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

#[tokio::test]
async fn phase2_repair_withdrawn_evidence_cannot_return_and_new_source_needs_review() {
    use chartlock_core::sha256_hex;
    use chartlock_llm::{ExtractionResult, LlmClient, LlmError};
    use chrono::NaiveDate;

    // Stubborn mock LLM that ignores the signed addendum and always returns the withdrawn v1 citation.
    struct StubbornV1Llm;
    #[async_trait::async_trait]
    impl LlmClient for StubbornV1Llm {
        async fn extract_clinical_discrepancy(
            &self,
            patient_id: &str,
            docs: &[chartlock_core::ClinicalDocument],
        ) -> Result<ExtractionResult, LlmError> {
            let pcp = docs
                .iter()
                .find(|d| d.document_id == "doc-p101-pcp-01")
                .unwrap();
            let er = docs
                .iter()
                .find(|d| d.document_id == "doc-p101-er-01")
                .unwrap();
            Ok(ExtractionResult {
                candidate: chartlock_core::CandidateClinicalExtraction {
                    patient_id: patient_id.to_string(),
                    subject: "patient".to_string(),
                    discrepancy_detected: true,
                    earlier_doc_id: pcp.document_id.clone(),
                    earlier_doc_version: pcp.version,
                    earlier_date: pcp.observed_on,
                    earlier_quote:
                        "Allergies reviewed: No known drug allergies reported at today's visit."
                            .to_string(),
                    later_doc_id: er.document_id.clone(),
                    later_doc_version: er.version,
                    later_date: er.observed_on,
                    later_quote: "Patient reports developing a diffuse maculopapular rash two days after taking oral penicillin in 2024; reaction was not formally evaluated or confirmed.".to_string(),
                    kind: "reported_reaction".to_string(),
                    substance: "penicillin".to_string(),
                    manifestation: "rash".to_string(),
                    verification: "unconfirmed".to_string(),
                    summary: "Stubborn model re-extracting withdrawn ER note.".to_string(),
                },
                provider: "stubborn-test".to_string(),
                model: "stubborn-v1".to_string(),
                input_tokens: 0,
                output_tokens: 0,
                latency_ms: 1,
            })
        }
    }

    // Part A: Publish v1 -> approve & verify withdrawal v2 -> unchanged notes (even with stubborn LLM,
    // retries, and restart) MUST NOT produce a new positive draft or publication.
    let (cfg, owner, app_db, pub_db, meko) = setup_fixture_env().await;
    let (clinician, pharmacist, _, clinical, pharmacy, _, publisher, fact_v1, _, _, _) =
        run_v1_baseline(&cfg, &app_db, &pub_db, &meko).await;

    clinical
        .load_signed_addendum(&clinician, "P-101", &workspace_root().join("fixtures"))
        .await
        .unwrap();
    let w_v2 = clinical
        .propose_correction_withdrawal(&clinician, "P-101")
        .await
        .unwrap();
    clinical
        .submit_disclosure_decision(
            &clinician,
            "P-101",
            &w_v2.fact_id,
            w_v2.version,
            true,
            Some("Verified family-history attribution error"),
            &w_v2.review.digest,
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

    let (after_w, _) = pharmacy
        .reconcile_fresh_session(&pharmacist, "P-101")
        .await
        .unwrap();
    assert_eq!(after_w.outcome, PharmacyOutcome::HistoryUnresolved);

    // 1. Standard fixture LLM extraction on unchanged notes MUST fail server-side
    let reextract = clinical.run_clinical_extraction(&clinician, "P-101").await;
    assert!(
        matches!(reextract, Err(GatewayError::Validation(_))),
        "unchanged withdrawn notes must be rejected server-side, got: {reextract:?}"
    );

    // 2. Even a stubborn model ignoring the addendum MUST be rejected server-side
    let stubborn_clinical = ClinicalGateway::new(
        app_db.clone(),
        Arc::new(StubbornV1Llm),
        meko.clone(),
        RuntimeMode::Fixture,
    );
    let stubborn_res = stubborn_clinical
        .run_clinical_extraction(&clinician, "P-101")
        .await;
    assert!(matches!(stubborn_res, Err(GatewayError::Validation(_))));

    // 3. Zero new fact versions or outbox jobs created, and restart + retry stays HistoryUnresolved
    let versions_after = app_db
        .list_all_fact_versions("P-101", "clinical")
        .await
        .unwrap();
    assert_eq!(versions_after.len(), 2);
    assert!(publisher.process_next_outbox_job().await.unwrap().is_none());

    let restarted_pool = PgPool::connect(&cfg.database_url).await.unwrap();
    let restarted_db = DbRepo::new(restarted_pool);
    let restarted_clinical = ClinicalGateway::new(
        restarted_db.clone(),
        Arc::new(FixtureLlmClient),
        meko.clone(),
        RuntimeMode::Fixture,
    );
    let restarted_pharmacy =
        PharmacyGateway::new(restarted_db.clone(), meko.clone(), RuntimeMode::Fixture);
    assert!(matches!(
        restarted_clinical
            .run_clinical_extraction(&clinician, "P-101")
            .await,
        Err(GatewayError::Validation(_))
    ));
    let (after_restart, _) = restarted_pharmacy
        .reconcile_fresh_session(&pharmacist, "P-101")
        .await
        .unwrap();
    assert_eq!(after_restart.outcome, PharmacyOutcome::HistoryUnresolved);
    assert_eq!(after_restart.fact_version, Some(w_v2.version));

    // Part B: Materially new authorized source (doc-p101-er-01 v2) IS allowed to create a fresh
    // pending_review draft, still requires fresh human review, and preserves immutable v1/v2 history.
    let v1_snapshot_before: String = sqlx::query_scalar(
        "SELECT to_jsonb(f)::text FROM fact_versions f WHERE fact_id = 'F-101-01' AND version = 1",
    )
    .fetch_one(&owner)
    .await
    .unwrap();
    let new_er_content = "Emergency Department Follow-Up Intake (Synthetic v2)\nDate: 2026-10-08\nMedication & Reaction History: Patient reports developing a diffuse maculopapular rash two days after taking oral penicillin in 2024; reaction was not formally evaluated or confirmed.\nFollow-up verification: Patient independently reconfirmed personal reaction history during pharmacy reconciliation follow-up.\n";
    let new_er_doc = chartlock_core::ClinicalDocument {
        document_id: "doc-p101-er-01".to_string(),
        patient_id: "P-101".to_string(),
        version: 2,
        doc_type: "emergency_intake_note".to_string(),
        title: "Emergency Department Follow-Up Note (v2)".to_string(),
        observed_on: NaiveDate::from_ymd_opt(2026, 10, 8).unwrap(),
        content: new_er_content.to_string(),
        content_sha256: sha256_hex(new_er_content.as_bytes()),
        private_marker_present: false,
    };
    app_db.insert_clinical_document(&new_er_doc).await.unwrap();

    let new_draft = clinical
        .run_clinical_extraction(&clinician, "P-101")
        .await
        .unwrap();
    assert_eq!(new_draft.status, "pending_review");
    assert!(!new_draft.is_withdrawal);
    assert_eq!(new_draft.source_doc_version, 2);
    assert_eq!(new_draft.supersedes_version, Some(w_v2.version));

    // Must NOT auto-publish; fresh Pharmacy check STILL stays HistoryUnresolved before human approval
    assert!(publisher.process_next_outbox_job().await.unwrap().is_none());
    let (still_unresolved, _) = pharmacy
        .reconcile_fresh_session(&pharmacist, "P-101")
        .await
        .unwrap();
    assert_eq!(still_unresolved.outcome, PharmacyOutcome::HistoryUnresolved);

    // Immutable historical v1 fact row is completely unchanged
    let v1_snapshot_after: String = sqlx::query_scalar(
        "SELECT to_jsonb(f)::text FROM fact_versions f WHERE fact_id = 'F-101-01' AND version = 1",
    )
    .fetch_one(&owner)
    .await
    .unwrap();
    assert_eq!(v1_snapshot_before, v1_snapshot_after);

    // Part C: Pre-correction positive draft created BEFORE withdrawal and submitted AFTERWARD
    // MUST be rejected under the approval lock (both while pending and after verified withdrawal).
    let (cfg2, _, db2, pub_db2, meko2) = setup_fixture_env().await;
    let (clin2, pharm2, _, c_gw2, p_gw2, _, pub_gw2, f_v1, _, _, _) =
        run_v1_baseline(&cfg2, &db2, &pub_db2, &meko2).await;
    let mut pre_correction_draft = f_v1.clone();
    pre_correction_draft.status = "pending_review".to_string();
    pre_correction_draft.receipt = "R-P101-PRE-CORR".to_string();
    let pre_draft_v2 = db2.save_proposal(pre_correction_draft).await.unwrap();
    assert_eq!(pre_draft_v2.version, 2);
    assert_eq!(pre_draft_v2.status, "pending_review");

    c_gw2
        .load_signed_addendum(&clin2, "P-101", &workspace_root().join("fixtures"))
        .await
        .unwrap();
    let w_v3 = c_gw2
        .propose_correction_withdrawal(&clin2, "P-101")
        .await
        .unwrap();
    assert_eq!(w_v3.version, 3);
    c_gw2
        .submit_disclosure_decision(
            &clin2,
            "P-101",
            &w_v3.fact_id,
            w_v3.version,
            true,
            None,
            &w_v3.review.digest,
        )
        .await
        .unwrap();

    // Attempting to approve pre-correction draft v2 while withdrawal v3 is pending MUST fail StaleSource
    let stale_submit_pending = c_gw2
        .submit_disclosure_decision(
            &clin2,
            "P-101",
            &pre_draft_v2.fact_id,
            pre_draft_v2.version,
            true,
            None,
            &pre_draft_v2.review.digest,
        )
        .await;
    assert!(
        matches!(stale_submit_pending, Err(GatewayError::StaleSource(_))),
        "pre-correction draft must be rejected while withdrawal is pending: {stale_submit_pending:?}"
    );

    // Publish withdrawal v3, then attempt again -> STILL rejected as StaleSource
    assert_eq!(
        pub_gw2
            .process_next_outbox_job()
            .await
            .unwrap()
            .unwrap()
            .state,
        "published_verified"
    );
    let stale_submit_after = c_gw2
        .submit_disclosure_decision(
            &clin2,
            "P-101",
            &pre_draft_v2.fact_id,
            pre_draft_v2.version,
            true,
            None,
            &pre_draft_v2.review.digest,
        )
        .await;
    assert!(matches!(
        stale_submit_after,
        Err(GatewayError::StaleSource(_))
    ));
    assert!(
        db2.get_outbox_by_fact(&pre_draft_v2.fact_id, pre_draft_v2.version)
            .await
            .unwrap()
            .is_none()
    );
    let (final_eval, _) = p_gw2
        .reconcile_fresh_session(&pharm2, "P-101")
        .await
        .unwrap();
    assert_eq!(final_eval.outcome, PharmacyOutcome::HistoryUnresolved);
    let _ = fact_v1;
}

#[tokio::test]
async fn phase2_repair_replay_verifies_displayed_content_and_provenance() {
    let (cfg, owner, app_db, pub_db, meko) = setup_fixture_env().await;
    let (
        clinician,
        pharmacist,
        billing_user,
        clinical,
        pharmacy,
        billing,
        publisher,
        _,
        pharm_v1_id,
        handoff_v1_id,
        billing_dec_id,
    ) = run_v1_baseline(&cfg, &app_db, &pub_db, &meko).await;

    clinical
        .load_signed_addendum(&clinician, "P-101", &workspace_root().join("fixtures"))
        .await
        .unwrap();
    let w = clinical
        .propose_correction_withdrawal(&clinician, "P-101")
        .await
        .unwrap();
    clinical
        .submit_disclosure_decision(
            &clinician,
            "P-101",
            &w.fact_id,
            w.version,
            true,
            None,
            &w.review.digest,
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

    let meko_calls_before = meko.call_count();

    // 1. Legitimate unchanged historical handoff, pharmacy alert, and billing record all verify cleanly
    let legit_handoff = clinical
        .replay_decision(&clinician, "P-101", handoff_v1_id)
        .await
        .unwrap();
    assert!(legit_handoff.is_historical);
    assert!(legit_handoff.verified_integrity);
    assert!(!legit_handoff.live_inference_used);
    assert!(!legit_handoff.fresh_retrieval_used);
    let legit_pharm = pharmacy
        .replay_decision(&pharmacist, "P-101", pharm_v1_id)
        .await
        .unwrap();
    assert!(legit_pharm.is_historical && legit_pharm.verified_integrity);
    let legit_billing = billing
        .replay_decision(&billing_user, "P-101", billing_dec_id)
        .await
        .unwrap();
    assert!(!legit_billing.is_historical && legit_billing.verified_integrity);
    assert_eq!(meko.call_count(), meko_calls_before);

    // 2. Non-owner chartlock_app role is DENIED from mutating fixed decision columns or decision_integrity
    let mut app_tx = app_db.begin_scoped_tx("P-101", "clinical").await.unwrap();
    assert!(
        sqlx::query(
            "UPDATE decisions SET evidence_snapshot_json = '{}'::jsonb WHERE decision_id = $1"
        )
        .bind(handoff_v1_id)
        .execute(&mut *app_tx)
        .await
        .is_err(),
        "chartlock_app must not have UPDATE privileges on fixed decision columns"
    );
    app_tx.rollback().await.unwrap();

    let mut int_tx = app_db.begin_scoped_tx("P-101", "clinical").await.unwrap();
    assert!(
        sqlx::query("UPDATE decision_integrity SET seal_sha256 = 'forged' WHERE decision_id = $1")
            .bind(handoff_v1_id)
            .execute(&mut *int_tx)
            .await
            .is_err(),
        "decision_integrity must be immutable"
    );
    int_tx.rollback().await.unwrap();

    // 3. Owner-level corruption of displayed snapshot text MUST fail replay verification
    let orig_snapshot: serde_json::Value =
        sqlx::query_scalar("SELECT evidence_snapshot_json FROM decisions WHERE decision_id = $1")
            .bind(handoff_v1_id)
            .fetch_one(&owner)
            .await
            .unwrap();
    sqlx::query("UPDATE decisions SET evidence_snapshot_json = jsonb_set(evidence_snapshot_json, '{note}', to_jsonb('changed after storage'::text)) WHERE decision_id = $1")
        .bind(handoff_v1_id)
        .execute(&owner)
        .await
        .unwrap();
    let altered_text_res = clinical
        .replay_decision(&clinician, "P-101", handoff_v1_id)
        .await;
    assert!(
        matches!(altered_text_res, Err(GatewayError::Validation(_))),
        "modified handoff text must fail verification, got: {altered_text_res:?}"
    );
    sqlx::query("UPDATE decisions SET evidence_snapshot_json = $1 WHERE decision_id = $2")
        .bind(&orig_snapshot)
        .bind(handoff_v1_id)
        .execute(&owner)
        .await
        .unwrap();

    // 4. Owner-level corruption of rule_version MUST fail replay verification
    sqlx::query("UPDATE decisions SET rule_version = '9.9' WHERE decision_id = $1")
        .bind(handoff_v1_id)
        .execute(&owner)
        .await
        .unwrap();
    assert!(matches!(
        clinical
            .replay_decision(&clinician, "P-101", handoff_v1_id)
            .await,
        Err(GatewayError::Validation(_))
    ));
    sqlx::query("UPDATE decisions SET rule_version = '1.0' WHERE decision_id = $1")
        .bind(handoff_v1_id)
        .execute(&owner)
        .await
        .unwrap();

    // 5. Missing fact_digest MUST fail replay verification (never treated as verified)
    let orig_digest: String =
        sqlx::query_scalar("SELECT fact_digest FROM decisions WHERE decision_id = $1")
            .bind(handoff_v1_id)
            .fetch_one(&owner)
            .await
            .unwrap();
    sqlx::query("UPDATE decisions SET fact_digest = NULL WHERE decision_id = $1")
        .bind(handoff_v1_id)
        .execute(&owner)
        .await
        .unwrap();
    assert!(matches!(
        clinical
            .replay_decision(&clinician, "P-101", handoff_v1_id)
            .await,
        Err(GatewayError::Validation(_))
    ));
    sqlx::query("UPDATE decisions SET fact_digest = $1 WHERE decision_id = $2")
        .bind(&orig_digest)
        .bind(handoff_v1_id)
        .execute(&owner)
        .await
        .unwrap();

    // Verify restored legitimate history still verifies cleanly
    assert!(
        clinical
            .replay_decision(&clinician, "P-101", handoff_v1_id)
            .await
            .unwrap()
            .verified_integrity
    );

    // 6. Pre-existing snapshot with missing integrity seal MUST NOT be marked verified
    sqlx::query("DELETE FROM decision_integrity WHERE decision_id = $1")
        .bind(handoff_v1_id)
        .execute(&owner)
        .await
        .unwrap();
    assert!(matches!(
        clinical
            .replay_decision(&clinician, "P-101", handoff_v1_id)
            .await,
        Err(GatewayError::Validation(_))
    ));

    assert_eq!(
        meko.call_count(),
        meko_calls_before,
        "Replay verification paths must make zero Meko calls"
    );
}

#[tokio::test]
async fn phase2_repair_replay_authorization_auditing_all_roles_and_fail_closed() {
    let (cfg, owner, app_db, pub_db, meko) = setup_fixture_env().await;
    let (
        clinician,
        pharmacist,
        billing_user,
        clinical,
        pharmacy,
        billing,
        _,
        _,
        pharm_v1_id,
        handoff_v1_id,
        billing_dec_id,
    ) = run_v1_baseline(&cfg, &app_db, &pub_db, &meko).await;

    let unknown_id = Uuid::new_v4();

    // 1. Billing denied on Clinical handoff, Pharmacy alert, and unknown ID -> all generic Forbidden + audited "denied"
    for target in [handoff_v1_id, pharm_v1_id, unknown_id] {
        let err = billing
            .replay_decision(&billing_user, "P-101", target)
            .await
            .unwrap_err();
        assert!(matches!(err, GatewayError::Forbidden(ref m) if m == "Access denied"));
        assert!(!err.to_string().contains("Priya"));
        assert!(!err.to_string().contains("penicillin"));
        assert!(!err.to_string().contains(&target.to_string()));
    }
    let billing_replay_results: Vec<String> = app_db
        .list_audit_events("P-101", &billing_user)
        .await
        .unwrap()
        .into_iter()
        .filter(|e| e.action == "replay_historical_decision")
        .map(|e| e.result)
        .collect();
    assert_eq!(billing_replay_results, vec!["denied", "denied", "denied"]);

    // 2. Pharmacy denied on Clinical handoff, Billing decision, and unknown ID -> all audited "denied"
    for target in [handoff_v1_id, billing_dec_id, unknown_id] {
        let err = pharmacy
            .replay_decision(&pharmacist, "P-101", target)
            .await
            .unwrap_err();
        assert!(matches!(err, GatewayError::Forbidden(ref m) if m == "Access denied"));
    }
    let pharm_replay_results: Vec<String> = app_db
        .list_audit_events("P-101", &pharmacist)
        .await
        .unwrap()
        .into_iter()
        .filter(|e| e.action == "replay_historical_decision")
        .map(|e| e.result)
        .collect();
    assert_eq!(pharm_replay_results, vec!["denied", "denied", "denied"]);

    // 3. Clinical denied on Billing decision and unknown ID, allowed on own handoff, verification_failed on tampered decision
    for target in [billing_dec_id, unknown_id] {
        let err = clinical
            .replay_decision(&clinician, "P-101", target)
            .await
            .unwrap_err();
        assert!(matches!(err, GatewayError::Forbidden(ref m) if m == "Access denied"));
    }
    assert!(
        clinical
            .replay_decision(&clinician, "P-101", handoff_v1_id)
            .await
            .unwrap()
            .verified_integrity
    );
    sqlx::query("UPDATE decisions SET rule_version = 'tampered' WHERE decision_id = $1")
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

    // 4. Expired assignment -> denied and audited
    sqlx::query("UPDATE assignments SET valid_until = NOW() - INTERVAL '1 minute' WHERE principal_id = 'clinician_1'")
        .execute(&owner)
        .await
        .unwrap();
    assert!(matches!(
        clinical
            .replay_decision(&clinician, "P-101", handoff_v1_id)
            .await,
        Err(GatewayError::Forbidden(ref m)) if m == "Access denied"
    ));
    sqlx::query("UPDATE assignments SET valid_until = NOW() + INTERVAL '30 days' WHERE principal_id = 'clinician_1'")
        .execute(&owner)
        .await
        .unwrap();

    // 5. Revoked session -> denied and audited
    app_db.revoke_session(clinician.session_id).await.unwrap();
    assert!(matches!(
        clinical
            .replay_decision(&clinician, "P-101", handoff_v1_id)
            .await,
        Err(GatewayError::Forbidden(ref m)) if m == "Access denied"
    ));

    // Verify all clinical replay outcomes in DB (most recent first):
    // revoked("denied"), expired("denied"), tampered("verification_failed"), own("allowed"), unknown("denied"), billing("denied")
    let (fresh_clinician, _) = app_db
        .create_session("clinician_1", &cfg.session_secret)
        .await
        .unwrap();
    let clin_replay_results: Vec<String> = app_db
        .list_audit_events("P-101", &fresh_clinician)
        .await
        .unwrap()
        .into_iter()
        .filter(|e| e.action == "replay_historical_decision")
        .map(|e| e.result)
        .collect();
    assert_eq!(
        clin_replay_results,
        vec![
            "denied",
            "denied",
            "verification_failed",
            "allowed",
            "denied",
            "denied"
        ]
    );

    // 6. Fail-closed if mandatory replay auditing fails
    sqlx::query(
        "CREATE OR REPLACE FUNCTION fail_replay_audit() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
             IF NEW.action = 'replay_historical_decision' THEN
                 RAISE EXCEPTION 'simulated audit store outage';
             END IF;
             RETURN NEW;
         END $$",
    )
    .execute(&owner)
    .await
    .unwrap();
    sqlx::query(
        "CREATE TRIGGER trg_fail_replay_audit BEFORE INSERT ON audit_events
             FOR EACH ROW EXECUTE FUNCTION fail_replay_audit()",
    )
    .execute(&owner)
    .await
    .unwrap();
    assert!(
        clinical
            .replay_decision(&fresh_clinician, "P-101", handoff_v1_id)
            .await
            .is_err(),
        "replay must fail closed when mandatory audit write fails"
    );
    sqlx::query("DROP TRIGGER trg_fail_replay_audit ON audit_events")
        .execute(&owner)
        .await
        .unwrap();
}

#[tokio::test]
async fn phase2_repair_what_changed_and_billing_no_invented_work() {
    let (cfg, _, app_db, pub_db, meko) = setup_fixture_env().await;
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
    let billing = BillingGateway::with_mode(app_db.clone(), RuntimeMode::Fixture);
    let publisher = PublisherGateway::new(pub_db, meko, RuntimeMode::Fixture);

    // Publish v1 and load addendum BEFORE any Pharmacy, Clinical handoff, or Billing decision exists
    let f = clinical
        .run_clinical_extraction(&clinician, "P-101")
        .await
        .unwrap();
    clinical
        .submit_disclosure_decision(
            &clinician,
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
        .load_signed_addendum(&clinician, "P-101", &workspace_root().join("fixtures"))
        .await
        .unwrap();

    let empty_view = clinical.load_workspace(&clinician, "P-101").await.unwrap();
    assert!(empty_view.recent_decisions.is_empty());
    assert!(
        app_db
            .list_decisions("P-101", Role::Billing)
            .await
            .unwrap()
            .is_empty()
    );

    // Clinical workspace must NEVER expose Billing claim IDs or invent non-existent decisions
    let clinical_json = serde_json::to_string(&empty_view).unwrap();
    assert!(
        !clinical_json.contains("CLM-101-8842"),
        "Clinical workspace must not expose Billing claim IDs"
    );

    let row = |key: &str| {
        empty_view
            .what_changed
            .rows
            .iter()
            .find(|r| r.item_key == key)
            .unwrap()
    };
    assert_eq!(row("pharmacy_alert").before_status, "Not run");
    assert_eq!(row("pharmacy_alert").after_status, "No prior alert");
    assert!(!row("pharmacy_alert").replayable);
    assert_eq!(row("clinical_handoff").before_status, "Not created");
    assert_eq!(row("clinical_handoff").after_status, "No prior handoff");
    assert!(!row("clinical_handoff").replayable);
    assert_eq!(row("billing_claim").label, "Billing records");
    assert_eq!(row("billing_claim").before_status, "Restricted to Billing");
    assert_eq!(row("billing_claim").after_status, "Verify in Billing");

    // Now populate genuine Billing, Pharmacy, and Clinical handoff decisions and run correction
    let billing_before = billing
        .load_workspace(&billing_user, "P-101")
        .await
        .unwrap();
    let billing_id_before = billing_before.latest_decision.unwrap().decision_id;
    assert_eq!(billing_before.decision_status.as_deref(), Some("current"));
    assert_eq!(billing_before.dependency_count, 0);
    assert_eq!(billing_before.observed_lookup_count, 1);
    assert!(billing_before.independent_of_clinical_records);

    let (eval_v1, _) = pharmacy
        .reconcile_fresh_session(&pharmacist, "P-101")
        .await
        .unwrap();
    assert_eq!(eval_v1.outcome, PharmacyOutcome::ReviewRequired);
    let handoff_v1 = clinical
        .create_clinical_handoff(&clinician, "P-101")
        .await
        .unwrap();

    let w = clinical
        .propose_correction_withdrawal(&clinician, "P-101")
        .await
        .unwrap();
    clinical
        .submit_disclosure_decision(
            &clinician,
            "P-101",
            &w.fact_id,
            w.version,
            true,
            None,
            &w.review.digest,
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

    // Check Pharmacy gap state after verified withdrawal and BEFORE fresh Pharmacy check
    let pharm_gap = pharmacy.load_workspace(&pharmacist, "P-101").await.unwrap();
    assert!(pharm_gap.recheck_required);
    assert!(pharm_gap.latest_evaluation.is_none());
    assert!(pharm_gap.current_decision.is_none());
    assert!(pharm_gap.latest_outdated_decision.is_some());

    let (eval_v2, _) = pharmacy
        .reconcile_fresh_session(&pharmacist, "P-101")
        .await
        .unwrap();
    assert_eq!(eval_v2.outcome, PharmacyOutcome::HistoryUnresolved);
    let handoff_v2 = clinical
        .create_clinical_handoff(&clinician, "P-101")
        .await
        .unwrap();

    // Populated What changed? reflects actual dependency links and still omits claim ID
    let populated_view = clinical.load_workspace(&clinician, "P-101").await.unwrap();
    assert!(
        !serde_json::to_string(&populated_view)
            .unwrap()
            .contains("CLM-101-8842")
    );
    let prow = |key: &str| {
        populated_view
            .what_changed
            .rows
            .iter()
            .find(|r| r.item_key == key)
            .unwrap()
    };
    assert_eq!(prow("pharmacy_alert").after_status, "Outdated (re-checked)");
    assert!(prow("pharmacy_alert").replayable);
    assert_eq!(prow("clinical_handoff").after_status, "Outdated");
    assert_eq!(
        prow("clinical_handoff").decision_id,
        Some(handoff_v1.decision_id)
    );
    assert_eq!(
        prow("revised_handoff").decision_id,
        Some(handoff_v2.decision_id)
    );

    // Billing compares the exact same independent claim decision before and after correction
    let billing_after = billing
        .load_workspace(&billing_user, "P-101")
        .await
        .unwrap();
    assert_eq!(
        billing_after.latest_decision.unwrap().decision_id,
        billing_id_before
    );
    assert_eq!(billing_after.decision_status.as_deref(), Some("current"));
    assert_eq!(billing_after.dependency_count, 0);
    assert_eq!(billing_after.observed_lookup_count, 2);
    assert!(billing_after.independent_of_clinical_records);
}

#[tokio::test]
async fn phase2_repair_current_handoff_and_what_changed_survive_activity_pagination() {
    let (cfg, _, app_db, pub_db, meko) = setup_fixture_env().await;
    let (
        clinician,
        pharmacist,
        billing_user,
        clinical,
        pharmacy,
        billing,
        publisher,
        _,
        _,
        handoff_v1_id,
        billing_dec_id,
    ) = run_v1_baseline(&cfg, &app_db, &pub_db, &meko).await;

    assert_eq!(
        clinical
            .load_workspace(&clinician, "P-101")
            .await
            .unwrap()
            .current_handoff
            .unwrap()
            .decision_id,
        handoff_v1_id
    );

    // Generate 26 subsequent Pharmacy decisions (exceeding LIMIT 25 on list_decisions)
    for _ in 0..26 {
        let (eval, _) = pharmacy
            .reconcile_fresh_session(&pharmacist, "P-101")
            .await
            .unwrap();
        assert_eq!(eval.outcome, PharmacyOutcome::ReviewRequired);
    }

    // Recent activity list stays bounded to 25, while exact scoped current handoff survives!
    let view = clinical.load_workspace(&clinician, "P-101").await.unwrap();
    assert_eq!(view.recent_decisions.len(), 25);
    assert_eq!(
        view.current_handoff.map(|h| h.decision_id),
        Some(handoff_v1_id),
        "current handoff must remain visible beyond recent activity pagination"
    );
    assert!(view.current_pharmacy_decision.is_some());
    assert!(
        clinical
            .replay_decision(&clinician, "P-101", handoff_v1_id)
            .await
            .unwrap()
            .verified_integrity
    );

    // Withdrawal still finds and invalidates handoff_v1_id and reports it in What changed?
    clinical
        .load_signed_addendum(&clinician, "P-101", &workspace_root().join("fixtures"))
        .await
        .unwrap();
    let w = clinical
        .propose_correction_withdrawal(&clinician, "P-101")
        .await
        .unwrap();
    clinical
        .submit_disclosure_decision(
            &clinician,
            "P-101",
            &w.fact_id,
            w.version,
            true,
            None,
            &w.review.digest,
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

    // 26 more fresh Pharmacy checks after withdrawal -> outdated history & current billing still exact!
    for _ in 0..26 {
        let (eval, _) = pharmacy
            .reconcile_fresh_session(&pharmacist, "P-101")
            .await
            .unwrap();
        assert_eq!(eval.outcome, PharmacyOutcome::HistoryUnresolved);
    }

    let post_view = clinical.load_workspace(&clinician, "P-101").await.unwrap();
    let handoff_row = post_view
        .what_changed
        .rows
        .iter()
        .find(|r| r.item_key == "clinical_handoff")
        .unwrap();
    assert_eq!(handoff_row.after_status, "Outdated");
    assert_eq!(handoff_row.decision_id, Some(handoff_v1_id));

    let pharm_ws = pharmacy.load_workspace(&pharmacist, "P-101").await.unwrap();
    assert!(pharm_ws.current_decision.is_some());
    assert!(pharm_ws.latest_outdated_decision.is_some());

    let billing_ws = billing
        .load_workspace(&billing_user, "P-101")
        .await
        .unwrap();
    assert_eq!(
        billing_ws.latest_decision.unwrap().decision_id,
        billing_dec_id
    );
}

#[tokio::test]
async fn phase2_repair_decision_and_audit_atomic_rollback_and_retry() {
    let (cfg, owner, app_db, pub_db, meko) = setup_fixture_env().await;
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
    let billing = BillingGateway::with_mode(app_db.clone(), RuntimeMode::Fixture);
    let publisher = PublisherGateway::new(pub_db, meko, RuntimeMode::Fixture);

    // Publish v1 so Pharmacy and Clinical handoff can be tested
    let f = clinical
        .run_clinical_extraction(&clinician, "P-101")
        .await
        .unwrap();
    clinical
        .submit_disclosure_decision(
            &clinician,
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

    // Helper: inject an audit write failure for a specific action, verify zero orphaned rows,
    // clear trigger, and verify clean retry succeeds with both decision + audit.
    let install_fault = |pool: PgPool, action: &'static str| async move {
        let fn_sql = format!(
            "CREATE OR REPLACE FUNCTION fail_audit_for_action() RETURNS trigger LANGUAGE plpgsql AS $$
             BEGIN
                 IF NEW.action = '{action}' THEN
                     RAISE EXCEPTION 'injected audit write failure for {action}';
                 END IF;
                 RETURN NEW;
             END $$"
        );
        sqlx::query(&fn_sql).execute(&pool).await.unwrap();
        sqlx::query("DROP TRIGGER IF EXISTS trg_fail_audit_for_action ON audit_events")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "CREATE TRIGGER trg_fail_audit_for_action BEFORE INSERT ON audit_events
                 FOR EACH ROW EXECUTE FUNCTION fail_audit_for_action()",
        )
        .execute(&pool)
        .await
        .unwrap();
    };

    // 1. Pharmacy reconciliation rolls back atomically on audit failure, then succeeds on retry
    install_fault(owner.clone(), "reconcile_order").await;
    assert!(
        pharmacy
            .reconcile_fresh_session(&pharmacist, "P-101")
            .await
            .is_err()
    );
    let count_after_pharm_fail: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM decisions")
        .fetch_one(&owner)
        .await
        .unwrap();
    assert_eq!(
        count_after_pharm_fail, 0,
        "failed pharmacy audit must roll back decision insert"
    );
    let int_after_pharm_fail: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM decision_integrity")
        .fetch_one(&owner)
        .await
        .unwrap();
    assert_eq!(int_after_pharm_fail, 0);
    let deps_after_pharm_fail: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM decision_dependencies")
            .fetch_one(&owner)
            .await
            .unwrap();
    assert_eq!(deps_after_pharm_fail, 0);
    sqlx::query("DROP TRIGGER trg_fail_audit_for_action ON audit_events")
        .execute(&owner)
        .await
        .unwrap();
    let (pharm_ok, _) = pharmacy
        .reconcile_fresh_session(&pharmacist, "P-101")
        .await
        .unwrap();
    assert_eq!(pharm_ok.outcome, PharmacyOutcome::ReviewRequired);

    // 2. Clinical handoff rolls back atomically on audit failure, then succeeds on retry
    install_fault(owner.clone(), "prepare_clinical_handoff").await;
    assert!(
        clinical
            .create_clinical_handoff(&clinician, "P-101")
            .await
            .is_err()
    );
    let clin_decisions_after_fail: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM decisions WHERE role = 'clinical'")
            .fetch_one(&owner)
            .await
            .unwrap();
    assert_eq!(
        clin_decisions_after_fail, 0,
        "failed handoff audit must roll back decision insert"
    );
    sqlx::query("DROP TRIGGER trg_fail_audit_for_action ON audit_events")
        .execute(&owner)
        .await
        .unwrap();
    let handoff_ok = clinical
        .create_clinical_handoff(&clinician, "P-101")
        .await
        .unwrap();
    assert_eq!(handoff_ok.status, "current");

    // 3. Billing claim decision rolls back atomically on audit failure, then succeeds on retry
    install_fault(owner.clone(), "read_claim_status").await;
    assert!(
        billing
            .load_workspace(&billing_user, "P-101")
            .await
            .is_err()
    );
    let bill_decisions_after_fail: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM decisions WHERE role = 'billing'")
            .fetch_one(&owner)
            .await
            .unwrap();
    assert_eq!(
        bill_decisions_after_fail, 0,
        "failed billing audit must roll back decision insert"
    );
    sqlx::query("DROP TRIGGER trg_fail_audit_for_action ON audit_events")
        .execute(&owner)
        .await
        .unwrap();
    let billing_ok = billing
        .load_workspace(&billing_user, "P-101")
        .await
        .unwrap();
    assert!(billing_ok.latest_decision.is_some());
    assert_eq!(billing_ok.dependency_count, 0);
}

#[tokio::test]
async fn phase4_repair_corrected_evidence_panel_lifecycle() {
    let (cfg, _, db, pub_db, meko) = setup_fixture_env().await;
    let (user, pharmacist, _, clinical, pharmacy, _, publisher, _, _, _, _) =
        run_v1_baseline(&cfg, &db, &pub_db, &meko).await;

    // 1. Before correction: active chart assessment shows DISCREPANCY
    let before = chartlock_gateway::build_evidence_checks_view_impl(
        &db,
        &user,
        "P-101",
        RuntimeMode::Fixture,
    )
    .await
    .unwrap()
    .live_patient_assessment
    .unwrap();
    assert_eq!(before.outcome_code, "DISCREPANCY");

    // 2. Load signed addendum -> still DISCREPANCY until proposed, approved, and verified
    clinical
        .load_signed_addendum(&user, "P-101", &workspace_root().join("fixtures"))
        .await
        .unwrap();
    let after_addendum = chartlock_gateway::build_evidence_checks_view_impl(
        &db,
        &user,
        "P-101",
        RuntimeMode::Fixture,
    )
    .await
    .unwrap()
    .live_patient_assessment
    .unwrap();
    assert_eq!(after_addendum.outcome_code, "DISCREPANCY");

    // 3. Propose withdrawal draft -> pending approval keeps DISCREPANCY with pending lifecycle note
    let draft_reject = clinical
        .propose_correction_withdrawal(&user, "P-101")
        .await
        .unwrap();
    let during_pending = chartlock_gateway::build_evidence_checks_view_impl(
        &db,
        &user,
        "P-101",
        RuntimeMode::Fixture,
    )
    .await
    .unwrap()
    .live_patient_assessment
    .unwrap();
    assert_eq!(during_pending.outcome_code, "DISCREPANCY");
    assert!(
        during_pending
            .headline
            .to_lowercase()
            .contains("withdrawal")
    );

    // 4. Reject withdrawal -> prior DISCREPANCY stays active
    clinical
        .submit_disclosure_decision(
            &user,
            "P-101",
            &draft_reject.fact_id,
            draft_reject.version,
            false,
            Some("need double-check"),
            &draft_reject.review.digest,
        )
        .await
        .unwrap();
    let after_reject = chartlock_gateway::build_evidence_checks_view_impl(
        &db,
        &user,
        "P-101",
        RuntimeMode::Fixture,
    )
    .await
    .unwrap()
    .live_patient_assessment
    .unwrap();
    assert_eq!(after_reject.outcome_code, "DISCREPANCY");

    // 5. Re-propose, approve, and verify publication -> active chart transitions to NO_PATIENT_ASSERTION!
    let draft_ok = clinical
        .propose_correction_withdrawal(&user, "P-101")
        .await
        .unwrap();
    clinical
        .submit_disclosure_decision(
            &user,
            "P-101",
            &draft_ok.fact_id,
            draft_ok.version,
            true,
            None,
            &draft_ok.review.digest,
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

    let (eval, _) = pharmacy
        .reconcile_fresh_session(&pharmacist, "P-101")
        .await
        .unwrap();
    assert_eq!(eval.outcome, PharmacyOutcome::HistoryUnresolved);

    let after = chartlock_gateway::build_evidence_checks_view_impl(
        &db,
        &user,
        "P-101",
        RuntimeMode::Fixture,
    )
    .await
    .unwrap()
    .live_patient_assessment
    .unwrap();
    assert_eq!(after.outcome_code, "NO_PATIENT_ASSERTION");
    assert_ne!(
        (before.outcome_code, before.headline, before.explanation),
        (after.outcome_code, after.headline, after.explanation),
        "Active chart assessment must reflect verified withdrawal"
    );
}

#[tokio::test]
async fn assistant_respects_scopes_and_invalidates_drafts_on_correction() {
    use chartlock_gateway::assistant::{Ask, AssistantGateway};
    let (cfg, _owner, app, worker, meko) = setup_fixture_env().await;
    let (doctor, pharmacist, biller, clinical, pharmacy, billing, _, _, _, _, _) =
        run_v1_baseline(&cfg, &app, &worker, &meko).await;
    let assistant = AssistantGateway {
        clinical: &clinical,
        pharmacy: &pharmacy,
        billing: &billing,
    };
    let ask = |p: &chartlock_core::AuthenticatedPrincipal, q: &str, revision: Option<String>| Ask {
        session_id: p.session_id,
        question: q.into(),
        check_revision: revision,
    };
    let first = assistant
        .answer(&doctor, "P-101", ask(&doctor, "Draft a handoff", None))
        .await
        .unwrap();
    assert!(!first.to_string().contains(SYNTHETIC_PRIVATE_MARKER_P101));
    let checked = assistant
        .answer(
            &pharmacist,
            "P-101",
            ask(&pharmacist, "Explain the alert", None),
        )
        .await
        .unwrap();
    assert!(checked.to_string().contains("unconfirmed"));
    assert!(!checked.to_string().contains("doc-p101"));
    let claim = assistant
        .answer(&biller, "P-101", ask(&biller, "Summarize claim", None))
        .await
        .unwrap();
    assert!(!claim.to_string().contains("penicillin"));
    assert!(matches!(
        assistant
            .answer(
                &biller,
                "P-101",
                ask(&biller, "What allergies does the patient have?", None)
            )
            .await,
        Err(GatewayError::Forbidden(_))
    ));
    assert!(matches!(
        assistant
            .answer(&doctor, "P-101", ask(&biller, "summary", None))
            .await,
        Err(GatewayError::Forbidden(_))
    ));
    clinical
        .load_signed_addendum(&doctor, "P-101", &workspace_root().join("fixtures"))
        .await
        .unwrap();
    let revision = first["revision"].as_str().unwrap().to_owned();
    let fresh = assistant
        .answer(
            &doctor,
            "P-101",
            ask(&doctor, "Draft a handoff", Some(revision)),
        )
        .await
        .unwrap();
    assert_eq!(fresh["current"], false);
    let updated = assistant
        .answer(
            &doctor,
            "P-101",
            ask(&doctor, "What changed since the last visit?", None),
        )
        .await
        .unwrap();
    assert!(updated.to_string().contains("signed correction"));
    assert!(!updated.to_string().contains("Patient reports developing"));
    let billing_check = assistant
        .answer(
            &biller,
            "P-101",
            ask(
                &biller,
                "Summarize claim",
                Some(claim["revision"].as_str().unwrap().to_owned()),
            ),
        )
        .await
        .unwrap();
    assert_eq!(billing_check["current"], true);
}
