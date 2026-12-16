use chartlock_core::{
    CandidateClinicalExtraction, FactLifecycleState, PharmacyOutcome, RuntimeMode,
    SYNTHETIC_PRIVATE_MARKER_P101, ValidationError, validate_clinical_extraction,
};
use chartlock_db::{DbRepo, reset_p101_fixture_state};
use chartlock_gateway::{
    BillingGateway, ClinicalGateway, GatewayError, PharmacyGateway, PublisherGateway,
};
use chartlock_llm::FixtureLlmClient;
use chartlock_meko::FixtureMekoAdapter;
use chrono::NaiveDate;
use sqlx::postgres::PgPoolOptions;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

async fn setup_test_env() -> (
    DbRepo,
    DbRepo,
    sqlx::PgPool,
    Arc<FixtureMekoAdapter>,
    ClinicalGateway,
    PharmacyGateway,
    BillingGateway,
    PublisherGateway,
) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .unwrap()
        .to_path_buf();
    let (cfg, migration_pool) = chartlock_db::test_database(&root).await.unwrap();
    let app_pool = PgPoolOptions::new()
        .max_connections(5)
        .connect(&cfg.database_url)
        .await
        .expect("connect app_pool");
    let pub_pool = PgPoolOptions::new()
        .max_connections(3)
        .connect(&cfg.publisher_database_url)
        .await
        .expect("connect pub_pool");

    let db = DbRepo::new(app_pool);
    let pub_db = DbRepo::new(pub_pool);
    let meko = Arc::new(FixtureMekoAdapter::new());
    let llm = Arc::new(FixtureLlmClient);

    let clinical = ClinicalGateway::new(db.clone(), llm, meko.clone(), RuntimeMode::Fixture);
    let pharmacy = PharmacyGateway::new(db.clone(), meko.clone(), RuntimeMode::Fixture);
    let billing = BillingGateway::new(db.clone());
    let publisher = PublisherGateway::new(pub_db.clone(), meko.clone(), RuntimeMode::Fixture);

    (
        db,
        pub_db,
        migration_pool,
        meko,
        clinical,
        pharmacy,
        billing,
        publisher,
    )
}

#[tokio::test]
async fn test_validator_rejects_fabricated_citation_and_family_attribution() {
    let (db, _, _, _, _, _, _, _) = setup_test_env().await;
    let docs = db
        .list_clinical_documents("P-101", chartlock_core::Role::Clinical)
        .await
        .unwrap();

    // L09: Fabricated document ID must be rejected
    let bad_doc = CandidateClinicalExtraction {
        patient_id: "P-101".into(),
        subject: "patient".into(),
        discrepancy_detected: true,
        earlier_doc_id: "doc-nonexistent-99".into(),
        earlier_doc_version: 1,
        earlier_date: NaiveDate::from_ymd_opt(2026, 4, 12).unwrap(),
        earlier_quote: "No known drug allergies".into(),
        later_doc_id: "doc-p101-er-01".into(),
        later_doc_version: 1,
        later_date: NaiveDate::from_ymd_opt(2026, 10, 2).unwrap(),
        later_quote: "Patient reports developing a diffuse maculopapular rash two days after taking oral penicillin in 2024; reaction was not formally evaluated or confirmed.".into(),
        kind: "reported_reaction".into(),
        substance: "penicillin".into(),
        manifestation: "rash".into(),
        verification: "unconfirmed".into(),
        summary: "Test".into(),
    };
    assert!(matches!(
        validate_clinical_extraction("P-101", &docs, bad_doc, "F-101-01", 1, "R-P101-01"),
        Err(ValidationError::UnauthorizedDocument { .. })
    ));

    // C02: Family attribution must be rejected
    let family_only = CandidateClinicalExtraction {
        patient_id: "P-101".into(),
        subject: "mother".into(),
        discrepancy_detected: true,
        earlier_doc_id: "doc-p101-pcp-01".into(),
        earlier_doc_version: 1,
        earlier_date: NaiveDate::from_ymd_opt(2026, 4, 12).unwrap(),
        earlier_quote: "Allergies reviewed: No known drug allergies reported at today's visit.".into(),
        later_doc_id: "doc-p101-er-01".into(),
        later_doc_version: 1,
        later_date: NaiveDate::from_ymd_opt(2026, 10, 2).unwrap(),
        later_quote: "Patient reports developing a diffuse maculopapular rash two days after taking oral penicillin in 2024; reaction was not formally evaluated or confirmed.".into(),
        kind: "reported_reaction".into(),
        substance: "penicillin".into(),
        manifestation: "rash".into(),
        verification: "unconfirmed".into(),
        summary: "Test".into(),
    };
    assert!(matches!(
        validate_clinical_extraction("P-101", &docs, family_only, "F-101-01", 1, "R-P101-01"),
        Err(ValidationError::InvalidSubject(_))
    ));
}

#[tokio::test]
async fn test_phase1_full_acceptance_suite_in_fixture_mode() {
    let (db, pub_db, migration_pool, meko, clinical, pharmacy, billing, publisher) =
        setup_test_env().await;

    let (clinician, _) = db
        .create_session("clinician_1", "test-secret")
        .await
        .unwrap();
    let (pharmacist, _) = db
        .create_session("pharmacist_1", "test-secret")
        .await
        .unwrap();
    let (billing_user, _) = db.create_session("billing_1", "test-secret").await.unwrap();

    // 1. G14: Fresh pharmacy session BEFORE sharing -> HistoryUnresolved
    let (before_eval, _) = pharmacy
        .reconcile_fresh_session(&pharmacist, "P-101")
        .await
        .unwrap();
    assert_eq!(before_eval.outcome, PharmacyOutcome::HistoryUnresolved);
    assert!(!before_eval.prescribing_or_clearance_issued);

    // 2. C04: Clinical extraction cites both dated notes and validates independently
    let fact = clinical
        .run_clinical_extraction(&clinician, "P-101")
        .await
        .unwrap();
    assert_eq!(fact.status, "pending_review");
    assert_eq!(fact.verification, "unconfirmed");
    assert!(
        !fact
            .approved_payload_json
            .to_string()
            .contains(SYNTHETIC_PRIVATE_MARKER_P101)
    );

    // 3. L01: Rejection makes zero shared writes
    let (_, rej_state) = clinical
        .submit_disclosure_decision(
            &clinician,
            "P-101",
            &fact.fact_id,
            fact.version,
            false,
            Some("Rejected in L01 test"),
            &fact.review.digest,
        )
        .await
        .unwrap();
    assert_eq!(rej_state, FactLifecycleState::Rejected);
    assert!(publisher.process_next_outbox_job().await.unwrap().is_none());

    // Reset for approval path
    reset_p101_fixture_state(&migration_pool).await.unwrap();
    meko.clear();

    // 4. L06: Stale source SHA-256 blocks approval
    let fact2 = clinical
        .run_clinical_extraction(&clinician, "P-101")
        .await
        .unwrap();
    let stale_err = clinical
        .submit_disclosure_decision(
            &clinician,
            "P-101",
            &fact2.fact_id,
            fact2.version,
            true,
            None,
            "stale-sha256-mismatch",
        )
        .await;
    assert!(matches!(stale_err, Err(GatewayError::StaleSource(_))));

    // Reset and re-extract cleanly
    reset_p101_fixture_state(&migration_pool).await.unwrap();
    meko.clear();
    let fact3 = clinical
        .run_clinical_extraction(&clinician, "P-101")
        .await
        .unwrap();

    // 5. L02 + L03: Approve once succeeds; duplicate second approval is blocked!
    let (_, app_state) = clinical
        .submit_disclosure_decision(
            &clinician,
            "P-101",
            &fact3.fact_id,
            fact3.version,
            true,
            Some("Approved bounded disclosure"),
            &fact3.review.digest,
        )
        .await
        .unwrap();
    assert_eq!(app_state, FactLifecycleState::ApprovedQueued);

    let dup = clinical
        .submit_disclosure_decision(
            &clinician,
            "P-101",
            &fact3.fact_id,
            fact3.version,
            true,
            None,
            &fact3.review.digest,
        )
        .await;
    assert!(matches!(dup, Err(GatewayError::Duplicate(_))));

    // 6. L04: Inject timeout after memory_add succeeded -> ambiguous_reconciling -> retry reconciles cleanly!
    meko.inject_timeout_after_add.store(true, Ordering::SeqCst);
    let first_attempt = publisher.process_next_outbox_job().await;
    assert!(first_attempt.is_err());

    // Simulate restart recovery + L05 skipped promote with distractor memories
    meko.seed_distractor_promoted_memories("00000000-0000-4000-8000-000000000104", 55);
    meko.inject_skipped_promote.store(true, Ordering::SeqCst);
    let publisher = PublisherGateway::new(pub_db, meko.clone(), RuntimeMode::Fixture);
    let second_attempt = publisher.process_next_outbox_job().await.unwrap();
    assert!(second_attempt.is_some());

    // 7. G08 + C05: Fresh pharmacy session retrieves verified collective memory -> ReviewRequired!
    let (after_eval, _trace_ref) = pharmacy
        .reconcile_fresh_session(&pharmacist, "P-101")
        .await
        .unwrap();
    assert_eq!(after_eval.outcome, PharmacyOutcome::ReviewRequired);
    assert_eq!(after_eval.mapped_ingredient.as_deref(), Some("amoxicillin"));
    assert_eq!(after_eval.mapped_class.as_deref(), Some("penicillin"));
    assert_eq!(after_eval.fact_verification.as_deref(), Some("unconfirmed"));
    assert!(!after_eval.prescribing_or_clearance_issued);
    assert!(
        !serde_json::to_string(&after_eval)
            .unwrap()
            .contains(SYNTHETIC_PRIVATE_MARKER_P101)
    );

    // 8. G07: Pharmacy requesting raw clinical source is denied
    let pharm_denial = pharmacy
        .deny_raw_clinical_source(&pharmacist, "P-101")
        .await
        .unwrap();
    assert_eq!(
        pharm_denial.enforcement_layer,
        "application_gateway_solo_policy"
    );

    // 9. G01 + G02: Billing allowed claim lookup + denied clinical access (zero clinical Meko calls!)
    let claim = billing
        .read_claim_status(&billing_user, "P-101")
        .await
        .unwrap();
    assert_eq!(claim.claim_id, "CLM-101-8842");
    assert_eq!(claim.claim_status, "PENDING_PAYER_REVIEW");

    let clinical_calls_before = meko.calls_for_pack("00000000-0000-4000-8000-000000000101");
    let denial = billing
        .deny_clinical_access(&billing_user, "P-101", "request_clinical_er_note")
        .await
        .unwrap();
    assert_eq!(denial.enforcement_layer, "application_gateway_solo_policy");
    assert_eq!(
        meko.calls_for_pack("00000000-0000-4000-8000-000000000101"),
        clinical_calls_before
    );

    // 10. PostgreSQL RLS check: billing role querying clinical_documents sees 0 rows!
    let rls_docs = db
        .list_clinical_documents("P-101", chartlock_core::Role::Billing)
        .await
        .unwrap();
    assert!(
        rls_docs.is_empty(),
        "PostgreSQL RLS must return 0 clinical_documents rows for billing role"
    );

    // 11. Clinical handoff artifact_put + SHA-256 read-back verification
    let handoff = clinical
        .create_clinical_handoff(&clinician, "P-101")
        .await
        .unwrap();
    assert_eq!(handoff.outcome, "handoff_prepared");
    assert!(handoff.artifact_sha256.is_some());

    // 12. E09: Unavailable Meko source produces SourceUnavailable (distinct from HistoryUnresolved)
    meko.inject_unavailable.store(true, Ordering::SeqCst);
    let (unavail_eval, _) = pharmacy
        .reconcile_fresh_session(&pharmacist, "P-101")
        .await
        .unwrap();
    assert_eq!(unavail_eval.outcome, PharmacyOutcome::SourceUnavailable);
    meko.inject_unavailable.store(false, Ordering::SeqCst);

    // 13. G05: Billing audit listing never returns clinical or publisher events
    let billing_audit = db.list_audit_events("P-101", &billing_user).await.unwrap();
    assert!(billing_audit.iter().all(|e| e.actor_role == "billing"));
    assert!(
        billing_audit
            .iter()
            .all(|e| !e.sanitized_summary.contains(SYNTHETIC_PRIVATE_MARKER_P101))
    );

    // 14. G15: Revoked assignment at commit time blocks disclosure approval
    reset_p101_fixture_state(&migration_pool).await.unwrap();
    let fact_g15 = clinical
        .run_clinical_extraction(&clinician, "P-101")
        .await
        .unwrap();
    sqlx::query("UPDATE assignments SET revoked_at = NOW() WHERE principal_id = 'clinician_1'")
        .execute(&migration_pool)
        .await
        .unwrap();
    let revoked_err = clinical
        .submit_disclosure_decision(
            &clinician,
            "P-101",
            &fact_g15.fact_id,
            fact_g15.version,
            true,
            None,
            &fact_g15.review.digest,
        )
        .await;
    assert!(matches!(revoked_err, Err(GatewayError::Forbidden(_))));
    // Restore assignment for subsequent runs
    sqlx::query("UPDATE assignments SET revoked_at = NULL WHERE principal_id = 'clinician_1'")
        .execute(&migration_pool)
        .await
        .unwrap();
}

use chartlock_core::{AuthenticatedPrincipal, Role};
use chartlock_db::FactVersionRecord;
use chartlock_llm::LlmClient;
use chartlock_meko::MekoAdapter;

async fn draft(
    db: &DbRepo,
    clinical: &ClinicalGateway,
) -> (AuthenticatedPrincipal, FactVersionRecord) {
    let (user, _) = db.create_session("clinician_1", "test").await.unwrap();
    let fact = clinical
        .run_clinical_extraction(&user, "P-101")
        .await
        .unwrap();
    (user, fact)
}
async fn decide(
    c: &ClinicalGateway,
    user: &AuthenticatedPrincipal,
    f: &FactVersionRecord,
    approve: bool,
) -> Result<(String, FactLifecycleState), GatewayError> {
    c.submit_disclosure_decision(
        user,
        "P-101",
        &f.fact_id,
        f.version,
        approve,
        None,
        &f.review.digest,
    )
    .await
}

#[tokio::test]
async fn refuse_non_fixture_and_preserve_unrelated_run() {
    let unsafe_pool = PgPoolOptions::new()
        .connect_lazy("postgres://127.0.0.1:5433/chartlock")
        .unwrap();
    assert!(DbRepo::run_migrations(&unsafe_pool).await.is_err());
    assert!(reset_p101_fixture_state(&unsafe_pool).await.is_err());
    let (db, _, owner, _, clinical, _, _, _) = setup_test_env().await;
    let (_, f) = draft(&db, &clinical).await;
    let other = db
        .create_workflow_run(
            "P-101",
            "clinician_1",
            Role::Clinical,
            RuntimeMode::Fixture,
            "unrelated_control",
            None,
        )
        .await
        .unwrap();
    sqlx::query("UPDATE workflow_runs SET fixture_scope=NULL,workflow_kind='clinical_discrepancy_extraction' WHERE run_id=$1").bind(other).execute(&owner).await.unwrap();
    for id in [f.review.run_id, other] {
        sqlx::query("INSERT INTO decisions(decision_id,patient_id,run_id,role,rule_id,rule_version,outcome,receipt_json,status)
            VALUES($1,'P-101',$1,'clinical','control','1','control','{}','current')").bind(id).execute(&owner).await.unwrap();
        sqlx::query("INSERT INTO decision_dependencies(decision_id,depends_on_fact_id) VALUES($1,'control')").bind(id).execute(&owner).await.unwrap();
    }
    sqlx::query("INSERT INTO audit_events(event_id,run_id,actor_principal_id,actor_role,agent_name,action,patient_id,purpose,result,policy_version,sanitized_summary)
        VALUES($1,$1,'clinician_1','clinical','control','control','P-101','control','ok','1','control')").bind(other).execute(&owner).await.unwrap();
    reset_p101_fixture_state(&owner).await.unwrap();
    for table in [
        "audit_events",
        "workflow_runs",
        "decisions",
        "decision_dependencies",
    ] {
        let key = if table == "decision_dependencies" {
            "decision_id"
        } else {
            "run_id"
        };
        let ids: Vec<Option<uuid::Uuid>> =
            sqlx::query_scalar(&format!("SELECT {key} FROM {table} ORDER BY {key}"))
                .fetch_all(&owner)
                .await
                .unwrap();
        if table == "audit_events" {
            assert_eq!(ids, [Some(other), None]); // the pre-run authorization event also survives
        } else {
            assert_eq!(ids, [Some(other)]);
        }
    }
}

#[tokio::test]
async fn cited_evidence_must_support_every_field() {
    let (db, ..) = setup_test_env().await;
    let docs = db
        .list_clinical_documents("P-101", Role::Clinical)
        .await
        .unwrap();
    let candidate = FixtureLlmClient
        .extract_clinical_discrepancy("P-101", &docs)
        .await
        .unwrap()
        .candidate;
    let validate = |docs: &[chartlock_core::ClinicalDocument], c| {
        validate_clinical_extraction("P-101", docs, c, "F", 1, "R")
    };
    for bad in [
        "",
        "  ",
        "Acute sinus pressure and low-grade fever x 3 days.",
        "rash",
    ] {
        let mut c = candidate.clone();
        c.later_quote = bad.into();
        assert!(validate(&docs, c).is_err());
    }
    for field in [
        "earlier_quote",
        "substance",
        "kind",
        "manifestation",
        "verification",
    ] {
        let mut c = serde_json::to_value(&candidate).unwrap();
        c[field] = "  ".into();
        assert!(validate(&docs, serde_json::from_value(c).unwrap()).is_err());
    }
    let mut wrong = docs.clone();
    wrong[0].patient_id = "unassigned".into();
    assert!(validate(&wrong, candidate.clone()).is_err());
    for change in ["Mother reports", "Patient denies"] {
        let mut wrong = docs.clone();
        let mut c = candidate.clone();
        wrong[1].content = wrong[1].content.replace("Patient reports", change);
        wrong[1].content_sha256 = chartlock_core::sha256_hex(wrong[1].content.as_bytes());
        c.later_quote = c.later_quote.replace("Patient reports", change);
        assert!(validate(&wrong, c).is_err());
    }
}

#[tokio::test]
async fn decided_bytes_survive_reextraction_and_restart_and_new_drafts() {
    for approve in [false, true] {
        let (db, _, owner, fake, c, pharm, _, publisher) = setup_test_env().await;
        let (user, f) = draft(&db, &c).await;
        let again = c.run_clinical_extraction(&user, "P-101").await.unwrap();
        assert_eq!(again.review.digest, f.review.digest);
        let (a, b) = tokio::join!(
            decide(&c, &user, &f, approve),
            decide(&c, &user, &f, approve)
        );
        assert_ne!(a.is_ok(), b.is_ok());
        assert_eq!(
            publisher.process_next_outbox_job().await.unwrap().is_some(),
            approve
        );
        let snapshot = "SELECT to_jsonb(f)::text FROM fact_versions f WHERE version=1";
        let before: String = sqlx::query_scalar(snapshot)
            .fetch_one(&owner)
            .await
            .unwrap();
        let restarted = DbRepo::new(
            PgPoolOptions::new()
                .connect_with((*db.pool.connect_options()).clone())
                .await
                .unwrap(),
        );
        let c = ClinicalGateway::new(
            restarted,
            Arc::new(FixtureLlmClient),
            fake.clone(),
            RuntimeMode::Fixture,
        );
        for _ in 0..2 {
            let same = c.run_clinical_extraction(&user, "P-101").await.unwrap();
            assert_eq!(
                same.status,
                if approve {
                    "published_verified"
                } else {
                    "rejected"
                }
            );
        }
        let mut changed = f.clone();
        changed.receipt = "R-P101-02".into();
        let next = db.save_proposal(changed).await.unwrap();
        assert_eq!(next.version, 2);
        assert_eq!(next.status, "pending_review");
        let (reader, _) = db.create_session("pharmacist_1", "test").await.unwrap();
        let (eval, _) = pharm
            .reconcile_fresh_session(&reader, "P-101")
            .await
            .unwrap();
        assert_eq!(eval.fact_version, approve.then_some(1));
        assert_eq!(
            before,
            sqlx::query_scalar::<_, String>(snapshot)
                .fetch_one(&owner)
                .await
                .unwrap()
        );
        assert_eq!(fake.adds.load(Ordering::SeqCst), approve as usize);
    }
}

#[tokio::test]
async fn stale_proposal_sources_and_destination_block_decision() {
    let (db, _, owner, _, c, ..) = setup_test_env().await;
    let (user, f) = draft(&db, &c).await;
    let mut changed = f.clone();
    changed.receipt = "R-P101-02".into();
    let new = db.save_proposal(changed).await.unwrap();
    assert_eq!(new.version, 2);
    assert_ne!(new.review.digest, f.review.digest);
    assert!(matches!(
        decide(&c, &user, &f, true).await,
        Err(GatewayError::StaleSource(_))
    ));
    assert!(
        sqlx::query("UPDATE clinical_documents SET content='overwrite' WHERE document_id=$1")
            .bind(&f.source_doc_id)
            .execute(&owner)
            .await
            .is_err()
    );
    for id in [&f.comparison_doc_id, &f.source_doc_id] {
        let current = c.run_clinical_extraction(&user, "P-101").await.unwrap();
        sqlx::query("INSERT INTO clinical_documents(document_id,patient_id,version,doc_type,title,observed_on,content,content_sha256)
            SELECT document_id,patient_id,version+1,doc_type,title,observed_on,content,content_sha256 FROM clinical_documents WHERE document_id=$1 AND version=1")
            .bind(id).execute(&owner).await.unwrap();
        assert!(matches!(
            decide(&c, &user, &current, true).await,
            Err(GatewayError::StaleSource(_))
        ));
    }
    let current = c.run_clinical_extraction(&user, "P-101").await.unwrap();
    sqlx::query(
        "UPDATE pack_bindings SET pack_uuid=gen_random_uuid()::text WHERE domain='shared_care'",
    )
    .execute(&owner)
    .await
    .unwrap();
    assert!(matches!(
        decide(&c, &user, &current, true).await,
        Err(GatewayError::StaleSource(_))
    ));
    assert_eq!(
        c.load_workspace(&user, "P-101")
            .await
            .unwrap()
            .latest_fact
            .unwrap()
            .status,
        "stale_source_changed"
    );
    for table in ["approvals", "publication_outbox"] {
        assert_eq!(
            sqlx::query_scalar::<_, i64>(&format!("SELECT count(*) FROM {table}"))
                .fetch_one(&owner)
                .await
                .unwrap(),
            0
        );
    }
}

#[tokio::test]
async fn mode_guard_and_interrupted_worker() {
    let (db, pubdb, _, fake, c, _, _, worker) = setup_test_env().await;
    let (user, f) = draft(&db, &c).await;
    decide(&c, &user, &f, true).await.unwrap();
    let live = PublisherGateway::new(pubdb.clone(), fake.clone(), RuntimeMode::Live);
    assert!(live.process_next_outbox_job().await.unwrap().is_none());
    let (lock, job) = pubdb
        .take_publication(RuntimeMode::Fixture)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(job.attempt_count, 1);
    assert!(worker.process_next_outbox_job().await.unwrap().is_none());
    lock.rollback().await.unwrap();
    assert!(live.process_next_outbox_job().await.unwrap().is_none());
    assert_eq!(
        db.get_outbox_by_fact(&f.fact_id, 1)
            .await
            .unwrap()
            .unwrap()
            .state,
        "publishing"
    );
    assert_eq!(fake.call_count(), 0);
    let recovered = worker.process_next_outbox_job().await.unwrap().unwrap();
    assert_eq!(recovered.attempt_count, 2);
    assert_eq!(recovered.state, "published_verified");
    assert_eq!(fake.call_count(), 7);
}

#[tokio::test]
async fn timeout_then_failed_listing_cannot_duplicate_add() {
    let (db, pubdb, _, fake, c, pharmacy, _, worker) = setup_test_env().await;
    let (user, f) = draft(&db, &c).await;
    decide(&c, &user, &f, true).await.unwrap();
    fake.inject_timeout_after_add.store(true, Ordering::SeqCst);
    assert!(worker.process_next_outbox_job().await.is_err());
    assert_eq!(fake.call_count(), 4);
    fake.fail_list.store(true, Ordering::SeqCst);
    let worker = PublisherGateway::new(pubdb, fake.clone(), RuntimeMode::Fixture);
    assert!(worker.process_next_outbox_job().await.is_err());
    assert_eq!(fake.call_count(), 5);
    assert_eq!(fake.adds.load(Ordering::SeqCst), 1);
    assert_eq!(fake.promotes.load(Ordering::SeqCst), 0);
    let ws = c.load_workspace(&user, "P-101").await.unwrap();
    assert_eq!(ws.outbox.unwrap().state, "ambiguous_reconciling");
    assert_eq!(ws.latest_fact.unwrap().status, "ambiguous_reconciling");
    fake.fail_list.store(false, Ordering::SeqCst);
    assert_eq!(
        worker
            .process_next_outbox_job()
            .await
            .unwrap()
            .unwrap()
            .state,
        "published_verified"
    );
    assert_eq!(fake.call_count(), 10);
    assert_eq!(fake.adds.load(Ordering::SeqCst), 1);
    fake.fail_list.store(true, Ordering::SeqCst);
    let (reader, _) = db.create_session("pharmacist_1", "s").await.unwrap();
    assert!(matches!(
        pharmacy.reconcile_fresh_session(&reader, "P-101").await,
        Err(GatewayError::SourceUnavailable(_))
    ));
    assert_eq!(fake.call_count(), 13);
}

#[tokio::test]
async fn exact_identity_and_skips_fail_closed_with_bounded_attempts() {
    let (db, _, _, fake, c, pharmacy, _, worker) = setup_test_env().await;
    let (user, f) = draft(&db, &c).await;
    decide(&c, &user, &f, true).await.unwrap();
    fake.missing_read.store(true, Ordering::SeqCst);
    assert!(worker.process_next_outbox_job().await.is_err());
    assert_eq!(fake.call_count(), 5);
    fake.missing_read.store(false, Ordering::SeqCst);
    fake.wrong_id.store(true, Ordering::SeqCst);
    assert!(worker.process_next_outbox_job().await.is_err());
    assert_eq!(fake.call_count(), 8);
    assert_eq!(fake.promotes.load(Ordering::SeqCst), 0);
    fake.wrong_id.store(false, Ordering::SeqCst);
    fake.skip_without_visibility.store(true, Ordering::SeqCst);
    for expected in [13, 18, 23] {
        assert!(worker.process_next_outbox_job().await.is_err());
        assert_eq!(fake.call_count(), expected);
    }
    assert_eq!(fake.adds.load(Ordering::SeqCst), 1);
    assert_eq!(fake.promotes.load(Ordering::SeqCst), 3);
    assert!(worker.process_next_outbox_job().await.unwrap().is_none());
    assert_eq!(fake.call_count(), 23);
    let ws = c.load_workspace(&user, "P-101").await.unwrap();
    assert_eq!(ws.outbox.unwrap().state, "failed_review_required");
    assert_eq!(ws.latest_fact.unwrap().status, "verification_failed");
    let (reader, _) = db.create_session("pharmacist_1", "s").await.unwrap();
    assert_eq!(
        pharmacy
            .reconcile_fresh_session(&reader, "P-101")
            .await
            .unwrap()
            .0
            .outcome,
        PharmacyOutcome::HistoryUnresolved
    );
}

#[tokio::test]
async fn stale_search_page_then_valid_collective_and_wrong_id() {
    let (db, _, owner, fake, c, pharmacy, _, worker) = setup_test_env().await;
    let (user, f) = draft(&db, &c).await;
    decide(&c, &user, &f, true).await.unwrap();
    fake.seed_distractor_promoted_memories("00000000-0000-4000-8000-000000000104", 55);
    worker.process_next_outbox_job().await.unwrap().unwrap();
    let (reader, _) = db.create_session("pharmacist_1", "s").await.unwrap();
    assert_eq!(
        pharmacy
            .reconcile_fresh_session(&reader, "P-101")
            .await
            .unwrap()
            .0
            .outcome,
        PharmacyOutcome::ReviewRequired
    );
    assert_eq!(fake.call_count(), 10);
    sqlx::query("UPDATE publication_outbox SET remote_memory_id='other'")
        .execute(&owner)
        .await
        .unwrap();
    assert_eq!(
        pharmacy
            .reconcile_fresh_session(&reader, "P-101")
            .await
            .unwrap()
            .0
            .outcome,
        PharmacyOutcome::HistoryUnresolved
    );
    assert_eq!(fake.call_count(), 13);
}

#[tokio::test]
async fn absent_after_timeout_is_not_permission_to_add_again() {
    let (db, _, _, fake, c, _, _, worker) = setup_test_env().await;
    let (user, f) = draft(&db, &c).await;
    decide(&c, &user, &f, true).await.unwrap();
    fake.inject_timeout_after_add.store(true, Ordering::SeqCst);
    assert!(worker.process_next_outbox_job().await.is_err());
    fake.clear(); // model both eventual lists reporting no items
    assert!(worker.process_next_outbox_job().await.is_err());
    assert_eq!(fake.call_count(), 6);
    assert_eq!(fake.adds.load(Ordering::SeqCst), 1);
    assert_eq!(fake.promotes.load(Ordering::SeqCst), 0);
    assert_eq!(
        db.get_outbox_by_fact(&f.fact_id, 1)
            .await
            .unwrap()
            .unwrap()
            .state,
        "ambiguous_reconciling"
    );
}
