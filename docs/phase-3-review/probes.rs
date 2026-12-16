// Temporarily place next to phase3_governance.rs to reproduce in the local test harness.
// For permanent use append only the tests below this include to phase3_governance.rs.
include!("phase3_governance.rs");

#[tokio::test]
async fn review_role_safe_directory_workspace_and_timeline() {
    let (_, cfg, db, _, _, _, _, pharmacy, billing, _) = setup_phase3_env().await;
    let mut exposed = Vec::new();
    for role in ["pharmacist_1", "billing_1"] {
        let (p, _) = db.create_session(role, &cfg.session_secret).await.unwrap();
        let patients = db
            .list_assigned_patients(&p, RuntimeMode::Fixture)
            .await
            .unwrap();
        assert!(patients.iter().any(|p| p.patient_id == "P-102"));
        let (ws, tl) = if role == "billing_1" {
            (
                serde_json::to_string(&billing.load_workspace(&p, "P-102").await.unwrap()).unwrap(),
                billing.decision_timeline(&p, "P-102").await.unwrap(),
            )
        } else {
            (
                serde_json::to_string(&pharmacy.load_workspace(&p, "P-102").await.unwrap())
                    .unwrap(),
                pharmacy.decision_timeline(&p, "P-102").await.unwrap(),
            )
        };
        for (name, json) in [
            ("directory", serde_json::to_string(&patients).unwrap()),
            ("workspace", ws),
            ("timeline", serde_json::to_string(&tl).unwrap()),
        ] {
            if json.to_lowercase().contains("family history only") {
                exposed.push((role, name));
            }
        }
    }
    assert!(
        exposed.is_empty(),
        "Unapproved family history disclosed to {exposed:?}"
    );
}

#[tokio::test]
async fn review_draft_is_not_a_correction() {
    let (root, cfg, db, _, _, _, clinical, _, _, publisher) = setup_phase3_env().await;
    let (p, _) = db
        .create_session("clinician_1", &cfg.session_secret)
        .await
        .unwrap();
    let f = clinical.run_clinical_extraction(&p, "P-101").await.unwrap();
    clinical
        .submit_disclosure_decision(
            &p,
            "P-101",
            &f.fact_id,
            f.version,
            true,
            None,
            &f.review.digest,
        )
        .await
        .unwrap();
    assert_eq!(
        publisher
            .process_next_outbox_job()
            .await
            .unwrap()
            .unwrap()
            .state,
        "published_verified"
    );
    clinical
        .load_signed_addendum(&p, "P-101", &root.join("fixtures"))
        .await
        .unwrap();
    let draft = clinical
        .propose_correction_withdrawal(&p, "P-101")
        .await
        .unwrap();
    assert_eq!(draft.status, "pending_review");
    assert!(
        db.get_outbox_by_fact(&draft.fact_id, draft.version)
            .await
            .unwrap()
            .is_none()
    );
    let timeline = clinical.decision_timeline(&p, "P-101").await.unwrap();
    let prior = timeline
        .snapshots
        .iter()
        .find(|s| s.stage_key == "after_sharing")
        .unwrap();
    let next = timeline
        .snapshots
        .iter()
        .find(|s| s.stage_key == "after_correction")
        .unwrap();
    assert!(
        !prior.is_historical
            && !next.recorded
            && !next.why_changed.contains("approved a minimal withdrawal"),
        "Draft described as effective, prior historical={}, correction recorded={}, approval claimed={}",
        prior.is_historical,
        next.recorded,
        next.why_changed.contains("approved a minimal withdrawal")
    );
}

#[tokio::test]
async fn review_comparison_is_read_only() {
    let (_, cfg, db, _, _, meko, clinical, pharmacy, billing, _) = setup_phase3_env().await;
    let (p, _) = db
        .create_session("demo_comparator", &cfg.session_secret)
        .await
        .unwrap();
    let meko: Arc<dyn MekoAdapter> = meko;
    let mode = RuntimeMode::Fixture;
    assert!(
        db.find_current_billing_decision("P-101", "CLM-101-8842", mode)
            .await
            .unwrap()
            .is_none()
    );
    let view = run_privileged_access_comparison_impl(
        &db,
        &meko,
        &clinical,
        &pharmacy,
        &billing,
        &p,
        &cfg.session_secret,
        "P-101",
        mode,
    )
    .await
    .unwrap();
    assert!(view.read_only);
    assert!(
        db.find_current_billing_decision("P-101", "CLM-101-8842", mode)
            .await
            .unwrap()
            .is_none(),
        "Read-only comparison created a persisted Billing decision"
    );
}

#[tokio::test]
async fn review_comparison_cleans_up_on_failure() {
    let (_, cfg, db, _, owner, meko, clinical, pharmacy, billing, _) = setup_phase3_env().await;
    let (p, _) = db
        .create_session("demo_comparator", &cfg.session_secret)
        .await
        .unwrap();
    let meko: Arc<dyn MekoAdapter> = meko;
    let q = "SELECT count(*) FROM sessions WHERE revoked_at IS NULL AND expires_at > now()";
    let before: i64 = sqlx::query_scalar(q).fetch_one(&owner).await.unwrap();
    let rev=sqlx::query("UPDATE assignments SET revoked_at=now() WHERE patient_id='P-101' AND principal_id='pharmacist_1'").execute(&owner).await.unwrap();
    assert!(rev.rows_affected() > 0);
    let result = run_privileged_access_comparison_impl(
        &db,
        &meko,
        &clinical,
        &pharmacy,
        &billing,
        &p,
        &cfg.session_secret,
        "P-101",
        RuntimeMode::Fixture,
    )
    .await;
    let after: i64 = sqlx::query_scalar(q).fetch_one(&owner).await.unwrap();
    assert!(result.is_err());
    assert_eq!(
        after, before,
        "Failed comparison left temporary sessions active"
    );
}

#[tokio::test]
async fn review_empty_timeline_has_no_recorded_checks() {
    let (_, cfg, db, _, _, _, clinical, pharmacy, _, _) = setup_phase3_env().await;
    let (c, _) = db
        .create_session("clinician_1", &cfg.session_secret)
        .await
        .unwrap();
    let (p, _) = db
        .create_session("pharmacist_1", &cfg.session_secret)
        .await
        .unwrap();
    let c = clinical.decision_timeline(&c, "P-101").await.unwrap();
    let p = pharmacy.decision_timeline(&p, "P-101").await.unwrap();
    let recorded: Vec<_> = [c, p]
        .iter()
        .flat_map(|v| {
            v.snapshots
                .iter()
                .filter(|s| s.recorded)
                .map(|s| (v.viewer_role.as_str().to_owned(), s.stage_key.clone()))
        })
        .collect();
    assert!(
        recorded.is_empty(),
        "Snapshots recorded without any checks: {recorded:?}"
    );
}
