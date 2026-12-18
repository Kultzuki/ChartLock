use crate::{GatewayError, metadata_matches, provider_failure};
use chartlock_core::{
    AuthenticatedPrincipal, ClinicalDocument, FactLifecycleState, HandoffCitation,
    MedicationRuleEvaluation, POLICY_VERSION, PackDomain, PharmacyOutcome, Role, RuntimeMode,
    ShareableFactPayload, evaluate_medication_order, patient_receipt_prefix, sha256_hex,
    validate_clinical_correction, validate_handoff_citations,
};
use chartlock_db::{
    AuditEventInsert, DbRepo, DecisionDependencyInsert, DecisionDependencyRecord, DecisionRecord,
    ExpectedDecisionEvidence, FactVersionRecord, build_decision_integrity, canonicalize_json,
    compute_approval_sha256, compute_decision_seal, compute_dependencies_records_sha256,
};
use chartlock_meko::MekoAdapter;
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;
use uuid::Uuid;

pub type PreCommitHook = Arc<dyn Fn() -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

pub const ADDENDUM_DOC_ID: &str = "doc-p101-er-addendum-01";
pub const ADDENDUM_QUOTE: &str = "Addendum after follow-up verification with patient: the 2024 diffuse maculopapular rash after oral penicillin recorded in doc-p101-er-01 v1 actually concerned the patient's mother (family history), not Priya Sharma personally. The earlier patient-attributed penicillin reaction report was entered in error and must be withdrawn from shared care.";
pub const ADDENDUM_SIGNER: &str = "Dr. Elena Vance, MD (Emergency Medicine Attending)";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WhatChangedRow {
    pub item_key: String,
    pub label: String,
    pub before_status: String,
    pub after_status: String,
    pub state_tone: String,
    pub detail: String,
    pub decision_id: Option<Uuid>,
    pub replayable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WhatChangedSummary {
    pub has_correction: bool,
    pub addendum_loaded: bool,
    pub correction_state: String,
    pub next_actor: String,
    pub next_action_summary: String,
    pub safety_notice: String,
    pub original_fact_version: Option<i32>,
    pub correction_fact_version: Option<i32>,
    pub rows: Vec<WhatChangedRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoricalSourceRef {
    pub document_id: String,
    pub version: i32,
    pub title: String,
    pub observed_on: NaiveDate,
    pub content_sha256: String,
    pub verified_hash_match: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoricalReplayView {
    pub decision_id: Uuid,
    pub patient_id: String,
    pub role: String,
    pub status: String,
    pub is_historical: bool,
    pub verified_integrity: bool,
    pub live_inference_used: bool,
    pub fresh_retrieval_used: bool,
    pub created_at: DateTime<Utc>,
    pub order_id: Option<String>,
    pub rule_id: String,
    pub rule_version: String,
    pub outcome: String,
    pub fact_id: Option<String>,
    pub fact_version: Option<i32>,
    pub fact_digest: Option<String>,
    pub publication_id: Option<String>,
    pub approved_by: Option<String>,
    pub approved_at: Option<DateTime<Utc>>,
    pub approval_policy_version: Option<String>,
    pub artifact_sha256: Option<String>,
    pub artifact_filename: Option<String>,
    pub outdated_at: Option<DateTime<Utc>>,
    pub outdated_reason: Option<String>,
    pub outdated_by_fact_id: Option<String>,
    pub outdated_by_fact_version: Option<i32>,
    pub superseded_by_decision_id: Option<Uuid>,
    pub dependencies: Vec<DecisionDependencyRecord>,
    pub evidence_snapshot: serde_json::Value,
    pub source_documents: Vec<HistoricalSourceRef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BillingPreview {
    pub claim: chartlock_core::BillingClaim,
    pub existing_decision: Option<DecisionRecord>,
    pub dependency_count: i64,
    pub observed_lookup_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BillingWorkspaceView {
    pub patient_id: String,
    pub patient_name: String,
    pub dob: String,
    pub mrn: String,
    pub claim: chartlock_core::BillingClaim,
    pub latest_decision: Option<DecisionRecord>,
    pub decision_status: Option<String>,
    pub dependency_count: i64,
    pub observed_lookup_count: i64,
    pub independent_of_clinical_records: bool,
}

pub struct WhatChangedEvidence<'a> {
    pub documents: &'a [ClinicalDocument],
    pub fact_versions: &'a [FactVersionRecord],
    pub dependent_on_original: &'a [DecisionRecord],
    pub current_pharmacy_after_withdrawal: Option<&'a DecisionRecord>,
    pub revised_handoff: Option<&'a DecisionRecord>,
    pub drug_name: &'a str,
    pub mode: RuntimeMode,
}

pub fn build_what_changed_summary(ev: WhatChangedEvidence<'_>) -> WhatChangedSummary {
    let documents = ev.documents;
    let fact_versions = ev.fact_versions;
    let dependent_on_original = ev.dependent_on_original;
    let current_pharmacy_after_withdrawal = ev.current_pharmacy_after_withdrawal;
    let revised_handoff = ev.revised_handoff;
    let mode_str = ev.mode.as_str();

    let addendum_loaded = documents.iter().any(|d| d.doc_type == "signed_addendum");

    let original_fact = fact_versions.iter().find(|f| {
        !f.is_withdrawal && matches!(f.status.as_str(), "published_verified" | "superseded")
    });
    let correction_fact = fact_versions.iter().find(|f| f.is_withdrawal);

    let linked_pharmacy = dependent_on_original
        .iter()
        .find(|d| d.role == "pharmacy" && d.mode == mode_str);
    let linked_handoff = dependent_on_original
        .iter()
        .find(|d| d.role == "clinical" && d.mode == mode_str && d.outcome == "handoff_prepared");

    let correction_state = match correction_fact.map(|f| f.status.as_str()) {
        None if addendum_loaded => "addendum_loaded",
        None => "none",
        Some("pending_review") => "awaiting_review",
        Some(
            "approved_queued" | "publishing" | "ambiguous_reconciling" | "verification_failed",
        ) => "update_pending",
        Some("published_verified") if revised_handoff.is_some() => "revised_complete",
        Some("published_verified") => "verified",
        Some("rejected") => "rejected",
        Some(_) => "addendum_loaded",
    };

    let (next_actor, next_action_summary) = match correction_state {
        "none" => (
            "Assigned clinician",
            "No correction loaded yet. Load the signed addendum if a record attribution error is reported.",
        ),
        "addendum_loaded" => (
            "Assigned clinician",
            "A signed clinical addendum arrived. Review and propose withdrawing the earlier penicillin report.",
        ),
        "awaiting_review" => (
            "Assigned clinician",
            "Review the exact outgoing withdrawal and approve or decline sharing it with Pharmacy.",
        ),
        "update_pending" => (
            "Sharing publisher",
            "The earlier report is blocked immediately. Wait for the withdrawal to finish verifying in shared care.",
        ),
        "verified" if current_pharmacy_after_withdrawal.is_none() => (
            "Assigned pharmacist",
            "The withdrawal is verified in shared care. Pharmacy needs to re-check shared history before a revised handoff is prepared.",
        ),
        "verified" => (
            "Assigned clinician",
            "Pharmacy completed a fresh check after withdrawal. Prepare the revised clinical handoff.",
        ),
        "revised_complete" => (
            "No further action needed",
            "Dependent decisions are marked outdated and replaced with verified post-correction records. Original history remains inspectable.",
        ),
        "rejected" => (
            "Assigned clinician",
            "Withdrawal draft was declined. The original shared report and any existing decisions remain active.",
        ),
        _ => (
            "Assigned clinician",
            "Review the current patient record state.",
        ),
    };

    let has_correction = addendum_loaded || correction_fact.is_some();
    let mut rows = Vec::new();

    if has_correction {
        let orig_before = if original_fact.is_some() {
            "Active"
        } else {
            "Not shared"
        };
        let orig_after = match original_fact.map(|f| f.status.as_str()) {
            Some("superseded") => ("Withdrawn", "withdrawn"),
            Some("published_verified") => ("Active", "unchanged"),
            _ => ("Not shared", "preserved"),
        };
        rows.push(WhatChangedRow {
            item_key: "original_report".into(),
            label: "Original reaction report".into(),
            before_status: orig_before.into(),
            after_status: orig_after.0.into(),
            state_tone: orig_after.1.into(),
            detail: match original_fact {
                Some(f) if f.status == "superseded" => {
                    format!(
                        "Shared fact {} v{} blocked immediately from active decisions.",
                        f.fact_id, f.version
                    )
                }
                Some(f) => format!(
                    "Shared fact {} v{} remains active until withdrawal is approved.",
                    f.fact_id, f.version
                ),
                None => "No active shared report.".into(),
            },
            decision_id: None,
            replayable: false,
        });

        let (pharm_before, pharm_after, pharm_tone, pharm_detail, pharm_id) = if let Some(pd) =
            linked_pharmacy
        {
            let before_label = match pd.outcome.as_str() {
                "review_required" => "Review required",
                "history_unresolved" => "History unresolved",
                "no_match_in_scope" => "No match in scope",
                other => other,
            };
            if pd.status == "outdated" {
                if current_pharmacy_after_withdrawal.is_some() {
                    (
                        before_label,
                        "Outdated (re-checked)",
                        "outdated",
                        "Earlier review-required alert marked outdated; Pharmacy completed a fresh check on the withdrawal.",
                        Some(pd.decision_id),
                    )
                } else {
                    (
                        before_label,
                        "Outdated",
                        "outdated",
                        "Directly depended on the withdrawn report. Pharmacy must re-check shared history.",
                        Some(pd.decision_id),
                    )
                }
            } else {
                (
                    before_label,
                    before_label,
                    "unchanged",
                    "Current Pharmacy alert directly depends on the earlier report and will become outdated if withdrawal is approved.",
                    Some(pd.decision_id),
                )
            }
        } else if let Some(post_pd) = current_pharmacy_after_withdrawal {
            (
                "Not run",
                "Checked after withdrawal",
                "updated",
                "No prior Pharmacy alert depended on the earlier report; Pharmacy completed a fresh check on the verified withdrawal.",
                Some(post_pd.decision_id),
            )
        } else {
            (
                "Not run",
                "No prior alert",
                "preserved",
                "No Pharmacy decision depended on the earlier report before this correction.",
                None,
            )
        };
        rows.push(WhatChangedRow {
            item_key: "pharmacy_alert".into(),
            label: "Pharmacy alert".into(),
            before_status: pharm_before.into(),
            after_status: pharm_after.into(),
            state_tone: pharm_tone.into(),
            detail: pharm_detail.into(),
            decision_id: pharm_id,
            replayable: pharm_id.is_some(),
        });

        let (handoff_before, handoff_after, handoff_tone, handoff_detail, handoff_id) =
            if let Some(hd) = linked_handoff {
                if hd.status == "outdated" {
                    (
                        "Current",
                        "Outdated",
                        "outdated",
                        "Indirectly depended on the withdrawn report via the Pharmacy alert. Preserved as historical.",
                        Some(hd.decision_id),
                    )
                } else {
                    (
                        "Current",
                        "Current",
                        "unchanged",
                        "Current clinical handoff indirectly depends on the earlier report and will become outdated if withdrawal is approved.",
                        Some(hd.decision_id),
                    )
                }
            } else {
                (
                    "Not created",
                    "No prior handoff",
                    "preserved",
                    "No clinical handoff depended on the earlier report before this correction.",
                    None,
                )
            };
        rows.push(WhatChangedRow {
            item_key: "clinical_handoff".into(),
            label: "Clinical handoff".into(),
            before_status: handoff_before.into(),
            after_status: handoff_after.into(),
            state_tone: handoff_tone.into(),
            detail: handoff_detail.into(),
            decision_id: handoff_id,
            replayable: handoff_id.is_some(),
        });

        let (rev_after, rev_tone, rev_detail, rev_id) = if let Some(rh) = revised_handoff {
            (
                "Updated after verification",
                "updated",
                "Revised cited handoff saved in the clinical pack after withdrawal verification and fresh Pharmacy check.",
                Some(rh.decision_id),
            )
        } else if correction_state == "update_pending" {
            (
                "Update pending",
                "pending",
                "Waiting for withdrawal delivery and fresh Pharmacy check before preparing a revised handoff.",
                None,
            )
        } else if correction_state == "verified" && current_pharmacy_after_withdrawal.is_some() {
            (
                "Ready to prepare",
                "pending",
                "Pharmacy completed a fresh check on the verified withdrawal. You can now prepare the revised handoff.",
                None,
            )
        } else if correction_state == "verified" {
            (
                "Ready after Pharmacy check",
                "pending",
                "Available once Pharmacy re-checks the verified withdrawal.",
                None,
            )
        } else {
            (
                "Not created yet",
                "preserved",
                "Created after withdrawal is approved, verified, and re-evaluated by Pharmacy.",
                None,
            )
        };
        rows.push(WhatChangedRow {
            item_key: "revised_handoff".into(),
            label: "Revised handoff".into(),
            before_status: "—".into(),
            after_status: rev_after.into(),
            state_tone: rev_tone.into(),
            detail: rev_detail.into(),
            decision_id: rev_id,
            replayable: rev_id.is_some(),
        });

        // Clinical role has zero access to billing claims or billing decision status.
        // Never expose claim IDs or assert billing outcomes from the Clinical workspace.
        rows.push(WhatChangedRow {
            item_key: "billing_claim".into(),
            label: "Billing records".into(),
            before_status: "Restricted to Billing".into(),
            after_status: "Verify in Billing".into(),
            state_tone: "preserved".into(),
            detail: "Clinical role cannot access billing claims or administrative status. Open the Billing view to check whether an independent claim record existed and remained current.".into(),
            decision_id: None,
            replayable: false,
        });

        rows.push(WhatChangedRow {
            item_key: "audit_history".into(),
            label: "Original audit history".into(),
            before_status: "Recorded".into(),
            after_status: "Preserved".into(),
            state_tone: "preserved".into(),
            detail: "All prior approvals, integrity seals, and outdated decisions remain intact for authorized historical replay.".into(),
            decision_id: None,
            replayable: false,
        });
    }

    WhatChangedSummary {
        has_correction,
        addendum_loaded,
        correction_state: correction_state.into(),
        next_actor: next_actor.into(),
        next_action_summary: next_action_summary.into(),
        safety_notice: format!(
            "Withdrawing the earlier report removes an unconfirmed alert, but it does not establish that {} is safe.",
            ev.drug_name
        ),
        original_fact_version: original_fact.map(|f| f.version),
        correction_fact_version: correction_fact.map(|f| f.version),
        rows,
    }
}

pub async fn load_signed_addendum_impl(
    db: &DbRepo,
    principal: &AuthenticatedPrincipal,
    patient_id: &str,
    fixtures_root: &Path,
) -> Result<ClinicalDocument, GatewayError> {
    let profile = db
        .get_patient_profile(patient_id)
        .await?
        .ok_or_else(|| GatewayError::Forbidden("Access denied".into()))?;
    if !profile.supports_addendum || patient_id != "P-101" {
        return Err(GatewayError::Validation(
            "No signed attribution addendum is configured for this patient.".into(),
        ));
    }
    let path = fixtures_root.join("p101/note-v3-addendum.txt");
    let content = std::fs::read_to_string(&path).map_err(|e| {
        GatewayError::SourceUnavailable(format!("addendum fixture unavailable: {e}"))
    })?;
    let content_sha256 = sha256_hex(content.as_bytes());
    let doc = ClinicalDocument {
        document_id: ADDENDUM_DOC_ID.to_string(),
        patient_id: patient_id.to_string(),
        version: 1,
        doc_type: "signed_addendum".to_string(),
        title: "Signed Clinical Addendum (Attribution Correction)".to_string(),
        observed_on: NaiveDate::from_ymd_opt(2026, 10, 5).unwrap(),
        content,
        content_sha256: content_sha256.clone(),
        private_marker_present: false,
    };
    let audit = AuditEventInsert {
        run_id: None,
        session_id: Some(principal.session_id),
        actor_principal_id: principal.principal_id.clone(),
        actor_role: "clinical".to_string(),
        agent_name: "clinical_reviewer_agent".to_string(),
        action: "load_signed_addendum".to_string(),
        patient_id: patient_id.to_string(),
        pack_domain: Some("clinical".to_string()),
        purpose: "medication_reconciliation_review".to_string(),
        result: "loaded".to_string(),
        evidence_refs_json: serde_json::json!([
            {"doc_id": doc.document_id, "version": doc.version, "sha256": content_sha256}
        ]),
        sanitized_summary: format!(
            "Loaded signed clinical addendum {} v{} for clinical review.",
            doc.document_id, doc.version
        ),
        provider_request_id: None,
        meko_conversation_id: None,
        latency_ms: Some(1),
        input_tokens: None,
        output_tokens: None,
    };
    let stored = db.insert_clinical_document_with_audit(&doc, &audit).await?;
    Ok(stored)
}

pub async fn propose_correction_withdrawal_impl(
    db: &DbRepo,
    principal: &AuthenticatedPrincipal,
    patient_id: &str,
    mode: RuntimeMode,
) -> Result<FactVersionRecord, GatewayError> {
    let docs = db
        .list_clinical_documents(patient_id, Role::Clinical)
        .await?;
    let Some((prior_fact, _prior_outbox)) = db
        .get_active_published_fact(patient_id, mode, "clinical")
        .await?
    else {
        return Err(GatewayError::Validation(
            "No active published shared fact exists to withdraw.".into(),
        ));
    };
    if prior_fact.is_withdrawal {
        return Err(GatewayError::Validation(
            "Active shared fact is already a withdrawal.".into(),
        ));
    }

    let er_doc = docs
        .iter()
        .find(|d| {
            d.document_id == prior_fact.source_doc_id && d.version == prior_fact.source_doc_version
        })
        .ok_or_else(|| {
            GatewayError::Validation("Original cited source document not found.".into())
        })?;

    let all_versions = db.list_all_fact_versions(patient_id, "clinical").await?;
    let next_version = all_versions.iter().map(|f| f.version).max().unwrap_or(1) + 1;
    let receipt = format!("{}-W{next_version}", patient_receipt_prefix(patient_id));
    let signed_at = DateTime::parse_from_rfc3339("2026-10-05T14:20:00Z")
        .unwrap()
        .with_timezone(&Utc);
    let clinical_reason = "Signed addendum clarifies the earlier reported penicillin reaction was entered in error for this patient.";

    let validated = validate_clinical_correction(
        patient_id,
        &docs,
        ADDENDUM_DOC_ID,
        1,
        ADDENDUM_QUOTE,
        &prior_fact.fact_id,
        next_version,
        &receipt,
        ADDENDUM_SIGNER,
        clinical_reason,
    )
    .map_err(|e| GatewayError::Validation(e.to_string()))?;

    let run_id = db
        .create_workflow_run(
            patient_id,
            &principal.principal_id,
            Role::Clinical,
            mode,
            "clinical_correction_withdrawal",
            None,
        )
        .await?;

    let destination = db
        .resolve_pack_uuid(patient_id, PackDomain::SharedCare, mode)
        .await?;

    let record = FactVersionRecord {
        review: chartlock_db::Review {
            run_id,
            mode,
            destination,
            comparison_sha256: er_doc.content_sha256.clone(),
            audience: String::new(),
            policy: String::new(),
            canonical: String::new(),
            digest: String::new(),
            supersedes_version: Some(prior_fact.version),
            supersedes_digest: Some(prior_fact.approved_payload_sha256.clone()),
        },
        fact_id: validated.shareable_payload.fact_id.clone(),
        version: validated.shareable_payload.version,
        patient_id: patient_id.to_string(),
        kind: validated.shareable_payload.kind.clone(),
        substance: validated.shareable_payload.substance.clone(),
        manifestation: validated.shareable_payload.manifestation.clone(),
        verification: validated.shareable_payload.verification.clone(),
        observed_on: validated.shareable_payload.observed_on,
        receipt: validated.shareable_payload.receipt.clone(),
        status: FactLifecycleState::PendingReview.as_str().to_string(),
        supersedes_version: Some(prior_fact.version),
        is_withdrawal: true,
        correction_reason: Some(validated.reason),
        correction_signer: Some(validated.signer),
        correction_signed_at: Some(signed_at),
        source_doc_id: validated.addendum_doc_id,
        source_doc_version: validated.addendum_doc_version,
        source_doc_sha256: validated.addendum_doc_sha256,
        source_quote: validated.addendum_quote,
        source_offset_start: validated.addendum_offset_start as i32,
        source_offset_end: validated.addendum_offset_end as i32,
        comparison_doc_id: er_doc.document_id.clone(),
        comparison_doc_version: er_doc.version,
        comparison_quote: prior_fact.source_quote.clone(),
        approved_payload_json: serde_json::to_value(&validated.shareable_payload)
            .map_err(|e| GatewayError::Internal(e.to_string()))?,
        approved_payload_sha256: validated.approved_payload_sha256,
        extraction_provider: "fixture".to_string(),
        extraction_model: "fixture-deterministic-v1".to_string(),
        updated_at: Utc::now(),
    };

    let proposal_audit = AuditEventInsert {
        run_id: Some(run_id),
        session_id: Some(principal.session_id),
        actor_principal_id: principal.principal_id.clone(),
        actor_role: "clinical".to_string(),
        agent_name: "clinical_reviewer_agent".to_string(),
        action: "propose_correction_withdrawal".to_string(),
        patient_id: patient_id.to_string(),
        pack_domain: Some("clinical".to_string()),
        purpose: "medication_reconciliation_review".to_string(),
        result: record.status.clone(),
        evidence_refs_json: serde_json::json!({
            "fact_id": record.fact_id,
            "fact_version": record.version,
            "supersedes_version": prior_fact.version,
            "addendum_doc_id": record.source_doc_id,
            "addendum_doc_version": record.source_doc_version
        }),
        sanitized_summary: format!(
            "Proposed withdrawal {} v{{version}} superseding v{} for clinician disclosure review.",
            record.fact_id, prior_fact.version
        ),
        provider_request_id: None,
        meko_conversation_id: None,
        latency_ms: Some(1),
        input_tokens: None,
        output_tokens: None,
    };

    let saved = db.save_proposal_with_audit(record, proposal_audit).await?;

    Ok(saved)
}

#[allow(clippy::too_many_arguments)]
pub async fn create_clinical_handoff_impl(
    db: &DbRepo,
    meko: &Arc<dyn MekoAdapter>,
    mode: RuntimeMode,
    principal: &AuthenticatedPrincipal,
    patient_id: &str,
    requested_pharmacy_decision_id: Option<Uuid>,
    override_citations: Option<Vec<HandoffCitation>>,
    pre_commit_hook: Option<&PreCommitHook>,
) -> Result<DecisionRecord, GatewayError> {
    if db.has_pending_withdrawal(patient_id, mode).await?.is_some() {
        return Err(GatewayError::StaleSource(
            "Update pending: a withdrawal is awaiting shared-care verification before a new handoff can be prepared.".into(),
        ));
    }

    let clinical_pack = db
        .resolve_pack_uuid(patient_id, PackDomain::Clinical, mode)
        .await?;
    let order = db
        .get_proposed_order(patient_id)
        .await?
        .ok_or_else(|| GatewayError::Validation("no proposed medication order".into()))?;
    let (fact, outbox) = db
        .get_active_published_fact(patient_id, mode, "clinical")
        .await?
        .ok_or_else(|| {
            GatewayError::Validation(
                "No verified active shared fact exists to link into a clinical handoff.".into(),
            )
        })?;
    let docs = db
        .list_clinical_documents(patient_id, Role::Clinical)
        .await?;

    let pharmacy_decision = if let Some(req_id) = requested_pharmacy_decision_id {
        let candidate = db
            .get_decision_by_id(patient_id, req_id, Role::Clinical)
            .await?
            .ok_or_else(|| {
                GatewayError::Validation("Requested pharmacy decision receipt not found.".into())
            })?;
        if candidate.role != "pharmacy"
            || candidate.status != "current"
            || candidate.mode != mode.as_str()
            || candidate.order_id.as_deref() != Some(order.order_id.as_str())
            || candidate.fact_id.as_deref() != Some(fact.fact_id.as_str())
            || candidate.fact_version != Some(fact.version)
            || candidate.fact_digest.as_deref() != Some(fact.approved_payload_sha256.as_str())
            || candidate.publication_id.as_deref() != Some(outbox.publication_id.as_str())
        {
            return Err(GatewayError::Validation(
                "Requested pharmacy decision receipt is stale, wrong mode/order, or does not match the active verified fact version.".into(),
            ));
        }
        candidate
    } else {
        db.find_current_decision_for_fact(
            patient_id,
            Role::Clinical,
            "pharmacy",
            None,
            mode,
            &order.order_id,
            &fact.fact_id,
            fact.version,
            &fact.approved_payload_sha256,
            &outbox.publication_id,
        )
        .await?
        .ok_or_else(|| {
            GatewayError::Validation(
                "No current Pharmacy decision matches the active verified shared fact version. Run a fresh Pharmacy check first.".into(),
            )
        })?
    };

    let citations = match override_citations {
        Some(c) => c,
        None => {
            let mut list = Vec::new();
            if let Some(src) = docs.iter().find(|d| {
                d.document_id == fact.source_doc_id && d.version == fact.source_doc_version
            }) {
                list.push(HandoffCitation {
                    document_id: src.document_id.clone(),
                    version: src.version,
                    content_sha256: src.content_sha256.clone(),
                    quote: fact.source_quote.clone(),
                });
            }
            if let Some(cmp) = docs.iter().find(|d| {
                d.document_id == fact.comparison_doc_id && d.version == fact.comparison_doc_version
            }) {
                list.push(HandoffCitation {
                    document_id: cmp.document_id.clone(),
                    version: cmp.version,
                    content_sha256: cmp.content_sha256.clone(),
                    quote: fact.comparison_quote.clone(),
                });
            }
            list
        }
    };

    let note = if fact.is_withdrawal {
        format!(
            "Revised clinical handoff for {} ({}): earlier shared penicillin reaction report (v{}) was withdrawn as entered in error via {} v{} (verified shared update {} v{}). Pharmacy re-evaluated the order ({}) with outcome '{}'. What remains unknown: withdrawal removes the mistaken attribution but does not establish medication safety or confirm absence of allergy; independent human review remains required.",
            order.drug_name,
            order.order_id,
            fact.supersedes_version.unwrap_or(1),
            fact.source_doc_id,
            fact.source_doc_version,
            fact.fact_id,
            fact.version,
            pharmacy_decision.decision_id,
            pharmacy_decision.outcome
        )
    } else {
        format!(
            "Clinical handoff for {} ({}): cites verified shared fact {} v{} (status: {}) and current Pharmacy evaluation {} (rule {} v{}, outcome: '{}'). Human review is required before proceeding; no allergy confirmation or prescribing advice is issued.",
            order.drug_name,
            order.order_id,
            fact.fact_id,
            fact.version,
            fact.verification,
            pharmacy_decision.decision_id,
            pharmacy_decision.rule_id,
            pharmacy_decision.rule_version,
            pharmacy_decision.outcome
        )
    };

    // L09: Deterministically validate every citation and note BEFORE artifact storage or DB insert.
    validate_handoff_citations(patient_id, &docs, &citations, &note)
        .map_err(|e| GatewayError::Validation(e.to_string()))?;

    let approval = db
        .get_approval_for_fact(patient_id, &fact.fact_id, fact.version)
        .await?;

    let handoff_decision_id = Uuid::new_v4();
    let handoff_filename = format!(
        "{}-clinical-handoff-v{}-{}.json",
        patient_id.to_lowercase().replace('-', ""),
        fact.version,
        handoff_decision_id
    );
    let handoff_json = serde_json::json!({
        "kind": if fact.is_withdrawal { "revised_clinical_handoff" } else { "clinical_handoff_summary" },
        "synthetic": true,
        "patient_id": patient_id,
        "order_id": order.order_id,
        "drug_name": order.drug_name,
        "fact_id": fact.fact_id,
        "fact_version": fact.version,
        "fact_kind": fact.kind,
        "fact_digest": fact.approved_payload_sha256,
        "publication_id": outbox.publication_id,
        "supersedes_version": fact.supersedes_version,
        "pharmacy_decision_id": pharmacy_decision.decision_id,
        "pharmacy_rule_id": pharmacy_decision.rule_id,
        "pharmacy_rule_version": pharmacy_decision.rule_version,
        "pharmacy_outcome": pharmacy_decision.outcome,
        "citations": citations,
        "note": note,
        "safety_caveat": if fact.is_withdrawal {
            "Withdrawing the earlier report does not establish medication safety or issue prescribing advice."
        } else {
            "Unconfirmed report for human review only; no prescribing or allergy confirmation."
        }
    });
    let bytes = serde_json::to_vec_pretty(&handoff_json)
        .map_err(|e| GatewayError::Internal(e.to_string()))?;
    let expected_sha = sha256_hex(&bytes);

    let conv_id = meko
        .create_conversation(
            &clinical_pack,
            "clinical_reviewer_agent",
            &format!(
                "handoff-{}-{}-v{}",
                patient_id, handoff_decision_id, fact.version
            ),
            &format!("Clinical handoff v{}", fact.version),
        )
        .await
        .map_err(|e| GatewayError::SourceUnavailable(e.to_string()))?;

    let put_res = meko
        .artifact_put(
            &clinical_pack,
            &conv_id,
            &handoff_filename,
            "application/json",
            &bytes,
        )
        .await
        .map_err(|e| GatewayError::SourceUnavailable(e.to_string()))?;

    let read_back = meko
        .artifact_get(&clinical_pack, &conv_id, &put_res.content_hash)
        .await
        .map_err(|e| GatewayError::SourceUnavailable(e.to_string()))?;
    let read_back_sha = sha256_hex(&read_back);
    if read_back_sha != expected_sha {
        return Err(GatewayError::Validation(format!(
            "artifact SHA-256 read-back mismatch: expected {expected_sha}, got {read_back_sha}"
        )));
    }

    // Deterministic barrier point for testing in-flight correction races before commit
    if let Some(hook) = pre_commit_hook {
        hook().await;
    }

    let run_id = db
        .create_workflow_run(
            patient_id,
            &principal.principal_id,
            Role::Clinical,
            mode,
            "clinical_handoff",
            Some(&conv_id),
        )
        .await?;

    let prior_outdated_handoff = db
        .find_unreplaced_outdated_decision(
            patient_id,
            Role::Clinical,
            "clinical",
            Some("handoff_prepared"),
            mode,
        )
        .await?;

    let evidence_snapshot = serde_json::json!({
        "captured_at": Utc::now(),
        "order_id": order.order_id,
        "drug_name": order.drug_name,
        "fact_id": fact.fact_id,
        "fact_version": fact.version,
        "fact_kind": fact.kind,
        "fact_digest": fact.approved_payload_sha256,
        "publication_id": outbox.publication_id,
        "pharmacy_decision_id": pharmacy_decision.decision_id,
        "pharmacy_outcome": pharmacy_decision.outcome,
        "pharmacy_rule_id": pharmacy_decision.rule_id,
        "pharmacy_rule_version": pharmacy_decision.rule_version,
        "approved_by": approval.as_ref().and_then(|a| a.actor_display_name.clone()).or_else(|| approval.as_ref().map(|a| a.actor_principal_id.clone())),
        "approved_at": approval.as_ref().map(|a| a.decided_at),
        "citations": citations,
        "note": note,
        "artifact_filename": handoff_filename,
        "artifact_sha256": expected_sha,
    });

    let decision = DecisionRecord {
        decision_id: handoff_decision_id,
        patient_id: patient_id.to_string(),
        run_id: Some(run_id),
        role: "clinical".to_string(),
        order_id: Some(order.order_id.clone()),
        rule_id: "HANDOFF-CITED-V1".to_string(),
        rule_version: "1.0".to_string(),
        outcome: "handoff_prepared".to_string(),
        fact_id: Some(fact.fact_id.clone()),
        fact_version: Some(fact.version),
        fact_digest: Some(fact.approved_payload_sha256.clone()),
        receipt_json: handoff_json,
        status: "current".to_string(),
        meko_trace_ref: Some(conv_id.clone()),
        artifact_sha256: Some(expected_sha),
        created_at: Utc::now(),
        mode: mode.as_str().to_string(),
        publication_id: Some(outbox.publication_id.clone()),
        evidence_snapshot_json: evidence_snapshot,
        outdated_at: None,
        outdated_reason: None,
        outdated_by_fact_id: None,
        outdated_by_fact_version: None,
        superseded_by_decision_id: None,
        artifact_filename: Some(handoff_filename),
        artifact_content_hash: Some(put_res.content_hash),
    };

    // Indirect dependency chain: fact -> pharmacy_decision -> clinical_handoff
    let deps = vec![DecisionDependencyInsert {
        depends_on_fact_id: None,
        depends_on_fact_version: None,
        depends_on_publication_id: None,
        depends_on_decision_id: Some(pharmacy_decision.decision_id),
        dependency_kind: "indirect".to_string(),
    }];

    let integrity = build_decision_integrity(&decision, &deps, approval.as_ref(), Some(bytes))?;

    let expected = ExpectedDecisionEvidence {
        mode,
        active_fact: Some((
            fact.fact_id.clone(),
            fact.version,
            fact.approved_payload_sha256.clone(),
            outbox.publication_id.clone(),
        )),
        captured_max_published_version: Some(fact.version),
        parent_decision_id: Some(pharmacy_decision.decision_id),
        supersedes_decision_id: prior_outdated_handoff.map(|d| d.decision_id),
    };

    let success_audit = AuditEventInsert {
        run_id: Some(run_id),
        session_id: Some(principal.session_id),
        actor_principal_id: principal.principal_id.clone(),
        actor_role: "clinical".to_string(),
        agent_name: "clinical_reviewer_agent".to_string(),
        action: if fact.is_withdrawal {
            "prepare_revised_clinical_handoff".to_string()
        } else {
            "prepare_clinical_handoff".to_string()
        },
        patient_id: patient_id.to_string(),
        pack_domain: Some("clinical".to_string()),
        purpose: "medication_reconciliation_review".to_string(),
        result: "handoff_prepared".to_string(),
        evidence_refs_json: serde_json::json!({
            "decision_id": decision.decision_id,
            "fact_id": fact.fact_id,
            "fact_version": fact.version,
            "pharmacy_decision_id": pharmacy_decision.decision_id,
            "artifact_sha256": decision.artifact_sha256,
            "integrity_seal_sha256": integrity.seal_sha256
        }),
        sanitized_summary: format!(
            "Saved and read-back verified clinical handoff {} linked to Pharmacy decision {} and {} v{}.",
            decision.decision_id, pharmacy_decision.decision_id, fact.fact_id, fact.version
        ),
        provider_request_id: None,
        meko_conversation_id: Some(conv_id.clone()),
        latency_ms: None,
        input_tokens: None,
        output_tokens: None,
    };

    if let Err(err) = db
        .insert_decision_checked(
            principal,
            &decision,
            &integrity,
            &deps,
            &expected,
            &success_audit,
        )
        .await
    {
        if matches!(err, chartlock_db::DbError::StaleSource { .. }) {
            let _ = db
                .record_audit(AuditEventInsert {
                    run_id: Some(run_id),
                    session_id: Some(principal.session_id),
                    actor_principal_id: principal.principal_id.clone(),
                    actor_role: "clinical".to_string(),
                    agent_name: "clinical_reviewer_agent".to_string(),
                    action: "stale_draft_cancelled".to_string(),
                    patient_id: patient_id.to_string(),
                    pack_domain: Some("clinical".to_string()),
                    purpose: "medication_reconciliation_review".to_string(),
                    result: "cancelled_stale".to_string(),
                    evidence_refs_json: serde_json::json!({
                        "fact_id": fact.fact_id,
                        "fact_version": fact.version,
                        "pharmacy_decision_id": pharmacy_decision.decision_id
                    }),
                    sanitized_summary: "Cancelled in-flight clinical handoff because underlying evidence changed before commit.".into(),
                    provider_request_id: None,
                    meko_conversation_id: Some(conv_id),
                    latency_ms: None,
                    input_tokens: None,
                    output_tokens: None,
                })
                .await;
        }
        return Err(GatewayError::from(err));
    }

    Ok(decision)
}

#[allow(clippy::too_many_arguments)]
pub async fn pharmacy_reconcile_impl(
    db: &DbRepo,
    meko: &Arc<dyn MekoAdapter>,
    mode: RuntimeMode,
    principal: &AuthenticatedPrincipal,
    patient_id: &str,
    pre_commit_hook: Option<&PreCommitHook>,
) -> Result<(MedicationRuleEvaluation, String), GatewayError> {
    let order = db
        .get_proposed_order(patient_id)
        .await?
        .ok_or_else(|| GatewayError::Validation("no proposed medication order".into()))?;

    // L08: If a withdrawal/correction is approved and awaiting verification, block v1 immediately
    // before any inference or rule evaluation, and return VerificationPending ("Update pending").
    if let Some(pending_job) = db.has_pending_withdrawal(patient_id, mode).await? {
        let eval = MedicationRuleEvaluation {
            rule_id: chartlock_core::BETA_LACTAM_RULE_ID.to_string(),
            rule_version: chartlock_core::BETA_LACTAM_RULE_VERSION.to_string(),
            order_id: order.order_id.clone(),
            drug_name: order.drug_name.clone(),
            mapped_ingredient: Some("amoxicillin".into()),
            mapped_class: Some("penicillin".into()),
            outcome: PharmacyOutcome::VerificationPending,
            fact_id: Some(pending_job.fact_id.clone()),
            fact_version: Some(pending_job.fact_version),
            fact_digest: Some(pending_job.approved_payload_sha256.clone()),
            fact_verification: Some("pending_update".into()),
            opaque_receipt: None,
            reference_citation: "DailyMed / CDC (RULE-BETA-LACTAM-V1)".into(),
            explanation: "Update pending: a clinician approved withdrawing the earlier reaction report, and the update is still being verified in shared care. The earlier report is blocked immediately; do not rely on prior alerts or assume medication safety.".into(),
            human_review_required: true,
            prescribing_or_clearance_issued: false,
        };
        db.record_audit(AuditEventInsert {
            run_id: None,
            session_id: Some(principal.session_id),
            actor_principal_id: principal.principal_id.clone(),
            actor_role: "pharmacy".to_string(),
            agent_name: "pharmacy_reconciliation_agent".to_string(),
            action: "reconcile_order".to_string(),
            patient_id: patient_id.to_string(),
            pack_domain: Some("shared_care".to_string()),
            purpose: "order_verification".to_string(),
            result: "verification_pending".to_string(),
            evidence_refs_json: serde_json::json!({
                "pending_publication_id": pending_job.publication_id,
                "fact_id": pending_job.fact_id,
                "fact_version": pending_job.fact_version
            }),
            sanitized_summary: format!(
                "Blocked stale version for {} while withdrawal publication {} is pending verification.",
                order.order_id, pending_job.publication_id
            ),
            provider_request_id: None,
            meko_conversation_id: None,
            latency_ms: None,
            input_tokens: None,
            output_tokens: None,
        })
        .await?;
        return Ok((eval, "update-pending".into()));
    }

    // Capture the active published version snapshot at retrieval time so we can detect
    // any in-flight publication or supersession before commit.
    let active = db
        .get_active_published_fact(patient_id, mode, "pharmacy")
        .await?;
    let captured_max_published_version = active.as_ref().map(|(f, _)| f.version);

    let shared_pack = db
        .resolve_pack_uuid(patient_id, PackDomain::SharedCare, mode)
        .await?;
    let pharmacy_pack = db
        .resolve_pack_uuid(patient_id, PackDomain::Pharmacy, mode)
        .await?;
    let fresh_session_tag = format!("pharm-fresh-{}-{}", patient_id, Uuid::new_v4());
    let conv_id = match meko
        .create_conversation(
            &pharmacy_pack,
            "pharmacy_reconciliation_agent",
            &fresh_session_tag,
            "Fresh pharmacy reconciliation lookup",
        )
        .await
    {
        Ok(id) => id,
        Err(chartlock_meko::MekoError::Unavailable(_)) => {
            let eval = MedicationRuleEvaluation {
                rule_id: chartlock_core::BETA_LACTAM_RULE_ID.to_string(),
                rule_version: chartlock_core::BETA_LACTAM_RULE_VERSION.to_string(),
                order_id: order.order_id,
                drug_name: order.drug_name,
                mapped_ingredient: Some("amoxicillin".into()),
                mapped_class: Some("penicillin".into()),
                outcome: PharmacyOutcome::SourceUnavailable,
                fact_id: None,
                fact_version: None,
                fact_digest: None,
                fact_verification: None,
                opaque_receipt: None,
                reference_citation: "DailyMed / CDC".into(),
                explanation: "Shared-care source unavailable. Do not infer absence of allergy."
                    .into(),
                human_review_required: true,
                prescribing_or_clearance_issued: false,
            };
            return Ok((eval, "source-unavailable".into()));
        }
        Err(e) => return Err(GatewayError::SourceUnavailable(e.to_string())),
    };

    let search_res = meko
        .context_search(
            &shared_pack,
            &conv_id,
            "pharmacy_reconciliation_agent",
            &format!("approved reaction history for patient {patient_id} penicillin"),
            10,
        )
        .await
        .map_err(|e| GatewayError::SourceUnavailable(e.to_string()))?;

    let mut collective = meko
        .memory_get_all_paginated(&shared_pack, &conv_id, true)
        .await
        .map_err(provider_failure)?;
    collective.sort_by_key(|m| {
        !search_res.memories.iter().any(|hit| {
            hit.memory_id == m.memory_id
                && hit.datapack_id == shared_pack
                && hit.text == m.text
                && hit.promoted
        })
    });

    let mut verified_fact: Option<(ShareableFactPayload, String, String)> = None;
    for item in collective {
        if !item.promoted || item.datapack_id != shared_pack || item.memory_id.is_empty() {
            continue;
        }
        let omitted = mode != RuntimeMode::Fixture && item.metadata.is_null();
        let Some(publication) = (if omitted {
            active
                .as_ref()
                .filter(|(_, o)| o.remote_memory_id.as_ref() == Some(&item.memory_id))
                .map(|(_, o)| o.publication_id.as_str())
        } else {
            item.metadata["publication_id"].as_str()
        }) else {
            continue;
        };
        let Ok(payload) = serde_json::from_str::<ShareableFactPayload>(&item.text) else {
            continue;
        };
        let digest = sha256_hex(item.text.as_bytes());
        if payload.patient_id == patient_id
            && payload.canonical_json().ok().as_ref() == Some(&item.text)
            && (omitted || metadata_matches(&item, publication, &payload, &digest))
            && db
                .verify_active_published_fact_index(
                    patient_id,
                    &payload,
                    &digest,
                    publication,
                    &item.memory_id,
                    &shared_pack,
                    mode,
                )
                .await?
        {
            verified_fact = Some((payload, digest, publication.to_string()));
            break;
        }
    }

    // Deterministic barrier point for testing in-flight correction races after retrieval, before commit
    if let Some(hook) = pre_commit_hook {
        hook().await;
    }

    let allowed = principal.role == Role::Pharmacy
        && db
            .verify_assignment(&principal.principal_id, Role::Pharmacy, patient_id)
            .await?;
    db.access_event(principal, patient_id, "deliver", allowed)
        .await?;
    if !allowed {
        return Err(GatewayError::Forbidden("Access denied".into()));
    }

    let evaluation = match &verified_fact {
        Some((payload, digest, _)) => evaluate_medication_order(&order, Some((payload, digest))),
        None => evaluate_medication_order(&order, None),
    };

    let run_id = db
        .create_workflow_run(
            patient_id,
            &principal.principal_id,
            Role::Pharmacy,
            mode,
            "pharmacy_reconciliation",
            Some(&conv_id),
        )
        .await?;

    let prior_outdated_pharmacy = db
        .find_unreplaced_outdated_decision(patient_id, Role::Pharmacy, "pharmacy", None, mode)
        .await?;

    let pub_id = verified_fact.as_ref().map(|(_, _, p)| p.clone());
    let approval = match (&evaluation.fact_id, evaluation.fact_version) {
        (Some(fid), Some(fv)) => db.get_approval_for_fact(patient_id, fid, fv).await?,
        _ => None,
    };

    let evidence_snapshot = serde_json::json!({
        "captured_at": Utc::now(),
        "order_id": order.order_id,
        "drug_name": order.drug_name,
        "mapped_ingredient": evaluation.mapped_ingredient,
        "mapped_class": evaluation.mapped_class,
        "rule_id": evaluation.rule_id,
        "rule_version": evaluation.rule_version,
        "reference_citation": evaluation.reference_citation,
        "fact_id": evaluation.fact_id,
        "fact_version": evaluation.fact_version,
        "fact_digest": evaluation.fact_digest,
        "fact_verification": evaluation.fact_verification,
        "opaque_receipt": evaluation.opaque_receipt,
        "publication_id": pub_id,
        "approved_by": approval.as_ref().and_then(|a| a.actor_display_name.clone()).or_else(|| approval.as_ref().map(|a| a.actor_principal_id.clone())),
        "approved_at": approval.as_ref().map(|a| a.decided_at),
        "explanation": evaluation.explanation,
    });

    let outcome_str = serde_json::to_value(&evaluation.outcome)
        .ok()
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_else(|| "history_unresolved".to_string());

    let decision = DecisionRecord {
        decision_id: Uuid::new_v4(),
        patient_id: patient_id.to_string(),
        run_id: Some(run_id),
        role: "pharmacy".to_string(),
        order_id: Some(order.order_id.clone()),
        rule_id: evaluation.rule_id.clone(),
        rule_version: evaluation.rule_version.clone(),
        outcome: outcome_str.clone(),
        fact_id: evaluation.fact_id.clone(),
        fact_version: evaluation.fact_version,
        fact_digest: evaluation.fact_digest.clone(),
        receipt_json: serde_json::to_value(&evaluation)
            .map_err(|e| GatewayError::Internal(e.to_string()))?,
        status: "current".to_string(),
        meko_trace_ref: Some(conv_id.clone()),
        artifact_sha256: None,
        created_at: Utc::now(),
        mode: mode.as_str().to_string(),
        publication_id: pub_id.clone(),
        evidence_snapshot_json: evidence_snapshot,
        outdated_at: None,
        outdated_reason: None,
        outdated_by_fact_id: None,
        outdated_by_fact_version: None,
        superseded_by_decision_id: None,
        artifact_filename: None,
        artifact_content_hash: None,
    };

    let deps = match (&verified_fact, &pub_id) {
        (Some((payload, _, _)), Some(p)) => vec![DecisionDependencyInsert {
            depends_on_fact_id: Some(payload.fact_id.clone()),
            depends_on_fact_version: Some(payload.version),
            depends_on_publication_id: Some(p.clone()),
            depends_on_decision_id: None,
            dependency_kind: "direct".to_string(),
        }],
        _ => Vec::new(),
    };

    let integrity = build_decision_integrity(&decision, &deps, approval.as_ref(), None)?;

    let expected = ExpectedDecisionEvidence {
        mode,
        active_fact: verified_fact
            .as_ref()
            .map(|(p, d, pid)| (p.fact_id.clone(), p.version, d.clone(), pid.clone())),
        captured_max_published_version,
        parent_decision_id: None,
        supersedes_decision_id: prior_outdated_pharmacy.map(|d| d.decision_id),
    };

    let success_audit = AuditEventInsert {
        run_id: Some(run_id),
        session_id: Some(principal.session_id),
        actor_principal_id: principal.principal_id.clone(),
        actor_role: "pharmacy".to_string(),
        agent_name: "pharmacy_reconciliation_agent".to_string(),
        action: "reconcile_order".to_string(),
        patient_id: patient_id.to_string(),
        pack_domain: Some("shared_care".to_string()),
        purpose: "order_verification".to_string(),
        result: outcome_str,
        evidence_refs_json: serde_json::json!({
            "decision_id": decision.decision_id,
            "fact_id": evaluation.fact_id,
            "fact_version": evaluation.fact_version,
            "opaque_receipt": evaluation.opaque_receipt,
            "integrity_seal_sha256": integrity.seal_sha256
        }),
        sanitized_summary: format!(
            "Fresh pharmacy session evaluated {} -> {}.",
            order.order_id, decision.outcome
        ),
        provider_request_id: None,
        meko_conversation_id: Some(conv_id.clone()),
        latency_ms: None,
        input_tokens: None,
        output_tokens: None,
    };

    if let Err(err) = db
        .insert_decision_checked(
            principal,
            &decision,
            &integrity,
            &deps,
            &expected,
            &success_audit,
        )
        .await
    {
        if matches!(err, chartlock_db::DbError::StaleSource { .. }) {
            let _ = db
                .record_audit(AuditEventInsert {
                    run_id: Some(run_id),
                    session_id: Some(principal.session_id),
                    actor_principal_id: principal.principal_id.clone(),
                    actor_role: "pharmacy".to_string(),
                    agent_name: "pharmacy_reconciliation_agent".to_string(),
                    action: "stale_draft_cancelled".to_string(),
                    patient_id: patient_id.to_string(),
                    pack_domain: Some("shared_care".to_string()),
                    purpose: "order_verification".to_string(),
                    result: "cancelled_stale".to_string(),
                    evidence_refs_json: serde_json::json!({
                        "fact_id": evaluation.fact_id,
                        "fact_version": evaluation.fact_version
                    }),
                    sanitized_summary: "Cancelled in-flight Pharmacy evaluation because shared evidence changed before commit.".into(),
                    provider_request_id: None,
                    meko_conversation_id: Some(conv_id),
                    latency_ms: None,
                    input_tokens: None,
                    output_tokens: None,
                })
                .await;
        }
        return Err(GatewayError::from(err));
    }

    Ok((evaluation, conv_id))
}

/// Authorized historical replay (L10) reconstructed 100% from recorded DB evidence
/// with ZERO live LLM inference and ZERO fresh Meko retrieval.
/// Records the final authorization / verification / delivery outcome fail-closed.
pub async fn replay_decision_impl(
    db: &DbRepo,
    principal: &AuthenticatedPrincipal,
    patient_id: &str,
    decision_id: Uuid,
) -> Result<HistoricalReplayView, GatewayError> {
    let deny_audit = |reason: &str| AuditEventInsert {
        run_id: None,
        session_id: Some(principal.session_id),
        actor_principal_id: principal.principal_id.clone(),
        actor_role: principal.role.as_str().to_string(),
        agent_name: "gateway_policy".to_string(),
        action: "replay_historical_decision".to_string(),
        patient_id: patient_id.to_string(),
        pack_domain: None,
        purpose: "access_control".to_string(),
        result: "denied".to_string(),
        evidence_refs_json: serde_json::json!([]),
        sanitized_summary: reason.to_string(),
        provider_request_id: None,
        meko_conversation_id: None,
        latency_ms: Some(0),
        input_tokens: None,
        output_tokens: None,
    };

    // 1. Re-verify active session AND active patient/role assignment before touching any decision
    let session_and_assignment_ok = db
        .verify_active_session_and_assignment(principal, patient_id)
        .await?;
    if !session_and_assignment_ok {
        db.record_audit(deny_audit(
            "Denied historical decision replay request due to inactive session or assignment.",
        ))
        .await?;
        return Err(GatewayError::Forbidden("Access denied".into()));
    }

    // 2. Role-scoped resource lookup under PostgreSQL RLS; log final denial if unauthorized or unknown
    let Some(decision) = db
        .get_decision_by_id(patient_id, decision_id, principal.role)
        .await?
    else {
        db.record_audit(deny_audit("Denied historical decision replay request."))
            .await?;
        return Err(GatewayError::Forbidden("Access denied".into()));
    };

    let dependencies = db.list_decision_dependencies(decision_id).await?;
    let approval = match (&decision.fact_id, decision.fact_version) {
        (Some(fid), Some(fv)) => db.get_approval_for_fact(patient_id, fid, fv).await?,
        _ => None,
    };
    let integrity = db
        .get_decision_integrity(patient_id, decision_id, principal.role)
        .await?;

    // 3. Comprehensive integrity verification over the immutable seal, displayed snapshot,
    //    authoritative artifact/receipt bytes, rule/version, outcome, approval, dependencies, and source docs.
    let mut verified_integrity = true;

    let Some(ref seal) = integrity else {
        db.record_audit(AuditEventInsert {
            run_id: decision.run_id,
            session_id: Some(principal.session_id),
            actor_principal_id: principal.principal_id.clone(),
            actor_role: principal.role.as_str().to_string(),
            agent_name: "gateway_policy".to_string(),
            action: "replay_historical_decision".to_string(),
            patient_id: patient_id.to_string(),
            pack_domain: None,
            purpose: "historical_replay".to_string(),
            result: "verification_failed".to_string(),
            evidence_refs_json: serde_json::json!({"decision_id": decision_id}),
            sanitized_summary:
                "Historical decision replay failed verification: missing immutable integrity seal."
                    .to_string(),
            provider_request_id: None,
            meko_conversation_id: None,
            latency_ms: Some(0),
            input_tokens: None,
            output_tokens: None,
        })
        .await?;
        return Err(GatewayError::Validation(
            "Historical record integrity verification failed: missing immutable integrity seal or insufficient provenance.".into(),
        ));
    };

    let deps_sha256 = compute_dependencies_records_sha256(&dependencies)?;
    if deps_sha256 != seal.dependencies_sha256 {
        verified_integrity = false;
    }

    // Verify fact, digest, publication, and approval bindings (missing digest is never valid when fact_id is present)
    if let Some(ref fid) = decision.fact_id {
        match (
            decision.fact_version,
            decision.fact_digest.as_deref(),
            decision.publication_id.as_deref(),
            approval.as_ref(),
        ) {
            (Some(fv), Some(expected_digest), Some(pub_id), Some(app)) => {
                if expected_digest.is_empty()
                    || app.approved_payload_sha256 != expected_digest
                    || app.publication_id != pub_id
                {
                    verified_integrity = false;
                }
                let expected_app_sha = compute_approval_sha256(app)?;
                if seal.approval_id != Some(app.approval_id)
                    || seal.approval_sha256.as_deref() != Some(expected_app_sha.as_str())
                {
                    verified_integrity = false;
                }
                if principal.role == Role::Clinical {
                    match db.get_fact_version(patient_id, fid, fv, "clinical").await? {
                        Some(fact_rec) => {
                            if fact_rec.approved_payload_sha256 != expected_digest {
                                verified_integrity = false;
                            }
                        }
                        None => {
                            verified_integrity = false;
                        }
                    }
                }
            }
            _ => {
                verified_integrity = false;
            }
        }
    } else if decision.fact_version.is_some()
        || decision.fact_digest.is_some()
        || seal.approval_id.is_some()
        || seal.approval_sha256.is_some()
    {
        verified_integrity = false;
    }

    // Recompute canonical seal over the exact stored decision fields, snapshot, receipt, dependencies, approval, and artifact bytes
    let expected_seal = compute_decision_seal(
        &decision,
        &deps_sha256,
        seal.approval_id,
        seal.approval_sha256.as_deref(),
        seal.artifact_canonical_bytes.as_deref(),
    )?;
    if expected_seal != seal.seal_sha256 {
        verified_integrity = false;
    }

    // Role-specific cross-checks between authoritative bytes, receipt, and displayed snapshot
    if decision.role == "clinical" && decision.outcome == "handoff_prepared" {
        match (
            decision.artifact_sha256.as_deref(),
            seal.artifact_canonical_bytes.as_deref(),
        ) {
            (Some(art_sha), Some(art_bytes)) => {
                if sha256_hex(art_bytes) != art_sha {
                    verified_integrity = false;
                }
                match serde_json::from_slice::<serde_json::Value>(art_bytes) {
                    Ok(art_json) => {
                        if canonicalize_json(&art_json) != canonicalize_json(&decision.receipt_json)
                            || decision.evidence_snapshot_json.get("note") != art_json.get("note")
                            || decision.evidence_snapshot_json.get("citations")
                                != art_json.get("citations")
                            || decision
                                .evidence_snapshot_json
                                .get("artifact_sha256")
                                .and_then(|v| v.as_str())
                                != Some(art_sha)
                        {
                            verified_integrity = false;
                        }
                    }
                    Err(_) => {
                        verified_integrity = false;
                    }
                }
            }
            _ => {
                verified_integrity = false;
            }
        }
    } else if decision.role == "pharmacy" {
        if decision
            .evidence_snapshot_json
            .get("rule_id")
            .and_then(|v| v.as_str())
            != Some(decision.rule_id.as_str())
            || decision
                .evidence_snapshot_json
                .get("rule_version")
                .and_then(|v| v.as_str())
                != Some(decision.rule_version.as_str())
            || decision.evidence_snapshot_json.get("explanation")
                != decision.receipt_json.get("explanation")
            || decision
                .evidence_snapshot_json
                .get("fact_digest")
                .and_then(|v| v.as_str())
                != decision.fact_digest.as_deref()
        {
            verified_integrity = false;
        }
    } else if decision.role == "billing"
        && (decision
            .evidence_snapshot_json
            .get("claim_id")
            .and_then(|v| v.as_str())
            != decision.order_id.as_deref()
            || decision
                .receipt_json
                .get("claim_id")
                .and_then(|v| v.as_str())
                != decision.order_id.as_deref())
    {
        verified_integrity = false;
    }

    let mut source_documents = Vec::new();
    if principal.role == Role::Clinical
        && let (Some(fid), Some(fv)) = (&decision.fact_id, decision.fact_version)
        && let Some(fact_rec) = db.get_fact_version(patient_id, fid, fv, "clinical").await?
    {
        for (doc_id, doc_ver, expected_hash) in [
            (
                fact_rec.comparison_doc_id.as_str(),
                fact_rec.comparison_doc_version,
                fact_rec.review.comparison_sha256.as_str(),
            ),
            (
                fact_rec.source_doc_id.as_str(),
                fact_rec.source_doc_version,
                fact_rec.source_doc_sha256.as_str(),
            ),
        ] {
            if let Some(doc) = db
                .get_clinical_document_version(patient_id, doc_id, doc_ver)
                .await?
            {
                let hash_ok = doc.content_sha256 == expected_hash
                    && sha256_hex(doc.content.as_bytes()) == expected_hash;
                if !hash_ok {
                    verified_integrity = false;
                }
                source_documents.push(HistoricalSourceRef {
                    document_id: doc.document_id,
                    version: doc.version,
                    title: doc.title,
                    observed_on: doc.observed_on,
                    content_sha256: doc.content_sha256,
                    verified_hash_match: hash_ok,
                });
            } else {
                verified_integrity = false;
            }
        }

        // For clinical handoffs, also verify every stored citation against clinical_documents
        if decision.role == "clinical" && decision.outcome == "handoff_prepared" {
            match serde_json::from_value::<Vec<HandoffCitation>>(
                decision
                    .receipt_json
                    .get("citations")
                    .cloned()
                    .unwrap_or(serde_json::Value::Null),
            ) {
                Ok(cits) if !cits.is_empty() => {
                    for c in &cits {
                        match db
                            .get_clinical_document_version(patient_id, &c.document_id, c.version)
                            .await?
                        {
                            Some(doc) => {
                                if doc.content_sha256 != c.content_sha256
                                    || sha256_hex(doc.content.as_bytes()) != c.content_sha256
                                    || !doc.content.contains(&c.quote)
                                {
                                    verified_integrity = false;
                                }
                            }
                            None => {
                                verified_integrity = false;
                            }
                        }
                    }
                }
                _ => {
                    verified_integrity = false;
                }
            }
        }
    }

    if !verified_integrity {
        db.record_audit(AuditEventInsert {
            run_id: decision.run_id,
            session_id: Some(principal.session_id),
            actor_principal_id: principal.principal_id.clone(),
            actor_role: principal.role.as_str().to_string(),
            agent_name: "gateway_policy".to_string(),
            action: "replay_historical_decision".to_string(),
            patient_id: patient_id.to_string(),
            pack_domain: None,
            purpose: "historical_replay".to_string(),
            result: "verification_failed".to_string(),
            evidence_refs_json: serde_json::json!({"decision_id": decision_id}),
            sanitized_summary: "Historical decision replay failed integrity verification."
                .to_string(),
            provider_request_id: None,
            meko_conversation_id: None,
            latency_ms: Some(0),
            input_tokens: None,
            output_tokens: None,
        })
        .await?;
        return Err(GatewayError::Validation(
            "Historical record integrity verification failed: stored evidence hash mismatch or missing provenance.".into(),
        ));
    }

    // 4. Record successful authorized delivery audit event fail-closed BEFORE returning replay view
    db.record_audit(AuditEventInsert {
        run_id: decision.run_id,
        session_id: Some(principal.session_id),
        actor_principal_id: principal.principal_id.clone(),
        actor_role: principal.role.as_str().to_string(),
        agent_name: "gateway_policy".to_string(),
        action: "replay_historical_decision".to_string(),
        patient_id: patient_id.to_string(),
        pack_domain: None,
        purpose: "historical_replay".to_string(),
        result: "allowed".to_string(),
        evidence_refs_json: serde_json::json!({
            "decision_id": decision.decision_id,
            "integrity_seal_sha256": seal.seal_sha256
        }),
        sanitized_summary: format!(
            "Delivered integrity-verified historical replay for decision {}.",
            decision.decision_id
        ),
        provider_request_id: None,
        meko_conversation_id: None,
        latency_ms: Some(0),
        input_tokens: None,
        output_tokens: None,
    })
    .await?;

    // Ensure non-clinical roles never receive clinical document citations or notes
    let mut snapshot = decision.evidence_snapshot_json.clone();
    if principal.role != Role::Clinical
        && let Some(obj) = snapshot.as_object_mut()
    {
        obj.remove("citations");
        obj.remove("note");
    }

    Ok(HistoricalReplayView {
        decision_id: decision.decision_id,
        patient_id: decision.patient_id,
        role: decision.role,
        status: decision.status.clone(),
        is_historical: decision.status == "outdated",
        verified_integrity,
        live_inference_used: false,
        fresh_retrieval_used: false,
        created_at: decision.created_at,
        order_id: decision.order_id,
        rule_id: decision.rule_id,
        rule_version: decision.rule_version,
        outcome: decision.outcome,
        fact_id: decision.fact_id,
        fact_version: decision.fact_version,
        fact_digest: decision.fact_digest,
        publication_id: decision.publication_id,
        approved_by: approval
            .as_ref()
            .and_then(|a| a.actor_display_name.clone())
            .or_else(|| approval.as_ref().map(|a| a.actor_principal_id.clone())),
        approved_at: approval.as_ref().map(|a| a.decided_at),
        approval_policy_version: approval
            .map(|a| a.policy_version)
            .or_else(|| Some(POLICY_VERSION.to_string())),
        artifact_sha256: decision.artifact_sha256,
        artifact_filename: decision.artifact_filename,
        outdated_at: decision.outdated_at,
        outdated_reason: decision.outdated_reason,
        outdated_by_fact_id: decision.outdated_by_fact_id,
        outdated_by_fact_version: decision.outdated_by_fact_version,
        superseded_by_decision_id: decision.superseded_by_decision_id,
        dependencies,
        evidence_snapshot: snapshot,
        source_documents,
    })
}
