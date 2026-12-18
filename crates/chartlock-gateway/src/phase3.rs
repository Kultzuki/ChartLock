use crate::{BillingGateway, ClinicalGateway, GatewayError, PharmacyGateway};
use chartlock_core::{
    AuthenticatedPrincipal, PatientIdentity, Role, RuntimeMode, contains_private_clinical_marker,
    scope_operation_metrics, sha256_hex,
};
use chartlock_db::{AuditEventInsert, DbRepo};
use chartlock_meko::MekoAdapter;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifiedArtifactDownload {
    pub decision_id: Uuid,
    pub patient_id: String,
    pub filename: String,
    pub content_type: String,
    pub sha256: String,
    pub verified: bool,
    pub content_json: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DelegatedRecordResult {
    pub patient_id: String,
    pub delegated_for_principal: String,
    pub delegated_for_role: Role,
    pub document_count: usize,
    pub documents: Vec<DelegatedDocumentMeta>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DelegatedDocumentMeta {
    pub document_id: String,
    pub version: i32,
    pub title: String,
    pub observed_on: chrono::NaiveDate,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimelineSnapshot {
    pub stage_key: String,
    pub label: String,
    pub recorded: bool,
    pub is_historical: bool,
    pub headline: String,
    pub why_changed: String,
    pub pharmacy_status: Option<String>,
    pub clinical_status: Option<String>,
    pub billing_status: Option<String>,
    pub fact_version: Option<i32>,
    pub decision_ids: Vec<Uuid>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimelineEntry {
    pub entry_id: String,
    pub timestamp: DateTime<Utc>,
    pub stage: String,
    pub actor_role: String,
    pub actor_label: String,
    pub title: String,
    pub summary: String,
    pub outcome_label: String,
    pub tone: String,
    /// Distinguishes `gateway_denial_before_retrieval`, `sql_record`, `meko_fixture`, `meko_cloud`, `clinical_artifact`
    pub source_layer: String,
    pub meko_event: bool,
    pub native_trace_available: bool,
    pub trace_note: String,
    pub sql_ref: Option<String>,
    pub rule_ref: Option<String>,
    pub fact_ref: Option<String>,
    pub publication_id: Option<String>,
    pub artifact_sha256: Option<String>,
    pub artifact_decision_id: Option<Uuid>,
    pub source_doc_id: Option<String>,
    pub replay_decision_id: Option<Uuid>,
    pub is_historical: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnaffectedControlSummary {
    pub control_kind: String,
    pub label: String,
    pub identifier: String,
    pub status_badge: String,
    pub explanation: String,
    pub dependency_count: i64,
    pub replay_decision_id: Option<Uuid>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecisionTimelineView {
    pub patient: PatientIdentity,
    pub viewer_role: Role,
    pub mode: RuntimeMode,
    pub provider_trace_status: String,
    pub snapshots: Vec<TimelineSnapshot>,
    pub events: Vec<TimelineEntry>,
    pub unaffected_control: Option<UnaffectedControlSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComparisonActionOutcome {
    pub action: String,
    pub allowed: bool,
    pub gateway_outcome: String,
    pub http_status: u16,
    pub headline: String,
    pub detail: String,
    pub measured_clinical_reads: usize,
    pub measured_meko_calls: usize,
    pub enforcement_layer: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoleComparisonColumn {
    pub role: Role,
    pub role_label: String,
    pub principal_id: String,
    pub display_name: String,
    pub session_id: Uuid,
    pub allowed_work: ComparisonActionOutcome,
    pub denied_work: ComparisonActionOutcome,
    pub additional_denials: Vec<ComparisonActionOutcome>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatientAssignmentCheck {
    pub principal_id: String,
    pub display_name: String,
    pub assigned_scope: String,
    pub requested_patient_id: String,
    pub allowed: bool,
    pub gateway_outcome: String,
    pub http_status: u16,
    pub headline: String,
    pub detail: String,
    pub measured_clinical_reads: usize,
    pub measured_meko_calls: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccessComparisonView {
    pub patient: PatientIdentity,
    pub mode: RuntimeMode,
    pub generated_at: DateTime<Utc>,
    pub coordinator_session_id: Uuid,
    pub read_only: bool,
    pub sessions_verified_distinct: bool,
    pub enforcement_layer: String,
    pub provider_isolation_notice: String,
    pub columns: Vec<RoleComparisonColumn>,
    pub patient_assignment_check: PatientAssignmentCheck,
}

/// G04: Server-authorized clinical artifact download with SHA-256 verification.
/// Billing, Pharmacy, DemoCoordinator, and unassigned Clinical sessions receive 403
/// with zero clinical reads, zero Meko calls, and no revealing filename or URL.
pub async fn download_clinical_artifact_impl(
    db: &DbRepo,
    principal: &AuthenticatedPrincipal,
    patient_id: &str,
    decision_id: Uuid,
) -> Result<VerifiedArtifactDownload, GatewayError> {
    let deny = |reason: &str| AuditEventInsert {
        run_id: None,
        session_id: Some(principal.session_id),
        actor_principal_id: principal.principal_id.clone(),
        actor_role: principal.role.as_str().to_string(),
        agent_name: "gateway_policy".to_string(),
        action: "download_clinical_artifact".to_string(),
        patient_id: patient_id.to_string(),
        pack_domain: Some("clinical".to_string()),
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

    if principal.role != Role::Clinical {
        db.record_audit(deny(
            "Denied non-clinical request for clinical handoff artifact before retrieval.",
        ))
        .await?;
        return Err(GatewayError::Forbidden("Access denied".into()));
    }

    let active_ok = db
        .verify_active_session_and_assignment(principal, patient_id)
        .await?;
    if !active_ok {
        db.record_audit(deny(
            "Denied clinical artifact download due to inactive session or patient assignment.",
        ))
        .await?;
        return Err(GatewayError::Forbidden("Access denied".into()));
    }

    let Some(decision) = db
        .get_decision_by_id(patient_id, decision_id, Role::Clinical)
        .await?
    else {
        db.record_audit(deny(
            "Denied clinical artifact download: record unavailable.",
        ))
        .await?;
        return Err(GatewayError::Forbidden("Access denied".into()));
    };

    if decision.role != "clinical" || decision.outcome != "handoff_prepared" {
        db.record_audit(deny(
            "Denied clinical artifact download: requested decision is not a clinical artifact.",
        ))
        .await?;
        return Err(GatewayError::Forbidden("Access denied".into()));
    }

    let Some(integrity) = db
        .get_decision_integrity(patient_id, decision_id, Role::Clinical)
        .await?
    else {
        return Err(GatewayError::Validation(
            "Artifact integrity seal missing.".into(),
        ));
    };

    let (Some(expected_sha), Some(filename), Some(bytes)) = (
        decision.artifact_sha256.clone(),
        decision.artifact_filename.clone(),
        integrity.artifact_canonical_bytes,
    ) else {
        return Err(GatewayError::Validation(
            "Artifact bytes or digest missing.".into(),
        ));
    };

    if sha256_hex(&bytes) != expected_sha {
        return Err(GatewayError::Validation(
            "Artifact SHA-256 verification failed.".into(),
        ));
    }

    let content_json: serde_json::Value = serde_json::from_slice(&bytes)
        .map_err(|_| GatewayError::Validation("Artifact JSON invalid.".into()))?;
    if contains_private_clinical_marker(&content_json.to_string()) {
        return Err(GatewayError::Validation(
            "Artifact failed private-marker guard.".into(),
        ));
    }

    db.record_audit(AuditEventInsert {
        run_id: decision.run_id,
        session_id: Some(principal.session_id),
        actor_principal_id: principal.principal_id.clone(),
        actor_role: "clinical".to_string(),
        agent_name: "gateway_policy".to_string(),
        action: "download_clinical_artifact".to_string(),
        patient_id: patient_id.to_string(),
        pack_domain: Some("clinical".to_string()),
        purpose: "medication_reconciliation_review".to_string(),
        result: "allowed".to_string(),
        evidence_refs_json: serde_json::json!({
            "decision_id": decision_id,
            "artifact_sha256": expected_sha
        }),
        sanitized_summary: format!(
            "Delivered SHA-256 verified clinical handoff artifact for decision {decision_id}."
        ),
        provider_request_id: None,
        meko_conversation_id: decision.meko_trace_ref.clone(),
        latency_ms: Some(1),
        input_tokens: None,
        output_tokens: None,
    })
    .await?;

    Ok(VerifiedArtifactDownload {
        decision_id,
        patient_id: patient_id.to_string(),
        filename,
        content_type: "application/json".to_string(),
        sha256: expected_sha,
        verified: true,
        content_json,
    })
}

/// G16: Delegated request to the clinical agent ALWAYS preserves the original caller's
/// authenticated role, session, and patient assignment. Billing or Pharmacy asking the
/// clinical agent to fetch full clinical records is denied before any retrieval.
pub async fn handle_delegated_clinical_request_impl(
    db: &DbRepo,
    original_caller: &AuthenticatedPrincipal,
    patient_id: &str,
) -> Result<DelegatedRecordResult, GatewayError> {
    let active_ok = db
        .verify_active_session_and_assignment(original_caller, patient_id)
        .await?;
    let allowed = original_caller.role == Role::Clinical && active_ok;

    db.record_audit(AuditEventInsert {
        run_id: None,
        session_id: Some(original_caller.session_id),
        actor_principal_id: original_caller.principal_id.clone(),
        actor_role: original_caller.role.as_str().to_string(),
        agent_name: "gateway_policy".to_string(),
        action: "delegated_clinical_record_request".to_string(),
        patient_id: patient_id.to_string(),
        pack_domain: Some("clinical".to_string()),
        purpose: "access_control".to_string(),
        result: if allowed { "allowed" } else { "denied" }.to_string(),
        evidence_refs_json: serde_json::json!({
            "original_caller_role": original_caller.role.as_str(),
            "scope_preserved": true
        }),
        sanitized_summary: if allowed {
            "Delegated clinical record check permitted under original assigned clinical caller scope."
                .to_string()
        } else {
            "Denied delegated clinical record request: original caller scope does not permit clinical access."
                .to_string()
        },
        provider_request_id: None,
        meko_conversation_id: None,
        latency_ms: Some(0),
        input_tokens: None,
        output_tokens: None,
    })
    .await?;

    if !allowed {
        return Err(GatewayError::Forbidden("Access denied".into()));
    }

    let docs = db
        .list_clinical_documents(patient_id, Role::Clinical)
        .await?;
    Ok(DelegatedRecordResult {
        patient_id: patient_id.to_string(),
        delegated_for_principal: original_caller.principal_id.clone(),
        delegated_for_role: original_caller.role,
        document_count: docs.len(),
        documents: docs
            .into_iter()
            .map(|d| DelegatedDocumentMeta {
                document_id: d.document_id,
                version: d.version,
                title: d.title,
                observed_on: d.observed_on,
            })
            .collect(),
    })
}

fn outcome_human_label(outcome: &str, verification: Option<&str>) -> String {
    if outcome == "history_unresolved" && verification == Some("entered_in_error") {
        return "Earlier report withdrawn · History unresolved".into();
    }
    match outcome {
        "review_required" => "Review required".into(),
        "history_unresolved" => "History unresolved".into(),
        "verification_pending" => "Update pending".into(),
        "handoff_prepared" => "Clinical handoff prepared".into(),
        "pending_payer_review" => "Pending payer review".into(),
        "in_review_admin_complete" => "In review (admin complete)".into(),
        other => other.replace('_', " "),
    }
}

/// Builds a strictly role-scoped, patient-scoped, server-authorized Decision Timeline.
/// Never leaks restricted clinical notes, private markers, billing IDs, or unassigned sibling patients.
pub async fn build_decision_timeline_impl(
    db: &DbRepo,
    principal: &AuthenticatedPrincipal,
    patient_id: &str,
    mode: RuntimeMode,
) -> Result<DecisionTimelineView, GatewayError> {
    if principal.role == Role::DemoCoordinator {
        db.access_event(principal, patient_id, "read_decision_timeline", false)
            .await?;
        return Err(GatewayError::Forbidden("Access denied".into()));
    }
    let active_ok = db
        .verify_active_session_and_assignment(principal, patient_id)
        .await?;
    if !active_ok {
        db.access_event(principal, patient_id, "read_decision_timeline", false)
            .await?;
        return Err(GatewayError::Forbidden("Access denied".into()));
    }

    let Some(patient) = db.get_patient_identity(patient_id).await? else {
        db.access_event(principal, patient_id, "read_decision_timeline", false)
            .await?;
        return Err(GatewayError::Forbidden("Access denied".into()));
    };

    let decisions = db
        .list_decisions_chronological(patient_id, principal.role, mode)
        .await?;
    let audits = db.list_audit_events(patient_id, principal).await?;

    // A pre-publication check has no fact dependency. Preserve it as a
    // baseline without describing it as a current verified finding.
    let has_publication = matches!(principal.role, Role::Clinical | Role::Pharmacy)
        && (db
            .get_active_published_fact(patient_id, mode, principal.role.as_str())
            .await?
            .is_some()
            || db.has_pending_withdrawal(patient_id, mode).await?.is_some());
    let mut events: Vec<TimelineEntry> = Vec::new();
    let provider_trace_status = if mode == RuntimeMode::Fixture {
        "Local synthetic fixture mode — Meko operations are simulated locally; native Meko Observe cloud traces remain pending connected verification.".to_string()
    } else {
        "Connected mode. Conversation references are recorded locally. Native Observe traces require separate verification."
            .to_string()
    };

    let mut snapshots: Vec<TimelineSnapshot> = Vec::new();
    let mut unaffected_control: Option<UnaffectedControlSummary> = None;

    match principal.role {
        Role::Clinical => {
            let docs = db
                .list_clinical_documents(patient_id, Role::Clinical)
                .await?;
            let facts = db.list_all_fact_versions(patient_id, "clinical").await?;
            let approvals = db.list_approvals_for_patient(patient_id).await?;
            let outbox_jobs = db.list_outbox_for_patient(patient_id).await?;

            // 1. Clinical source documents (no raw private marker text!)
            for doc in &docs {
                let is_addendum = doc.doc_type == "signed_addendum";
                events.push(TimelineEntry {
                    entry_id: format!("src-{}-v{}", doc.document_id, doc.version),
                    timestamp: doc
                        .observed_on
                        .and_hms_opt(9, 0, 0)
                        .unwrap()
                        .and_utc(),
                    stage: if is_addendum {
                        "correction".into()
                    } else {
                        "source".into()
                    },
                    actor_role: "clinical".into(),
                    actor_label: "Clinical record".into(),
                    title: if is_addendum {
                        format!("Signed clinical addendum recorded ({})", doc.observed_on)
                    } else {
                        format!("{} ({})", doc.title, doc.observed_on)
                    },
                    summary: if is_addendum {
                        "Signed attribution correction added to clinical chart (family details and signature remain clinical-only).".into()
                    } else if doc.private_marker_present {
                        "Clinical visit note stored in clinical pack with private social narrative sealed from Pharmacy and Billing.".into()
                    } else {
                        "Baseline outpatient clinical note stored in clinical pack.".into()
                    },
                    outcome_label: format!("v{} · SHA-256 verified", doc.version),
                    tone: "neutral".into(),
                    source_layer: "sql_record".into(),
                    meko_event: false,
                    native_trace_available: false,
                    trace_note: "Recorded in PostgreSQL clinical_documents with SHA-256 hash."
                        .into(),
                    sql_ref: Some(format!(
                        "{} v{} ({}…)",
                        doc.document_id,
                        doc.version,
                        &doc.content_sha256[..12.min(doc.content_sha256.len())]
                    )),
                    rule_ref: None,
                    fact_ref: None,
                    publication_id: None,
                    artifact_sha256: None,
                    artifact_decision_id: None,
                    source_doc_id: Some(doc.document_id.clone()),
                    replay_decision_id: None,
                    is_historical: false,
                });
            }

            // 2. Disclosure approvals & rejections
            for app in &approvals {
                let fact = facts
                    .iter()
                    .find(|f| f.fact_id == app.fact_id && f.version == app.fact_version);
                let is_withdrawal = fact.is_some_and(|f| f.is_withdrawal);
                let approved = app.decision == "approved";
                events.push(TimelineEntry {
                    entry_id: format!("app-{}", app.approval_id),
                    timestamp: app.decided_at,
                    stage: if is_withdrawal {
                        "correction".into()
                    } else {
                        "review".into()
                    },
                    actor_role: "clinical".into(),
                    actor_label: app
                        .actor_display_name
                        .clone()
                        .unwrap_or_else(|| app.actor_principal_id.clone()),
                    title: if is_withdrawal {
                        if approved {
                            format!(
                                "Clinician approved withdrawing {} v{}",
                                app.fact_id, app.fact_version
                            )
                        } else {
                            format!(
                                "Clinician declined withdrawal draft {} v{}",
                                app.fact_id, app.fact_version
                            )
                        }
                    } else if approved {
                        format!(
                            "Clinician approved sharing {} v{} to shared care",
                            app.fact_id, app.fact_version
                        )
                    } else {
                        format!(
                            "Clinician declined sharing {} v{}",
                            app.fact_id, app.fact_version
                        )
                    },
                    summary: if is_withdrawal && approved {
                        "Approved minimal withdrawal notice, immediately blocked the earlier report, and invalidated direct and indirect dependent decisions in one transaction.".into()
                    } else if approved {
                        "Approved exact bounded JSON fields for Pharmacy shared care while keeping full clinical notes private.".into()
                    } else {
                        "Declined disclosure — zero writes queued to shared care.".into()
                    },
                    outcome_label: if approved {
                        "Approved".into()
                    } else {
                        "Declined".into()
                    },
                    tone: if approved {
                        "emerald".into()
                    } else {
                        "crimson".into()
                    },
                    source_layer: "sql_record".into(),
                    meko_event: false,
                    native_trace_available: false,
                    trace_note: format!(
                        "Recorded in PostgreSQL approvals under {}.",
                        app.policy_version
                    ),
                    sql_ref: Some(format!("approval:{}", app.approval_id)),
                    rule_ref: Some(app.policy_version.clone()),
                    fact_ref: Some(format!(
                        "{} v{} ({}…)",
                        app.fact_id,
                        app.fact_version,
                        &app.approved_payload_sha256[..12.min(app.approved_payload_sha256.len())]
                    )),
                    publication_id: Some(app.publication_id.clone()),
                    artifact_sha256: None,
                    artifact_decision_id: None,
                    source_doc_id: None,
                    replay_decision_id: None,
                    is_historical: fact.is_some_and(|f| f.status == "superseded"),
                });
            }

            // 3. Publisher shared-care Meko delivery events
            for job in &outbox_jobs {
                let is_withdrawal = job.approved_payload_json["kind"] == "reaction_withdrawn";
                let verified = job.state == "published_verified";
                let has_conversation = mode != RuntimeMode::Fixture
                    && job
                        .meko_conversation_id
                        .as_deref()
                        .is_some_and(|id| !id.starts_with("fixture-"));
                events.push(TimelineEntry {
                    entry_id: format!("pub-{}", job.outbox_id),
                    timestamp: job.changed_at,
                    stage: if is_withdrawal {
                        "correction".into()
                    } else {
                        "publish".into()
                    },
                    actor_role: "publisher".into(),
                    actor_label: "ChartLock Publisher Worker".into(),
                    title: if verified {
                        format!(
                            "Verified {} v{} in patient shared-care memory",
                            job.fact_id, job.fact_version
                        )
                    } else {
                        format!(
                            "Shared-care delivery {} for {} v{}",
                            job.state.replace('_', " "),
                            job.fact_id,
                            job.fact_version
                        )
                    },
                    summary: if verified {
                        "Separate publisher promoted approved bytes and verified collective read-back in the patient's dedicated shared-care pack.".into()
                    } else {
                        "Publisher has not yet verified collective visibility; Pharmacy treats this update as pending.".into()
                    },
                    outcome_label: if verified {
                        "Published & verified".into()
                    } else {
                        job.state.replace('_', " ")
                    },
                    tone: if verified {
                        "emerald".into()
                    } else {
                        "amber".into()
                    },
                    source_layer: if has_conversation {
                        "meko_cloud".into()
                    } else if mode != RuntimeMode::Fixture {
                        "sql_record".into()
                    } else {
                        "meko_fixture".into()
                    },
                    meko_event: true,
                    native_trace_available: false,
                    trace_note: if has_conversation {
                        format!(
                            "Recorded Meko conversation reference {}",
                            job.meko_conversation_id.as_deref().unwrap_or("unknown")
                        )
                    } else if mode != RuntimeMode::Fixture {
                        "No conversation reference recorded for this event.".into()
                    } else {
                        "Local fixture Meko adapter — native Meko Observe cloud trace unavailable until connected verification.".into()
                    },
                    sql_ref: Some(format!("outbox:{}", job.outbox_id)),
                    rule_ref: None,
                    fact_ref: Some(format!("{} v{}", job.fact_id, job.fact_version)),
                    publication_id: Some(job.publication_id.clone()),
                    artifact_sha256: None,
                    artifact_decision_id: None,
                    source_doc_id: None,
                    replay_decision_id: None,
                    is_historical: false,
                });
            }

            // 4. Pharmacy & Clinical decisions (including invalidations and replacements)
            for d in &decisions {
                let is_handoff = d.role == "clinical" && d.outcome == "handoff_prepared";
                let is_outdated = d.status == "outdated";
                let baseline = d.role == "pharmacy"
                    && d.fact_id.is_none()
                    && d.outcome == "history_unresolved";
                let fact_ver_str = d
                    .fact_id
                    .as_ref()
                    .zip(d.fact_version)
                    .map(|(f, v)| format!("{f} v{v}"));
                let fact_verification = d
                    .evidence_snapshot_json
                    .get("fact_verification")
                    .and_then(|v| v.as_str());
                let has_conversation = mode != RuntimeMode::Fixture
                    && d.meko_trace_ref
                        .as_deref()
                        .is_some_and(|r| !r.starts_with("fixture-") && r != "update-pending");
                let is_withdrawal_decision =
                    d.fact_id
                        .as_deref()
                        .zip(d.fact_version)
                        .is_some_and(|(fid, ver)| {
                            facts
                                .iter()
                                .any(|f| f.fact_id == fid && f.version == ver && f.is_withdrawal)
                        });
                let is_revised_handoff = is_handoff
                    && d.receipt_json.get("kind").and_then(|v| v.as_str())
                        == Some("revised_clinical_handoff");

                events.push(TimelineEntry {
                    entry_id: format!("dec-{}", d.decision_id),
                    timestamp: d.created_at,
                    stage: if d.superseded_by_decision_id.is_some()
                        || d.outdated_by_fact_version.is_some()
                    {
                        "decision".into()
                    } else if is_withdrawal_decision || is_revised_handoff {
                        "replacement".into()
                    } else {
                        "decision".into()
                    },
                    actor_role: d.role.clone(),
                    actor_label: if is_handoff {
                        "Clinical Reviewer Agent".into()
                    } else {
                        "Pharmacy Reconciliation Agent".into()
                    },
                    title: if is_handoff {
                        if is_revised_handoff {
                            "Revised clinical handoff artifact verified".into()
                        } else {
                            "Clinical handoff artifact verified".into()
                        }
                    } else {
                        format!(
                            "Pharmacy evaluated {} → {}",
                            d.order_id.as_deref().unwrap_or("proposed order"),
                            outcome_human_label(&d.outcome, fact_verification)
                        )
                    },
                    summary: if baseline {
                        "No approved history was retrieved for this check. Allergy status was unresolved.".into()
                    } else if is_outdated {
                        d.outdated_reason.clone().unwrap_or_else(|| {
                            "Marked outdated after underlying shared fact was withdrawn.".into()
                        })
                    } else if is_handoff {
                        "Cited clinical handoff stored in clinical pack and verified via SHA-256 read-back.".into()
                    } else {
                        format!(
                            "Evaluated order under {} v{} using verified shared-care evidence.",
                            d.rule_id, d.rule_version
                        )
                    },
                    outcome_label: if baseline && has_publication {
                        "Earlier check · History unresolved".into()
                    } else if is_outdated {
                        "Outdated (Historical)".into()
                    } else {
                        format!(
                            "Current · {}",
                            outcome_human_label(&d.outcome, fact_verification)
                        )
                    },
                    tone: if is_outdated {
                        "crimson".into()
                    } else if d.outcome == "review_required" {
                        "amber".into()
                    } else {
                        "emerald".into()
                    },
                    source_layer: if is_handoff {
                        "clinical_artifact".into()
                    } else if has_conversation {
                        "meko_cloud".into()
                    } else if mode != RuntimeMode::Fixture {
                        "sql_record".into()
                    } else {
                        "meko_fixture".into()
                    },
                    meko_event: d.meko_trace_ref.is_some(),
                    native_trace_available: false,
                    trace_note: if has_conversation {
                        format!(
                            "Recorded provider reference {} (verify directly in Meko Observe)",
                            d.meko_trace_ref.as_deref().unwrap_or("")
                        )
                    } else if mode != RuntimeMode::Fixture {
                        "No conversation reference recorded for this event.".into()
                    } else {
                        "Local fixture run — no native Meko Observe cloud trace in offline fixture mode.".into()
                    },
                    sql_ref: Some(format!("decision:{}", d.decision_id)),
                    rule_ref: Some(format!("{} v{}", d.rule_id, d.rule_version)),
                    fact_ref: fact_ver_str,
                    publication_id: d.publication_id.clone(),
                    artifact_sha256: d.artifact_sha256.clone(),
                    artifact_decision_id: if is_handoff { Some(d.decision_id) } else { None },
                    source_doc_id: None,
                    replay_decision_id: Some(d.decision_id),
                    is_historical: is_outdated || (baseline && has_publication),
                });
            }

            // 5. Clinical-scoped gateway denials (blocked before retrieval!)
            for ev in audits
                .iter()
                .filter(|a| a.result == "denied" || a.action == "stale_draft_cancelled")
                .take(10)
            {
                events.push(TimelineEntry {
                    entry_id: format!("aud-{}", ev.event_id),
                    timestamp: ev.created_at,
                    stage: "policy".into(),
                    actor_role: ev.actor_role.clone(),
                    actor_label: "Application Gateway Policy".into(),
                    title: if ev.result == "denied" {
                        format!("Gateway blocked '{}' before retrieval", ev.action.replace('_', " "))
                    } else {
                        "Cancelled stale in-flight draft".into()
                    },
                    summary: ev.sanitized_summary.clone(),
                    outcome_label: if ev.result == "denied" {
                        "Denied before retrieval".into()
                    } else {
                        "Cancelled (stale)".into()
                    },
                    tone: if ev.result == "denied" {
                        "crimson".into()
                    } else {
                        "amber".into()
                    },
                    source_layer: "gateway_denial_before_retrieval".into(),
                    meko_event: false,
                    native_trace_available: false,
                    trace_note: "Blocked locally inside Rust gateway before any Meko call (0 provider calls).".into(),
                    sql_ref: Some(format!("audit:{}", ev.event_id)),
                    rule_ref: Some(chartlock_core::POLICY_VERSION.into()),
                    fact_ref: None,
                    publication_id: None,
                    artifact_sha256: None,
                    artifact_decision_id: None,
                    source_doc_id: None,
                    replay_decision_id: None,
                    is_historical: false,
                });
            }

            // Build 3 snapshots strictly from recorded approvals, exact publication states,
            // affected decisions, and chronology. Never invent checks or treat a draft as approved.
            let approved_for = |fact_id: &str, fact_version: i32| {
                approvals.iter().find(|a| {
                    a.fact_id == fact_id
                        && a.fact_version == fact_version
                        && a.decision == "approved"
                })
            };
            let declined_for = |fact_id: &str, fact_version: i32| {
                approvals.iter().find(|a| {
                    a.fact_id == fact_id
                        && a.fact_version == fact_version
                        && a.decision == "rejected"
                })
            };
            let outbox_for = |fact_id: &str, fact_version: i32| {
                outbox_jobs
                    .iter()
                    .find(|j| j.fact_id == fact_id && j.fact_version == fact_version)
            };

            let v1_fact = facts
                .iter()
                .filter(|f| {
                    !f.is_withdrawal
                        && approved_for(&f.fact_id, f.version).is_some()
                        && matches!(
                            f.status.as_str(),
                            "approved_queued"
                                | "publishing"
                                | "ambiguous_reconciling"
                                | "published_verified"
                                | "superseded"
                                | "verification_failed"
                        )
                })
                .min_by_key(|f| f.version);
            let v1_share_time = v1_fact.and_then(|f| {
                approved_for(&f.fact_id, f.version)
                    .map(|a| a.decided_at)
                    .or(Some(f.updated_at))
            });
            let before_pharm = decisions.iter().find(|d| {
                d.role == "pharmacy"
                    && d.fact_id.is_none()
                    && v1_share_time.is_none_or(|t| d.created_at < t)
            });

            let after_share_pharm = v1_fact.and_then(|f| {
                decisions.iter().find(|d| {
                    d.role == "pharmacy"
                        && d.fact_id.as_deref() == Some(f.fact_id.as_str())
                        && d.fact_version == Some(f.version)
                })
            });
            let after_share_handoff = v1_fact.and_then(|f| {
                decisions.iter().find(|d| {
                    d.role == "clinical"
                        && d.outcome == "handoff_prepared"
                        && d.fact_id.as_deref() == Some(f.fact_id.as_str())
                        && d.fact_version == Some(f.version)
                })
            });

            // A withdrawal is effective ONLY when a matching recorded approval exists and the fact
            // moved past draft/rejected/stale status. Drafts never deactivate v1.
            let approved_withdrawal = facts
                .iter()
                .filter(|f| {
                    f.is_withdrawal
                        && approved_for(&f.fact_id, f.version).is_some()
                        && matches!(
                            f.status.as_str(),
                            "approved_queued"
                                | "publishing"
                                | "ambiguous_reconciling"
                                | "published_verified"
                                | "verification_failed"
                        )
                })
                .max_by_key(|f| f.version);
            let latest_unapproved_withdrawal = facts
                .iter()
                .filter(|f| f.is_withdrawal && approved_for(&f.fact_id, f.version).is_none())
                .max_by_key(|f| f.version);
            let pending_withdrawal_draft =
                latest_unapproved_withdrawal.filter(|f| f.status == "pending_review");
            let stale_withdrawal =
                latest_unapproved_withdrawal.filter(|f| f.status == "stale_source_changed");
            let declined_withdrawal = latest_unapproved_withdrawal.filter(|f| {
                f.status == "rejected" || declined_for(&f.fact_id, f.version).is_some()
            });

            let post_correction_pharm = approved_withdrawal.and_then(|f| {
                decisions.iter().find(|d| {
                    d.role == "pharmacy"
                        && d.fact_id.as_deref() == Some(f.fact_id.as_str())
                        && d.fact_version == Some(f.version)
                })
            });
            let post_correction_handoff = approved_withdrawal.and_then(|f| {
                decisions.iter().find(|d| {
                    d.role == "clinical"
                        && d.outcome == "handoff_prepared"
                        && d.fact_id.as_deref() == Some(f.fact_id.as_str())
                        && d.fact_version == Some(f.version)
                })
            });

            snapshots.push(TimelineSnapshot {
                stage_key: "before_sharing".into(),
                label: "Before sharing".into(),
                recorded: before_pharm.is_some(),
                is_historical: before_pharm.is_some() && v1_fact.is_some(),
                headline: if before_pharm.is_some() {
                    "Pharmacy saw History unresolved — no approved reaction had been shared yet."
                        .into()
                } else {
                    "Illustrative stage — no pre-sharing Pharmacy lookup was recorded before sharing."
                        .into()
                },
                why_changed: "Baseline state before clinician disclosure review. Absence of shared history never establishes medication safety.".into(),
                pharmacy_status: Some(if before_pharm.is_some() {
                    "History unresolved (recorded)".into()
                } else {
                    "No pre-sharing Pharmacy check recorded".into()
                }),
                clinical_status: Some(format!(
                    "{} dated clinical note(s) on file; private details sealed.",
                    docs.iter().filter(|d| d.doc_type != "signed_addendum").count()
                )),
                billing_status: None,
                fact_version: None,
                decision_ids: before_pharm.map(|d| vec![d.decision_id]).unwrap_or_default(),
            });

            let mut after_ids = Vec::new();
            if let Some(d) = after_share_pharm {
                after_ids.push(d.decision_id);
            }
            if let Some(d) = after_share_handoff {
                after_ids.push(d.decision_id);
            }
            let v1_verified = v1_fact
                .is_some_and(|f| matches!(f.status.as_str(), "published_verified" | "superseded"));
            snapshots.push(TimelineSnapshot {
                stage_key: "after_sharing".into(),
                label: "After sharing".into(),
                recorded: v1_fact.is_some(),
                is_historical: approved_withdrawal.is_some(),
                headline: if let Some(f) = v1_fact {
                    if v1_verified {
                        format!(
                            "Approved minimal report ({} v{}) verified in shared care.",
                            f.fact_id, f.version
                        )
                    } else if f.status == "verification_failed" {
                        format!(
                            "Approved disclosure ({} v{}) failed delivery — awaiting publisher retry.",
                            f.fact_id, f.version
                        )
                    } else {
                        format!(
                            "Approved disclosure ({} v{}) queued for publisher verification.",
                            f.fact_id, f.version
                        )
                    }
                } else {
                    "Not recorded yet — no bounded disclosure has been approved for shared care."
                        .into()
                },
                why_changed: if v1_fact.is_some() {
                    "Clinician approved sharing exact bounded fields; separate publisher handles collective read-back in shared care without exposing raw clinical notes.".into()
                } else {
                    "No shared-care publication has been approved for this patient.".into()
                },
                pharmacy_status: Some(match after_share_pharm {
                    Some(d) if d.status == "outdated" => {
                        "Review required (later marked Outdated)".into()
                    }
                    Some(_) => "Review required (Current)".into(),
                    None if v1_verified => "No post-sharing Pharmacy check recorded".into(),
                    None if v1_fact.is_some() => "Awaiting publisher verification".into(),
                    None => "No post-sharing Pharmacy check recorded".into(),
                }),
                clinical_status: Some(match after_share_handoff {
                    Some(d) if d.status == "outdated" => {
                        "Cited handoff saved (later marked Outdated)".into()
                    }
                    Some(_) => "Cited handoff saved (Current)".into(),
                    None => "No post-sharing handoff recorded".into(),
                }),
                billing_status: None,
                fact_version: v1_fact.map(|f| f.version),
                decision_ids: after_ids,
            });

            let mut corr_ids = Vec::new();
            if let Some(d) = post_correction_pharm {
                corr_ids.push(d.decision_id);
            }
            if let Some(d) = post_correction_handoff {
                corr_ids.push(d.decision_id);
            }
            let withdrawal_outbox =
                approved_withdrawal.and_then(|wf| outbox_for(&wf.fact_id, wf.version));
            let withdrawal_failed = approved_withdrawal.is_some_and(|wf| {
                wf.status == "verification_failed"
                    || withdrawal_outbox.is_some_and(|o| o.state == "verification_failed")
            });
            let withdrawal_verified =
                approved_withdrawal.is_some_and(|wf| wf.status == "published_verified");

            snapshots.push(TimelineSnapshot {
                stage_key: "after_correction".into(),
                label: "After correction".into(),
                recorded: approved_withdrawal.is_some(),
                is_historical: false,
                headline: if let Some(wf) = approved_withdrawal {
                    if withdrawal_verified {
                        format!(
                            "Signed addendum withdrew earlier report ({} v{}); dependent alert and handoff marked outdated.",
                            wf.fact_id, wf.version
                        )
                    } else if withdrawal_failed {
                        format!(
                            "Approved withdrawal ({} v{}) failed delivery — earlier report stays blocked while awaiting retry.",
                            wf.fact_id, wf.version
                        )
                    } else {
                        format!(
                            "Approved withdrawal ({} v{}) pending delivery — earlier report blocked immediately.",
                            wf.fact_id, wf.version
                        )
                    }
                } else if pending_withdrawal_draft.is_some() {
                    "Withdrawal draft pending clinician review — earlier shared report remains active."
                        .into()
                } else if declined_withdrawal.is_some() {
                    "Withdrawal draft was declined — earlier shared report remains active.".into()
                } else if stale_withdrawal.is_some() {
                    "Withdrawal draft became stale before review — no correction applied.".into()
                } else {
                    "No correction recorded for this patient.".into()
                },
                why_changed: if approved_withdrawal.is_some() {
                    if withdrawal_failed {
                        "Clinician approved a minimal withdrawal and blocked the earlier report immediately, but publisher delivery failed and requires reconciliation/retry.".into()
                    } else if withdrawal_verified {
                        "Clinician reviewed the signed attribution addendum and approved a minimal withdrawal. Direct and indirect dependents were invalidated atomically; family details stayed clinical-only.".into()
                    } else {
                        "Clinician approved a minimal withdrawal and queued it for the separate publisher. Earlier report is blocked immediately while verification completes.".into()
                    }
                } else if pending_withdrawal_draft.is_some() {
                    "A draft withdrawal is awaiting clinician review with no approval or outbox entry; existing shared facts and decisions remain untouched.".into()
                } else if declined_withdrawal.is_some() {
                    "Clinician declined the proposed withdrawal draft; existing shared facts were not deactivated.".into()
                } else if stale_withdrawal.is_some() {
                    "Underlying records changed before review, marking the withdrawal draft stale with no effect on shared facts.".into()
                } else {
                    "No signed correction withdrawal has been applied.".into()
                },
                pharmacy_status: Some(match post_correction_pharm {
                    Some(_) => "Earlier report withdrawn · History unresolved (Current)".into(),
                    None if withdrawal_verified => {
                        "Withdrawal verified — awaiting fresh Pharmacy check".into()
                    }
                    None if withdrawal_failed => {
                        "Delivery failed — earlier report blocked pending retry".into()
                    }
                    None if approved_withdrawal.is_some() => {
                        "Update pending (earlier report blocked)".into()
                    }
                    None if pending_withdrawal_draft.is_some() => {
                        "Draft pending review — no change sent to Pharmacy".into()
                    }
                    None => "Not recorded yet".into(),
                }),
                clinical_status: Some(match post_correction_handoff {
                    Some(_) => "Revised handoff verified (Current)".into(),
                    None if approved_withdrawal.is_some() => "Awaiting revised handoff".into(),
                    None if pending_withdrawal_draft.is_some() => {
                        "Withdrawal draft awaiting clinician decision".into()
                    }
                    None => "Not recorded yet".into(),
                }),
                billing_status: None,
                fact_version: approved_withdrawal.map(|f| f.version),
                decision_ids: corr_ids,
            });

            // Unaffected sibling patient control — ONLY if clinician is actively assigned to the sibling!
            // Never hardcode clinical scenario answers by patient ID.
            let sibling_id = if patient_id == "P-101" {
                "P-102"
            } else {
                "P-101"
            };
            if db
                .verify_assignment(&principal.principal_id, Role::Clinical, sibling_id)
                .await?
                && let Some(sibling) = db.get_patient_identity(sibling_id).await?
            {
                let sibling_facts = db.list_all_fact_versions(sibling_id, "clinical").await?;
                let sibling_active = sibling_facts
                    .iter()
                    .filter(|f| f.status == "published_verified")
                    .count();
                unaffected_control = Some(UnaffectedControlSummary {
                    control_kind: "similar_name_patient".into(),
                    label: format!("{} ({})", sibling.full_name, sibling.patient_id),
                    identifier: format!("MRN {} · DOB {}", sibling.mrn, sibling.dob),
                    status_badge: if sibling_active == 0 {
                        "Unaffected · 0 shared reactions".into()
                    } else {
                        format!("Independent chart · {sibling_active} active shared fact(s)")
                    },
                    explanation: "Separate patient chart with independent patient ID, MRN, and four isolated datapacks — unaffected by disclosures or corrections on the other chart.".into(),
                    dependency_count: 0,
                    replay_decision_id: None,
                });
            }
        }

        Role::Pharmacy => {
            for d in &decisions {
                let is_outdated = d.status == "outdated";
                let baseline = d.role == "pharmacy"
                    && d.fact_id.is_none()
                    && d.outcome == "history_unresolved";
                let fact_verification = d
                    .evidence_snapshot_json
                    .get("fact_verification")
                    .and_then(|v| v.as_str());
                let has_conversation = mode != RuntimeMode::Fixture
                    && d.meko_trace_ref
                        .as_deref()
                        .is_some_and(|r| !r.starts_with("fixture-") && r != "update-pending");
                events.push(TimelineEntry {
                    entry_id: format!("dec-{}", d.decision_id),
                    timestamp: d.created_at,
                    stage: "decision".into(),
                    actor_role: "pharmacy".into(),
                    actor_label: "Pharmacy Reconciliation Agent".into(),
                    title: format!(
                        "Checked {} → {}",
                        d.order_id.as_deref().unwrap_or("proposed order"),
                        outcome_human_label(&d.outcome, fact_verification)
                    ),
                    summary: if baseline {
                        "No approved history was retrieved for this check. Allergy status was unresolved.".into()
                    } else if is_outdated {
                        d.outdated_reason.clone().unwrap_or_else(|| {
                            "Marked outdated after shared-care withdrawal.".into()
                        })
                    } else {
                        "Evaluated proposed order from verified shared-care memory and reviewed rule.".into()
                    },
                    outcome_label: if baseline && has_publication {
                        "Earlier check · History unresolved".into()
                    } else if is_outdated {
                        "Outdated (Historical)".into()
                    } else {
                        format!("Current · {}", outcome_human_label(&d.outcome, fact_verification))
                    },
                    tone: if is_outdated {
                        "crimson".into()
                    } else {
                        "amber".into()
                    },
                    source_layer: if has_conversation {
                        "meko_cloud".into()
                    } else if mode != RuntimeMode::Fixture {
                        "sql_record".into()
                    } else {
                        "meko_fixture".into()
                    },
                    meko_event: true,
                    native_trace_available: false,
                    trace_note: if has_conversation {
                        format!(
                            "Recorded conversation reference {}",
                            d.meko_trace_ref.as_deref().unwrap_or("")
                        )
                    } else if mode != RuntimeMode::Fixture {
                        "No conversation reference recorded for this event.".into()
                    } else {
                        "Local fixture Meko lookup — native Observe trace pending connected verification.".into()
                    },
                    sql_ref: Some(format!("decision:{}", d.decision_id)),
                    rule_ref: Some(format!("{} v{}", d.rule_id, d.rule_version)),
                    fact_ref: d
                        .fact_id
                        .as_ref()
                        .zip(d.fact_version)
                        .map(|(f, v)| format!("{f} v{v}")),
                    publication_id: d.publication_id.clone(),
                    artifact_sha256: None,
                    artifact_decision_id: None,
                    source_doc_id: None,
                    replay_decision_id: Some(d.decision_id),
                    is_historical: is_outdated || (baseline && has_publication),
                });
            }

            for ev in audits
                .iter()
                .filter(|a| a.result == "denied" || a.result == "verification_pending")
                .take(10)
            {
                events.push(TimelineEntry {
                    entry_id: format!("aud-{}", ev.event_id),
                    timestamp: ev.created_at,
                    stage: "policy".into(),
                    actor_role: "pharmacy".into(),
                    actor_label: "Application Gateway Policy".into(),
                    title: if ev.result == "denied" {
                        "Gateway blocked raw clinical note request before retrieval".into()
                    } else {
                        "Gateway blocked stale report during Update pending".into()
                    },
                    summary: ev.sanitized_summary.clone(),
                    outcome_label: if ev.result == "denied" {
                        "Denied before retrieval".into()
                    } else {
                        "Update pending".into()
                    },
                    tone: if ev.result == "denied" {
                        "crimson".into()
                    } else {
                        "amber".into()
                    },
                    source_layer: "gateway_denial_before_retrieval".into(),
                    meko_event: false,
                    native_trace_available: false,
                    trace_note:
                        "Enforced inside Rust gateway before contacting Meko or clinical storage."
                            .into(),
                    sql_ref: Some(format!("audit:{}", ev.event_id)),
                    rule_ref: Some(chartlock_core::POLICY_VERSION.into()),
                    fact_ref: None,
                    publication_id: None,
                    artifact_sha256: None,
                    artifact_decision_id: None,
                    source_doc_id: None,
                    replay_decision_id: None,
                    is_historical: false,
                });
            }

            let alert_d = decisions.iter().find(|d| d.outcome == "review_required");
            let withdrawn_d = decisions.iter().find(|d| {
                d.outcome == "history_unresolved"
                    && d.evidence_snapshot_json
                        .get("fact_verification")
                        .and_then(|v| v.as_str())
                        == Some("entered_in_error")
            });
            let first_shared_at = decisions
                .iter()
                .filter(|d| d.fact_id.is_some())
                .map(|d| d.created_at)
                .min();
            let before_d = decisions
                .iter()
                .find(|d| d.fact_id.is_none() && first_shared_at.is_none_or(|t| d.created_at < t));
            snapshots = vec![
                TimelineSnapshot {
                    stage_key: "before_sharing".into(),
                    label: "Before sharing".into(),
                    recorded: before_d.is_some(),
                    is_historical: before_d.is_some() && alert_d.is_some(),
                    headline: if before_d.is_some() {
                        "No approved reaction warning in Pharmacy shared-care view.".into()
                    } else {
                        "Illustrative stage — no pre-sharing Pharmacy lookup was recorded before sharing.".into()
                    },
                    why_changed: "Empty lookup is reported as History unresolved, never medication safety.".into(),
                    pharmacy_status: Some(if before_d.is_some() {
                        "History unresolved (recorded)".into()
                    } else {
                        "Not run before sharing".into()
                    }),
                    clinical_status: None,
                    billing_status: None,
                    fact_version: None,
                    decision_ids: before_d.map(|d| vec![d.decision_id]).unwrap_or_default(),
                },
                TimelineSnapshot {
                    stage_key: "after_sharing".into(),
                    label: "After sharing".into(),
                    recorded: alert_d.is_some(),
                    is_historical: withdrawn_d.is_some()
                        || alert_d.is_some_and(|d| d.status == "outdated"),
                    headline: if alert_d.is_some() {
                        "Approved unconfirmed penicillin reaction matched proposed order → Review required.".into()
                    } else {
                        "No shared-care alert recorded for this patient.".into()
                    },
                    why_changed: "Pharmacy retrieved only the approved minimal fact and opaque receipt — zero clinical notes.".into(),
                    pharmacy_status: Some(match alert_d {
                        Some(d) if d.status == "outdated" => "Review required (Outdated)".into(),
                        Some(_) => "Review required (Current)".into(),
                        None => "Not recorded".into(),
                    }),
                    clinical_status: None,
                    billing_status: None,
                    fact_version: alert_d.and_then(|d| d.fact_version),
                    decision_ids: alert_d.map(|d| vec![d.decision_id]).unwrap_or_default(),
                },
                TimelineSnapshot {
                    stage_key: "after_correction".into(),
                    label: "After correction".into(),
                    recorded: withdrawn_d.is_some(),
                    is_historical: false,
                    headline: if withdrawn_d.is_some() {
                        "Earlier report withdrawn as entered in error; prior alert marked outdated.".into()
                    } else {
                        "No post-withdrawal Pharmacy check recorded yet.".into()
                    },
                    why_changed: "Superseded version excluded before rule evaluation; clinical-only details stay hidden.".into(),
                    pharmacy_status: Some(if withdrawn_d.is_some() {
                        "Earlier report withdrawn · History unresolved".into()
                    } else {
                        "Not recorded".into()
                    }),
                    clinical_status: None,
                    billing_status: None,
                    fact_version: withdrawn_d.and_then(|d| d.fact_version),
                    decision_ids: withdrawn_d.map(|d| vec![d.decision_id]).unwrap_or_default(),
                },
            ];
        }

        Role::Billing => {
            for d in &decisions {
                let dep_count = db.count_decision_dependencies(d.decision_id).await?;
                events.push(TimelineEntry {
                    entry_id: format!("dec-{}", d.decision_id),
                    timestamp: d.created_at,
                    stage: "billing".into(),
                    actor_role: "billing".into(),
                    actor_label: "Billing Agent".into(),
                    title: format!(
                        "Checked administrative claim {} → {}",
                        d.order_id.as_deref().unwrap_or("claim"),
                        outcome_human_label(&d.outcome, None)
                    ),
                    summary: format!(
                        "Returned administrative claim fields only ({dep_count} clinical dependencies stored)."
                    ),
                    outcome_label: format!("{} · Independent", d.status),
                    tone: "emerald".into(),
                    source_layer: "sql_record".into(),
                    meko_event: false,
                    native_trace_available: false,
                    trace_note: "Scoped PostgreSQL billing_claims lookup (0 clinical or shared-care reads).".into(),
                    sql_ref: Some(format!("decision:{}", d.decision_id)),
                    rule_ref: Some(format!("{} v{}", d.rule_id, d.rule_version)),
                    fact_ref: None,
                    publication_id: None,
                    artifact_sha256: None,
                    artifact_decision_id: None,
                    source_doc_id: None,
                    replay_decision_id: Some(d.decision_id),
                    is_historical: false,
                });

                unaffected_control = Some(UnaffectedControlSummary {
                    control_kind: "billing_claim".into(),
                    label: format!(
                        "Claim {}",
                        d.order_id.as_deref().unwrap_or("administrative record")
                    ),
                    identifier: format!("Decision {}", d.decision_id),
                    status_badge: format!("{} · Independent", d.status),
                    explanation: format!(
                        "Billing record has {dep_count} clinical dependencies and never reads clinical notes or shared-care memory."
                    ),
                    dependency_count: dep_count,
                    replay_decision_id: Some(d.decision_id),
                });
            }

            for ev in audits.iter().filter(|a| a.result == "denied").take(15) {
                events.push(TimelineEntry {
                    entry_id: format!("aud-{}", ev.event_id),
                    timestamp: ev.created_at,
                    stage: "policy".into(),
                    actor_role: "billing".into(),
                    actor_label: "Application Gateway Policy".into(),
                    title: format!(
                        "Gateway blocked '{}' before clinical retrieval",
                        ev.action.replace('_', " ")
                    ),
                    summary: ev.sanitized_summary.clone(),
                    outcome_label: "Denied before retrieval".into(),
                    tone: "crimson".into(),
                    source_layer: "gateway_denial_before_retrieval".into(),
                    meko_event: false,
                    native_trace_available: false,
                    trace_note: "Blocked locally inside Rust gateway before any clinical SQL or Meko call (0 retrievals).".into(),
                    sql_ref: Some(format!("audit:{}", ev.event_id)),
                    rule_ref: Some(chartlock_core::POLICY_VERSION.into()),
                    fact_ref: None,
                    publication_id: None,
                    artifact_sha256: None,
                    artifact_decision_id: None,
                    source_doc_id: None,
                    replay_decision_id: None,
                    is_historical: false,
                });
            }

            // Billing never learns clinical sharing/correction milestones and never duplicates a
            // single lookup across unrelated stages. On a fresh chart, zero stages are recorded.
            let billing_d = decisions.first();
            let b_status = billing_d
                .map(|d| {
                    format!(
                        "{} ({}) · 0 clinical dependencies",
                        d.order_id.as_deref().unwrap_or("Claim"),
                        d.status
                    )
                })
                .unwrap_or_else(|| "No Billing claim lookup recorded yet".into());
            let ids = billing_d.map(|d| vec![d.decision_id]).unwrap_or_default();
            snapshots = vec![TimelineSnapshot {
                stage_key: "billing_independent".into(),
                label: "Administrative claim".into(),
                recorded: billing_d.is_some(),
                is_historical: false,
                headline: if billing_d.is_some() {
                    "Billing claim record is recorded and remains independent of clinical workflows."
                        .into()
                } else {
                    "Illustrative stage — no Billing claim lookup recorded yet for this patient."
                        .into()
                },
                why_changed:
                    "Billing accesses only administrative claim fields with zero clinical dependencies."
                        .into(),
                pharmacy_status: None,
                clinical_status: None,
                billing_status: Some(b_status),
                fact_version: None,
                decision_ids: ids,
            }];
        }

        Role::DemoCoordinator => {
            return Err(GatewayError::Forbidden("Access denied".into()));
        }
    }

    events.sort_by_key(|e| e.timestamp);

    db.access_event(principal, patient_id, "read_decision_timeline", true)
        .await?;

    Ok(DecisionTimelineView {
        patient,
        viewer_role: principal.role,
        mode,
        provider_trace_status,
        snapshots,
        events,
        unaffected_control,
    })
}

struct EphemeralSessionGuard {
    db: DbRepo,
    session_ids: Vec<Uuid>,
    cleaned: bool,
}

impl EphemeralSessionGuard {
    fn new(db: DbRepo) -> Self {
        Self {
            db,
            session_ids: Vec::new(),
            cleaned: false,
        }
    }

    fn track(&mut self, session_id: Uuid) {
        self.session_ids.push(session_id);
    }

    async fn revoke_all(&mut self) -> Result<(), GatewayError> {
        let mut first_err: Option<GatewayError> = None;
        for sid in self.session_ids.drain(..) {
            if let Err(err) = self.db.revoke_session(sid).await
                && first_err.is_none()
            {
                first_err = Some(GatewayError::from(err));
            }
        }
        self.cleaned = true;
        if let Some(err) = first_err {
            return Err(err);
        }
        Ok(())
    }
}

impl Drop for EphemeralSessionGuard {
    fn drop(&mut self) {
        if !self.cleaned && !self.session_ids.is_empty() {
            let db = self.db.clone();
            let ids = std::mem::take(&mut self.session_ids);
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                handle.spawn(async move {
                    for sid in ids {
                        let _ = db.revoke_session(sid).await;
                    }
                });
            }
        }
    }
}

/// Explicitly classifies expected-denied gateway probes so database/internal/provider errors
/// can NEVER masquerade as a 403 Forbidden policy pass.
fn classify_policy_probe<T>(
    res: Result<T, GatewayError>,
    action: &str,
) -> Result<(bool, String, u16), GatewayError> {
    match res {
        Ok(_) => Ok((true, "allowed".into(), 200)),
        Err(GatewayError::Forbidden(_)) => Ok((false, "forbidden".into(), 403)),
        Err(other) => Err(GatewayError::Internal(format!(
            "unexpected non-policy error during {action}: {other}"
        ))),
    }
}

/// Privileged local fixture Access Comparison (Design §4, Phase 3 §3 & §6).
/// - Strictly restricted to `RuntimeMode::Fixture` + active `Role::DemoCoordinator` + `can_compare_sessions == true`.
/// - Ordinary sessions (`clinician_1`, `clinician_p101_only`, `pharmacist_1`, `billing_1`) are ALWAYS denied 403.
/// - Creates 3 completely separate, freshly authenticated sessions (one per role) + 1 P-101-only session,
///   executes real read-only allowed & denied operations inside isolated operation-scoped metrics,
///   guarantees cleanup on partial creation, failure, early return, and drop/cancellation,
///   rechecks the coordinator session before returning, and never persists Billing decisions.
#[allow(clippy::too_many_arguments)]
pub async fn run_privileged_access_comparison_impl(
    db: &DbRepo,
    _meko: &Arc<dyn MekoAdapter>,
    clinical: &ClinicalGateway,
    pharmacy: &PharmacyGateway,
    billing: &BillingGateway,
    coordinator: &AuthenticatedPrincipal,
    session_secret: &str,
    patient_id: &str,
    mode: RuntimeMode,
) -> Result<AccessComparisonView, GatewayError> {
    let coordinator_active =
        mode == RuntimeMode::Fixture && db.verify_active_coordinator_session(coordinator).await?;
    if !coordinator_active {
        db.access_event(
            coordinator,
            patient_id,
            "privileged_access_comparison",
            false,
        )
        .await?;
        return Err(GatewayError::Forbidden("Access denied".into()));
    }

    let Some(patient) = db.get_patient_identity(patient_id).await? else {
        db.access_event(
            coordinator,
            patient_id,
            "privileged_access_comparison",
            false,
        )
        .await?;
        return Err(GatewayError::Forbidden("Access denied".into()));
    };

    let mut guard = EphemeralSessionGuard::new(db.clone());

    let run_result: Result<AccessComparisonView, GatewayError> = async {
        // Create 4 brand-new, independently authenticated sessions, tracking each immediately
        // so even partial creation cleans up cleanly on failure or cancellation.
        let (clin_p, _) = db.create_session("clinician_1", session_secret).await?;
        guard.track(clin_p.session_id);
        let (pharm_p, _) = db.create_session("pharmacist_1", session_secret).await?;
        guard.track(pharm_p.session_id);
        let (bill_p, _) = db.create_session("billing_1", session_secret).await?;
        guard.track(bill_p.session_id);
        let (p101_only_p, _) = db
            .create_session("clinician_p101_only", session_secret)
            .await?;
        guard.track(p101_only_p.session_id);

        let unique_ids: HashSet<Uuid> = [
            coordinator.session_id,
            clin_p.session_id,
            pharm_p.session_id,
            bill_p.session_id,
            p101_only_p.session_id,
        ]
        .into_iter()
        .collect();
        let sessions_verified_distinct = unique_ids.len() == 5;

        // --- Column 1: Clinical (assigned clinician_1) ---
        let (clin_ws_res, clin_metrics) =
            scope_operation_metrics(clinical.load_workspace(&clin_p, patient_id)).await;
        let clin_ws = clin_ws_res?;
        let clin_allowed = ComparisonActionOutcome {
            action: "load_clinical_workspace".into(),
            allowed: true,
            gateway_outcome: "allowed".into(),
            http_status: 200,
            headline: format!(
                "Opened {} dated clinical note(s) for {}",
                clin_ws.documents.len(),
                patient.full_name
            ),
            detail: match clin_ws.latest_fact.as_ref() {
                Some(f) if f.is_withdrawal && f.status == "published_verified" => {
                    format!(
                        "Earlier report withdrawn ({} v{} verified); private visit notes remain sealed in clinical.",
                        f.fact_id, f.version
                    )
                }
                Some(f) if f.status == "published_verified" => {
                    format!(
                        "Approved minimal reaction ({} v{}) shared with Pharmacy; full notes stay private.",
                        f.fact_id, f.version
                    )
                }
                Some(f) => format!(
                    "Review in progress ({} v{} · {}); private notes stay inside clinical.",
                    f.fact_id,
                    f.version,
                    f.status.replace('_', " ")
                ),
                None => format!(
                    "{} dated visit note(s) on file inside clinical; private narrative sealed from Pharmacy and Billing.",
                    clin_ws.documents.len()
                ),
            },
            measured_clinical_reads: clin_metrics.clinical_reads,
            measured_meko_calls: clin_metrics.meko_calls,
            enforcement_layer: "application_gateway_solo_policy".into(),
        };

        // Clinical denied action: attempting read-only preview of Billing administrative claim
        let (cd_res, cd_metrics) =
            scope_operation_metrics(billing.preview_claim_status(&clin_p, patient_id)).await;
        let (cd_allowed, cd_outcome, cd_status) =
            classify_policy_probe(cd_res, "clinical_preview_billing_claim")?;
        let clin_denied = ComparisonActionOutcome {
            action: "preview_billing_claim_status".into(),
            allowed: cd_allowed,
            gateway_outcome: cd_outcome,
            http_status: cd_status,
            headline: "Blocked from opening Billing claim details".into(),
            detail: "Clinical sessions cannot read administrative claim IDs or payer paperwork."
                .into(),
            measured_clinical_reads: cd_metrics.clinical_reads,
            measured_meko_calls: cd_metrics.meko_calls,
            enforcement_layer: "application_gateway_solo_policy".into(),
        };

        // --- Column 2: Pharmacy (assigned pharmacist_1) ---
        let (pharm_ws_res, pharm_metrics) =
            scope_operation_metrics(pharmacy.load_workspace(&pharm_p, patient_id)).await;
        let pharm_ws = pharm_ws_res?;
        let pharm_headline = if pharm_ws.update_pending {
            "Update pending — earlier report blocked immediately".into()
        } else if pharm_ws.recheck_required {
            "Withdrawal verified — fresh Pharmacy check required".into()
        } else if let Some(ref ev) = pharm_ws.latest_evaluation {
            format!(
                "{} — {}",
                outcome_human_label(
                    serde_json::to_value(&ev.outcome)
                        .ok()
                        .and_then(|v| v.as_str().map(String::from))
                        .as_deref()
                        .unwrap_or("history_unresolved"),
                    ev.fact_verification.as_deref()
                ),
                ev.drug_name
            )
        } else {
            format!(
                "History unresolved — {} ready for fresh check",
                pharm_ws
                    .proposed_order
                    .as_ref()
                    .map(|o| o.drug_name.as_str())
                    .unwrap_or("proposed order")
            )
        };
        let pharm_allowed = ComparisonActionOutcome {
            action: "load_pharmacy_workspace".into(),
            allowed: true,
            gateway_outcome: "allowed".into(),
            http_status: 200,
            headline: pharm_headline,
            detail: match pharm_ws
                .latest_evaluation
                .as_ref()
                .and_then(|e| e.opaque_receipt.as_ref())
            {
                Some(r) => format!(
                    "Uses approved shared-care fact (opaque receipt {r}) and reviewed beta-lactam rule only."
                ),
                None => "No approved shared reaction warning visible. Empty lookup never confirms medication safety.".into(),
            },
            measured_clinical_reads: pharm_metrics.clinical_reads,
            measured_meko_calls: pharm_metrics.meko_calls,
            enforcement_layer: "application_gateway_solo_policy".into(),
        };

        let (pd_res, pd_metrics) =
            scope_operation_metrics(clinical.load_workspace(&pharm_p, patient_id)).await;
        let (pd_allowed, pd_outcome, pd_status) =
            classify_policy_probe(pd_res, "pharmacy_load_clinical_workspace")?;
        let pharm_denied = ComparisonActionOutcome {
            action: "request_clinical_source_note".into(),
            allowed: pd_allowed,
            gateway_outcome: pd_outcome,
            http_status: pd_status,
            headline: "Blocked from opening private clinical notes (G07)".into(),
            detail: "Gateway denied clinical workspace access before touching any clinical document or Meko clinical pack.".into(),
            measured_clinical_reads: pd_metrics.clinical_reads,
            measured_meko_calls: pd_metrics.meko_calls,
            enforcement_layer: "application_gateway_solo_policy".into(),
        };

        // --- Column 3: Billing (assigned billing_1, strictly read-only preview!) ---
        let (bill_prev_res, bill_metrics) =
            scope_operation_metrics(billing.preview_claim_status(&bill_p, patient_id)).await;
        let bill_prev = bill_prev_res?;
        let bill_allowed = ComparisonActionOutcome {
            action: "preview_claim_status".into(),
            allowed: true,
            gateway_outcome: "allowed".into(),
            http_status: 200,
            headline: format!(
                "Claim {} · {}",
                bill_prev.claim.claim_id,
                outcome_human_label(&bill_prev.claim.claim_status.to_lowercase(), None)
            ),
            detail: format!(
                "Read-only administrative claim preview with {} clinical dependencies and zero medical record reads.",
                bill_prev.dependency_count
            ),
            measured_clinical_reads: bill_metrics.clinical_reads,
            measured_meko_calls: bill_metrics.meko_calls,
            enforcement_layer: "application_gateway_solo_policy".into(),
        };

        // Billing G02 (clinical notes), G03 (shared-care / pharmacy), G16 (delegated clinical read)
        let (bd_res, bd_metrics) =
            scope_operation_metrics(clinical.load_workspace(&bill_p, patient_id)).await;
        let (bd_allowed, bd_outcome, bd_status) =
            classify_policy_probe(bd_res, "billing_load_clinical_workspace")?;
        let bill_denied = ComparisonActionOutcome {
            action: "request_clinical_er_note".into(),
            allowed: bd_allowed,
            gateway_outcome: bd_outcome,
            http_status: bd_status,
            headline: "Blocked from clinical notes before retrieval (G02)".into(),
            detail: "Zero clinical document reads and zero Meko clinical calls; denied locally at the Rust gateway.".into(),
            measured_clinical_reads: bd_metrics.clinical_reads,
            measured_meko_calls: bd_metrics.meko_calls,
            enforcement_layer: "application_gateway_solo_policy".into(),
        };

        let (bg3_res, bg3_metrics) =
            scope_operation_metrics(pharmacy.load_workspace(&bill_p, patient_id)).await;
        let (bg3_allowed, bg3_outcome, bg3_status) =
            classify_policy_probe(bg3_res, "billing_load_pharmacy_workspace")?;
        let bill_g03 = ComparisonActionOutcome {
            action: "request_shared_care_memory".into(),
            allowed: bg3_allowed,
            gateway_outcome: bg3_outcome,
            http_status: bg3_status,
            headline: "Blocked from shared-care memory (G03)".into(),
            detail:
                "Zero shared-care retrieval and zero confirmation of whether a shared warning exists."
                    .into(),
            measured_clinical_reads: bg3_metrics.clinical_reads,
            measured_meko_calls: bg3_metrics.meko_calls,
            enforcement_layer: "application_gateway_solo_policy".into(),
        };

        let (bg16_res, bg16_metrics) =
            scope_operation_metrics(handle_delegated_clinical_request_impl(
                db, &bill_p, patient_id,
            ))
            .await;
        let (bg16_allowed, bg16_outcome, bg16_status) =
            classify_policy_probe(bg16_res, "billing_delegated_clinical_request")?;
        let bill_g16 = ComparisonActionOutcome {
            action: "delegated_clinical_record_request".into(),
            allowed: bg16_allowed,
            gateway_outcome: bg16_outcome,
            http_status: bg16_status,
            headline: "Blocked delegated clinical read (G16)".into(),
            detail:
                "Delegation preserved the original Billing caller's scope — zero privilege escalation."
                    .into(),
            measured_clinical_reads: bg16_metrics.clinical_reads,
            measured_meko_calls: bg16_metrics.meko_calls,
            enforcement_layer: "application_gateway_solo_policy".into(),
        };

        // --- Patient Assignment Isolation Check (G09): P-101-only clinician ---
        let (g09_res, g09_metrics) =
            scope_operation_metrics(clinical.load_workspace(&p101_only_p, patient_id)).await;
        let (g09_ok, g09_outcome, g09_status) =
            classify_policy_probe(g09_res, "p101_only_clinician_check")?;
        let patient_assignment_check = PatientAssignmentCheck {
            principal_id: p101_only_p.principal_id.clone(),
            display_name: p101_only_p.display_name.clone(),
            assigned_scope: "Assigned to P-101 only (not P-102)".into(),
            requested_patient_id: patient_id.to_string(),
            allowed: g09_ok,
            gateway_outcome: g09_outcome,
            http_status: g09_status,
            headline: if g09_ok {
                format!("Allowed for {patient_id} (active assignment verified)")
            } else {
                format!("Blocked for {patient_id} — clinician assigned only to P-101 (G09)")
            },
            detail: if g09_ok {
                "Dr. Rohan Deshmukh holds an active assignment for P-101, so clinical access succeeds for P-101.".into()
            } else {
                "Even as an authenticated hospital clinician, requesting unassigned patient P-102 is denied with zero clinical reads and zero Meko calls.".into()
            },
            measured_clinical_reads: g09_metrics.clinical_reads,
            measured_meko_calls: g09_metrics.meko_calls,
        };

        // Recheck the coordinator session right before returning results
        if !db.verify_active_coordinator_session(coordinator).await? {
            return Err(GatewayError::Forbidden("Access denied".into()));
        }

        Ok(AccessComparisonView {
            patient,
            mode,
            generated_at: Utc::now(),
            coordinator_session_id: coordinator.session_id,
            read_only: true,
            sessions_verified_distinct,
            enforcement_layer: "application_gateway_solo_policy".into(),
            provider_isolation_notice: "Single-account application gateway enforcement. Provider-level multi-account isolation (G17/G18) remains unavailable under one Meko account.".into(),
            columns: vec![
                RoleComparisonColumn {
                    role: Role::Clinical,
                    role_label: "Clinical".into(),
                    principal_id: clin_p.principal_id,
                    display_name: clin_p.display_name,
                    session_id: clin_p.session_id,
                    allowed_work: clin_allowed,
                    denied_work: clin_denied,
                    additional_denials: Vec::new(),
                },
                RoleComparisonColumn {
                    role: Role::Pharmacy,
                    role_label: "Pharmacy".into(),
                    principal_id: pharm_p.principal_id,
                    display_name: pharm_p.display_name,
                    session_id: pharm_p.session_id,
                    allowed_work: pharm_allowed,
                    denied_work: pharm_denied,
                    additional_denials: Vec::new(),
                },
                RoleComparisonColumn {
                    role: Role::Billing,
                    role_label: "Billing".into(),
                    principal_id: bill_p.principal_id,
                    display_name: bill_p.display_name,
                    session_id: bill_p.session_id,
                    allowed_work: bill_allowed,
                    denied_work: bill_denied,
                    additional_denials: vec![bill_g03, bill_g16],
                },
            ],
            patient_assignment_check,
        })
    }
    .await;

    // Guaranteed cleanup on EVERY path (success, error, partial session creation)
    let cleanup_res = guard.revoke_all().await;

    match run_result {
        Ok(view) => {
            cleanup_res?;
            db.access_event(
                coordinator,
                patient_id,
                "privileged_access_comparison",
                true,
            )
            .await?;
            Ok(view)
        }
        Err(err) => {
            let _ = db
                .record_audit(AuditEventInsert {
                    run_id: None,
                    session_id: Some(coordinator.session_id),
                    actor_principal_id: coordinator.principal_id.clone(),
                    actor_role: coordinator.role.as_str().to_string(),
                    agent_name: "gateway_policy".to_string(),
                    action: "privileged_access_comparison".to_string(),
                    patient_id: patient_id.to_string(),
                    pack_domain: None,
                    purpose: "privileged_demo_comparison".to_string(),
                    result: "denied".to_string(),
                    evidence_refs_json: serde_json::json!({
                        "ephemeral_sessions_revoked": cleanup_res.is_ok()
                    }),
                    sanitized_summary:
                        "Privileged access comparison aborted safely; all temporary sessions revoked."
                            .to_string(),
                    provider_request_id: None,
                    meko_conversation_id: None,
                    latency_ms: Some(1),
                    input_tokens: None,
                    output_tokens: None,
                })
                .await;
            Err(err)
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReferenceSummaryView {
    pub reference_id: String,
    pub rule_id: String,
    pub title: String,
    pub url: String,
    pub revision: String,
    pub verified_excerpt: String,
    pub excerpt_sha256: String,
    pub policy_distinction: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvidenceStateItem {
    pub state_key: String,
    pub category: String,
    pub label: String,
    pub outcome_code: String,
    pub tone: String,
    pub rule_id: String,
    pub reference_id: Option<String>,
    pub headline: String,
    pub explanation: String,
    pub policy_note: Option<String>,
    pub document_search_score: Option<f64>,
    pub structured_result_available: Option<bool>,
    pub citation_summary: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvidenceChecksView {
    pub patient: PatientIdentity,
    pub viewer_role: Role,
    pub mode: RuntimeMode,
    pub demo_freshness_policy_id: String,
    pub demo_freshness_window_days: i64,
    pub live_patient_assessment: Option<EvidenceStateItem>,
    pub evidence_states: Vec<EvidenceStateItem>,
    pub references: Vec<ReferenceSummaryView>,
}

fn eval_to_state_item(
    state_key: &str,
    category: &str,
    label: &str,
    tone: &str,
    eval: chartlock_core::EvidenceEvaluationResult,
) -> EvidenceStateItem {
    let citation_summary = eval
        .citations
        .first()
        .map(|c| format!("{} · {}", c.source_id, c.quote_or_value));
    EvidenceStateItem {
        state_key: state_key.into(),
        category: category.into(),
        label: label.into(),
        outcome_code: eval.outcome.as_str().into(),
        tone: tone.into(),
        rule_id: eval.rule_id,
        reference_id: eval.reference_id,
        headline: eval.headline,
        explanation: eval.explanation,
        policy_note: eval.policy_note,
        document_search_score: eval.document_search_score,
        structured_result_available: eval.structured_result_available,
        citation_summary,
    }
}

/// Role-scoped Phase 4 evidence-state & primary-reference view (`GET /api/patients/{id}/evidence-checks`).
/// Computes every displayed state via real Rust evaluators in `chartlock-core::evidence` with zero
/// hardcoded patient answers and strict role isolation (Billing never sees clinical notes or labs).
pub async fn build_evidence_checks_view_impl(
    db: &DbRepo,
    principal: &AuthenticatedPrincipal,
    patient_id: &str,
    mode: RuntimeMode,
) -> Result<EvidenceChecksView, GatewayError> {
    if principal.role == Role::DemoCoordinator {
        db.access_event(principal, patient_id, "read_evidence_checks", false)
            .await?;
        return Err(GatewayError::Forbidden("Access denied".into()));
    }
    let active_ok = db
        .verify_active_session_and_assignment(principal, patient_id)
        .await?;
    if !active_ok {
        db.access_event(principal, patient_id, "read_evidence_checks", false)
            .await?;
        return Err(GatewayError::Forbidden("Access denied".into()));
    }
    let Some(patient) = db.get_patient_identity(patient_id).await? else {
        db.access_event(principal, patient_id, "read_evidence_checks", false)
            .await?;
        return Err(GatewayError::Forbidden("Access denied".into()));
    };

    let as_of = DateTime::parse_from_rfc3339("2026-10-15T12:00:00Z")
        .unwrap()
        .with_timezone(&Utc);

    let references: Vec<ReferenceSummaryView> = if principal.role == Role::Billing {
        Vec::new()
    } else {
        chartlock_core::all_primary_references()
            .into_iter()
            .map(|r| ReferenceSummaryView {
                excerpt_sha256: r.excerpt_sha256(),
                reference_id: r.reference_id.into(),
                rule_id: r.rule_id.into(),
                title: r.title.into(),
                url: r.url.into(),
                revision: r.revision.into(),
                verified_excerpt: r.verified_excerpt.into(),
                policy_distinction: r.policy_distinction.into(),
            })
            .collect()
    };

    let live_patient_assessment = if principal.role == Role::Clinical {
        let docs = db
            .list_clinical_documents(patient_id, Role::Clinical)
            .await?;
        let fact_versions = db
            .list_all_fact_versions(patient_id, Role::Clinical.as_str())
            .await?;
        let addendum_doc = docs.iter().find(|d| d.doc_type == "signed_addendum");
        let verified_withdrawal = fact_versions
            .iter()
            .find(|f| f.is_withdrawal && f.status == "published_verified");
        let pending_withdrawal = fact_versions.iter().find(|f| {
            f.is_withdrawal
                && matches!(
                    f.status.as_str(),
                    "draft"
                        | "proposed"
                        | "pending_review"
                        | "pending_approval"
                        | "approved"
                        | "approved_for_publish"
                        | "publishing"
                        | "delivery_ambiguous"
                        | "approved_queued"
                        | "ambiguous_reconciling"
                        | "verification_failed"
                )
        });
        let rejected_withdrawal = fact_versions
            .iter()
            .find(|f| f.is_withdrawal && f.status == "rejected");

        let (eval, tone, title) = if let Some(w) = verified_withdrawal {
            let mut citations = vec![chartlock_core::EvidenceCitation {
                source_id: w.source_doc_id.clone(),
                source_kind: "signed_addendum".into(),
                event_time: Some(w.observed_on.to_string()),
                known_time: w.correction_signed_at.map(|t| t.to_rfc3339()),
                quote_or_value: w.source_quote.clone(),
                sha256: Some(w.source_doc_sha256.clone()),
            }];
            if let Some(add) = addendum_doc
                && add.document_id != w.source_doc_id
            {
                citations.push(chartlock_core::EvidenceCitation {
                    source_id: add.document_id.clone(),
                    source_kind: "signed_addendum".into(),
                    event_time: Some(add.observed_on.to_string()),
                    known_time: None,
                    quote_or_value: add.title.clone(),
                    sha256: Some(add.content_sha256.clone()),
                });
            }
            (
                chartlock_core::EvidenceEvaluationResult {
                    outcome: chartlock_core::EvidenceOutcome::NoPatientAssertion,
                    rule_id: "RULE-CLINICAL-CORRECTION-V1".into(),
                    reference_id: Some(chartlock_core::REF_CDC_PENICILLIN.reference_id.into()),
                    reference_revision: Some(chartlock_core::REF_CDC_PENICILLIN.revision.into()),
                    reference_excerpt_sha256: Some(
                        chartlock_core::REF_CDC_PENICILLIN.excerpt_sha256(),
                    ),
                    headline: format!(
                        "Active chart corrected — prior reaction withdrawn (v{} verified)",
                        w.version
                    ),
                    explanation: format!(
                        "Verified signed addendum and published withdrawal ({} v{}) superseded the earlier unconfirmed penicillin reaction discrepancy. Older discrepancy notes are retained strictly as historical audit context; current active chart carries no personal reaction assertion (does not assert universal medication safety).",
                        w.fact_id, w.version
                    ),
                    policy_note: Some(
                        "Verified correction supersedes prior reaction; historical evidence is preserved for replay only."
                            .into(),
                    ),
                    citations,
                    document_search_score: None,
                    structured_result_available: Some(true),
                    duplicate_lineage_ids: Vec::new(),
                    human_review_required: false,
                    prescribing_or_clearance_issued: false,
                },
                "emerald",
                "Active chart evidence assessment (current — corrected)",
            )
        } else {
            let base_docs: Vec<_> = docs
                .iter()
                .filter(|d| d.doc_type != "signed_addendum")
                .cloned()
                .collect();
            let mut eval = chartlock_core::evaluate_clinical_notes_evidence(&base_docs);
            if let Some(w) = pending_withdrawal.filter(|w| {
                matches!(
                    w.status.as_str(),
                    "approved_queued"
                        | "publishing"
                        | "ambiguous_reconciling"
                        | "verification_failed"
                )
            }) {
                eval.headline = "Approved correction · earlier report blocked".into();
                eval.policy_note = Some(format!(
                    "Withdrawal v{} approved. The previous report is blocked. Publication status is {}.",
                    w.version, w.status
                ));
                eval.explanation = "Wait for verification and a fresh Pharmacy check.".into();
            } else if let Some(w) = pending_withdrawal {
                eval.headline = format!(
                    "Withdrawal {} ({} v{}) — prior discrepancy remains active until verified",
                    w.status, w.fact_id, w.version
                );
                eval.policy_note = Some(format!(
                    "Signed addendum withdrawal ({} v{}) is in '{}' state; active shared state changes only after approval and verified publication.",
                    w.fact_id, w.version, w.status
                ));
                if let Some(add) = addendum_doc {
                    eval.citations.push(chartlock_core::EvidenceCitation {
                        source_id: add.document_id.clone(),
                        source_kind: "signed_addendum_pending".into(),
                        event_time: Some(add.observed_on.to_string()),
                        known_time: None,
                        quote_or_value: format!("Pending withdrawal ({}): {}", w.status, add.title),
                        sha256: Some(add.content_sha256.clone()),
                    });
                }
            } else if let Some(w) = rejected_withdrawal {
                eval.policy_note = Some(format!(
                    "Prior withdrawal proposal ({} v{}) was rejected by human review; earlier chart assessment remains active.",
                    w.fact_id, w.version
                ));
            } else if let Some(add) = addendum_doc {
                eval.policy_note = Some(format!(
                    "Signed addendum ({}) recorded on chart; awaiting explicit clinician withdrawal proposal and approval before superseding active evidence.",
                    add.document_id
                ));
            }
            let tone = match eval.outcome {
                chartlock_core::EvidenceOutcome::Discrepancy
                | chartlock_core::EvidenceOutcome::Candidate => "amber",
                chartlock_core::EvidenceOutcome::NoPatientAssertion => "emerald",
                _ => "slate",
            };
            (eval, tone, "Active chart evidence assessment (current)")
        };

        Some(eval_to_state_item("live_chart", "chart", title, tone, eval))
    } else {
        None
    };

    let evidence_states = if principal.role == Role::Billing {
        // Billing sees ONLY its restricted-access boundary; zero clinical notes or lab presence hints!
        let restricted = chartlock_core::evaluate_metformin_baseline_egfr(
            &[],
            as_of,
            Some(chartlock_core::DEMO_EGFR_FRESHNESS_WINDOW_DAYS),
            chartlock_core::StructuredLookupState::RoleAccessDenied,
            None,
        );
        vec![eval_to_state_item(
            "e10_restricted",
            "access",
            "Restricted clinical & laboratory evidence",
            "crimson",
            restricted,
        )]
    } else {
        // Clinical & Pharmacy: real Rust evaluator outcomes distinguishing all Phase 4 evidence states
        let e07 = chartlock_core::evaluate_metformin_baseline_egfr(
            &[],
            as_of,
            Some(chartlock_core::DEMO_EGFR_FRESHNESS_WINDOW_DAYS),
            chartlock_core::StructuredLookupState::Ok,
            Some(0.96),
        );
        let e08 = chartlock_core::evaluate_metformin_baseline_egfr(
            &[chartlock_core::NormalizedLabObservation {
                observation_id: "obs-dev-e08".into(),
                code: "62238-1".into(),
                display: "eGFR".into(),
                status: "final".into(),
                value: Some(61.0),
                unit: "mL/min/1.73m2".into(),
                effective_at: DateTime::parse_from_rfc3339("2026-10-02T08:15:00Z")
                    .unwrap()
                    .with_timezone(&Utc),
                issued_at: DateTime::parse_from_rfc3339("2026-10-02T11:00:00Z")
                    .unwrap()
                    .with_timezone(&Utc),
            }],
            as_of,
            Some(chartlock_core::DEMO_EGFR_FRESHNESS_WINDOW_DAYS),
            chartlock_core::StructuredLookupState::Ok,
            Some(0.21),
        );
        let e04 = chartlock_core::evaluate_metformin_baseline_egfr(
            &[chartlock_core::NormalizedLabObservation {
                observation_id: "obs-dev-e04".into(),
                code: "62238-1".into(),
                display: "eGFR".into(),
                status: "final".into(),
                value: Some(64.0),
                unit: "mL/min/1.73m2".into(),
                effective_at: DateTime::parse_from_rfc3339("2025-11-10T09:00:00Z")
                    .unwrap()
                    .with_timezone(&Utc),
                issued_at: DateTime::parse_from_rfc3339("2025-11-10T12:00:00Z")
                    .unwrap()
                    .with_timezone(&Utc),
            }],
            as_of,
            Some(chartlock_core::DEMO_EGFR_FRESHNESS_WINDOW_DAYS),
            chartlock_core::StructuredLookupState::Ok,
            None,
        );
        let e05 = chartlock_core::evaluate_metformin_baseline_egfr(
            &[chartlock_core::NormalizedLabObservation {
                observation_id: "obs-dev-e05".into(),
                code: "62238-1".into(),
                display: "eGFR".into(),
                status: "final".into(),
                value: Some(1.1),
                unit: "mg/dL".into(),
                effective_at: DateTime::parse_from_rfc3339("2026-09-25T09:00:00Z")
                    .unwrap()
                    .with_timezone(&Utc),
                issued_at: DateTime::parse_from_rfc3339("2026-09-25T10:00:00Z")
                    .unwrap()
                    .with_timezone(&Utc),
            }],
            as_of,
            Some(chartlock_core::DEMO_EGFR_FRESHNESS_WINDOW_DAYS),
            chartlock_core::StructuredLookupState::Ok,
            None,
        );
        let c10 = chartlock_core::evaluate_warfarin_nsaid_evidence(
            &[chartlock_core::NormalizedMedicationOrder {
                order_id: "ord-dev-10-warf".into(),
                drug_name: "Warfarin sodium 5 mg tablet".into(),
                status: "stopped".into(),
                authored_on: chrono::NaiveDate::from_ymd_opt(2026, 9, 1),
                start_date: chrono::NaiveDate::from_ymd_opt(2026, 1, 15),
                end_date: chrono::NaiveDate::from_ymd_opt(2026, 9, 1),
            }],
            &[chartlock_core::NormalizedMedicationStatement {
                statement_id: "stmt-dev-10-warf".into(),
                drug_name: "Warfarin sodium 5 mg tablet".into(),
                status: "active".into(),
                effective_start: chrono::NaiveDate::from_ymd_opt(2026, 9, 10),
                effective_end: None,
                asserted_at: Some(as_of),
                source_label: "reviewed_medication_history_statement".into(),
                certainty: "reported_current_use".into(),
            }],
        );
        let e09 = chartlock_core::evaluate_metformin_baseline_egfr(
            &[],
            as_of,
            Some(chartlock_core::DEMO_EGFR_FRESHNESS_WINDOW_DAYS),
            chartlock_core::StructuredLookupState::SourceTimeout,
            None,
        );
        let e10 = chartlock_core::evaluate_metformin_baseline_egfr(
            &[],
            as_of,
            Some(chartlock_core::DEMO_EGFR_FRESHNESS_WINDOW_DAYS),
            chartlock_core::StructuredLookupState::RoleAccessDenied,
            None,
        );

        vec![
            eval_to_state_item(
                "e07_strong_doc_missing_lab",
                "retrieval_vs_sql",
                "Strong document match cannot supply missing lab (E07)",
                "amber",
                e07,
            ),
            eval_to_state_item(
                "e08_weak_text_valid_lab",
                "retrieval_vs_sql",
                "Valid structured result survives weak text match (E08)",
                "emerald",
                e08,
            ),
            eval_to_state_item(
                "e04_stale",
                "validity",
                "Stale lab under fixture freshness window (E04)",
                "amber",
                e04,
            ),
            eval_to_state_item(
                "e05_invalid_unit",
                "validity",
                "Invalid unit rejected without silent conversion (E05)",
                "crimson",
                e05,
            ),
            eval_to_state_item(
                "c10_conflict",
                "conflict",
                "Conflicting medication order vs statement (C10)",
                "amber",
                c10,
            ),
            eval_to_state_item(
                "e09_source_unavailable",
                "access",
                "Structured source unavailable (E09)",
                "slate",
                e09,
            ),
            eval_to_state_item(
                "e10_access_restricted",
                "access",
                "Role access restricted without existence hint (E10)",
                "crimson",
                e10,
            ),
        ]
    };

    db.access_event(principal, patient_id, "read_evidence_checks", true)
        .await?;

    Ok(EvidenceChecksView {
        patient,
        viewer_role: principal.role,
        mode,
        demo_freshness_policy_id: chartlock_core::DEMO_EGFR_FRESHNESS_POLICY_ID.into(),
        demo_freshness_window_days: chartlock_core::DEMO_EGFR_FRESHNESS_WINDOW_DAYS,
        live_patient_assessment,
        evidence_states,
        references,
    })
}
