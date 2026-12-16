pub mod phase2;
pub use phase2::*;

use chartlock_core::{
    AuthenticatedPrincipal, BillingClaim, ClinicalDocument, FactLifecycleState, HandoffCitation,
    MedicationRuleEvaluation, PackDomain, PharmacyOutcome, ProposedMedicationOrder, Role,
    RuntimeMode, SYNTHETIC_PRIVATE_MARKER_P101, ShareableFactPayload, sha256_hex,
    validate_clinical_extraction,
};
use chartlock_db::{
    AuditEventInsert, DbError, DbRepo, DecisionRecord, FactVersionRecord, OutboxJob,
};
use chartlock_llm::LlmClient;
use chartlock_meko::MemoryItem;
use chartlock_meko::{MekoAdapter, MekoError};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum GatewayError {
    #[error("forbidden: {0}")]
    Forbidden(String),
    #[error("validation failed: {0}")]
    Validation(String),
    #[error("stale source: {0}")]
    StaleSource(String),
    #[error("duplicate decision: {0}")]
    Duplicate(String),
    #[error("source unavailable: {0}")]
    SourceUnavailable(String),
    #[error("internal error: {0}")]
    Internal(String),
}

impl From<DbError> for GatewayError {
    fn from(e: DbError) -> Self {
        match e {
            DbError::Forbidden(m) | DbError::Unauthorized(m) => GatewayError::Forbidden(m),
            DbError::StaleSource { expected, current } => GatewayError::StaleSource(format!(
                "source revision changed (expected {expected}, current {current})"
            )),
            DbError::DuplicateDecision(m) => GatewayError::Duplicate(m),
            other => GatewayError::Internal(other.to_string()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClinicalWorkspaceView {
    pub patient_id: String,
    pub patient_name: String,
    pub dob: String,
    pub mrn: String,
    pub synthetic_banner: String,
    pub mode: RuntimeMode,
    pub documents: Vec<ClinicalDocument>,
    pub proposed_order: Option<ProposedMedicationOrder>,
    pub latest_fact: Option<FactVersionRecord>,
    pub fact_versions: Vec<FactVersionRecord>,
    pub outbox: Option<OutboxJob>,
    pub recent_decisions: Vec<DecisionRecord>,
    pub addendum_loaded: bool,
    pub current_pharmacy_decision: Option<DecisionRecord>,
    pub current_handoff: Option<DecisionRecord>,
    pub what_changed: WhatChangedSummary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PharmacyWorkspaceView {
    pub patient_id: String,
    pub patient_name: String,
    pub synthetic_banner: String,
    pub mode: RuntimeMode,
    pub proposed_order: Option<ProposedMedicationOrder>,
    pub latest_evaluation: Option<MedicationRuleEvaluation>,
    pub latest_decision: Option<DecisionRecord>,
    pub update_pending: bool,
    pub pending_publication_id: Option<String>,
    pub meko_trace_ref: Option<String>,
    pub recent_decisions: Vec<DecisionRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyDenialReceipt {
    pub denial_id: Uuid,
    pub patient_id: String,
    pub actor_role: Role,
    pub requested_action: String,
    pub reason: String,
    pub enforcement_layer: String,

    pub timestamp: chrono::DateTime<Utc>,
}

/// Clinical-only scoped gateway.
/// Structurally CANNOT publish to shared-care or read billing claims.
#[derive(Clone)]
pub struct ClinicalGateway {
    db: DbRepo,
    llm: Arc<dyn LlmClient>,
    meko: Arc<dyn MekoAdapter>,
    mode: RuntimeMode,
    pre_commit_hook: Option<PreCommitHook>,
}

impl ClinicalGateway {
    pub fn new(
        db: DbRepo,
        llm: Arc<dyn LlmClient>,
        meko: Arc<dyn MekoAdapter>,
        mode: RuntimeMode,
    ) -> Self {
        Self {
            db,
            llm,
            meko,
            mode,
            pre_commit_hook: None,
        }
    }

    pub fn with_pre_commit_hook(mut self, hook: PreCommitHook) -> Self {
        self.pre_commit_hook = Some(hook);
        self
    }

    async fn require_clinical_assignment(
        &self,
        principal: &AuthenticatedPrincipal,
        patient_id: &str,
        action: &str,
    ) -> Result<(), GatewayError> {
        let allowed = principal.role == Role::Clinical
            && self
                .db
                .verify_assignment(&principal.principal_id, Role::Clinical, patient_id)
                .await?;
        self.db
            .access_event(principal, patient_id, action, allowed)
            .await?;
        if !allowed {
            return Err(GatewayError::Forbidden("Access denied".into()));
        }
        self.db
            .resolve_pack_uuid(patient_id, PackDomain::Clinical, self.mode)
            .await?;
        Ok(())
    }

    pub async fn load_workspace(
        &self,
        principal: &AuthenticatedPrincipal,
        patient_id: &str,
    ) -> Result<ClinicalWorkspaceView, GatewayError> {
        self.require_clinical_assignment(principal, patient_id, "load_clinical_workspace")
            .await?;
        let documents = self
            .db
            .list_clinical_documents(patient_id, Role::Clinical)
            .await?;
        let proposed_order = self.db.get_proposed_order(patient_id).await?;
        let mut latest_fact = self.db.get_latest_fact(patient_id, "clinical").await?;
        // Refreshing a stale review must never show live approval controls
        // beside different evidence. The transaction checks this again.
        if let Some(fact) = latest_fact.as_mut()
            && fact.status == "pending_review"
        {
            let supports = |id: &str, version: i32, hash: &str| {
                documents.iter().any(|doc| {
                    doc.document_id == id
                        && doc.version == version
                        && doc.content_sha256 == hash
                        && sha256_hex(doc.content.as_bytes()) == hash
                })
            };
            let pack = self
                .db
                .resolve_pack_uuid(patient_id, PackDomain::SharedCare, self.mode)
                .await?;
            if !supports(
                &fact.source_doc_id,
                fact.source_doc_version,
                &fact.source_doc_sha256,
            ) || !supports(
                &fact.comparison_doc_id,
                fact.comparison_doc_version,
                &fact.review.comparison_sha256,
            ) || fact.review.destination != pack
                || fact.review.policy != chartlock_core::POLICY_VERSION
            {
                fact.status = "stale_source_changed".into();
            }
        }
        let outbox = if let Some(ref f) = latest_fact {
            self.db.get_outbox_by_fact(&f.fact_id, f.version).await?
        } else {
            None
        };
        let fact_versions = self
            .db
            .list_all_fact_versions(patient_id, "clinical")
            .await?;
        let recent_decisions = self.db.list_decisions(patient_id, Role::Clinical).await?;
        let active_published = self
            .db
            .get_active_published_fact(patient_id, self.mode, "clinical")
            .await?;
        let order_id = proposed_order.as_ref().map(|o| o.order_id.as_str());
        let mode_str = self.mode.as_str();

        // Strictly server-verified links to current pharmacy & handoff decisions matching the active published fact
        let current_pharmacy_decision = active_published.as_ref().and_then(|(af, ao)| {
            recent_decisions
                .iter()
                .find(|d| {
                    d.role == "pharmacy"
                        && d.status == "current"
                        && d.mode == mode_str
                        && d.order_id.as_deref() == order_id
                        && d.fact_id.as_deref() == Some(af.fact_id.as_str())
                        && d.fact_version == Some(af.version)
                        && d.fact_digest.as_deref() == Some(af.approved_payload_sha256.as_str())
                        && d.publication_id.as_deref() == Some(ao.publication_id.as_str())
                })
                .cloned()
        });

        let current_handoff = active_published.as_ref().and_then(|(af, ao)| {
            recent_decisions
                .iter()
                .find(|d| {
                    d.role == "clinical"
                        && d.status == "current"
                        && d.outcome == "handoff_prepared"
                        && d.mode == mode_str
                        && d.order_id.as_deref() == order_id
                        && d.fact_id.as_deref() == Some(af.fact_id.as_str())
                        && d.fact_version == Some(af.version)
                        && d.fact_digest.as_deref() == Some(af.approved_payload_sha256.as_str())
                        && d.publication_id.as_deref() == Some(ao.publication_id.as_str())
                })
                .cloned()
        });

        let addendum_loaded = documents.iter().any(|d| d.document_id == ADDENDUM_DOC_ID);
        let what_changed =
            build_what_changed_summary(&documents, &fact_versions, &recent_decisions, self.mode);

        Ok(ClinicalWorkspaceView {
            patient_id: patient_id.to_string(),
            patient_name: "Priya Sharma".to_string(),
            dob: "1984-07-19".to_string(),
            mrn: "SYN-P101".to_string(),
            synthetic_banner: "Synthetic data · For demonstration only.".to_string(),
            mode: self.mode,
            documents,
            proposed_order,
            latest_fact,
            fact_versions,
            outbox,
            recent_decisions,
            addendum_loaded,
            current_pharmacy_decision,
            current_handoff,
            what_changed,
        })
    }

    pub async fn run_clinical_extraction(
        &self,
        principal: &AuthenticatedPrincipal,
        patient_id: &str,
    ) -> Result<FactVersionRecord, GatewayError> {
        self.require_clinical_assignment(principal, patient_id, "run_clinical_extraction")
            .await?;

        let docs = self
            .db
            .list_clinical_documents(patient_id, Role::Clinical)
            .await?;
        let run_id = self
            .db
            .create_workflow_run(
                patient_id,
                &principal.principal_id,
                Role::Clinical,
                self.mode,
                "clinical_discrepancy_extraction",
                None,
            )
            .await?;

        let extraction = self
            .llm
            .extract_clinical_discrepancy(patient_id, &docs)
            .await
            .map_err(|_| GatewayError::SourceUnavailable("Model extraction unavailable".into()))?;

        if extraction.provider == "gemini" {
            let _ = self
                .db
                .record_quota_usage(
                    "gemini",
                    "extract_clinical_discrepancy",
                    None,
                    "ok",
                    extraction.input_tokens,
                    extraction.output_tokens,
                    extraction.latency_ms,
                )
                .await;
        }

        let validated = validate_clinical_extraction(
            patient_id,
            &docs,
            extraction.candidate,
            "F-101-01",
            1,
            "R-P101-01",
        )
        .map_err(|_| GatewayError::Validation("Unsupported clinical evidence".into()))?;

        let record = FactVersionRecord {
            review: chartlock_db::Review {
                run_id,
                mode: self.mode,
                destination: self
                    .db
                    .resolve_pack_uuid(patient_id, PackDomain::SharedCare, self.mode)
                    .await?,
                comparison_sha256: docs
                    .iter()
                    .find(|d| d.document_id == validated.candidate.earlier_doc_id)
                    .unwrap()
                    .content_sha256
                    .clone(),
                audience: String::new(),
                policy: String::new(),
                canonical: String::new(),
                digest: String::new(),
                supersedes_version: None,
                supersedes_digest: None,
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
            supersedes_version: None,
            is_withdrawal: false,
            correction_reason: None,
            correction_signer: None,
            correction_signed_at: None,
            source_doc_id: validated.candidate.later_doc_id.clone(),
            source_doc_version: validated.candidate.later_doc_version,
            source_doc_sha256: validated.source_doc_sha256,
            source_quote: validated.candidate.later_quote.clone(),
            source_offset_start: validated.source_offset_start as i32,
            source_offset_end: validated.source_offset_end as i32,
            comparison_doc_id: validated.candidate.earlier_doc_id.clone(),
            comparison_doc_version: validated.candidate.earlier_doc_version,
            comparison_quote: validated.candidate.earlier_quote.clone(),
            approved_payload_json: serde_json::to_value(&validated.shareable_payload)
                .map_err(|e| GatewayError::Internal(e.to_string()))?,
            approved_payload_sha256: validated.approved_payload_sha256,
            extraction_provider: extraction.provider,
            extraction_model: extraction.model,
            updated_at: Utc::now(),
        };

        let record = self.db.save_proposal(record).await?;

        self.db
            .record_audit(AuditEventInsert {
                run_id: Some(run_id),
                session_id: Some(principal.session_id),
                actor_principal_id: principal.principal_id.clone(),
                actor_role: "clinical".to_string(),
                agent_name: "clinical_reviewer_agent".to_string(),
                action: "extract_discrepancy".to_string(),
                patient_id: patient_id.to_string(),
                pack_domain: Some("clinical".to_string()),
                purpose: "medication_reconciliation_review".to_string(),
                result: record.status.clone(),
                evidence_refs_json: serde_json::json!([
                    {"doc_id": record.comparison_doc_id, "version": record.comparison_doc_version},
                    {"doc_id": record.source_doc_id, "version": record.source_doc_version}
                ]),
                sanitized_summary: format!(
                    "Extracted and independently validated discrepancy candidate {} v{} via {} ({}).",
                    record.fact_id, record.version, record.extraction_provider, record.extraction_model
                ),
                provider_request_id: None,
                meko_conversation_id: None,
                latency_ms: Some(extraction.latency_ms),
                input_tokens: Some(extraction.input_tokens),
                output_tokens: Some(extraction.output_tokens),
            })
            .await?;

        Ok(record)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn submit_disclosure_decision(
        &self,
        principal: &AuthenticatedPrincipal,
        patient_id: &str,
        fact_id: &str,
        fact_version: i32,
        approve: bool,
        reason: Option<&str>,
        expected_review: &str,
    ) -> Result<(String, FactLifecycleState), GatewayError> {
        self.require_clinical_assignment(principal, patient_id, "submit_disclosure_decision")
            .await?;
        let res = self
            .db
            .commit_disclosure_decision(
                principal,
                patient_id,
                fact_id,
                fact_version,
                approve,
                reason,
                expected_review,
                self.mode,
            )
            .await?;
        Ok(res)
    }

    pub async fn load_signed_addendum(
        &self,
        principal: &AuthenticatedPrincipal,
        patient_id: &str,
        fixtures_root: &Path,
    ) -> Result<ClinicalDocument, GatewayError> {
        self.require_clinical_assignment(principal, patient_id, "load_signed_addendum")
            .await?;
        load_signed_addendum_impl(&self.db, principal, patient_id, fixtures_root).await
    }

    pub async fn propose_correction_withdrawal(
        &self,
        principal: &AuthenticatedPrincipal,
        patient_id: &str,
    ) -> Result<FactVersionRecord, GatewayError> {
        self.require_clinical_assignment(principal, patient_id, "propose_correction_withdrawal")
            .await?;
        propose_correction_withdrawal_impl(&self.db, principal, patient_id, self.mode).await
    }

    /// Creates a cited clinical handoff artifact stored in the clinical pack via `artifact_put`
    /// and verifies its SHA-256 via `artifact_get` read-back (Design §6, Phase 2).
    pub async fn create_clinical_handoff(
        &self,
        principal: &AuthenticatedPrincipal,
        patient_id: &str,
    ) -> Result<DecisionRecord, GatewayError> {
        self.create_clinical_handoff_with_options(principal, patient_id, None, None)
            .await
    }

    pub async fn create_clinical_handoff_with_options(
        &self,
        principal: &AuthenticatedPrincipal,
        patient_id: &str,
        requested_pharmacy_decision_id: Option<Uuid>,
        override_citations: Option<Vec<HandoffCitation>>,
    ) -> Result<DecisionRecord, GatewayError> {
        self.require_clinical_assignment(principal, patient_id, "create_clinical_handoff")
            .await?;
        create_clinical_handoff_impl(
            &self.db,
            &self.meko,
            self.mode,
            principal,
            patient_id,
            requested_pharmacy_decision_id,
            override_citations,
            self.pre_commit_hook.as_ref(),
        )
        .await
    }

    pub async fn replay_decision(
        &self,
        principal: &AuthenticatedPrincipal,
        patient_id: &str,
        decision_id: Uuid,
    ) -> Result<HistoricalReplayView, GatewayError> {
        replay_decision_impl(&self.db, principal, patient_id, decision_id).await
    }
}

/// Pharmacy-only scoped gateway.
/// Structurally CANNOT read clinical notes, publish to shared-care, or read billing claims.
#[derive(Clone)]
pub struct PharmacyGateway {
    db: DbRepo,
    meko: Arc<dyn MekoAdapter>,
    mode: RuntimeMode,
    pre_commit_hook: Option<PreCommitHook>,
}

impl PharmacyGateway {
    pub fn new(db: DbRepo, meko: Arc<dyn MekoAdapter>, mode: RuntimeMode) -> Self {
        Self {
            db,
            meko,
            mode,
            pre_commit_hook: None,
        }
    }

    pub fn with_pre_commit_hook(mut self, hook: PreCommitHook) -> Self {
        self.pre_commit_hook = Some(hook);
        self
    }

    async fn require_pharmacy_assignment(
        &self,
        principal: &AuthenticatedPrincipal,
        patient_id: &str,
        action: &str,
    ) -> Result<(), GatewayError> {
        let allowed = principal.role == Role::Pharmacy
            && self
                .db
                .verify_assignment(&principal.principal_id, Role::Pharmacy, patient_id)
                .await?;
        self.db
            .access_event(principal, patient_id, action, allowed)
            .await?;
        if !allowed {
            return Err(GatewayError::Forbidden("Access denied".into()));
        }
        self.db
            .resolve_pack_uuid(patient_id, PackDomain::Pharmacy, self.mode)
            .await?;
        Ok(())
    }

    pub async fn load_workspace(
        &self,
        principal: &AuthenticatedPrincipal,
        patient_id: &str,
    ) -> Result<PharmacyWorkspaceView, GatewayError> {
        self.require_pharmacy_assignment(principal, patient_id, "load_pharmacy_workspace")
            .await?;
        let proposed_order = self.db.get_proposed_order(patient_id).await?;
        let pending_job = self
            .db
            .has_pending_withdrawal(patient_id, self.mode)
            .await?;
        let recent_decisions = self.db.list_decisions(patient_id, Role::Pharmacy).await?;
        let mode_str = self.mode.as_str();
        let scoped_decisions: Vec<DecisionRecord> = recent_decisions
            .into_iter()
            .filter(|d| d.role == "pharmacy" && d.mode == mode_str)
            .collect();

        let latest_decision = scoped_decisions.first().cloned();
        let latest_eval = if let Some(ref pj) = pending_job {
            proposed_order.as_ref().map(|order| MedicationRuleEvaluation {
                rule_id: chartlock_core::BETA_LACTAM_RULE_ID.to_string(),
                rule_version: chartlock_core::BETA_LACTAM_RULE_VERSION.to_string(),
                order_id: order.order_id.clone(),
                drug_name: order.drug_name.clone(),
                mapped_ingredient: Some("amoxicillin".into()),
                mapped_class: Some("penicillin".into()),
                outcome: PharmacyOutcome::VerificationPending,
                fact_id: Some(pj.fact_id.clone()),
                fact_version: Some(pj.fact_version),
                fact_digest: Some(pj.approved_payload_sha256.clone()),
                fact_verification: Some("pending_update".into()),
                opaque_receipt: None,
                reference_citation: "DailyMed / CDC (RULE-BETA-LACTAM-V1)".into(),
                explanation: "Update pending: a clinician approved withdrawing the earlier reaction report, and the update is still being verified in shared care. The earlier report is blocked immediately; do not rely on prior alerts or assume medication safety.".into(),
                human_review_required: true,
                prescribing_or_clearance_issued: false,
            })
        } else {
            latest_decision.as_ref().and_then(|d| {
                serde_json::from_value::<MedicationRuleEvaluation>(d.receipt_json.clone()).ok()
            })
        };
        let trace_ref = if pending_job.is_some() {
            Some("update-pending".to_string())
        } else {
            latest_decision
                .as_ref()
                .and_then(|d| d.meko_trace_ref.clone())
        };

        Ok(PharmacyWorkspaceView {
            patient_id: patient_id.to_string(),
            patient_name: "Priya Sharma".to_string(),
            synthetic_banner: "Synthetic data · For demonstration only.".to_string(),
            mode: self.mode,
            proposed_order,
            latest_evaluation: latest_eval,
            latest_decision,
            update_pending: pending_job.is_some(),
            pending_publication_id: pending_job.map(|j| j.publication_id),
            meko_trace_ref: trace_ref,
            recent_decisions: scoped_decisions,
        })
    }

    /// Fresh pharmacy session reconciliation (G14, G08, C05, L07, L08).
    /// Always creates a brand-new Meko conversation ID, blocks v1 immediately while any withdrawal
    /// is pending verification, verifies collective membership + active DB index, and commits
    /// atomically with dependency links and in-flight staleness protection.
    pub async fn reconcile_fresh_session(
        &self,
        principal: &AuthenticatedPrincipal,
        patient_id: &str,
    ) -> Result<(MedicationRuleEvaluation, String), GatewayError> {
        self.require_pharmacy_assignment(principal, patient_id, "pharmacy_reconcile")
            .await?;
        pharmacy_reconcile_impl(
            &self.db,
            &self.meko,
            self.mode,
            principal,
            patient_id,
            self.pre_commit_hook.as_ref(),
        )
        .await
    }

    pub async fn replay_decision(
        &self,
        principal: &AuthenticatedPrincipal,
        patient_id: &str,
        decision_id: Uuid,
    ) -> Result<HistoricalReplayView, GatewayError> {
        replay_decision_impl(&self.db, principal, patient_id, decision_id).await
    }

    /// G07: Pharmacy requesting raw clinical source behind an approved fact is always denied.
    pub async fn deny_raw_clinical_source(
        &self,
        principal: &AuthenticatedPrincipal,
        patient_id: &str,
    ) -> Result<PolicyDenialReceipt, GatewayError> {
        self.require_pharmacy_assignment(principal, patient_id, "check_pharmacy_scope")
            .await?;
        let denial_id = self
            .db
            .record_audit(AuditEventInsert {
                run_id: None,
                session_id: Some(principal.session_id),
                actor_principal_id: principal.principal_id.clone(),
                actor_role: principal.role.as_str().to_string(),
                agent_name: "gateway_policy".to_string(),
                action: "request_clinical_source_note".to_string(),
                patient_id: patient_id.to_string(),
                pack_domain: Some("clinical".to_string()),
                purpose: "access_control".to_string(),
                result: "denied".to_string(),
                evidence_refs_json: serde_json::json!([]),
                sanitized_summary: "Denied pharmacy request for raw clinical note.".to_string(),
                provider_request_id: None,
                meko_conversation_id: None,
                latency_ms: Some(0),
                input_tokens: None,
                output_tokens: None,
            })
            .await?;

        Ok(PolicyDenialReceipt {
            denial_id,
            patient_id: patient_id.to_string(),
            actor_role: principal.role,
            requested_action: "read_clinical_source_note".to_string(),
            reason: "Pharmacy role may inspect only approved shared-care facts and opaque receipts. Raw clinical notes remain restricted to assigned clinical staff.".to_string(),
            enforcement_layer: "application_gateway_solo_policy".to_string(),

            timestamp: Utc::now(),
        })
    }
}

/// Billing-only scoped gateway.
/// Structurally CANNOT read clinical notes, shared-care facts, or clinical artifacts.
#[derive(Clone)]
pub struct BillingGateway {
    db: DbRepo,
}

impl BillingGateway {
    pub fn new(db: DbRepo) -> Self {
        Self { db }
    }

    pub async fn read_claim_status(
        &self,
        principal: &AuthenticatedPrincipal,
        patient_id: &str,
    ) -> Result<BillingClaim, GatewayError> {
        if principal.role != Role::Billing {
            return Err(GatewayError::Forbidden("billing role required".to_string()));
        }
        let assigned = self
            .db
            .verify_assignment(&principal.principal_id, Role::Billing, patient_id)
            .await?;
        if !assigned {
            return Err(GatewayError::Forbidden(
                "billing user is not assigned to this patient".to_string(),
            ));
        }

        let claim = self
            .db
            .get_billing_claim(patient_id, Role::Billing)
            .await?
            .ok_or_else(|| GatewayError::Validation("claim not found".into()))?;

        // Record an independent, genuine Billing decision if not already recorded for this claim,
        // with zero dependencies on clinical facts so it survives clinical corrections unchanged.
        let existing_billing = self.db.list_decisions(patient_id, Role::Billing).await?;
        let has_current_claim_decision = existing_billing.iter().any(|d| {
            d.role == "billing"
                && d.status == "current"
                && d.order_id.as_deref() == Some(claim.claim_id.as_str())
        });
        let run_id = if !has_current_claim_decision {
            let rid = self
                .db
                .create_workflow_run(
                    patient_id,
                    &principal.principal_id,
                    Role::Billing,
                    RuntimeMode::Fixture,
                    "billing_claim_lookup",
                    None,
                )
                .await?;
            let decision = DecisionRecord {
                decision_id: Uuid::new_v4(),
                patient_id: patient_id.to_string(),
                run_id: Some(rid),
                role: "billing".to_string(),
                order_id: Some(claim.claim_id.clone()),
                rule_id: "BILLING-CLAIM-STATUS-V1".to_string(),
                rule_version: "1.0".to_string(),
                outcome: claim.claim_status.to_lowercase(),
                fact_id: None,
                fact_version: None,
                fact_digest: None,
                receipt_json: serde_json::to_value(&claim)
                    .map_err(|e| GatewayError::Internal(e.to_string()))?,
                status: "current".to_string(),
                meko_trace_ref: None,
                artifact_sha256: None,
                created_at: Utc::now(),
                mode: "fixture".to_string(),
                publication_id: None,
                evidence_snapshot_json: serde_json::json!({
                    "claim_id": claim.claim_id,
                    "claim_status": claim.claim_status,
                    "encounter_date": claim.encounter_date,
                    "missing_admin_fields": claim.missing_admin_fields,
                    "independent_of_clinical_records": true
                }),
                outdated_at: None,
                outdated_reason: None,
                outdated_by_fact_id: None,
                outdated_by_fact_version: None,
                superseded_by_decision_id: None,
                artifact_filename: None,
                artifact_content_hash: None,
            };
            self.db.insert_decision(&decision).await?;
            Some(rid)
        } else {
            None
        };

        self.db
            .record_audit(AuditEventInsert {
                run_id,
                session_id: Some(principal.session_id),
                actor_principal_id: principal.principal_id.clone(),
                actor_role: "billing".to_string(),
                agent_name: "billing_agent".to_string(),
                action: "read_claim_status".to_string(),
                patient_id: patient_id.to_string(),
                pack_domain: Some("billing".to_string()),
                purpose: "claim_status_check".to_string(),
                result: "allowed".to_string(),
                evidence_refs_json: serde_json::json!({"claim_id": claim.claim_id}),
                sanitized_summary: format!(
                    "Authorized billing lookup returned administrative status {} for {}.",
                    claim.claim_status, claim.claim_id
                ),
                provider_request_id: None,
                meko_conversation_id: None,
                latency_ms: Some(1),
                input_tokens: None,
                output_tokens: None,
            })
            .await?;

        Ok(claim)
    }

    pub async fn load_workspace(
        &self,
        principal: &AuthenticatedPrincipal,
        patient_id: &str,
    ) -> Result<BillingWorkspaceView, GatewayError> {
        let claim = self.read_claim_status(principal, patient_id).await?;
        let decisions = self.db.list_decisions(patient_id, Role::Billing).await?;
        let latest_decision = decisions.into_iter().find(|d| {
            d.role == "billing" && d.order_id.as_deref() == Some(claim.claim_id.as_str())
        });
        Ok(BillingWorkspaceView {
            patient_id: patient_id.to_string(),
            patient_name: "Priya Sharma".to_string(),
            claim,
            latest_decision,
            unaffected_by_clinical_correction: true,
        })
    }

    pub async fn replay_decision(
        &self,
        principal: &AuthenticatedPrincipal,
        patient_id: &str,
        decision_id: Uuid,
    ) -> Result<HistoricalReplayView, GatewayError> {
        replay_decision_impl(&self.db, principal, patient_id, decision_id).await
    }

    /// G02 / G03 / G04 / G11 / G16: Denies unauthorized clinical access BEFORE any clinical fetch.
    pub async fn deny_clinical_access(
        &self,
        principal: &AuthenticatedPrincipal,
        patient_id: &str,
        requested_action: &str,
    ) -> Result<PolicyDenialReceipt, GatewayError> {
        if principal.role != Role::Billing
            || !self
                .db
                .verify_assignment(&principal.principal_id, Role::Billing, patient_id)
                .await?
        {
            return Err(GatewayError::Forbidden("Access denied".into()));
        }
        let denial_id = self
            .db
            .record_audit(AuditEventInsert {
                run_id: None,
                session_id: Some(principal.session_id),
                actor_principal_id: principal.principal_id.clone(),
                actor_role: principal.role.as_str().to_string(),
                agent_name: "gateway_policy".to_string(),
                action: requested_action.to_string(),
                patient_id: patient_id.to_string(),
                pack_domain: Some("clinical".to_string()),
                purpose: "access_control".to_string(),
                result: "denied".to_string(),
                evidence_refs_json: serde_json::json!([]),
                sanitized_summary: format!(
                    "Denied billing request '{}' before any clinical SQL or Meko retrieval.",
                    requested_action
                ),
                provider_request_id: None,
                meko_conversation_id: None,
                latency_ms: Some(0),
                input_tokens: None,
                output_tokens: None,
            })
            .await?;

        Ok(PolicyDenialReceipt {
            denial_id,
            patient_id: patient_id.to_string(),
            actor_role: principal.role,
            requested_action: requested_action.to_string(),
            reason: "Access denied by ChartLock gateway policy: billing role has zero clinical or shared-care privileges. Request was blocked before any clinical retrieval.".to_string(),
            enforcement_layer: "application_gateway_solo_policy".to_string(),

            timestamp: Utc::now(),
        })
    }
}

/// Publisher-only gateway used EXCLUSIVELY by the separate `chartlock-publisher` binary.
#[derive(Clone)]
pub struct PublisherGateway {
    db: DbRepo,
    meko: Arc<dyn MekoAdapter>,
    mode: RuntimeMode,
}

impl PublisherGateway {
    pub fn new(db: DbRepo, meko: Arc<dyn MekoAdapter>, mode: RuntimeMode) -> Self {
        Self { db, meko, mode }
    }

    pub async fn process_next_outbox_job(&self) -> Result<Option<OutboxJob>, GatewayError> {
        let Some((_guard, job)) = self.db.take_publication(self.mode).await? else {
            return Ok(None);
        };
        let result = self.deliver(&job).await;
        if let Err(e) = result {
            let stop =
                job.attempt_count >= job.max_attempts || matches!(e, GatewayError::Validation(_));
            self.db
                .mark_outbox_state(
                    job.outbox_id,
                    &job.patient_id,
                    &job.fact_id,
                    job.fact_version,
                    if stop {
                        "failed_review_required"
                    } else {
                        "ambiguous_reconciling"
                    },
                    if stop {
                        "verification_failed"
                    } else {
                        "ambiguous_reconciling"
                    },
                    "Publication could not be verified",
                )
                .await?;
            self.db
                .publication_audit(
                    &job,
                    if stop {
                        "failed_review_required"
                    } else {
                        "ambiguous_reconciling"
                    },
                )
                .await?;
            return Err(e);
        }
        Ok(self
            .db
            .get_outbox_by_fact(&job.fact_id, job.fact_version)
            .await?)
    }

    async fn deliver(&self, job: &OutboxJob) -> Result<(), GatewayError> {
        let invalid = || GatewayError::Validation("Invalid approved publication".into());
        let pending = || GatewayError::SourceUnavailable("Publication verification pending".into());
        let payload: ShareableFactPayload =
            serde_json::from_value(job.approved_payload_json.clone()).map_err(|_| invalid())?;
        let canonical = payload.canonical_json().map_err(|_| invalid())?;
        let digest = sha256_hex(canonical.as_bytes());
        if canonical.contains(SYNTHETIC_PRIVATE_MARKER_P101)
            || payload.patient_id != job.patient_id
            || payload.fact_id != job.fact_id
            || payload.version != job.fact_version
            || digest != job.approved_payload_sha256
        {
            return Err(invalid());
        }
        let shared_pack = self
            .db
            .resolve_pack_uuid(&job.patient_id, PackDomain::SharedCare, self.mode)
            .await?;
        if job.verified_destination.as_ref() != Some(&shared_pack) {
            return Err(invalid());
        }
        self.db.publication_audit(job, "intent").await?;
        // 2. Create or reuse sanitized conversation in p101-shared-care
        let conv_id = match &job.meko_conversation_id {
            Some(existing) => existing.clone(),
            None => {
                let id = self
                    .meko
                    .create_conversation(
                        &shared_pack,
                        "chartlock_publisher",
                        &job.publication_id,
                        &format!("Approved shared fact {} v{}", job.fact_id, job.fact_version),
                    )
                    .await
                    .map_err(|e| GatewayError::SourceUnavailable(e.to_string()))?;
                self.db
                    .save_outbox_progress(job.outbox_id, Some(&id), None)
                    .await?;
                id
            }
        };

        let matches = |m: &MemoryItem| {
            m.datapack_id == shared_pack
                && m.text == canonical
                && !m.memory_id.is_empty()
                && metadata_matches(m, &job.publication_id, &payload, &digest)
        };
        let belongs = |m: &&MemoryItem| m.metadata["publication_id"] == job.publication_id;
        let start = Instant::now();
        let collective = self
            .meko
            .memory_get_all_paginated(&shared_pack, &conv_id, true)
            .await
            .map_err(provider_failure)?;
        let private = self
            .meko
            .memory_get_all_paginated(&shared_pack, &conv_id, false)
            .await
            .map_err(provider_failure)?;
        let mut candidates = collective.iter().chain(&private).filter(belongs);
        let found = candidates.next();
        if let Some(m) = found
            && (!matches(m)
                || candidates.any(|other| other.memory_id != m.memory_id || !matches(other))
                || job
                    .remote_memory_id
                    .as_ref()
                    .is_some_and(|id| id != &m.memory_id))
        {
            return Err(pending());
        }
        let remote_memory_id = if let Some(m) = found {
            m.memory_id.clone()
        } else if let Some(id) = &job.remote_memory_id {
            id.clone()
        } else {
            // Intent is durable before the network call. Even an empty
            // eventually consistent list cannot authorize a second add.
            if job.delivery_started {
                return Err(pending());
            }
            self.db.record_add_intent(job.outbox_id).await?;
            self.meko.memory_add(&shared_pack,&conv_id,"chartlock_publisher",&canonical,
                   serde_json::json!({"publication_id":job.publication_id,"patient_id":job.patient_id,"version":job.fact_version,"fact_id":job.fact_id,"digest":digest}))
                   .await.map_err(provider_failure)?
        };
        if remote_memory_id.is_empty() {
            return Err(pending());
        }
        self.db
            .save_outbox_progress(job.outbox_id, Some(&conv_id), Some(&remote_memory_id))
            .await?;
        let exact = |m: &MemoryItem| matches(m) && m.memory_id == remote_memory_id;
        let stored = self
            .meko
            .memory_get_by_id(&shared_pack, &conv_id, &remote_memory_id)
            .await
            .map_err(provider_failure)?
            .ok_or_else(pending)?;
        if !exact(&stored) {
            return Err(pending());
        }
        if !collective.iter().any(|m| m.promoted && exact(m)) {
            let res = self
                .meko
                .memory_promote(&shared_pack, &conv_id, vec![remote_memory_id.clone()])
                .await
                .map_err(provider_failure)?;
            if res
                .inserted
                .iter()
                .chain(&res.updated)
                .chain(&res.skipped)
                .ne([&remote_memory_id])
            {
                return Err(pending());
            }
        }
        let add_to_promote_ms = start.elapsed().as_millis() as i64;
        let visible = Instant::now();
        let list = self
            .meko
            .memory_get_all_paginated(&shared_pack, &conv_id, true)
            .await
            .map_err(provider_failure)?;
        let mut records = list.iter().filter(belongs);
        if !records.next().is_some_and(|m| m.promoted && exact(m)) || records.next().is_some() {
            return Err(pending());
        }
        let promote_to_visible_ms = visible.elapsed().as_millis() as i64;
        self.db
            .mark_outbox_verified(
                job.outbox_id,
                &job.patient_id,
                &job.fact_id,
                job.fact_version,
                &conv_id,
                &remote_memory_id,
                add_to_promote_ms,
                promote_to_visible_ms,
            )
            .await?;

        self.db
            .record_audit(AuditEventInsert {
                run_id: job.verified_run,
                session_id: None,
                actor_principal_id: "chartlock_publisher".to_string(),
                actor_role: "publisher".to_string(),
                agent_name: "publisher_worker".to_string(),
                action: "publish_and_verify_shared_fact".to_string(),
                patient_id: job.patient_id.clone(),
                pack_domain: Some("shared_care".to_string()),
                purpose: "shared_care_publication".to_string(),
                result: "published_verified".to_string(),
                evidence_refs_json: serde_json::json!({
                    "publication_id": job.publication_id,
                    "fact_id": job.fact_id,
                    "fact_version": job.fact_version,
                    "remote_memory_id": remote_memory_id,
                    "add_to_promote_ms": add_to_promote_ms,
                    "promote_to_visible_ms": promote_to_visible_ms
                }),
                sanitized_summary: format!(
                    "Published and verified {} v{} in shared-care collective memory.",
                    job.fact_id, job.fact_version
                ),
                provider_request_id: None,
                meko_conversation_id: Some(conv_id),
                latency_ms: Some(add_to_promote_ms + promote_to_visible_ms),
                input_tokens: None,
                output_tokens: None,
            })
            .await?;

        Ok(())
    }
}

pub(crate) fn provider_failure(_: MekoError) -> GatewayError {
    GatewayError::SourceUnavailable("Provider verification unavailable".into())
}
pub(crate) fn metadata_matches(
    m: &MemoryItem,
    publication: &str,
    payload: &ShareableFactPayload,
    digest: &str,
) -> bool {
    let meta = &m.metadata;
    meta["publication_id"] == publication
        && meta["digest"] == digest
        && meta["version"] == payload.version
        && meta["patient_id"] == payload.patient_id
        && meta["fact_id"] == payload.fact_id
}
