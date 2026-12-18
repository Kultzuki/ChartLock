pub mod assistant;
pub mod phase2;
pub mod phase3;
pub use phase2::*;
pub use phase3::*;

use chartlock_core::{
    AuthenticatedPrincipal, BillingClaim, ClinicalDocument, FactLifecycleState, HandoffCitation,
    MedicationRuleEvaluation, PackDomain, PharmacyOutcome, ProposedMedicationOrder, Role,
    RuntimeMode, ShareableFactPayload, contains_private_clinical_marker, patient_fact_id,
    patient_receipt_prefix, sha256_hex, validate_clinical_extraction,
};
use chartlock_db::{
    AuditEventInsert, DbError, DbRepo, DecisionRecord, FactVersionRecord, OutboxJob,
    build_decision_integrity,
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
            DbError::WithdrawnEvidence(m) => GatewayError::Validation(m),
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
    pub supports_addendum: bool,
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
    pub dob: String,
    pub mrn: String,
    pub synthetic_banner: String,
    pub mode: RuntimeMode,
    pub proposed_order: Option<ProposedMedicationOrder>,
    pub latest_evaluation: Option<MedicationRuleEvaluation>,
    pub latest_decision: Option<DecisionRecord>,
    pub current_decision: Option<DecisionRecord>,
    pub latest_outdated_decision: Option<DecisionRecord>,
    pub recheck_required: bool,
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
                .verify_active_session_and_assignment(principal, patient_id)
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
            let withdrawn_block = if !fact.is_withdrawal {
                self.db
                    .is_source_evidence_withdrawn(
                        patient_id,
                        &fact.fact_id,
                        &fact.substance,
                        &fact.source_doc_id,
                        fact.source_doc_version,
                        &fact.source_doc_sha256,
                    )
                    .await?
                    .is_some()
                    || self
                        .db
                        .has_pending_withdrawal(patient_id, self.mode)
                        .await?
                        .is_some()
            } else {
                false
            };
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
                || withdrawn_block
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

        // Exact scoped server-verified queries independent of recent_decisions pagination (LIMIT 25)
        let (current_pharmacy_decision, current_handoff) =
            if let (Some((af, ao)), Some(order)) = (&active_published, &proposed_order) {
                let pharm = self
                    .db
                    .find_current_decision_for_fact(
                        patient_id,
                        Role::Clinical,
                        "pharmacy",
                        None,
                        self.mode,
                        &order.order_id,
                        &af.fact_id,
                        af.version,
                        &af.approved_payload_sha256,
                        &ao.publication_id,
                    )
                    .await?;
                let handoff = self
                    .db
                    .find_current_decision_for_fact(
                        patient_id,
                        Role::Clinical,
                        "clinical",
                        Some("handoff_prepared"),
                        self.mode,
                        &order.order_id,
                        &af.fact_id,
                        af.version,
                        &af.approved_payload_sha256,
                        &ao.publication_id,
                    )
                    .await?;
                (pharm, handoff)
            } else {
                (None, None)
            };

        let original_fact = fact_versions.iter().find(|f| {
            !f.is_withdrawal && matches!(f.status.as_str(), "published_verified" | "superseded")
        });
        let dependent_on_original = if let Some(orig) = original_fact {
            self.db
                .find_decisions_dependent_on_fact(
                    patient_id,
                    Role::Clinical,
                    self.mode,
                    &orig.fact_id,
                    orig.version,
                )
                .await?
        } else {
            Vec::new()
        };

        let correction_fact = fact_versions.iter().find(|f| f.is_withdrawal);
        let (current_pharmacy_after_withdrawal, revised_handoff) =
            if let (Some(cf), Some(order)) = (correction_fact, &proposed_order) {
                if cf.status == "published_verified" {
                    if let Some(co) = self.db.get_outbox_by_fact(&cf.fact_id, cf.version).await? {
                        let post_pharm = self
                            .db
                            .find_current_decision_for_fact(
                                patient_id,
                                Role::Clinical,
                                "pharmacy",
                                None,
                                self.mode,
                                &order.order_id,
                                &cf.fact_id,
                                cf.version,
                                &cf.approved_payload_sha256,
                                &co.publication_id,
                            )
                            .await?;
                        let post_handoff = self
                            .db
                            .find_current_decision_for_fact(
                                patient_id,
                                Role::Clinical,
                                "clinical",
                                Some("handoff_prepared"),
                                self.mode,
                                &order.order_id,
                                &cf.fact_id,
                                cf.version,
                                &cf.approved_payload_sha256,
                                &co.publication_id,
                            )
                            .await?;
                        (post_pharm, post_handoff)
                    } else {
                        (None, None)
                    }
                } else {
                    (None, None)
                }
            } else {
                (None, None)
            };

        let profile = self
            .db
            .get_patient_profile(patient_id)
            .await?
            .ok_or_else(|| GatewayError::Forbidden("Access denied".into()))?;
        let addendum_loaded = documents.iter().any(|d| d.doc_type == "signed_addendum");
        let what_changed = build_what_changed_summary(WhatChangedEvidence {
            documents: &documents,
            fact_versions: &fact_versions,
            dependent_on_original: &dependent_on_original,
            current_pharmacy_after_withdrawal: current_pharmacy_after_withdrawal.as_ref(),
            revised_handoff: revised_handoff.as_ref(),
            drug_name: proposed_order
                .as_ref()
                .map(|o| o.drug_name.as_str())
                .unwrap_or("the proposed medication"),
            mode: self.mode,
        });

        Ok(ClinicalWorkspaceView {
            patient_id: profile.patient_id,
            patient_name: profile.full_name,
            dob: profile.dob.format("%Y-%m-%d").to_string(),
            mrn: profile.mrn,
            synthetic_banner: profile.synthetic_banner,
            supports_addendum: profile.supports_addendum,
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

        if extraction.provider == "nebius" || extraction.provider == "gemini" {
            let _ = self
                .db
                .record_quota_usage(
                    &extraction.provider,
                    "extract_clinical_discrepancy",
                    None,
                    "ok",
                    extraction.input_tokens,
                    extraction.output_tokens,
                    extraction.latency_ms,
                )
                .await;
        }

        let fact_id = patient_fact_id(patient_id);
        let receipt = format!("{}-01", patient_receipt_prefix(patient_id));
        let candidate_subject = extraction.candidate.subject.clone();
        let validated = match validate_clinical_extraction(
            patient_id,
            &docs,
            extraction.candidate,
            &fact_id,
            1,
            &receipt,
        ) {
            Ok(v) => v,
            Err(chartlock_core::ValidationError::EvidenceBackedNoPatientAssertion {
                reason,
                doc_id,
                offset_start,
                offset_end,
                ..
            }) => {
                let (summary, user_msg, reason_code) = match reason {
                    chartlock_core::NoPatientAssertionReason::FamilyHistoryOnly => (
                        "No personal reaction documented (family history only); zero shared-care draft created.",
                        "No personal reaction found: the note records family history only, which cannot become a patient-attributed allergy report.",
                        "family_history_only",
                    ),
                    chartlock_core::NoPatientAssertionReason::ExplicitDenial => (
                        "Explicit patient denial recorded; zero shared-care draft created.",
                        "No personal reaction found: the note preserves an explicit denial without asserting universal medication safety.",
                        "explicit_denial",
                    ),
                };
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
                        result: "no_patient_assertion".to_string(),
                        evidence_refs_json: serde_json::json!({
                            "subject": candidate_subject,
                            "reason": reason_code,
                            "verified_doc_id": doc_id,
                            "offset_start": offset_start,
                            "offset_end": offset_end,
                            "shared_proposal_created": false
                        }),
                        sanitized_summary: summary.to_string(),
                        provider_request_id: None,
                        meko_conversation_id: None,
                        latency_ms: Some(extraction.latency_ms),
                        input_tokens: Some(extraction.input_tokens),
                        output_tokens: Some(extraction.output_tokens),
                    })
                    .await?;
                return Err(GatewayError::Validation(user_msg.into()));
            }
            Err(err) => {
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
                        result: "rejected".to_string(),
                        evidence_refs_json: serde_json::json!({
                            "validation_error": format!("{err:?}"),
                            "shared_proposal_created": false
                        }),
                        sanitized_summary:
                            "Rejected unsupported or invalid model extraction output before draft creation."
                                .to_string(),
                        provider_request_id: None,
                        meko_conversation_id: None,
                        latency_ms: Some(extraction.latency_ms),
                        input_tokens: Some(extraction.input_tokens),
                        output_tokens: Some(extraction.output_tokens),
                    })
                    .await?;
                return Err(GatewayError::Validation(
                    "Unsupported clinical evidence".into(),
                ));
            }
        };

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

        let proposal_audit = AuditEventInsert {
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
                "Extracted and independently validated discrepancy candidate {} v{{version}} via {} ({}).",
                record.fact_id, record.extraction_provider, record.extraction_model
            ),
            provider_request_id: None,
            meko_conversation_id: None,
            latency_ms: Some(extraction.latency_ms),
            input_tokens: Some(extraction.input_tokens),
            output_tokens: Some(extraction.output_tokens),
        };

        let record = match self
            .db
            .save_proposal_with_audit(record, proposal_audit)
            .await
        {
            Ok(saved) => saved,
            Err(DbError::WithdrawnEvidence(msg)) => {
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
                        result: "blocked_withdrawn_evidence".to_string(),
                        evidence_refs_json: serde_json::json!({
                            "source_doc_id": validated.candidate.later_doc_id,
                            "source_doc_version": validated.candidate.later_doc_version
                        }),
                        sanitized_summary:
                            "Blocked reassertion of previously withdrawn reaction from unchanged source evidence."
                                .to_string(),
                        provider_request_id: None,
                        meko_conversation_id: None,
                        latency_ms: Some(extraction.latency_ms),
                        input_tokens: Some(extraction.input_tokens),
                        output_tokens: Some(extraction.output_tokens),
                    })
                    .await?;
                return Err(GatewayError::Validation(msg));
            }
            Err(other) => return Err(GatewayError::from(other)),
        };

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
        let res = match self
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
            .await
        {
            Ok(ok) => ok,
            Err(DbError::WithdrawnEvidence(msg)) => {
                self.db
                    .record_audit(AuditEventInsert {
                        run_id: None,
                        session_id: Some(principal.session_id),
                        actor_principal_id: principal.principal_id.clone(),
                        actor_role: "clinical".to_string(),
                        agent_name: "human_reviewer".to_string(),
                        action: "disclosure_blocked_withdrawn".to_string(),
                        patient_id: patient_id.to_string(),
                        pack_domain: Some("shared_care".to_string()),
                        purpose: "disclosure_review".to_string(),
                        result: "rejected_withdrawn_evidence".to_string(),
                        evidence_refs_json: serde_json::json!({
                            "fact_id": fact_id,
                            "fact_version": fact_version
                        }),
                        sanitized_summary:
                            "Rejected approval of reaction draft backed only by previously withdrawn source evidence."
                                .to_string(),
                        provider_request_id: None,
                        meko_conversation_id: None,
                        latency_ms: None,
                        input_tokens: None,
                        output_tokens: None,
                    })
                    .await?;
                return Err(GatewayError::StaleSource(msg));
            }
            Err(other) => return Err(GatewayError::from(other)),
        };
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

    pub async fn download_artifact(
        &self,
        principal: &AuthenticatedPrincipal,
        patient_id: &str,
        decision_id: Uuid,
    ) -> Result<VerifiedArtifactDownload, GatewayError> {
        download_clinical_artifact_impl(&self.db, principal, patient_id, decision_id).await
    }

    pub async fn handle_delegated_record_request(
        &self,
        original_caller: &AuthenticatedPrincipal,
        patient_id: &str,
    ) -> Result<DelegatedRecordResult, GatewayError> {
        handle_delegated_clinical_request_impl(&self.db, original_caller, patient_id).await
    }

    pub async fn decision_timeline(
        &self,
        principal: &AuthenticatedPrincipal,
        patient_id: &str,
    ) -> Result<DecisionTimelineView, GatewayError> {
        build_decision_timeline_impl(&self.db, principal, patient_id, self.mode).await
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
                .verify_active_session_and_assignment(principal, patient_id)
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

        // Exact scoped queries independent of recent_decisions pagination (LIMIT 25)
        let current_decision = if pending_job.is_some() {
            None
        } else {
            self.db
                .find_latest_decision_for_role(
                    patient_id,
                    Role::Pharmacy,
                    "pharmacy",
                    self.mode,
                    Some("current"),
                )
                .await?
        };
        let active = self
            .db
            .get_active_published_fact(patient_id, self.mode, "pharmacy")
            .await?;
        let needs_check = active.as_ref().is_some_and(|(fact, job)| {
            current_decision.as_ref().is_none_or(|d| {
                d.fact_version != Some(fact.version)
                    || d.fact_id.as_ref() != Some(&fact.fact_id)
                    || d.fact_digest.as_ref() != Some(&job.approved_payload_sha256)
            })
        });
        let current_decision = current_decision.filter(|_| !needs_check);
        let latest_outdated_decision = self
            .db
            .find_latest_decision_for_role(
                patient_id,
                Role::Pharmacy,
                "pharmacy",
                self.mode,
                Some("outdated"),
            )
            .await?;

        // Strictly separate active evaluation data from historical/outdated decisions.
        // In the gap after verified withdrawal and before a fresh check, current_decision is None
        // and recheck_required is true — never present an outdated alert as latest_evaluation.
        let recheck_required = pending_job.is_none()
            && current_decision.is_none()
            && (needs_check || latest_outdated_decision.is_some());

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
            current_decision.as_ref().and_then(|d| {
                serde_json::from_value::<MedicationRuleEvaluation>(d.receipt_json.clone()).ok()
            })
        };
        let trace_ref = if pending_job.is_some() {
            Some("update-pending".to_string())
        } else {
            current_decision
                .as_ref()
                .and_then(|d| d.meko_trace_ref.clone())
        };
        let latest_decision = current_decision
            .clone()
            .or_else(|| latest_outdated_decision.clone());

        let profile = self
            .db
            .get_patient_profile(patient_id)
            .await?
            .ok_or_else(|| GatewayError::Forbidden("Access denied".into()))?;
        Ok(PharmacyWorkspaceView {
            patient_id: profile.patient_id,
            patient_name: profile.full_name,
            dob: profile.dob.format("%Y-%m-%d").to_string(),
            mrn: profile.mrn,
            synthetic_banner: profile.synthetic_banner,
            mode: self.mode,
            proposed_order,
            latest_evaluation: latest_eval,
            latest_decision,
            current_decision,
            latest_outdated_decision,
            recheck_required,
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

    pub async fn decision_timeline(
        &self,
        principal: &AuthenticatedPrincipal,
        patient_id: &str,
    ) -> Result<DecisionTimelineView, GatewayError> {
        build_decision_timeline_impl(&self.db, principal, patient_id, self.mode).await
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
    mode: RuntimeMode,
}

impl BillingGateway {
    pub fn new(db: DbRepo) -> Self {
        Self {
            db,
            mode: RuntimeMode::Fixture,
        }
    }

    pub fn with_mode(db: DbRepo, mode: RuntimeMode) -> Self {
        Self { db, mode }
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

        // Exact scoped query independent of recent activity pagination (LIMIT 25).
        // Record an independent, genuine Billing decision + immutable integrity seal + audit atomically
        // if not already recorded for this claim, with zero dependencies on clinical facts.
        let existing_decision = self
            .db
            .find_current_billing_decision(patient_id, &claim.claim_id, self.mode)
            .await?;
        if let Some(existing) = existing_decision {
            self.db
                .record_audit(AuditEventInsert {
                    run_id: None,
                    session_id: Some(principal.session_id),
                    actor_principal_id: principal.principal_id.clone(),
                    actor_role: "billing".to_string(),
                    agent_name: "billing_agent".to_string(),
                    action: "read_claim_status".to_string(),
                    patient_id: patient_id.to_string(),
                    pack_domain: Some("billing".to_string()),
                    purpose: "claim_status_check".to_string(),
                    result: "allowed".to_string(),
                    evidence_refs_json: serde_json::json!({
                        "claim_id": claim.claim_id,
                        "decision_id": existing.decision_id
                    }),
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
        } else {
            let rid = self
                .db
                .create_workflow_run(
                    patient_id,
                    &principal.principal_id,
                    Role::Billing,
                    self.mode,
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
                mode: self.mode.as_str().to_string(),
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
            let integrity = build_decision_integrity(&decision, &[], None, None)?;
            let audit = AuditEventInsert {
                run_id: Some(rid),
                session_id: Some(principal.session_id),
                actor_principal_id: principal.principal_id.clone(),
                actor_role: "billing".to_string(),
                agent_name: "billing_agent".to_string(),
                action: "read_claim_status".to_string(),
                patient_id: patient_id.to_string(),
                pack_domain: Some("billing".to_string()),
                purpose: "claim_status_check".to_string(),
                result: "allowed".to_string(),
                evidence_refs_json: serde_json::json!({
                    "claim_id": claim.claim_id,
                    "decision_id": decision.decision_id,
                    "integrity_seal_sha256": integrity.seal_sha256
                }),
                sanitized_summary: format!(
                    "Authorized billing lookup returned administrative status {} for {}.",
                    claim.claim_status, claim.claim_id
                ),
                provider_request_id: None,
                meko_conversation_id: None,
                latency_ms: Some(1),
                input_tokens: None,
                output_tokens: None,
            };
            self.db
                .insert_billing_decision_with_audit(&decision, &integrity, &audit)
                .await?;
        }

        Ok(claim)
    }

    /// Strictly read-only Billing claim preview for privileged comparison and dry inspections.
    /// Enforces role + active session + assignment and reads the scoped `billing_claims` row,
    /// while leaving `workflow_runs`, `decisions`, `decision_dependencies`, `decision_integrity`,
    /// and `read_claim_status` lookup counts completely untouched.
    pub async fn preview_claim_status(
        &self,
        principal: &AuthenticatedPrincipal,
        patient_id: &str,
    ) -> Result<BillingPreview, GatewayError> {
        if principal.role != Role::Billing {
            self.db
                .access_event(principal, patient_id, "preview_claim_status", false)
                .await?;
            return Err(GatewayError::Forbidden("billing role required".to_string()));
        }
        let active_assigned = self
            .db
            .verify_active_session_and_assignment(principal, patient_id)
            .await?;
        if !active_assigned {
            self.db
                .access_event(principal, patient_id, "preview_claim_status", false)
                .await?;
            return Err(GatewayError::Forbidden(
                "billing user is not assigned to this patient".to_string(),
            ));
        }

        let claim = self
            .db
            .get_billing_claim(patient_id, Role::Billing)
            .await?
            .ok_or_else(|| GatewayError::Validation("claim not found".into()))?;

        let existing_decision = self
            .db
            .find_current_billing_decision(patient_id, &claim.claim_id, self.mode)
            .await?;
        let (dependency_count, observed_lookup_count) = match &existing_decision {
            Some(d) => (
                self.db.count_decision_dependencies(d.decision_id).await?,
                self.db
                    .count_billing_decision_lookups(patient_id, d.decision_id)
                    .await?,
            ),
            None => (0, 0),
        };

        self.db
            .record_audit(AuditEventInsert {
                run_id: None,
                session_id: Some(principal.session_id),
                actor_principal_id: principal.principal_id.clone(),
                actor_role: "billing".to_string(),
                agent_name: "billing_agent".to_string(),
                action: "preview_claim_status".to_string(),
                patient_id: patient_id.to_string(),
                pack_domain: Some("billing".to_string()),
                purpose: "claim_status_check".to_string(),
                result: "allowed".to_string(),
                evidence_refs_json: serde_json::json!({
                    "claim_id": claim.claim_id,
                    "read_only_preview": true
                }),
                sanitized_summary: format!(
                    "Read-only billing preview returned administrative status {} for {}.",
                    claim.claim_status, claim.claim_id
                ),
                provider_request_id: None,
                meko_conversation_id: None,
                latency_ms: Some(1),
                input_tokens: None,
                output_tokens: None,
            })
            .await?;

        Ok(BillingPreview {
            claim,
            existing_decision,
            dependency_count,
            observed_lookup_count,
        })
    }

    pub async fn load_workspace(
        &self,
        principal: &AuthenticatedPrincipal,
        patient_id: &str,
    ) -> Result<BillingWorkspaceView, GatewayError> {
        let claim = self.read_claim_status(principal, patient_id).await?;
        let latest_decision = self
            .db
            .find_current_billing_decision(patient_id, &claim.claim_id, self.mode)
            .await?;
        let (dependency_count, observed_lookup_count) = match &latest_decision {
            Some(d) => (
                self.db.count_decision_dependencies(d.decision_id).await?,
                self.db
                    .count_billing_decision_lookups(patient_id, d.decision_id)
                    .await?,
            ),
            None => (0, 0),
        };
        let decision_status = latest_decision.as_ref().map(|d| d.status.clone());
        let independent_of_clinical_records = latest_decision
            .as_ref()
            .is_some_and(|d| d.status == "current" && dependency_count == 0);
        let profile = self
            .db
            .get_patient_profile(patient_id)
            .await?
            .ok_or_else(|| GatewayError::Forbidden("Access denied".into()))?;
        Ok(BillingWorkspaceView {
            patient_id: profile.patient_id,
            patient_name: profile.full_name,
            dob: profile.dob.format("%Y-%m-%d").to_string(),
            mrn: profile.mrn,
            claim,
            latest_decision,
            decision_status,
            dependency_count,
            observed_lookup_count,
            independent_of_clinical_records,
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

    pub async fn decision_timeline(
        &self,
        principal: &AuthenticatedPrincipal,
        patient_id: &str,
    ) -> Result<DecisionTimelineView, GatewayError> {
        build_decision_timeline_impl(&self.db, principal, patient_id, self.mode).await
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
        self.process(false).await
    }
    pub async fn verify_existing(&self) -> Result<Option<OutboxJob>, GatewayError> {
        self.process(true).await
    }
    async fn process(&self, existing: bool) -> Result<Option<OutboxJob>, GatewayError> {
        let Some((_guard, job)) = self.db.take_delivery(self.mode, existing).await? else {
            return Ok(None);
        };
        let result = self.deliver(&job, existing).await;
        if let Err(e) = result {
            let stop = existing
                || job.attempt_count >= job.max_attempts
                || matches!(e, GatewayError::Validation(_));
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

    async fn deliver(&self, job: &OutboxJob, existing: bool) -> Result<(), GatewayError> {
        let invalid = || GatewayError::Validation("Invalid approved publication".into());
        let pending = || GatewayError::SourceUnavailable("Publication verification pending".into());
        let payload: ShareableFactPayload =
            serde_json::from_value(job.approved_payload_json.clone()).map_err(|_| invalid())?;
        let canonical = payload.canonical_json().map_err(|_| invalid())?;
        let digest = sha256_hex(canonical.as_bytes());
        if contains_private_clinical_marker(&canonical)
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
                && (metadata_matches(m, &job.publication_id, &payload, &digest)
                    || (m.promoted && m.metadata.is_null() && self.mode != RuntimeMode::Fixture))
        };
        // Collective listings can omit private metadata. In that case only the
        // persisted remote identity can bind an item to this reviewed publication.
        let belongs = |m: &&MemoryItem| {
            m.metadata["publication_id"] == job.publication_id
                || job.remote_memory_id.as_ref() == Some(&m.memory_id)
        };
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
        if !collective.iter().any(|m| m.promoted && exact(m)) {
            if existing {
                return Err(pending());
            }
            let stored = self
                .meko
                .memory_get_by_id(&shared_pack, &conv_id, &remote_memory_id)
                .await
                .map_err(provider_failure)?
                .ok_or_else(pending)?;
            if !exact(&stored) {
                return Err(pending());
            }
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
        let mut records = list
            .iter()
            .filter(|m| belongs(m) || m.memory_id == remote_memory_id);
        if !records.next().is_some_and(|m| m.promoted && exact(m)) || records.next().is_some() {
            return Err(pending());
        }
        let promote_to_visible_ms = visible.elapsed().as_millis() as i64;
        let publish_audit = AuditEventInsert {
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
            meko_conversation_id: Some(conv_id.clone()),
            latency_ms: Some(add_to_promote_ms + promote_to_visible_ms),
            input_tokens: None,
            output_tokens: None,
        };
        self.db
            .mark_outbox_verified_with_audit(
                job.outbox_id,
                &job.patient_id,
                &job.fact_id,
                job.fact_version,
                &conv_id,
                &remote_memory_id,
                add_to_promote_ms,
                promote_to_visible_ms,
                &publish_audit,
            )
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

/// Authorizes a caller to subscribe to a clinical workflow progress stream (`/api/events/stream`)
/// and records a `subscribe_progress` audit event for both allowed and denied attempts.
pub async fn authorize_progress_stream(
    db: &DbRepo,
    principal: &AuthenticatedPrincipal,
    patient_id: &str,
    run_id: Uuid,
    mode: RuntimeMode,
) -> Result<(), GatewayError> {
    let allowed = principal.role == Role::Clinical
        && db
            .verify_assignment(&principal.principal_id, principal.role, patient_id)
            .await
            .unwrap_or(false)
        && db
            .is_authorized_clinical_run(run_id, patient_id, &principal.principal_id, mode)
            .await
            .unwrap_or(false);
    db.access_event(principal, patient_id, "subscribe_progress", allowed)
        .await?;
    if !allowed {
        return Err(GatewayError::Forbidden(
            "Not authorized to subscribe to this clinical progress stream".into(),
        ));
    }
    Ok(())
}
