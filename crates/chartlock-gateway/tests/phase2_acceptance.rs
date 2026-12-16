use chartlock_core::{
    HandoffCitation, PharmacyOutcome, Role, RuntimeMode, SYNTHETIC_PRIVATE_MARKER_P101,
};
use chartlock_db::DbRepo;
use chartlock_gateway::{
    BillingGateway, ClinicalGateway, GatewayError, PharmacyGateway, PreCommitHook, PublisherGateway,
};
use chartlock_llm::FixtureLlmClient;
use chartlock_meko::{FixtureMekoAdapter, MekoAdapter};
use sqlx::PgPool;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Barrier;
use uuid::Uuid;

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

async fn setup_fixture_env() -> (
    chartlock_core::AppConfig,
    PgPool,
    DbRepo,
    DbRepo,
    Arc<FixtureMekoAdapter>,
) {
    let root = workspace_root();
    let (cfg, owner) = chartlock_db::test_database(&root).await.unwrap();
    let app_pool = PgPool::connect(&cfg.database_url).await.unwrap();
    let pub_pool = PgPool::connect(&cfg.publisher_database_url).await.unwrap();
    let meko = Arc::new(FixtureMekoAdapter::new());
    (
        cfg,
        owner,
        DbRepo::new(app_pool),
        DbRepo::new(pub_pool),
        meko,
    )
}

async fn run_v1_baseline(
    cfg: &chartlock_core::AppConfig,
    app_db: &DbRepo,
    pub_db: &DbRepo,
    meko: &Arc<FixtureMekoAdapter>,
) -> (
    chartlock_core::AuthenticatedPrincipal,
    chartlock_core::AuthenticatedPrincipal,
    chartlock_core::AuthenticatedPrincipal,
    ClinicalGateway,
    PharmacyGateway,
    BillingGateway,
    PublisherGateway,
    chartlock_db::FactVersionRecord,
    Uuid,
    Uuid,
    Uuid,
) {
    let (clinician, _) = app_db
        .create_session("clinician_1", &cfg.session_secret)
        .await
        .unwrap();
    let (pharmacist, _) = app_db
        .create_session("pharmacist_1", &cfg.session_secret)
        .await
        .unwrap();
    let (billing_user, _) = app_db
        .create_session("billing_1", &cfg.session_secret)
        .await
        .unwrap();

    let clinical = ClinicalGateway::new(
        app_db.clone(),
        Arc::new(FixtureLlmClient),
        meko.clone(),
        RuntimeMode::Fixture,
    );
    let pharmacy = PharmacyGateway::new(app_db.clone(), meko.clone(), RuntimeMode::Fixture);
    let billing = BillingGateway::new(app_db.clone());
    let publisher = PublisherGateway::new(pub_db.clone(), meko.clone(), RuntimeMode::Fixture);

    // 1. Extract, approve, and publish v1
    let fact_v1 = clinical
        .run_clinical_extraction(&clinician, "P-101")
        .await
        .unwrap();
    clinical
        .submit_disclosure_decision(
            &clinician,
            "P-101",
            &fact_v1.fact_id,
            fact_v1.version,
            true,
            Some("Approved v1 for Phase 2 baseline"),
            &fact_v1.review.digest,
        )
        .await
        .unwrap();
    let job_v1 = publisher.process_next_outbox_job().await.unwrap().unwrap();
    assert_eq!(job_v1.state, "published_verified");

    // 2. Fresh Pharmacy check -> ReviewRequired
    let (eval_v1, _) = pharmacy
        .reconcile_fresh_session(&pharmacist, "P-101")
        .await
        .unwrap();
    assert_eq!(eval_v1.outcome, PharmacyOutcome::ReviewRequired);
    let pharm_decisions = app_db
        .list_decisions("P-101", Role::Pharmacy)
        .await
        .unwrap();
    let pharm_v1_id = pharm_decisions[0].decision_id;

    // 3. Cited Clinical handoff linked to Pharmacy v1 decision
    let handoff_v1 = clinical
        .create_clinical_handoff(&clinician, "P-101")
        .await
        .unwrap();
    assert_eq!(handoff_v1.status, "current");

    // 4. Independent Billing claim check (unaffected control)
    let billing_ws = billing
        .load_workspace(&billing_user, "P-101")
        .await
        .unwrap();
    assert_eq!(billing_ws.claim.claim_id, "CLM-101-8842");
    let billing_dec_id = billing_ws.latest_decision.unwrap().decision_id;

    (
        clinician,
        pharmacist,
        billing_user,
        clinical,
        pharmacy,
        billing,
        publisher,
        fact_v1,
        pharm_v1_id,
        handoff_v1.decision_id,
        billing_dec_id,
    )
}

#[tokio::test]
async fn phase2_full_correction_lifecycle_indirect_propagation_billing_control_and_replay() {
    let (cfg, owner, app_db, pub_db, meko) = setup_fixture_env().await;
    let (
        clinician,
        pharmacist,
        billing_user,
        clinical,
        pharmacy,
        billing,
        publisher,
        fact_v1,
        pharm_v1_id,
        handoff_v1_id,
        billing_dec_id,
    ) = run_v1_baseline(&cfg, &app_db, &pub_db, &meko).await;

    // Verify stored dependency chain:
    // Pharmacy alert -> direct dependency on (F-101-01, v1)
    // Clinical handoff -> INDIRECT dependency on pharmacy_alert.decision_id only
    let pharm_deps = app_db
        .list_decision_dependencies(pharm_v1_id)
        .await
        .unwrap();
    assert_eq!(pharm_deps.len(), 1);
    assert_eq!(
        pharm_deps[0].depends_on_fact_id.as_deref(),
        Some("F-101-01")
    );
    assert_eq!(pharm_deps[0].depends_on_fact_version, Some(1));
    assert_eq!(pharm_deps[0].dependency_kind, "direct");

    let handoff_deps = app_db
        .list_decision_dependencies(handoff_v1_id)
        .await
        .unwrap();
    assert_eq!(handoff_deps.len(), 1);
    assert_eq!(handoff_deps[0].depends_on_fact_id, None);
    assert_eq!(handoff_deps[0].depends_on_decision_id, Some(pharm_v1_id));
    assert_eq!(handoff_deps[0].dependency_kind, "indirect");

    // 1. Load signed addendum (clinical-only)
    let addendum = clinical
        .load_signed_addendum(&clinician, "P-101", &workspace_root().join("fixtures"))
        .await
        .unwrap();
    assert_eq!(addendum.document_id, "doc-p101-er-addendum-01");

    // 2. Propose withdrawal v2 and verify zero family/private leakage in shareable bytes
    let draft_v2 = clinical
        .propose_correction_withdrawal(&clinician, "P-101")
        .await
        .unwrap();
    assert_eq!(draft_v2.version, 2);
    assert_eq!(draft_v2.kind, "reaction_withdrawn");
    assert_eq!(draft_v2.supersedes_version, Some(1));
    let canonical_lower = draft_v2.review.canonical.to_lowercase();
    for forbidden in ["mother", "family", "vance", "custody", "social work"] {
        assert!(
            !canonical_lower.contains(forbidden),
            "withdrawal payload must not leak clinical-only term '{forbidden}'"
        );
    }
    assert!(
        !draft_v2
            .review
            .canonical
            .contains(SYNTHETIC_PRIVATE_MARKER_P101)
    );

    // 3. Reject withdrawal draft -> v1, Pharmacy alert, Clinical handoff, and Billing remain current
    let (_, rejected_state) = clinical
        .submit_disclosure_decision(
            &clinician,
            "P-101",
            &draft_v2.fact_id,
            draft_v2.version,
            false,
            Some("Hold withdrawal pending double check"),
            &draft_v2.review.digest,
        )
        .await
        .unwrap();
    assert_eq!(rejected_state.as_str(), "rejected");
    assert!(
        app_db
            .get_outbox_by_fact(&draft_v2.fact_id, draft_v2.version)
            .await
            .unwrap()
            .is_none()
    );
    let v1_after_reject = app_db
        .get_fact_version("P-101", &fact_v1.fact_id, 1, "clinical")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(v1_after_reject.status, "published_verified");
    assert_eq!(
        app_db
            .get_decision_by_id("P-101", pharm_v1_id, Role::Clinical)
            .await
            .unwrap()
            .unwrap()
            .status,
        "current"
    );
    assert_eq!(
        app_db
            .get_decision_by_id("P-101", handoff_v1_id, Role::Clinical)
            .await
            .unwrap()
            .unwrap()
            .status,
        "current"
    );

    // 4. Propose withdrawal again -> safely allocates revision v3 (never hardcoded v2!)
    let draft_v3 = clinical
        .propose_correction_withdrawal(&clinician, "P-101")
        .await
        .unwrap();
    assert_eq!(draft_v3.version, 3);
    assert_eq!(draft_v3.supersedes_version, Some(1));

    // 5. L03: Two concurrent approvals on v3 -> exactly ONE succeeds, ONE fails Duplicate
    let (r1, r2) = tokio::join!(
        clinical.submit_disclosure_decision(
            &clinician,
            "P-101",
            &draft_v3.fact_id,
            draft_v3.version,
            true,
            Some("Approved withdrawal"),
            &draft_v3.review.digest,
        ),
        clinical.submit_disclosure_decision(
            &clinician,
            "P-101",
            &draft_v3.fact_id,
            draft_v3.version,
            true,
            Some("Duplicate concurrent approval"),
            &draft_v3.review.digest,
        ),
    );
    assert!(
        (r1.is_ok() && matches!(r2, Err(GatewayError::Duplicate(_))))
            || (r2.is_ok() && matches!(r1, Err(GatewayError::Duplicate(_)))),
        "expected exactly one approval and one duplicate conflict: r1={r1:?}, r2={r2:?}"
    );

    // 6. Atomic withdrawal check: v1 superseded, direct Pharmacy alert outdated,
    //    INDIRECT Clinical handoff outdated, Billing control UNCHANGED!
    let v1_after_approve = app_db
        .get_fact_version("P-101", &fact_v1.fact_id, 1, "clinical")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(v1_after_approve.status, "superseded");

    let pharm_v1_after = app_db
        .get_decision_by_id("P-101", pharm_v1_id, Role::Clinical)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(pharm_v1_after.status, "outdated");
    assert_eq!(pharm_v1_after.outdated_by_fact_version, Some(3));

    let handoff_v1_after = app_db
        .get_decision_by_id("P-101", handoff_v1_id, Role::Clinical)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(handoff_v1_after.status, "outdated");
    assert_eq!(handoff_v1_after.outdated_by_fact_version, Some(3));

    let billing_after = app_db
        .get_decision_by_id("P-101", billing_dec_id, Role::Billing)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(billing_after.status, "current");

    // 7. L08 (PENDING_UPDATE): Before v3 finishes publishing, Pharmacy immediately blocks v1
    //    and returns VerificationPending, and Clinical refuses new handoff.
    let (pending_eval, pending_trace) = pharmacy
        .reconcile_fresh_session(&pharmacist, "P-101")
        .await
        .unwrap();
    assert_eq!(pending_eval.outcome, PharmacyOutcome::VerificationPending);
    assert_eq!(pending_trace, "update-pending");

    let handoff_while_pending = clinical.create_clinical_handoff(&clinician, "P-101").await;
    assert!(matches!(
        handoff_while_pending,
        Err(GatewayError::StaleSource(_))
    ));

    // 8. L04: Interrupted publish across worker restart -> stays pending, then recovers with 1 add
    let adds_before_v3 = meko.adds.load(std::sync::atomic::Ordering::SeqCst);
    meko.inject_timeout_after_add
        .store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(publisher.process_next_outbox_job().await.is_err());

    // Pharmacy must STILL see VerificationPending (never fall back to v1)
    let (still_pending, _) = pharmacy
        .reconcile_fresh_session(&pharmacist, "P-101")
        .await
        .unwrap();
    assert_eq!(still_pending.outcome, PharmacyOutcome::VerificationPending);

    // Restarted worker recovers without duplicate add
    let restarted_publisher =
        PublisherGateway::new(pub_db.clone(), meko.clone(), RuntimeMode::Fixture);
    let job_v3 = restarted_publisher
        .process_next_outbox_job()
        .await
        .unwrap()
        .unwrap();
    assert_eq!(job_v3.state, "published_verified");
    assert_eq!(
        meko.adds.load(std::sync::atomic::Ordering::SeqCst) - adds_before_v3,
        1,
        "restarted worker must reconcile existing add without duplicating memory_add"
    );

    // 9. L07 (SUPERSEDED): Confirm v1 is STILL ranked #1 in Meko context_search, yet fresh
    //    Pharmacy session excludes v1 before rule execution and evaluates v3 withdrawal.
    let shared_pack = "00000000-0000-4000-8000-000000000104";
    let raw_search = meko
        .context_search(shared_pack, "verify-order", "test", "penicillin", 10)
        .await
        .unwrap();
    assert!(
        raw_search
            .memories
            .first()
            .unwrap()
            .text
            .contains("\"version\":1"),
        "v1 must remain top-ranked hit in Meko to prove L07 exclusion"
    );

    let (eval_v3, _) = pharmacy
        .reconcile_fresh_session(&pharmacist, "P-101")
        .await
        .unwrap();
    assert_eq!(eval_v3.outcome, PharmacyOutcome::HistoryUnresolved);
    assert_eq!(eval_v3.fact_version, Some(3));
    assert_eq!(
        eval_v3.fact_verification.as_deref(),
        Some("entered_in_error")
    );
    assert!(!eval_v3.prescribing_or_clearance_issued);
    assert!(
        eval_v3
            .explanation
            .to_lowercase()
            .contains("does not establish")
    );
    assert!(!eval_v3.explanation.to_lowercase().contains("mother"));

    // 10. Revised clinical handoff cites v3 + new Pharmacy decision and links superseded_by
    let handoff_v3 = clinical
        .create_clinical_handoff(&clinician, "P-101")
        .await
        .unwrap();
    assert_eq!(handoff_v3.status, "current");
    assert_eq!(handoff_v3.fact_version, Some(3));
    assert!(handoff_v3.artifact_sha256.is_some());
    let handoff_note = handoff_v3.receipt_json["note"].as_str().unwrap();
    assert!(handoff_note.to_lowercase().contains("withdrawn"));
    assert!(handoff_note.to_lowercase().contains("does not establish"));

    // Verify Billing control STILL untouched after entire correction + revised handoff
    let billing_final = app_db
        .get_decision_by_id("P-101", billing_dec_id, Role::Billing)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(billing_final.status, "current");

    // 11. L10 (REPLAY): Authorized historical replay with ZERO provider calls!
    let meko_calls_before_replay = meko.call_count();

    let clin_replay_handoff = clinical
        .replay_decision(&clinician, "P-101", handoff_v1_id)
        .await
        .unwrap();
    assert!(clin_replay_handoff.is_historical);
    assert!(clin_replay_handoff.verified_integrity);
    assert!(!clin_replay_handoff.live_inference_used);
    assert!(!clin_replay_handoff.fresh_retrieval_used);
    assert_eq!(clin_replay_handoff.fact_version, Some(1));
    assert_eq!(
        clin_replay_handoff.superseded_by_decision_id,
        Some(handoff_v3.decision_id)
    );
    assert_eq!(clin_replay_handoff.source_documents.len(), 2);
    assert!(
        clin_replay_handoff
            .source_documents
            .iter()
            .all(|d| d.verified_hash_match)
    );

    let pharm_replay = pharmacy
        .replay_decision(&pharmacist, "P-101", pharm_v1_id)
        .await
        .unwrap();
    assert!(pharm_replay.is_historical);
    assert!(pharm_replay.source_documents.is_empty());
    assert!(pharm_replay.evidence_snapshot.get("citations").is_none());

    // Role boundaries on replay: Pharmacy cannot replay Clinical handoff; Billing cannot replay Pharmacy/Clinical
    assert!(matches!(
        pharmacy
            .replay_decision(&pharmacist, "P-101", handoff_v1_id)
            .await,
        Err(GatewayError::Forbidden(_))
    ));
    assert!(matches!(
        billing
            .replay_decision(&billing_user, "P-101", pharm_v1_id)
            .await,
        Err(GatewayError::Forbidden(_))
    ));
    assert!(matches!(
        billing
            .replay_decision(&billing_user, "P-101", handoff_v1_id)
            .await,
        Err(GatewayError::Forbidden(_))
    ));
    let billing_replay = billing
        .replay_decision(&billing_user, "P-101", billing_dec_id)
        .await
        .unwrap();
    assert!(!billing_replay.is_historical);
    assert_eq!(billing_replay.status, "current");

    assert_eq!(
        meko.call_count(),
        meko_calls_before_replay,
        "Historical replay must make ZERO Meko provider calls"
    );

    // Integrity failure test: tamper stored fact_digest via owner pool -> replay must fail clearly
    sqlx::query("UPDATE decisions SET fact_digest = 'tampered-hash' WHERE decision_id = $1")
        .bind(pharm_v1_id)
        .execute(&owner)
        .await
        .unwrap();
    assert!(matches!(
        clinical
            .replay_decision(&clinician, "P-101", pharm_v1_id)
            .await,
        Err(GatewayError::Validation(_))
    ));
}

#[tokio::test]
async fn phase2_rejects_fabricated_citations_and_mismatched_receipts() {
    let (cfg, _owner, app_db, pub_db, meko) = setup_fixture_env().await;
    let (
        clinician,
        _pharmacist,
        _billing_user,
        clinical,
        _pharmacy,
        _billing,
        _publisher,
        _fact_v1,
        _pharm_v1_id,
        _handoff_v1_id,
        _billing_dec_id,
    ) = run_v1_baseline(&cfg, &app_db, &pub_db, &meko).await;

    let calls_before = meko.call_count();
    let decisions_before = app_db
        .list_decisions("P-101", Role::Clinical)
        .await
        .unwrap()
        .len();

    // L09: Fabricated document ID rejected BEFORE artifact_put or DB storage
    let fake_doc = vec![HandoffCitation {
        document_id: "doc-fabricated-999".into(),
        version: 1,
        content_sha256: "0000".into(),
        quote: "Patient has confirmed anaphylaxis".into(),
    }];
    let res = clinical
        .create_clinical_handoff_with_options(&clinician, "P-101", None, Some(fake_doc))
        .await;
    assert!(matches!(res, Err(GatewayError::Validation(_))));
    assert_eq!(
        meko.call_count(),
        calls_before,
        "Fabricated citation must be rejected before any Meko artifact_put"
    );
    assert_eq!(
        app_db
            .list_decisions("P-101", Role::Clinical)
            .await
            .unwrap()
            .len(),
        decisions_before
    );

    // Mismatched / non-existent pharmacy receipt ID rejected
    let bad_receipt = clinical
        .create_clinical_handoff_with_options(&clinician, "P-101", Some(Uuid::new_v4()), None)
        .await;
    assert!(matches!(bad_receipt, Err(GatewayError::Validation(_))));
    assert_eq!(meko.call_count(), calls_before);
}

#[tokio::test]
async fn phase2_deterministic_inflight_race_prevents_stale_commit() {
    let (cfg, _owner, app_db, pub_db, meko) = setup_fixture_env().await;
    let (
        clinician,
        pharmacist,
        _billing_user,
        clinical,
        _pharmacy,
        _billing,
        _publisher,
        _fact_v1,
        pharm_v1_id,
        _handoff_v1_id,
        _billing_dec_id,
    ) = run_v1_baseline(&cfg, &app_db, &pub_db, &meko).await;

    // Load addendum and prepare withdrawal draft v2 (NOT yet approved)
    clinical
        .load_signed_addendum(&clinician, "P-101", &workspace_root().join("fixtures"))
        .await
        .unwrap();
    let draft_v2 = clinical
        .propose_correction_withdrawal(&clinician, "P-101")
        .await
        .unwrap();

    // Deterministic barrier: pause Pharmacy AND Clinical handoff right after retrieval/artifact creation,
    // approve the withdrawal v2 while both are in-flight, then resume both and assert both fail StaleSource!
    let reached_pharm = Arc::new(Barrier::new(2));
    let release_pharm = Arc::new(Barrier::new(2));
    let rp1 = reached_pharm.clone();
    let rel1 = release_pharm.clone();
    let pharm_hook: PreCommitHook = Arc::new(move || {
        let rp = rp1.clone();
        let rel = rel1.clone();
        Box::pin(async move {
            rp.wait().await;
            rel.wait().await;
        })
    });

    let reached_clin = Arc::new(Barrier::new(2));
    let release_clin = Arc::new(Barrier::new(2));
    let rc1 = reached_clin.clone();
    let rel2 = release_clin.clone();
    let clin_hook: PreCommitHook = Arc::new(move || {
        let rc = rc1.clone();
        let rel = rel2.clone();
        Box::pin(async move {
            rc.wait().await;
            rel.wait().await;
        })
    });

    let racing_pharmacy = PharmacyGateway::new(app_db.clone(), meko.clone(), RuntimeMode::Fixture)
        .with_pre_commit_hook(pharm_hook);
    let racing_clinical = ClinicalGateway::new(
        app_db.clone(),
        Arc::new(FixtureLlmClient),
        meko.clone(),
        RuntimeMode::Fixture,
    )
    .with_pre_commit_hook(clin_hook);

    let p_clone = pharmacist.clone();
    let pharm_task = tokio::spawn(async move {
        racing_pharmacy
            .reconcile_fresh_session(&p_clone, "P-101")
            .await
    });

    let c_clone = clinician.clone();
    let clin_task = tokio::spawn(async move {
        racing_clinical
            .create_clinical_handoff_with_options(&c_clone, "P-101", Some(pharm_v1_id), None)
            .await
    });

    // Wait until BOTH in-flight tasks have finished retrieval / artifact creation and paused before commit
    reached_pharm.wait().await;
    reached_clin.wait().await;

    // Now approve the correction withdrawal while both are paused in-flight!
    clinical
        .submit_disclosure_decision(
            &clinician,
            "P-101",
            &draft_v2.fact_id,
            draft_v2.version,
            true,
            Some("Approved correction during in-flight work"),
            &draft_v2.review.digest,
        )
        .await
        .unwrap();

    // Release both paused tasks
    release_pharm.wait().await;
    release_clin.wait().await;

    let pharm_res = pharm_task.await.unwrap();
    let clin_res = clin_task.await.unwrap();

    assert!(
        matches!(pharm_res, Err(GatewayError::StaleSource(_))),
        "In-flight Pharmacy check must be rejected as stale, got: {pharm_res:?}"
    );
    assert!(
        matches!(clin_res, Err(GatewayError::StaleSource(_))),
        "In-flight Clinical handoff must be rejected as stale, got: {clin_res:?}"
    );

    // Zero stale current decisions may exist after the race
    let all_decisions = app_db
        .list_decisions("P-101", Role::Clinical)
        .await
        .unwrap();
    assert!(
        all_decisions.iter().all(|d| d.status == "outdated"),
        "All v1 clinical and pharmacy decisions must be outdated; no stale decision may be current"
    );

    // Delayed worker cannot reactivate superseded v1
    let v1_outbox = app_db
        .get_outbox_by_fact("F-101-01", 1)
        .await
        .unwrap()
        .unwrap();
    let reactivate = pub_db
        .mark_outbox_verified(
            v1_outbox.outbox_id,
            "P-101",
            "F-101-01",
            1,
            "late-conv",
            "late-mem",
            1,
            1,
        )
        .await;
    assert!(
        reactivate.is_err(),
        "Delayed worker must never reactivate a superseded v1 fact"
    );
    let v1_still = app_db
        .get_fact_version("P-101", "F-101-01", 1, "clinical")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(v1_still.status, "superseded");
}
