use chartlock_core::{
    AuthenticatedPrincipal, BillingClaim, ClinicalDocument, FactLifecycleState, POLICY_VERSION,
    PackDomain, PatientIdentity, PatientProfile, ProposedMedicationOrder, Role, RuntimeMode,
    ShareableFactPayload, patient_fixture_scope,
};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use sqlx::{PgPool, Postgres, Row, Transaction};
use thiserror::Error;
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Error)]
pub enum DbError {
    #[error("database error: {0}")]
    Sqlx(#[from] sqlx::Error),
    #[error("unauthorized: {0}")]
    Unauthorized(String),
    #[error("forbidden: {0}")]
    Forbidden(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("stale source revision: expected {expected}, current {current}")]
    StaleSource { expected: String, current: String },
    #[error("duplicate decision or publication already exists for {0}")]
    DuplicateDecision(String),
    #[error("invalid state: {0}")]
    InvalidState(String),
    #[error("withdrawn evidence: {0}")]
    WithdrawnEvidence(String),
    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Review {
    pub run_id: Uuid,
    pub mode: RuntimeMode,
    pub comparison_sha256: String,
    pub destination: String,
    pub audience: String,
    pub policy: String,
    pub canonical: String,
    pub digest: String,
    #[serde(default)]
    pub supersedes_version: Option<i32>,
    #[serde(default)]
    pub supersedes_digest: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FactVersionRecord {
    pub review: Review,
    pub fact_id: String,
    pub version: i32,
    pub patient_id: String,
    pub kind: String,
    pub substance: String,
    pub manifestation: String,
    pub verification: String,
    pub observed_on: NaiveDate,
    pub receipt: String,
    pub status: String,
    #[serde(default)]
    pub supersedes_version: Option<i32>,
    #[serde(default)]
    pub is_withdrawal: bool,
    #[serde(default)]
    pub correction_reason: Option<String>,
    #[serde(default)]
    pub correction_signer: Option<String>,
    #[serde(default)]
    pub correction_signed_at: Option<DateTime<Utc>>,
    pub source_doc_id: String,
    pub source_doc_version: i32,
    pub source_doc_sha256: String,
    pub source_quote: String,
    pub source_offset_start: i32,
    pub source_offset_end: i32,
    pub comparison_doc_id: String,
    pub comparison_doc_version: i32,
    pub comparison_quote: String,
    pub approved_payload_json: serde_json::Value,
    pub approved_payload_sha256: String,
    pub extraction_provider: String,
    pub extraction_model: String,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutboxJob {
    #[serde(skip)]
    pub changed_at: DateTime<Utc>,
    pub delivery_started: bool,
    #[serde(skip)]
    pub verified_destination: Option<String>,
    #[serde(skip)]
    pub verified_run: Option<Uuid>,
    pub outbox_id: Uuid,
    pub publication_id: String,
    pub fact_id: String,
    pub fact_version: i32,
    pub patient_id: String,
    pub destination_pack_domain: String,
    pub approved_payload_json: serde_json::Value,
    pub approved_payload_sha256: String,
    pub state: String,
    pub attempt_count: i32,
    pub max_attempts: i32,
    pub meko_conversation_id: Option<String>,
    pub remote_memory_id: Option<String>,
    pub add_to_promote_ms: Option<i64>,
    pub promote_to_visible_ms: Option<i64>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEventInsert {
    pub run_id: Option<Uuid>,
    pub session_id: Option<Uuid>,
    pub actor_principal_id: String,
    pub actor_role: String,
    pub agent_name: String,
    pub action: String,
    pub patient_id: String,
    pub pack_domain: Option<String>,
    pub purpose: String,
    pub result: String,
    pub evidence_refs_json: serde_json::Value,
    pub sanitized_summary: String,
    pub provider_request_id: Option<String>,
    pub meko_conversation_id: Option<String>,
    pub latency_ms: Option<i64>,
    pub input_tokens: Option<i32>,
    pub output_tokens: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEventView {
    pub event_id: Uuid,
    pub run_id: Option<Uuid>,
    pub actor_principal_id: String,
    pub actor_role: String,
    pub agent_name: String,
    pub action: String,
    pub patient_id: String,
    pub pack_domain: Option<String>,
    pub purpose: String,
    pub result: String,
    pub sanitized_summary: String,
    pub provider_request_id: Option<String>,
    pub meko_conversation_id: Option<String>,
    pub latency_ms: Option<i64>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecisionRecord {
    pub decision_id: Uuid,
    pub patient_id: String,
    pub run_id: Option<Uuid>,
    pub role: String,
    pub order_id: Option<String>,
    pub rule_id: String,
    pub rule_version: String,
    pub outcome: String,
    pub fact_id: Option<String>,
    pub fact_version: Option<i32>,
    pub fact_digest: Option<String>,
    pub receipt_json: serde_json::Value,
    pub status: String,
    pub meko_trace_ref: Option<String>,
    pub artifact_sha256: Option<String>,
    pub created_at: DateTime<Utc>,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub publication_id: Option<String>,
    #[serde(default)]
    pub evidence_snapshot_json: serde_json::Value,
    #[serde(default)]
    pub outdated_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub outdated_reason: Option<String>,
    #[serde(default)]
    pub outdated_by_fact_id: Option<String>,
    #[serde(default)]
    pub outdated_by_fact_version: Option<i32>,
    #[serde(default)]
    pub superseded_by_decision_id: Option<Uuid>,
    #[serde(default)]
    pub artifact_filename: Option<String>,
    #[serde(default)]
    pub artifact_content_hash: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecisionDependencyInsert {
    pub depends_on_fact_id: Option<String>,
    pub depends_on_fact_version: Option<i32>,
    pub depends_on_publication_id: Option<String>,
    pub depends_on_decision_id: Option<Uuid>,
    pub dependency_kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecisionDependencyRecord {
    pub decision_id: Uuid,
    pub depends_on_fact_id: Option<String>,
    pub depends_on_fact_version: Option<i32>,
    pub depends_on_publication_id: Option<String>,
    pub depends_on_decision_id: Option<Uuid>,
    pub dependency_kind: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalRecord {
    pub approval_id: Uuid,
    pub publication_id: String,
    pub fact_id: String,
    pub fact_version: i32,
    pub patient_id: String,
    pub actor_principal_id: String,
    pub actor_display_name: Option<String>,
    pub decision: String,
    pub reason: Option<String>,
    pub destination_domain: String,
    pub policy_version: String,
    pub expected_source_sha256: String,
    pub approved_payload_sha256: String,
    pub decided_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct ExpectedDecisionEvidence {
    pub mode: RuntimeMode,
    pub active_fact: Option<(String, i32, String, String)>,
    pub captured_max_published_version: Option<i32>,
    pub parent_decision_id: Option<Uuid>,
    pub supersedes_decision_id: Option<Uuid>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecisionIntegrityRecord {
    pub decision_id: Uuid,
    pub patient_id: String,
    pub role: String,
    pub seal_version: String,
    pub seal_sha256: String,
    pub dependencies_sha256: String,
    pub approval_id: Option<Uuid>,
    pub approval_sha256: Option<String>,
    pub artifact_canonical_bytes: Option<Vec<u8>>,
    pub sealed_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct DecisionIntegrityInsert {
    pub seal_version: String,
    pub seal_sha256: String,
    pub dependencies_sha256: String,
    pub approval_id: Option<Uuid>,
    pub approval_sha256: Option<String>,
    pub artifact_canonical_bytes: Option<Vec<u8>>,
}

/// Recursively normalizes JSON objects with sorted keys so hashing is deterministic
/// before and after PostgreSQL JSONB round-trips.
pub fn canonicalize_json(value: &serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let mut out = serde_json::Map::new();
            for k in keys {
                out.insert(k.clone(), canonicalize_json(&map[k]));
            }
            serde_json::Value::Object(out)
        }
        serde_json::Value::Array(arr) => {
            serde_json::Value::Array(arr.iter().map(canonicalize_json).collect())
        }
        other => other.clone(),
    }
}

pub fn canonical_json_bytes(value: &serde_json::Value) -> Result<Vec<u8>, DbError> {
    Ok(serde_json::to_vec(&canonicalize_json(value))?)
}

pub fn compute_dependencies_sha256(deps: &[DecisionDependencyInsert]) -> Result<String, DbError> {
    let mut normalized: Vec<serde_json::Value> = deps
        .iter()
        .map(|d| {
            serde_json::json!({
                "dependency_kind": d.dependency_kind,
                "depends_on_decision_id": d.depends_on_decision_id,
                "depends_on_fact_id": d.depends_on_fact_id,
                "depends_on_fact_version": d.depends_on_fact_version,
                "depends_on_publication_id": d.depends_on_publication_id,
            })
        })
        .collect();
    normalized.sort_by_key(|a| a.to_string());
    let bytes = canonical_json_bytes(&serde_json::Value::Array(normalized))?;
    Ok(chartlock_core::sha256_hex(&bytes))
}

pub fn compute_dependencies_records_sha256(
    deps: &[DecisionDependencyRecord],
) -> Result<String, DbError> {
    let inserts: Vec<DecisionDependencyInsert> = deps
        .iter()
        .map(|d| DecisionDependencyInsert {
            depends_on_fact_id: d.depends_on_fact_id.clone(),
            depends_on_fact_version: d.depends_on_fact_version,
            depends_on_publication_id: d.depends_on_publication_id.clone(),
            depends_on_decision_id: d.depends_on_decision_id,
            dependency_kind: d.dependency_kind.clone(),
        })
        .collect();
    compute_dependencies_sha256(&inserts)
}

pub fn compute_approval_sha256(approval: &ApprovalRecord) -> Result<String, DbError> {
    let val = serde_json::json!({
        "approval_id": approval.approval_id,
        "publication_id": approval.publication_id,
        "fact_id": approval.fact_id,
        "fact_version": approval.fact_version,
        "patient_id": approval.patient_id,
        "actor_principal_id": approval.actor_principal_id,
        "decision": approval.decision,
        "policy_version": approval.policy_version,
        "expected_source_sha256": approval.expected_source_sha256,
        "approved_payload_sha256": approval.approved_payload_sha256,
        "decided_at_micros": approval.decided_at.timestamp_micros(),
    });
    Ok(chartlock_core::sha256_hex(&canonical_json_bytes(&val)?))
}

pub fn compute_decision_seal(
    decision: &DecisionRecord,
    dependencies_sha256: &str,
    approval_id: Option<Uuid>,
    approval_sha256: Option<&str>,
    artifact_canonical_bytes: Option<&[u8]>,
) -> Result<String, DbError> {
    let artifact_bytes_sha256 = artifact_canonical_bytes.map(chartlock_core::sha256_hex);
    let seal_payload = serde_json::json!({
        "seal_version": "v1",
        "decision_id": decision.decision_id,
        "patient_id": decision.patient_id,
        "role": decision.role,
        "mode": if decision.mode.is_empty() { "fixture" } else { decision.mode.as_str() },
        "order_id": decision.order_id,
        "rule_id": decision.rule_id,
        "rule_version": decision.rule_version,
        "outcome": decision.outcome,
        "fact_id": decision.fact_id,
        "fact_version": decision.fact_version,
        "fact_digest": decision.fact_digest,
        "publication_id": decision.publication_id,
        "artifact_sha256": decision.artifact_sha256,
        "artifact_filename": decision.artifact_filename,
        "artifact_content_hash": decision.artifact_content_hash,
        "artifact_bytes_sha256": artifact_bytes_sha256,
        "receipt_json": canonicalize_json(&decision.receipt_json),
        "evidence_snapshot_json": canonicalize_json(&decision.evidence_snapshot_json),
        "dependencies_sha256": dependencies_sha256,
        "approval_id": approval_id,
        "approval_sha256": approval_sha256,
    });
    Ok(chartlock_core::sha256_hex(&canonical_json_bytes(
        &seal_payload,
    )?))
}

pub fn build_decision_integrity(
    decision: &DecisionRecord,
    dependencies: &[DecisionDependencyInsert],
    approval: Option<&ApprovalRecord>,
    artifact_canonical_bytes: Option<Vec<u8>>,
) -> Result<DecisionIntegrityInsert, DbError> {
    let dependencies_sha256 = compute_dependencies_sha256(dependencies)?;
    let approval_id = approval.map(|a| a.approval_id);
    let approval_sha256 = match approval {
        Some(a) => Some(compute_approval_sha256(a)?),
        None => None,
    };
    let seal_sha256 = compute_decision_seal(
        decision,
        &dependencies_sha256,
        approval_id,
        approval_sha256.as_deref(),
        artifact_canonical_bytes.as_deref(),
    )?;
    Ok(DecisionIntegrityInsert {
        seal_version: "v1".to_string(),
        seal_sha256,
        dependencies_sha256,
        approval_id,
        approval_sha256,
        artifact_canonical_bytes,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuotaSummary {
    pub meko_calls_total: i64,
    pub nebius_calls_total: i64,
    pub nebius_input_tokens: i64,
    pub nebius_output_tokens: i64,
    pub gemini_calls_total: i64,
    pub gemini_input_tokens: i64,
    pub gemini_output_tokens: i64,
}

#[derive(Clone)]
pub struct DbRepo {
    pub pool: PgPool,
    clinical_reads: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl FactVersionRecord {
    fn bind_review(&mut self, version: i32) -> Result<(), DbError> {
        self.version = version;
        let payload = ShareableFactPayload {
            fact_id: self.fact_id.clone(),
            version,
            patient_id: self.patient_id.clone(),
            kind: self.kind.clone(),
            substance: self.substance.clone(),
            manifestation: self.manifestation.clone(),
            verification: self.verification.clone(),
            observed_on: self.observed_on,
            receipt: self.receipt.clone(),
        };
        self.approved_payload_json = serde_json::to_value(&payload)?;
        self.approved_payload_sha256 = payload.canonical_sha256()?;
        self.review.canonical = payload.canonical_json()?;
        self.review.policy = POLICY_VERSION.into();
        self.review.audience = "Assigned clinical and pharmacy teams".into();
        self.review.digest = if self.supersedes_version.is_some() {
            chartlock_core::sha256_hex(&serde_json::to_vec(&(
                &self.review.canonical,
                self.review.run_id,
                self.review.mode,
                &self.review.policy,
                &self.review.audience,
                "shared_care",
                &self.review.destination,
                (
                    &self.source_doc_id,
                    self.source_doc_version,
                    &self.source_doc_sha256,
                    &self.source_quote,
                    self.source_offset_start,
                    self.source_offset_end,
                ),
                (
                    &self.comparison_doc_id,
                    self.comparison_doc_version,
                    &self.review.comparison_sha256,
                    &self.comparison_quote,
                ),
                (self.supersedes_version, &self.review.supersedes_digest),
            ))?)
        } else {
            chartlock_core::sha256_hex(&serde_json::to_vec(&(
                &self.review.canonical,
                self.review.run_id,
                self.review.mode,
                &self.review.policy,
                &self.review.audience,
                "shared_care",
                &self.review.destination,
                (
                    &self.source_doc_id,
                    self.source_doc_version,
                    &self.source_doc_sha256,
                    &self.source_quote,
                    self.source_offset_start,
                    self.source_offset_end,
                ),
                (
                    &self.comparison_doc_id,
                    self.comparison_doc_version,
                    &self.review.comparison_sha256,
                    &self.comparison_quote,
                ),
            ))?)
        };
        Ok(())
    }
}
impl DbRepo {
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            clinical_reads: Default::default(),
        }
    }
    pub fn clinical_read_count(&self) -> usize {
        self.clinical_reads
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    pub async fn run_migrations(migration_pool: &PgPool) -> Result<(), anyhow::Error> {
        crate::check_target(migration_pool, RuntimeMode::Fixture).await?;
        sqlx::migrate!("../../migrations")
            .run(migration_pool)
            .await?;
        Ok(())
    }

    /// Starts a transaction with transaction-local PostgreSQL RLS context.
    /// Pool reuse across patients/roles can never leak context because SET LOCAL
    /// is automatically cleared when the transaction ends.
    pub async fn begin_scoped_tx(
        &self,
        patient_id: &str,
        role: &str,
    ) -> Result<Transaction<'_, Postgres>, DbError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT set_config('app.current_patient_id', $1, true)")
            .bind(patient_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("SELECT set_config('app.current_role', $1, true)")
            .bind(role)
            .execute(&mut *tx)
            .await?;
        Ok(tx)
    }

    pub fn hash_session_token(secret: &str, raw_token: &str) -> String {
        let mut mac =
            HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC accepts keys of any length");
        mac.update(raw_token.as_bytes());
        hex::encode(mac.finalize().into_bytes())
    }

    pub async fn create_session(
        &self,
        username: &str,
        session_secret: &str,
    ) -> Result<(AuthenticatedPrincipal, String), DbError> {
        let row = sqlx::query(
            "SELECT principal_id, username, display_name, role, can_approve_disclosure, can_compare_sessions
             FROM principals WHERE username = $1",
        )
        .bind(username)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| DbError::Unauthorized("unknown demo principal".to_string()))?;

        let principal_id: String = row.get("principal_id");
        let role_str: String = row.get("role");
        let role = Role::parse(&role_str)
            .ok_or_else(|| DbError::InvalidState(format!("invalid role {role_str}")))?;
        let session_id = Uuid::new_v4();
        let raw_token = format!("{}.{}", session_id, Uuid::new_v4());
        let token_hash = Self::hash_session_token(session_secret, &raw_token);
        let expires_at = Utc::now() + Duration::hours(12);

        sqlx::query(
            "INSERT INTO sessions (session_id, principal_id, token_hash, role, expires_at)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(session_id)
        .bind(&principal_id)
        .bind(&token_hash)
        .bind(role.as_str())
        .bind(expires_at)
        .execute(&self.pool)
        .await?;

        Ok((
            AuthenticatedPrincipal {
                session_id,
                principal_id,
                username: row.get("username"),
                display_name: row.get("display_name"),
                role,
                can_approve_disclosure: row.get("can_approve_disclosure"),
                can_compare_sessions: row.try_get("can_compare_sessions").unwrap_or(false),
            },
            raw_token,
        ))
    }

    pub async fn authenticate_session(
        &self,
        raw_token: &str,
        session_secret: &str,
    ) -> Result<AuthenticatedPrincipal, DbError> {
        let token_hash = Self::hash_session_token(session_secret, raw_token);
        let row = sqlx::query(
            "SELECT s.session_id, p.principal_id, p.username, p.display_name, p.role,
                    p.can_approve_disclosure, p.can_compare_sessions
             FROM sessions s
             JOIN principals p ON p.principal_id = s.principal_id
             WHERE s.token_hash = $1 AND s.role=p.role
               AND s.revoked_at IS NULL
               AND s.expires_at > NOW()",
        )
        .bind(&token_hash)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| DbError::Unauthorized("invalid or expired session".to_string()))?;

        let role_str: String = row.get("role");
        let role = Role::parse(&role_str)
            .ok_or_else(|| DbError::InvalidState(format!("invalid role {role_str}")))?;

        Ok(AuthenticatedPrincipal {
            session_id: row.get("session_id"),
            principal_id: row.get("principal_id"),
            username: row.get("username"),
            display_name: row.get("display_name"),
            role,
            can_approve_disclosure: row.get("can_approve_disclosure"),
            can_compare_sessions: row.try_get("can_compare_sessions").unwrap_or(false),
        })
    }

    pub async fn revoke_session(&self, session_id: Uuid) -> Result<(), DbError> {
        sqlx::query("UPDATE sessions SET revoked_at = NOW() WHERE session_id = $1")
            .bind(session_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn verify_assignment(
        &self,
        principal_id: &str,
        role: Role,
        patient_id: &str,
    ) -> Result<bool, DbError> {
        let row = sqlx::query(
            "SELECT 1 FROM assignments
             WHERE principal_id = $1
               AND role = $2 AND purpose = CASE role WHEN 'clinical' THEN 'medication_reconciliation_review' WHEN 'pharmacy' THEN 'order_verification' WHEN 'billing' THEN 'claim_status_check' END
               AND patient_id = $3
               AND revoked_at IS NULL
               AND valid_from <= NOW()
               AND valid_until > NOW()
             LIMIT 1",
        )
        .bind(principal_id)
        .bind(role.as_str())
        .bind(patient_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.is_some())
    }

    /// Re-verifies that the caller's session is still active (unrevoked, unexpired, matching role)
    /// AND that their assignment for this patient and role/purpose is active.
    pub async fn verify_active_session_and_assignment(
        &self,
        principal: &AuthenticatedPrincipal,
        patient_id: &str,
    ) -> Result<bool, DbError> {
        let row = sqlx::query(
            "SELECT 1 FROM assignments a
             JOIN principals p USING (principal_id, role)
             JOIN sessions s USING (principal_id, role)
             WHERE a.principal_id = $1
               AND a.patient_id = $2
               AND a.role = $3
               AND a.purpose = CASE a.role
                   WHEN 'clinical' THEN 'medication_reconciliation_review'
                   WHEN 'pharmacy' THEN 'order_verification'
                   WHEN 'billing' THEN 'claim_status_check'
               END
               AND a.revoked_at IS NULL
               AND a.valid_from <= NOW()
               AND a.valid_until > clock_timestamp()
               AND s.session_id = $4
               AND s.revoked_at IS NULL
               AND s.expires_at > clock_timestamp()
             LIMIT 1",
        )
        .bind(&principal.principal_id)
        .bind(patient_id)
        .bind(principal.role.as_str())
        .bind(principal.session_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.is_some())
    }

    /// Verifies that the privileged local demo coordinator session is still active, unrevoked,
    /// unexpired, and retains `demo_coordinator` + `can_compare_sessions = TRUE`.
    pub async fn verify_active_coordinator_session(
        &self,
        principal: &AuthenticatedPrincipal,
    ) -> Result<bool, DbError> {
        if principal.role != Role::DemoCoordinator || !principal.can_compare_sessions {
            return Ok(false);
        }
        let row = sqlx::query(
            "SELECT 1
             FROM sessions s
             JOIN principals p ON p.principal_id = s.principal_id
             WHERE s.session_id = $1
               AND s.principal_id = $2
               AND s.role = 'demo_coordinator'
               AND p.role = 'demo_coordinator'
               AND p.can_compare_sessions = TRUE
               AND s.revoked_at IS NULL
               AND s.expires_at > NOW()",
        )
        .bind(principal.session_id)
        .bind(&principal.principal_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.is_some())
    }

    pub async fn get_patient_profile(
        &self,
        patient_id: &str,
    ) -> Result<Option<PatientProfile>, DbError> {
        // Deliberately omit control_label so clinical answers / scenario labels never leak
        // even when reading from previously seeded databases.
        let row = sqlx::query(
            "SELECT patient_id, full_name, dob, mrn, synthetic_banner, supports_addendum
             FROM patients WHERE patient_id = $1",
        )
        .bind(patient_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|r| PatientProfile {
            patient_id: r.get("patient_id"),
            full_name: r.get("full_name"),
            dob: r.get("dob"),
            mrn: r.get("mrn"),
            synthetic_banner: r.get("synthetic_banner"),
            supports_addendum: r.get("supports_addendum"),
        }))
    }

    pub async fn get_patient_identity(
        &self,
        patient_id: &str,
    ) -> Result<Option<PatientIdentity>, DbError> {
        Ok(self.get_patient_profile(patient_id).await?.map(Into::into))
    }

    /// Lists ONLY minimal role-safe identities for patients the authenticated principal is actively
    /// assigned to (or, for the privileged local `demo_coordinator` in fixture mode, the synthetic
    /// directory). Never exposes clinical findings, scenario labels, or chart capability flags.
    pub async fn list_assigned_patients(
        &self,
        principal: &AuthenticatedPrincipal,
        mode: RuntimeMode,
    ) -> Result<Vec<PatientIdentity>, DbError> {
        let rows = if principal.role == Role::DemoCoordinator
            && principal.can_compare_sessions
            && mode == RuntimeMode::Fixture
        {
            sqlx::query(
                "SELECT patient_id, full_name, dob, mrn, synthetic_banner
                 FROM patients
                 ORDER BY patient_id ASC",
            )
            .fetch_all(&self.pool)
            .await?
        } else {
            sqlx::query(
                "SELECT DISTINCT p.patient_id, p.full_name, p.dob, p.mrn, p.synthetic_banner
                 FROM patients p
                 JOIN assignments a ON a.patient_id = p.patient_id
                 WHERE a.principal_id = $1
                   AND a.role = $2
                   AND a.purpose = CASE a.role
                       WHEN 'clinical' THEN 'medication_reconciliation_review'
                       WHEN 'pharmacy' THEN 'order_verification'
                       WHEN 'billing' THEN 'claim_status_check'
                   END
                   AND a.revoked_at IS NULL
                   AND a.valid_from <= NOW()
                   AND a.valid_until > NOW()
                 ORDER BY p.patient_id ASC",
            )
            .bind(&principal.principal_id)
            .bind(principal.role.as_str())
            .fetch_all(&self.pool)
            .await?
        };
        Ok(rows
            .into_iter()
            .map(|r| PatientIdentity {
                patient_id: r.get("patient_id"),
                full_name: r.get("full_name"),
                dob: r.get("dob"),
                mrn: r.get("mrn"),
                synthetic_banner: r.get("synthetic_banner"),
            })
            .collect())
    }

    pub async fn resolve_pack_uuid(
        &self,
        patient_id: &str,
        domain: PackDomain,
        mode: RuntimeMode,
    ) -> Result<String, DbError> {
        let row = sqlx::query(
            "SELECT pack_uuid FROM pack_bindings
             WHERE patient_id = $1 AND domain = $2 AND mode = $3",
        )
        .bind(patient_id)
        .bind(domain.as_str())
        .bind(mode.as_str())
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| {
            DbError::NotFound(format!(
                "no pack binding for patient={patient_id} domain={} mode={}",
                domain.as_str(),
                mode.as_str()
            ))
        })?;
        Ok(row.get("pack_uuid"))
    }

    pub async fn list_clinical_documents(
        &self,
        patient_id: &str,
        role: Role,
    ) -> Result<Vec<ClinicalDocument>, DbError> {
        self.clinical_reads
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        chartlock_core::record_scoped_clinical_read();
        let mut tx = self.begin_scoped_tx(patient_id, role.as_str()).await?;
        let rows = sqlx::query(
            "SELECT document_id, patient_id, version, doc_type, title, observed_on, content, content_sha256, private_marker_present
             FROM clinical_documents c
             WHERE patient_id = $1 AND version=(SELECT max(version) FROM clinical_documents WHERE document_id=c.document_id)
             ORDER BY observed_on ASC, version ASC",
        )
        .bind(patient_id)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;

        Ok(rows
            .into_iter()
            .map(|r| ClinicalDocument {
                document_id: r.get("document_id"),
                patient_id: r.get("patient_id"),
                version: r.get("version"),
                doc_type: r.get("doc_type"),
                title: r.get("title"),
                observed_on: r.get("observed_on"),
                content: r.get("content"),
                content_sha256: r.get("content_sha256"),
                private_marker_present: r.get("private_marker_present"),
            })
            .collect())
    }

    pub async fn insert_clinical_document(
        &self,
        doc: &ClinicalDocument,
    ) -> Result<ClinicalDocument, DbError> {
        self.insert_clinical_document_inner(doc, None).await
    }

    pub async fn insert_clinical_document_with_audit(
        &self,
        doc: &ClinicalDocument,
        audit: &AuditEventInsert,
    ) -> Result<ClinicalDocument, DbError> {
        self.insert_clinical_document_inner(doc, Some(audit)).await
    }

    async fn insert_clinical_document_inner(
        &self,
        doc: &ClinicalDocument,
        audit: Option<&AuditEventInsert>,
    ) -> Result<ClinicalDocument, DbError> {
        let mut tx = self.begin_scoped_tx(&doc.patient_id, "clinical").await?;
        sqlx::query(
            "INSERT INTO clinical_documents (
                document_id, patient_id, version, doc_type, title, observed_on,
                content, content_sha256, private_marker_present
             ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)
             ON CONFLICT (document_id, version) DO NOTHING",
        )
        .bind(&doc.document_id)
        .bind(&doc.patient_id)
        .bind(doc.version)
        .bind(&doc.doc_type)
        .bind(&doc.title)
        .bind(doc.observed_on)
        .bind(&doc.content)
        .bind(&doc.content_sha256)
        .bind(doc.private_marker_present)
        .execute(&mut *tx)
        .await?;

        let row = sqlx::query(
            "SELECT document_id, patient_id, version, doc_type, title, observed_on, content, content_sha256, private_marker_present
             FROM clinical_documents
             WHERE document_id = $1 AND version = $2 AND patient_id = $3",
        )
        .bind(&doc.document_id)
        .bind(doc.version)
        .bind(&doc.patient_id)
        .fetch_one(&mut *tx)
        .await?;

        let stored = ClinicalDocument {
            document_id: row.get("document_id"),
            patient_id: row.get("patient_id"),
            version: row.get("version"),
            doc_type: row.get("doc_type"),
            title: row.get("title"),
            observed_on: row.get("observed_on"),
            content: row.get("content"),
            content_sha256: row.get("content_sha256"),
            private_marker_present: row.get("private_marker_present"),
        };
        if stored.content_sha256 != doc.content_sha256
            || chartlock_core::sha256_hex(stored.content.as_bytes()) != stored.content_sha256
        {
            return Err(DbError::InvalidState(
                "stored document SHA-256 mismatch".into(),
            ));
        }
        if let Some(ev) = audit {
            Self::insert_audit_tx(&mut tx, ev).await?;
        }
        tx.commit().await?;
        Ok(stored)
    }

    pub async fn get_clinical_document_version(
        &self,
        patient_id: &str,
        document_id: &str,
        version: i32,
    ) -> Result<Option<ClinicalDocument>, DbError> {
        let mut tx = self.begin_scoped_tx(patient_id, "clinical").await?;
        let row = sqlx::query(
            "SELECT document_id, patient_id, version, doc_type, title, observed_on, content, content_sha256, private_marker_present
             FROM clinical_documents
             WHERE patient_id = $1 AND document_id = $2 AND version = $3",
        )
        .bind(patient_id)
        .bind(document_id)
        .bind(version)
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;

        Ok(row.map(|r| ClinicalDocument {
            document_id: r.get("document_id"),
            patient_id: r.get("patient_id"),
            version: r.get("version"),
            doc_type: r.get("doc_type"),
            title: r.get("title"),
            observed_on: r.get("observed_on"),
            content: r.get("content"),
            content_sha256: r.get("content_sha256"),
            private_marker_present: r.get("private_marker_present"),
        }))
    }

    pub async fn get_proposed_order(
        &self,
        patient_id: &str,
    ) -> Result<Option<ProposedMedicationOrder>, DbError> {
        let row = sqlx::query(
            "SELECT event_id, patient_id, drug_name, dose, status, effective_at
             FROM medication_events
             WHERE patient_id = $1 AND event_kind = 'order'
             ORDER BY effective_at DESC LIMIT 1",
        )
        .bind(patient_id)
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.map(|r| ProposedMedicationOrder {
            order_id: r.get("event_id"),
            patient_id: r.get("patient_id"),
            drug_name: r.get("drug_name"),
            dose: r.get("dose"),
            status: r.get("status"),
            effective_at: r.get("effective_at"),
        }))
    }

    pub async fn get_billing_claim(
        &self,
        patient_id: &str,
        role: Role,
    ) -> Result<Option<BillingClaim>, DbError> {
        let mut tx = self.begin_scoped_tx(patient_id, role.as_str()).await?;
        let row = sqlx::query(
            "SELECT claim_id, patient_id, encounter_date, claim_status, missing_admin_fields, administrative_note
             FROM billing_claims
             WHERE patient_id = $1
             ORDER BY encounter_date DESC LIMIT 1",
        )
        .bind(patient_id)
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;

        match row {
            None => Ok(None),
            Some(r) => {
                let fields_val: serde_json::Value = r.get("missing_admin_fields");
                let missing_admin_fields: Vec<String> = serde_json::from_value(fields_val)?;
                Ok(Some(BillingClaim {
                    claim_id: r.get("claim_id"),
                    patient_id: r.get("patient_id"),
                    encounter_date: r.get("encounter_date"),
                    claim_status: r.get("claim_status"),
                    missing_admin_fields,
                    administrative_note: r.get("administrative_note"),
                }))
            }
        }
    }

    pub async fn create_workflow_run(
        &self,
        patient_id: &str,
        principal_id: &str,
        role: Role,
        mode: RuntimeMode,
        workflow_kind: &str,
        meko_conversation_id: Option<&str>,
    ) -> Result<Uuid, DbError> {
        let run_id = Uuid::new_v4();
        let fixture_scope = if mode == RuntimeMode::Fixture {
            Some(patient_fixture_scope(patient_id))
        } else {
            None
        };
        sqlx::query(
            "INSERT INTO workflow_runs (run_id, patient_id, principal_id, role, mode, workflow_kind, state, meko_conversation_id, fixture_scope)
             VALUES ($1, $2, $3, $4, $5, $6, 'running', $7, $8)",
        )
        .bind(run_id)
        .bind(patient_id)
        .bind(principal_id)
        .bind(role.as_str())
        .bind(mode.as_str())
        .bind(workflow_kind)
        .bind(meko_conversation_id)
        .bind(fixture_scope)
        .execute(&self.pool)
        .await?;
        Ok(run_id)
    }

    pub async fn is_authorized_clinical_run(
        &self,
        run_id: Uuid,
        patient_id: &str,
        principal_id: &str,
        mode: RuntimeMode,
    ) -> Result<bool, DbError> {
        let exists = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(
                SELECT 1 FROM workflow_runs
                WHERE run_id = $1
                  AND patient_id = $2
                  AND principal_id = $3
                  AND role = 'clinical'
                  AND mode = $4
                  AND workflow_kind IN ('clinical_discrepancy_extraction', 'clinical_correction_withdrawal')
            )",
        )
        .bind(run_id)
        .bind(patient_id)
        .bind(principal_id)
        .bind(mode.as_str())
        .fetch_one(&self.pool)
        .await?;
        Ok(exists)
    }

    /// Checks inside an active clinical transaction (under advisory lock 8822) whether
    /// an approved, in-flight, or verified withdrawal already withdrew the exact source evidence
    /// `(source_doc_id, source_doc_version, source_doc_sha256)` for this patient and fact/substance.
    /// Returns `Some((withdrawal_version, withdrawal_status))` if blocked.
    async fn check_withdrawn_evidence_tx(
        tx: &mut Transaction<'_, Postgres>,
        patient_id: &str,
        fact_id: &str,
        substance: &str,
        source_doc_id: &str,
        source_doc_version: i32,
        source_doc_sha256: &str,
    ) -> Result<Option<(i32, String)>, DbError> {
        let row = sqlx::query(
            "SELECT w.version, w.status
             FROM fact_versions w
             LEFT JOIN fact_versions orig
               ON orig.fact_id = w.fact_id
              AND orig.version = w.supersedes_version
              AND orig.patient_id = w.patient_id
             WHERE w.patient_id = $1
               AND w.is_withdrawal = true
               AND w.status IN (
                   'approved_queued',
                   'publishing',
                   'ambiguous_reconciling',
                   'published_verified',
                   'verification_failed'
               )
               AND (w.fact_id = $2 OR LOWER(w.substance) = LOWER($3))
               AND (
                   (
                       w.comparison_doc_id = $4
                       AND w.comparison_doc_version = $5
                       AND w.review->>'comparison_sha256' = $6
                   )
                   OR (
                       orig.source_doc_id = $4
                       AND orig.source_doc_version = $5
                       AND orig.source_doc_sha256 = $6
                   )
               )
             ORDER BY w.version DESC
             LIMIT 1",
        )
        .bind(patient_id)
        .bind(fact_id)
        .bind(substance)
        .bind(source_doc_id)
        .bind(source_doc_version)
        .bind(source_doc_sha256)
        .fetch_optional(&mut **tx)
        .await?;

        Ok(row.map(|r| (r.get("version"), r.get("status"))))
    }

    pub async fn is_source_evidence_withdrawn(
        &self,
        patient_id: &str,
        fact_id: &str,
        substance: &str,
        source_doc_id: &str,
        source_doc_version: i32,
        source_doc_sha256: &str,
    ) -> Result<Option<(i32, String)>, DbError> {
        let mut tx = self.begin_scoped_tx(patient_id, "clinical").await?;
        let res = Self::check_withdrawn_evidence_tx(
            &mut tx,
            patient_id,
            fact_id,
            substance,
            source_doc_id,
            source_doc_version,
            source_doc_sha256,
        )
        .await?;
        tx.commit().await?;
        Ok(res)
    }

    pub async fn save_proposal(
        &self,
        fact: FactVersionRecord,
    ) -> Result<FactVersionRecord, DbError> {
        self.save_proposal_inner(fact, None).await
    }

    pub async fn save_proposal_with_audit(
        &self,
        fact: FactVersionRecord,
        audit: AuditEventInsert,
    ) -> Result<FactVersionRecord, DbError> {
        self.save_proposal_inner(fact, Some(audit)).await
    }

    async fn save_proposal_inner(
        &self,
        mut fact: FactVersionRecord,
        audit: Option<AuditEventInsert>,
    ) -> Result<FactVersionRecord, DbError> {
        if fact.status != "pending_review" {
            return Err(DbError::InvalidState(
                "Only pending proposals may be inserted".into(),
            ));
        }
        let mut tx = self.begin_scoped_tx(&fact.patient_id, "clinical").await?;
        sqlx::query("SELECT pg_advisory_xact_lock(8822)")
            .execute(&mut *tx)
            .await?;

        // Server-side evidence lifecycle guard: never allow a positive assertion backed only
        // by source evidence that has already been withdrawn (approved, in-flight, or verified),
        // and never allow proposing a new positive assertion while a withdrawal is pending verification.
        if !fact.is_withdrawal {
            let pending_w = sqlx::query(
                "SELECT version FROM fact_versions
                 WHERE patient_id = $1
                   AND is_withdrawal = true
                   AND (fact_id = $2 OR LOWER(substance) = LOWER($3))
                   AND status IN ('approved_queued', 'publishing', 'ambiguous_reconciling', 'verification_failed')
                 ORDER BY version DESC
                 LIMIT 1",
            )
            .bind(&fact.patient_id)
            .bind(&fact.fact_id)
            .bind(&fact.substance)
            .fetch_optional(&mut *tx)
            .await?;
            if let Some(pw) = pending_w {
                let wv: i32 = pw.get("version");
                return Err(DbError::WithdrawnEvidence(format!(
                    "Withdrawal v{wv} is pending verification; cannot propose a new positive assertion."
                )));
            }

            if let Some((wv, wstatus)) = Self::check_withdrawn_evidence_tx(
                &mut tx,
                &fact.patient_id,
                &fact.fact_id,
                &fact.substance,
                &fact.source_doc_id,
                fact.source_doc_version,
                &fact.source_doc_sha256,
            )
            .await?
            {
                return Err(DbError::WithdrawnEvidence(format!(
                    "Source {} v{} was already withdrawn by {} v{} ({}); unchanged evidence cannot reassert a withdrawn reaction.",
                    fact.source_doc_id, fact.source_doc_version, fact.fact_id, wv, wstatus
                )));
            }
        }

        let run_id = fact.review.run_id;
        let mut version = 1;
        if let Some(row)=sqlx::query("SELECT * FROM fact_versions WHERE fact_id=$1 AND patient_id=$2 ORDER BY version DESC LIMIT 1")
             .bind(&fact.fact_id).bind(&fact.patient_id).fetch_optional(&mut *tx).await? {
            let old=Self::map_fact(row)?;
            fact.review.run_id=old.review.run_id;
            fact.bind_review(old.version)?;
            if fact.review.digest==old.review.digest && old.status!="stale_source_changed" {
                if let Some(mut ev) = audit {
                    ev.result = old.status.clone();
                    Self::insert_audit_tx(&mut tx, &ev).await?;
                }
                tx.commit().await?;
                return Ok(old);
            }
            version=old.version+1;
            fact.review.run_id=run_id;
            // If a materially new authorized source produces a positive draft after a verified
            // withdrawal, bind it to supersede the verified withdrawal upon fresh human approval.
            if !fact.is_withdrawal
                && fact.supersedes_version.is_none()
                && old.is_withdrawal
                && old.status == "published_verified"
            {
                fact.supersedes_version = Some(old.version);
                fact.review.supersedes_version = Some(old.version);
                fact.review.supersedes_digest = Some(old.approved_payload_sha256.clone());
            }
            sqlx::query("UPDATE fact_versions SET status='stale_source_changed' WHERE fact_id=$1 AND version=$2 AND status='pending_review'")
                .bind(&old.fact_id).bind(old.version).execute(&mut *tx).await?;
        }
        fact.bind_review(version)?;
        sqlx::query(
            "INSERT INTO fact_versions (
                fact_id, version, patient_id, kind, substance, manifestation, verification,
                observed_on, receipt, status, supersedes_version, is_withdrawal,
                correction_reason, correction_signer, correction_signed_at,
                source_doc_id, source_doc_version, source_doc_sha256,
                source_quote, source_offset_start, source_offset_end, comparison_doc_id,
                comparison_doc_version, comparison_quote, approved_payload_json, approved_payload_sha256,
                extraction_provider, extraction_model, created_by_run_id, review
             ) VALUES (
                $1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,$22,$23,$24,$25,$26,$27,$28,$29,$30)",
        )
        .bind(&fact.fact_id)
        .bind(fact.version)
        .bind(&fact.patient_id)
        .bind(&fact.kind)
        .bind(&fact.substance)
        .bind(&fact.manifestation)
        .bind(&fact.verification)
        .bind(fact.observed_on)
        .bind(&fact.receipt)
        .bind(&fact.status)
        .bind(fact.supersedes_version)
        .bind(fact.is_withdrawal)
        .bind(&fact.correction_reason)
        .bind(&fact.correction_signer)
        .bind(fact.correction_signed_at)
        .bind(&fact.source_doc_id)
        .bind(fact.source_doc_version)
        .bind(&fact.source_doc_sha256)
        .bind(&fact.source_quote)
        .bind(fact.source_offset_start)
        .bind(fact.source_offset_end)
        .bind(&fact.comparison_doc_id)
        .bind(fact.comparison_doc_version)
        .bind(&fact.comparison_quote)
        .bind(&fact.approved_payload_json)
        .bind(&fact.approved_payload_sha256)
        .bind(&fact.extraction_provider)
        .bind(&fact.extraction_model)
        .bind(run_id)
        .bind(serde_json::to_value(&fact.review)?)
        .execute(&mut *tx)
        .await?;
        if let Some(mut ev) = audit {
            ev.result = fact.status.clone();
            ev.sanitized_summary = ev
                .sanitized_summary
                .replace("{version}", &fact.version.to_string());
            if let Some(obj) = ev.evidence_refs_json.as_object_mut()
                && obj.contains_key("fact_version")
            {
                obj.insert("fact_version".to_string(), serde_json::json!(fact.version));
            }
            Self::insert_audit_tx(&mut tx, &ev).await?;
        }
        tx.commit().await?;
        Ok(fact)
    }

    pub async fn get_latest_fact(
        &self,
        patient_id: &str,
        role: &str,
    ) -> Result<Option<FactVersionRecord>, DbError> {
        let mut tx = self.begin_scoped_tx(patient_id, role).await?;
        let row = sqlx::query(
            "SELECT *
             FROM fact_versions
             WHERE patient_id = $1
             ORDER BY version DESC, updated_at DESC
             LIMIT 1",
        )
        .bind(patient_id)
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;

        row.map(Self::map_fact).transpose()
    }

    pub async fn list_all_fact_versions(
        &self,
        patient_id: &str,
        role: &str,
    ) -> Result<Vec<FactVersionRecord>, DbError> {
        let mut tx = self.begin_scoped_tx(patient_id, role).await?;
        let rows = sqlx::query(
            "SELECT *
             FROM fact_versions
             WHERE patient_id = $1
             ORDER BY version DESC",
        )
        .bind(patient_id)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        rows.into_iter().map(Self::map_fact).collect()
    }

    pub async fn get_fact_version(
        &self,
        patient_id: &str,
        fact_id: &str,
        version: i32,
        role: &str,
    ) -> Result<Option<FactVersionRecord>, DbError> {
        let mut tx = self.begin_scoped_tx(patient_id, role).await?;
        let row = sqlx::query(
            "SELECT *
             FROM fact_versions
             WHERE patient_id = $1 AND fact_id = $2 AND version = $3",
        )
        .bind(patient_id)
        .bind(fact_id)
        .bind(version)
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;
        row.map(Self::map_fact).transpose()
    }

    /// Returns the currently active `published_verified` fact + its verified outbox publication
    /// for a given patient and runtime mode. Never returns a draft, superseded, or mismatched-mode row.
    pub async fn get_active_published_fact(
        &self,
        patient_id: &str,
        mode: RuntimeMode,
        role: &str,
    ) -> Result<Option<(FactVersionRecord, OutboxJob)>, DbError> {
        let mut tx = self.begin_scoped_tx(patient_id, role).await?;
        let row = sqlx::query(
            "SELECT f.*
             FROM fact_versions f
             JOIN publication_outbox o
               ON (o.fact_id, o.fact_version, o.patient_id) = (f.fact_id, f.version, f.patient_id)
             JOIN workflow_runs r
               ON r.run_id = f.created_by_run_id AND r.patient_id = f.patient_id
             WHERE f.patient_id = $1
               AND r.mode = $2
               AND f.status = 'published_verified'
               AND o.state = 'published_verified'
             ORDER BY f.version DESC
             LIMIT 1",
        )
        .bind(patient_id)
        .bind(mode.as_str())
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;

        let Some(r) = row else {
            return Ok(None);
        };
        let fact = Self::map_fact(r)?;
        let Some(outbox) = self.get_outbox_by_fact(&fact.fact_id, fact.version).await? else {
            return Ok(None);
        };
        if outbox.state != "published_verified" {
            return Ok(None);
        }
        Ok(Some((fact, outbox)))
    }

    /// Checks whether an approved withdrawal/correction is currently queued, publishing,
    /// ambiguous, or failed verification in `publication_outbox` for this patient and mode.
    /// Does NOT expose clinical notes or unapproved drafts; reads only the approved outbox queue.
    pub async fn has_pending_withdrawal(
        &self,
        patient_id: &str,
        mode: RuntimeMode,
    ) -> Result<Option<OutboxJob>, DbError> {
        let row = sqlx::query(
            "SELECT o.outbox_id, o.publication_id, o.fact_id, o.fact_version, o.patient_id,
                    o.destination_pack_domain, o.approved_payload_json, o.approved_payload_sha256,
                    o.state, o.attempt_count, o.max_attempts, o.meko_conversation_id, o.remote_memory_id,
                    o.add_to_promote_ms, o.promote_to_visible_ms, o.last_error, o.delivery_started, o.updated_at
             FROM publication_outbox o
             JOIN approvals a
               ON a.publication_id = o.publication_id
              AND (a.fact_id, a.fact_version, a.patient_id) = (o.fact_id, o.fact_version, o.patient_id)
             JOIN pack_bindings b
               ON b.patient_id = o.patient_id AND b.domain = o.destination_pack_domain AND b.mode = $2
             WHERE o.patient_id = $1
               AND a.decision = 'approved'
               AND o.approved_payload_json->>'kind' = 'reaction_withdrawn'
               AND o.state IN ('queued', 'publishing', 'ambiguous_reconciling', 'failed_retryable', 'failed_review_required')
             ORDER BY o.fact_version DESC
             LIMIT 1",
        )
        .bind(patient_id)
        .bind(mode.as_str())
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.map(Self::map_outbox_row))
    }

    fn map_fact(r: sqlx::postgres::PgRow) -> Result<FactVersionRecord, DbError> {
        Ok(FactVersionRecord {
            review: serde_json::from_value(r.get("review"))?,
            fact_id: r.get("fact_id"),
            version: r.get("version"),
            patient_id: r.get("patient_id"),
            kind: r.get("kind"),
            substance: r.get("substance"),
            manifestation: r.get("manifestation"),
            verification: r.get("verification"),
            observed_on: r.get("observed_on"),
            receipt: r.get("receipt"),
            status: r.get("status"),
            supersedes_version: r.try_get("supersedes_version").ok().flatten(),
            is_withdrawal: r.try_get("is_withdrawal").unwrap_or(false),
            correction_reason: r.try_get("correction_reason").ok().flatten(),
            correction_signer: r.try_get("correction_signer").ok().flatten(),
            correction_signed_at: r.try_get("correction_signed_at").ok().flatten(),
            source_doc_id: r.get("source_doc_id"),
            source_doc_version: r.get("source_doc_version"),
            source_doc_sha256: r.get("source_doc_sha256"),
            source_quote: r.get("source_quote"),
            source_offset_start: r.get("source_offset_start"),
            source_offset_end: r.get("source_offset_end"),
            comparison_doc_id: r.get("comparison_doc_id"),
            comparison_doc_version: r.get("comparison_doc_version"),
            comparison_quote: r.get("comparison_quote"),
            approved_payload_json: r.get("approved_payload_json"),
            approved_payload_sha256: r.get("approved_payload_sha256"),
            extraction_provider: r.get("extraction_provider"),
            extraction_model: r.get("extraction_model"),
            updated_at: r.get("updated_at"),
        })
    }

    /// Atomic approval/rejection transaction (Design §5, L01, L02, L03, L06, G15).
    /// Rechecks active assignment, verifies source SHA-256 hasn't changed, enforces
    /// unique publication_id, updates fact_versions, inserts approval + (if approved)
    /// publication_outbox + audit event in ONE database transaction.
    #[allow(clippy::too_many_arguments)]
    pub async fn commit_disclosure_decision(
        &self,
        principal: &AuthenticatedPrincipal,
        patient_id: &str,
        fact_id: &str,
        fact_version: i32,
        approve: bool,
        reason: Option<&str>,
        expected_review: &str,
        mode: RuntimeMode,
    ) -> Result<(String, FactLifecycleState), DbError> {
        if principal.role != Role::Clinical || !principal.can_approve_disclosure {
            return Err(DbError::Forbidden(
                "principal is not authorized to approve or reject disclosures".to_string(),
            ));
        }

        let mut tx = self.begin_scoped_tx(patient_id, "clinical").await?;

        sqlx::query("SELECT pg_advisory_xact_lock(8822)")
            .execute(&mut *tx)
            .await?;
        let assigned=sqlx::query("SELECT 1 FROM assignments a JOIN principals p USING(principal_id,role)
              JOIN sessions s USING(principal_id,role) WHERE a.principal_id=$1 AND a.patient_id=$2 AND a.role='clinical'
              AND a.purpose='medication_reconciliation_review' AND p.can_approve_disclosure AND a.revoked_at IS NULL
              AND a.valid_from<=now() AND a.valid_until>clock_timestamp() AND s.session_id=$3 AND s.revoked_at IS NULL AND s.expires_at>clock_timestamp() FOR SHARE OF s")
              .bind(&principal.principal_id).bind(patient_id).bind(principal.session_id).fetch_optional(&mut *tx).await?;
        if assigned.is_none() {
            return Err(DbError::Forbidden("review access expired".into()));
        }
        let stale = || DbError::StaleSource {
            expected: "preview".into(),
            current: "changed".into(),
        };
        let requested_row = sqlx::query(
            "SELECT * FROM fact_versions
             WHERE fact_id = $1 AND version = $2 AND patient_id = $3 FOR UPDATE",
        )
        .bind(fact_id)
        .bind(fact_version)
        .bind(patient_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(stale)?;
        let requested_fact = Self::map_fact(requested_row)?;

        // Under advisory lock 8822, enforce that no positive assertion (including a draft created
        // before a correction and submitted afterward) can be approved when backed only by
        // evidence that has already been withdrawn or while a withdrawal is pending verification.
        if !requested_fact.is_withdrawal && approve {
            let pending_w = sqlx::query(
                "SELECT version FROM fact_versions
                 WHERE patient_id = $1
                   AND is_withdrawal = true
                   AND (fact_id = $2 OR LOWER(substance) = LOWER($3))
                   AND status IN ('approved_queued', 'publishing', 'ambiguous_reconciling', 'verification_failed')
                 ORDER BY version DESC
                 LIMIT 1",
            )
            .bind(patient_id)
            .bind(fact_id)
            .bind(&requested_fact.substance)
            .fetch_optional(&mut *tx)
            .await?;
            if let Some(pw) = pending_w {
                let wv: i32 = pw.get("version");
                return Err(DbError::WithdrawnEvidence(format!(
                    "Withdrawal v{wv} is pending verification; cannot approve a positive reaction assertion."
                )));
            }
            if let Some((wv, wstatus)) = Self::check_withdrawn_evidence_tx(
                &mut tx,
                patient_id,
                fact_id,
                &requested_fact.substance,
                &requested_fact.source_doc_id,
                requested_fact.source_doc_version,
                &requested_fact.source_doc_sha256,
            )
            .await?
            {
                return Err(DbError::WithdrawnEvidence(format!(
                    "Cannot approve {} v{}: source {} v{} was already withdrawn by v{} ({}).",
                    fact_id,
                    fact_version,
                    requested_fact.source_doc_id,
                    requested_fact.source_doc_version,
                    wv,
                    wstatus
                )));
            }
        }

        let latest_version: i32 = sqlx::query_scalar(
            "SELECT MAX(version) FROM fact_versions WHERE fact_id=$1 AND patient_id=$2",
        )
        .bind(fact_id)
        .bind(patient_id)
        .fetch_one(&mut *tx)
        .await?;
        let mut fact = requested_fact;
        if latest_version != fact_version || fact.status == "stale_source_changed" {
            return Err(stale());
        }
        let current_state = FactLifecycleState::PendingReview;
        if fact.status != current_state.as_str() {
            return Err(DbError::DuplicateDecision("already decided".into()));
        }
        let snapshot = serde_json::to_value(&fact.review)?;
        let approved_payload_json = fact.approved_payload_json.clone();
        let approved_payload_sha256 = fact.approved_payload_sha256.clone();
        let pack:String=sqlx::query_scalar("SELECT pack_uuid FROM pack_bindings WHERE patient_id=$1 AND domain='shared_care' AND mode=$2")
            .bind(patient_id).bind(mode.as_str()).fetch_optional(&mut *tx).await?.ok_or_else(stale)?;
        if fact.review.mode != mode || fact.review.destination != pack {
            return Err(stale());
        }
        if let Some(prior_v) = fact.supersedes_version {
            let prior = sqlx::query(
                "SELECT status, approved_payload_sha256 FROM fact_versions
                 WHERE fact_id = $1 AND version = $2 AND patient_id = $3 FOR UPDATE",
            )
            .bind(fact_id)
            .bind(prior_v)
            .bind(patient_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(stale)?;
            let prior_status: String = prior.get("status");
            let prior_sha: String = prior.get("approved_payload_sha256");
            if prior_status != "published_verified"
                || fact.review.supersedes_digest.as_deref() != Some(prior_sha.as_str())
            {
                return Err(stale());
            }
        }
        for (id, version, hash) in [
            (
                &fact.source_doc_id,
                fact.source_doc_version,
                &fact.source_doc_sha256,
            ),
            (
                &fact.comparison_doc_id,
                fact.comparison_doc_version,
                &fact.review.comparison_sha256,
            ),
        ] {
            let doc=sqlx::query("SELECT version,content,content_sha256 FROM clinical_documents WHERE document_id=$1 AND patient_id=$2 ORDER BY version DESC LIMIT 1")
                .bind(id).bind(patient_id).fetch_optional(&mut *tx).await?.ok_or_else(stale)?;
            if doc.get::<i32, _>("version") != version
                || doc.get::<String, _>("content_sha256") != *hash
                || chartlock_core::sha256_hex(doc.get::<&str, _>("content").as_bytes()) != *hash
            {
                return Err(stale());
            }
        }
        fact.bind_review(fact_version)?;
        if snapshot != serde_json::to_value(&fact.review)?
            || fact.review.digest != expected_review
            || fact.approved_payload_json != approved_payload_json
            || fact.approved_payload_sha256 != approved_payload_sha256
        {
            return Err(stale());
        }

        let next_state = if approve {
            current_state
                .transition(FactLifecycleState::ApprovedQueued)
                .map_err(|e| DbError::InvalidState(e.to_string()))?
        } else {
            current_state
                .transition(FactLifecycleState::Rejected)
                .map_err(|e| DbError::InvalidState(e.to_string()))?
        };

        let publication_id = format!("pub-{}-v{}", fact.review.run_id, fact_version);
        let approval_id = Uuid::new_v4();
        let decision_str = if approve { "approved" } else { "rejected" };

        sqlx::query(
            "INSERT INTO approvals (
                approval_id, publication_id, fact_id, fact_version, patient_id,
                actor_principal_id, decision, reason, destination_domain, policy_version,
                expected_source_sha256, approved_payload_sha256,review_digest
             ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,'shared_care',$9,$10,$11,$12)",
        )
        .bind(approval_id)
        .bind(&publication_id)
        .bind(fact_id)
        .bind(fact_version)
        .bind(patient_id)
        .bind(&principal.principal_id)
        .bind(decision_str)
        .bind(reason)
        .bind(POLICY_VERSION)
        .bind(&fact.source_doc_sha256)
        .bind(&approved_payload_sha256)
        .bind(expected_review)
        .execute(&mut *tx)
        .await
        .map_err(|e| {
            if e.to_string().contains("duplicate key") {
                DbError::DuplicateDecision(publication_id.clone())
            } else {
                DbError::Sqlx(e)
            }
        })?;

        sqlx::query(
            "UPDATE fact_versions SET status = $1, updated_at = NOW()
             WHERE fact_id = $2 AND version = $3",
        )
        .bind(next_state.as_str())
        .bind(fact_id)
        .bind(fact_version)
        .execute(&mut *tx)
        .await?;

        let mut invalidated_decisions: Vec<(Uuid, String)> = Vec::new();
        if approve {
            if let Some(prior_v) = fact.supersedes_version {
                sqlx::query(
                    "UPDATE fact_versions SET status = 'superseded', updated_at = NOW()
                     WHERE fact_id = $1 AND version = $2 AND patient_id = $3 AND status = 'published_verified'",
                )
                .bind(fact_id)
                .bind(prior_v)
                .bind(patient_id)
                .execute(&mut *tx)
                .await?;

                let outdated_reason = format!(
                    "Superseded by approved withdrawal {} v{} (earlier {} v{} marked entered in error).",
                    fact_id, fact_version, fact_id, prior_v
                );
                let invalidated_rows = sqlx::query(
                    "WITH RECURSIVE affected(decision_id) AS (
                        SELECT dd.decision_id
                        FROM decision_dependencies dd
                        WHERE dd.depends_on_fact_id = $1 AND dd.depends_on_fact_version = $2
                        UNION
                        SELECT dd.decision_id
                        FROM decision_dependencies dd
                        JOIN affected a ON dd.depends_on_decision_id = a.decision_id
                     )
                     UPDATE decisions
                     SET status = 'outdated',
                         outdated_at = NOW(),
                         outdated_reason = $3,
                         outdated_by_fact_id = $1,
                         outdated_by_fact_version = $4
                     WHERE decision_id IN (SELECT decision_id FROM affected)
                       AND patient_id = $5
                       AND status = 'current'
                     RETURNING decision_id, role",
                )
                .bind(fact_id)
                .bind(prior_v)
                .bind(&outdated_reason)
                .bind(fact_version)
                .bind(patient_id)
                .fetch_all(&mut *tx)
                .await?;
                for r in invalidated_rows {
                    invalidated_decisions.push((r.get("decision_id"), r.get("role")));
                }

                // If approving a withdrawal, mark any other pending positive drafts supported by
                // the withdrawn source as stale_source_changed in the same transaction.
                if fact.is_withdrawal {
                    sqlx::query(
                        "UPDATE fact_versions
                         SET status = 'stale_source_changed', updated_at = NOW()
                         WHERE patient_id = $1
                           AND fact_id = $2
                           AND version <> $3
                           AND is_withdrawal = false
                           AND status = 'pending_review'
                           AND source_doc_id = $4
                           AND source_doc_version = $5
                           AND source_doc_sha256 = $6",
                    )
                    .bind(patient_id)
                    .bind(fact_id)
                    .bind(fact_version)
                    .bind(&fact.comparison_doc_id)
                    .bind(fact.comparison_doc_version)
                    .bind(&fact.review.comparison_sha256)
                    .execute(&mut *tx)
                    .await?;
                }
            }

            sqlx::query(
                "INSERT INTO publication_outbox (
                    outbox_id, publication_id, fact_id, fact_version, patient_id,
                    destination_pack_domain, approved_payload_json, approved_payload_sha256, state
                 ) VALUES ($1,$2,$3,$4,$5,'shared_care',$6,$7,'queued')",
            )
            .bind(Uuid::new_v4())
            .bind(&publication_id)
            .bind(fact_id)
            .bind(fact_version)
            .bind(patient_id)
            .bind(&approved_payload_json)
            .bind(&approved_payload_sha256)
            .execute(&mut *tx)
            .await?;
        }

        // Audit record in same transaction (fail-closed)
        let audit_action = if fact.is_withdrawal {
            if approve {
                "correction_withdrawal_approved"
            } else {
                "correction_withdrawal_rejected"
            }
        } else if approve {
            "disclosure_approved"
        } else {
            "disclosure_rejected"
        };
        let audit_summary = if fact.is_withdrawal {
            if approve {
                format!(
                    "Approved withdrawal {} v{} superseding v{}; marked {} dependent decision(s) outdated and queued shared-care update.",
                    fact_id,
                    fact_version,
                    fact.supersedes_version.unwrap_or(0),
                    invalidated_decisions.len()
                )
            } else {
                format!(
                    "Rejected withdrawal draft {} v{}; prior shared version and current decisions remain active.",
                    fact_id, fact_version
                )
            }
        } else if approve {
            format!(
                "Approved bounded disclosure of {fact_id} v{fact_version} for shared-care publication."
            )
        } else {
            format!(
                "Rejected disclosure of {fact_id} v{fact_version}; zero shared-care writes queued."
            )
        };
        sqlx::query(
            "INSERT INTO audit_events (
                event_id, session_id, actor_principal_id, actor_role, agent_name,
                action, patient_id, pack_domain, purpose, result, policy_version,
                evidence_refs_json, sanitized_summary,run_id
             ) VALUES ($1,$2,$3,$4,'human_reviewer',$5,$6,'shared_care','disclosure_review',$7,$8,$9,$10,$11)",
        )
        .bind(Uuid::new_v4())
        .bind(principal.session_id)
        .bind(&principal.principal_id)
        .bind(principal.role.as_str())
        .bind(audit_action)
        .bind(patient_id)
        .bind(decision_str)
        .bind(POLICY_VERSION)
        .bind(serde_json::json!({
            "fact_id": fact_id,
            "fact_version": fact_version,
            "supersedes_version": fact.supersedes_version,
            "publication_id": publication_id,
            "approved_payload_sha256": approved_payload_sha256,
            "invalidated_decision_count": invalidated_decisions.len()
        }))
        .bind(audit_summary)
        .bind(fact.review.run_id).execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok((publication_id, next_state))
    }

    pub async fn get_outbox_by_fact(
        &self,
        fact_id: &str,
        fact_version: i32,
    ) -> Result<Option<OutboxJob>, DbError> {
        let row = sqlx::query(
            "SELECT outbox_id, publication_id, fact_id, fact_version, patient_id,
                    destination_pack_domain, approved_payload_json, approved_payload_sha256,
                    state, attempt_count, max_attempts, meko_conversation_id, remote_memory_id,
                    add_to_promote_ms, promote_to_visible_ms, last_error,delivery_started,updated_at
             FROM publication_outbox
             WHERE fact_id = $1 AND fact_version = $2",
        )
        .bind(fact_id)
        .bind(fact_version)
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.map(Self::map_outbox_row))
    }

    // One publisher per solo database. The transaction-scoped lock is held
    // across provider calls and is released by Postgres on disconnect.
    pub async fn take_publication(
        &self,
        mode: RuntimeMode,
    ) -> Result<Option<(Transaction<'static, Postgres>, OutboxJob)>, DbError> {
        self.take_delivery(mode, false).await
    }
    pub async fn take_delivery(
        &self,
        mode: RuntimeMode,
        existing: bool,
    ) -> Result<Option<(Transaction<'static, Postgres>, OutboxJob)>, DbError> {
        let Some(guard) = self.publisher_guard().await? else {
            return Ok(None);
        };
        self.recover_interrupted_outbox_jobs(mode).await?;
        Ok(self
            .claim_next_outbox_job(mode, existing)
            .await?
            .map(|job| (guard, job)))
    }
    async fn publisher_guard(&self) -> Result<Option<Transaction<'static, Postgres>>, DbError> {
        let mut guard = self.pool.begin().await?;
        let held: bool = sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(8823)")
            .fetch_one(&mut *guard)
            .await?;
        Ok(held.then_some(guard))
    }
    async fn claim_next_outbox_job(
        &self,
        mode: RuntimeMode,
        existing: bool,
    ) -> Result<Option<OutboxJob>, DbError> {
        let candidate_patients: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT o.patient_id
             FROM publication_outbox o
             WHERE ($1 AND o.state='failed_review_required' AND o.remote_memory_id IS NOT NULL) OR (NOT $1 AND o.state IN ('queued','ambiguous_reconciling','failed_retryable') AND o.attempt_count < o.max_attempts)
             ORDER BY o.patient_id ASC",
        ).bind(existing)
        .fetch_all(&self.pool)
        .await?;

        for patient_id in candidate_patients {
            let mut tx = self.begin_scoped_tx(&patient_id, "publisher").await?;
            let row = sqlx::query(
                "SELECT o.*, r.run_id AS verified_run, b.pack_uuid AS verified_destination
                 FROM publication_outbox o
                 JOIN fact_versions f ON (f.fact_id,f.version,f.patient_id)=(o.fact_id,o.fact_version,o.patient_id)
                 JOIN workflow_runs r ON r.run_id=f.created_by_run_id AND r.patient_id=f.patient_id
                 JOIN approvals a ON a.publication_id=o.publication_id AND (a.fact_id,a.fact_version,a.patient_id)=(o.fact_id,o.fact_version,o.patient_id)
                 JOIN pack_bindings b ON b.patient_id=o.patient_id AND b.domain=o.destination_pack_domain AND b.mode=r.mode
                 WHERE o.patient_id=$3
                   AND r.mode=$1 AND f.review->>'mode'=$1 AND f.review->>'destination'=b.pack_uuid
                   AND r.run_id::text=f.review->>'run_id' AND a.review_digest=f.review->>'digest'
                   AND a.policy_version=$2 AND a.decision='approved'
                   AND a.destination_domain=b.domain AND a.approved_payload_sha256=o.approved_payload_sha256
                   AND f.approved_payload_sha256=o.approved_payload_sha256 AND f.approved_payload_json=o.approved_payload_json
                   AND (($4 AND f.status='verification_failed' AND o.state='failed_review_required'
                     AND o.delivery_started AND o.remote_memory_id IS NOT NULL AND o.meko_conversation_id IS NOT NULL)
                     OR (NOT $4 AND f.status IN ('approved_queued','publishing','ambiguous_reconciling')
                   AND o.state IN ('queued','ambiguous_reconciling','failed_retryable')
                   AND o.attempt_count<o.max_attempts))
                 ORDER BY o.created_at LIMIT 1 FOR UPDATE OF o SKIP LOCKED",
            )
            .bind(mode.as_str())
            .bind(POLICY_VERSION)
            .bind(&patient_id).bind(existing)
            .fetch_optional(&mut *tx)
            .await?;

            let Some(r) = row else {
                tx.commit().await?;
                continue;
            };
            let mut job = Self::map_outbox_row(r);

            sqlx::query(
                "UPDATE publication_outbox
                 SET state = 'publishing', attempt_count = attempt_count + $2, locked_at = NOW(), updated_at = NOW()
                 WHERE outbox_id = $1",
            )
            .bind(job.outbox_id).bind(i32::from(!existing))
            .execute(&mut *tx)
            .await?;

            sqlx::query(
                "UPDATE fact_versions SET status = 'publishing', updated_at = NOW()
                 WHERE fact_id = $1 AND version = $2",
            )
            .bind(&job.fact_id)
            .bind(job.fact_version)
            .execute(&mut *tx)
            .await?;

            tx.commit().await?;
            job.attempt_count += i32::from(!existing);
            job.state = "publishing".to_string();
            return Ok(Some(job));
        }

        Ok(None)
    }

    async fn recover_interrupted_outbox_jobs(&self, mode: RuntimeMode) -> Result<u64, DbError> {
        let publishing_patients: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT patient_id FROM publication_outbox WHERE state = 'publishing'",
        )
        .fetch_all(&self.pool)
        .await?;

        let mut total = 0u64;
        for patient_id in publishing_patients {
            let mut tx = self.begin_scoped_tx(&patient_id, "publisher").await?;
            let res = sqlx::query(
                "WITH recovered AS (
                    UPDATE publication_outbox o
                    SET state = CASE WHEN attempt_count >= max_attempts THEN 'failed_review_required' ELSE 'ambiguous_reconciling' END,
                        updated_at = now()
                    FROM fact_versions f
                    JOIN workflow_runs r ON r.run_id = f.created_by_run_id
                    WHERE (f.fact_id, f.version, f.patient_id) = (o.fact_id, o.fact_version, o.patient_id)
                      AND o.patient_id = $2
                      AND o.state = 'publishing'
                      AND r.mode = $1
                      AND f.review->>'mode' = $1
                    RETURNING o.fact_id, o.fact_version, o.state
                 )
                 UPDATE fact_versions f
                 SET status = CASE WHEN x.state = 'failed_review_required' THEN 'verification_failed' ELSE x.state END
                 FROM recovered x
                 WHERE (f.fact_id, f.version) = (x.fact_id, x.fact_version)",
            )
            .bind(mode.as_str())
            .bind(&patient_id)
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
            total += res.rows_affected();
        }
        Ok(total)
    }
    pub async fn publication_audit(&self, job: &OutboxJob, result: &str) -> Result<(), DbError> {
        sqlx::query("INSERT INTO audit_events(event_id,actor_principal_id,actor_role,agent_name,action,patient_id,pack_domain,purpose,result,policy_version,sanitized_summary,run_id)
           VALUES ($1,'chartlock_publisher','publisher','publisher_worker','publication_attempt',$2,'shared_care','shared_care_publication',$3,$4,'Shared publication verification',$5)")
           .bind(Uuid::new_v4()).bind(&job.patient_id).bind(result).bind(POLICY_VERSION).bind(job.verified_run).execute(&self.pool).await?;
        Ok(())
    }
    pub async fn record_add_intent(&self, id: Uuid) -> Result<(), DbError> {
        let n=sqlx::query("UPDATE publication_outbox SET delivery_started=true WHERE outbox_id=$1 AND NOT delivery_started AND state='publishing'")
            .bind(id).execute(&self.pool).await?.rows_affected();
        if n != 1 {
            return Err(DbError::InvalidState("add already attempted".into()));
        }
        Ok(())
    }
    pub async fn save_outbox_progress(
        &self,
        outbox_id: Uuid,
        meko_conversation_id: Option<&str>,
        remote_memory_id: Option<&str>,
    ) -> Result<(), DbError> {
        sqlx::query(
            "UPDATE publication_outbox
             SET meko_conversation_id = COALESCE($2, meko_conversation_id),
                 remote_memory_id = COALESCE($3, remote_memory_id),
                 updated_at = NOW()
             WHERE outbox_id = $1",
        )
        .bind(outbox_id)
        .bind(meko_conversation_id)
        .bind(remote_memory_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn mark_outbox_verified(
        &self,
        outbox_id: Uuid,
        patient_id: &str,
        fact_id: &str,
        fact_version: i32,
        meko_conversation_id: &str,
        remote_memory_id: &str,
        add_to_promote_ms: i64,
        promote_to_visible_ms: i64,
    ) -> Result<(), DbError> {
        self.mark_outbox_verified_inner(
            outbox_id,
            patient_id,
            fact_id,
            fact_version,
            meko_conversation_id,
            remote_memory_id,
            add_to_promote_ms,
            promote_to_visible_ms,
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn mark_outbox_verified_with_audit(
        &self,
        outbox_id: Uuid,
        patient_id: &str,
        fact_id: &str,
        fact_version: i32,
        meko_conversation_id: &str,
        remote_memory_id: &str,
        add_to_promote_ms: i64,
        promote_to_visible_ms: i64,
        audit: &AuditEventInsert,
    ) -> Result<(), DbError> {
        self.mark_outbox_verified_inner(
            outbox_id,
            patient_id,
            fact_id,
            fact_version,
            meko_conversation_id,
            remote_memory_id,
            add_to_promote_ms,
            promote_to_visible_ms,
            Some(audit),
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn mark_outbox_verified_inner(
        &self,
        outbox_id: Uuid,
        patient_id: &str,
        fact_id: &str,
        fact_version: i32,
        meko_conversation_id: &str,
        remote_memory_id: &str,
        add_to_promote_ms: i64,
        promote_to_visible_ms: i64,
        audit: Option<&AuditEventInsert>,
    ) -> Result<(), DbError> {
        let mut tx = self.begin_scoped_tx(patient_id, "publisher").await?;
        sqlx::query(
            "UPDATE publication_outbox
             SET state = 'published_verified',
                 meko_conversation_id = $2,
                 remote_memory_id = $3,
                 promoted_at = NOW(),
                 verified_at = NOW(),
                 add_to_promote_ms = $4,
                 promote_to_visible_ms = $5,
                 last_error = NULL,
                 updated_at = NOW()
             WHERE outbox_id = $1",
        )
        .bind(outbox_id)
        .bind(meko_conversation_id)
        .bind(remote_memory_id)
        .bind(add_to_promote_ms)
        .bind(promote_to_visible_ms)
        .execute(&mut *tx)
        .await?;

        let updated = sqlx::query(
            "UPDATE fact_versions
             SET status = 'published_verified', updated_at = NOW()
             WHERE fact_id = $1 AND version = $2 AND status IN ('publishing', 'ambiguous_reconciling')",
        )
        .bind(fact_id)
        .bind(fact_version)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if updated != 1 {
            return Err(DbError::InvalidState(
                "fact version was superseded or is no longer publishing; refusing to reactivate"
                    .into(),
            ));
        }

        if let Some(ev) = audit {
            Self::insert_audit_tx(&mut tx, ev).await?;
        }

        tx.commit().await?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn mark_outbox_state(
        &self,
        outbox_id: Uuid,
        patient_id: &str,
        fact_id: &str,
        fact_version: i32,
        outbox_state: &str,
        fact_state: &str,
        last_error: &str,
    ) -> Result<(), DbError> {
        let mut tx = self.begin_scoped_tx(patient_id, "publisher").await?;
        sqlx::query(
            "UPDATE publication_outbox
             SET state = $2, last_error = $3, updated_at = NOW()
             WHERE outbox_id = $1",
        )
        .bind(outbox_id)
        .bind(outbox_state)
        .bind(last_error)
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            "UPDATE fact_versions
             SET status = $3, updated_at = NOW()
             WHERE fact_id = $1 AND version = $2",
        )
        .bind(fact_id)
        .bind(fact_version)
        .bind(fact_state)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(())
    }

    /// Checks whether a given fact_id + version + sha256 is active and published_verified.
    /// Used by Pharmacy to validate collective memory retrieved from Meko (solo-account guard).
    #[allow(clippy::too_many_arguments)]
    pub async fn verify_active_published_fact_index(
        &self,
        patient_id: &str,
        payload: &ShareableFactPayload,
        digest: &str,
        publication: &str,
        remote: &str,
        pack: &str,
        mode: RuntimeMode,
    ) -> Result<bool, DbError> {
        let mut tx = self.begin_scoped_tx(patient_id, "pharmacy").await?;
        let row=sqlx::query("SELECT 1 FROM fact_versions f
            JOIN publication_outbox o ON (o.fact_id,o.fact_version,o.patient_id)=(f.fact_id,f.version,f.patient_id)
            JOIN approvals a ON a.publication_id=o.publication_id AND (a.fact_id,a.fact_version,a.patient_id)=(f.fact_id,f.version,f.patient_id)
            JOIN workflow_runs r ON r.run_id=f.created_by_run_id AND r.patient_id=f.patient_id
            WHERE f.patient_id=$1 AND f.fact_id=$2 AND f.version=$3 AND f.approved_payload_sha256=$4
            AND o.approved_payload_sha256=$4 AND a.approved_payload_sha256=$4 AND a.decision='approved'
            AND o.publication_id=$5 AND o.remote_memory_id=$6 AND f.review->>'destination'=$7 AND r.mode=$8
            AND a.review_digest=f.review->>'digest' AND f.status='published_verified' AND o.state='published_verified'
            AND f.version=(SELECT MAX(version) FROM fact_versions WHERE patient_id=$1 AND fact_id=$2 AND status='published_verified')")
            .bind(patient_id).bind(&payload.fact_id).bind(payload.version).bind(digest).bind(publication).bind(remote).bind(pack).bind(mode.as_str()).fetch_optional(&mut *tx).await?;
        tx.commit().await?;
        Ok(row.is_some())
    }

    pub async fn insert_decision(&self, decision: &DecisionRecord) -> Result<(), DbError> {
        let mut tx = self
            .begin_scoped_tx(&decision.patient_id, &decision.role)
            .await?;
        let mode_str = if decision.mode.is_empty() {
            "fixture"
        } else {
            decision.mode.as_str()
        };
        let fixture_scope = if mode_str == "fixture" {
            Some(patient_fixture_scope(&decision.patient_id))
        } else {
            None
        };
        sqlx::query(
            "INSERT INTO decisions (
                decision_id, patient_id, run_id, role, order_id, rule_id, rule_version,
                outcome, fact_id, fact_version, fact_digest, receipt_json, status,
                meko_trace_ref, artifact_sha256, mode, fixture_scope, publication_id,
                evidence_snapshot_json, artifact_filename, artifact_content_hash
             ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21)",
        )
        .bind(decision.decision_id)
        .bind(&decision.patient_id)
        .bind(decision.run_id)
        .bind(&decision.role)
        .bind(&decision.order_id)
        .bind(&decision.rule_id)
        .bind(&decision.rule_version)
        .bind(&decision.outcome)
        .bind(&decision.fact_id)
        .bind(decision.fact_version)
        .bind(&decision.fact_digest)
        .bind(&decision.receipt_json)
        .bind(&decision.status)
        .bind(&decision.meko_trace_ref)
        .bind(&decision.artifact_sha256)
        .bind(mode_str)
        .bind(fixture_scope)
        .bind(&decision.publication_id)
        .bind(&decision.evidence_snapshot_json)
        .bind(&decision.artifact_filename)
        .bind(&decision.artifact_content_hash)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Atomically verifies active session, role assignment, evidence version freshness, and
    /// parent decision currency before persisting a decision, its immutable integrity seal,
    /// its dependency links, replacement pointer, and mandatory audit event in ONE transaction.
    /// Prevents in-flight race conditions and guarantees no active decision can commit without an audit trail.
    #[allow(clippy::too_many_arguments)]
    pub async fn insert_decision_checked(
        &self,
        principal: &AuthenticatedPrincipal,
        decision: &DecisionRecord,
        integrity: &DecisionIntegrityInsert,
        dependencies: &[DecisionDependencyInsert],
        expected: &ExpectedDecisionEvidence,
        audit_event: &AuditEventInsert,
    ) -> Result<(), DbError> {
        let mut tx = self
            .begin_scoped_tx(&decision.patient_id, &decision.role)
            .await?;
        sqlx::query("SELECT pg_advisory_xact_lock(8822)")
            .execute(&mut *tx)
            .await?;

        // 1. Re-verify active session & assignment inside the serialized commit transaction
        let assigned = sqlx::query(
            "SELECT 1 FROM assignments a
             JOIN principals p USING (principal_id, role)
             JOIN sessions s USING (principal_id, role)
             WHERE a.principal_id = $1 AND a.patient_id = $2 AND a.role = $3
               AND a.purpose = CASE a.role
                   WHEN 'clinical' THEN 'medication_reconciliation_review'
                   WHEN 'pharmacy' THEN 'order_verification'
                   WHEN 'billing' THEN 'claim_status_check'
               END
               AND a.revoked_at IS NULL
               AND a.valid_from <= NOW() AND a.valid_until > clock_timestamp()
               AND s.session_id = $4 AND s.revoked_at IS NULL AND s.expires_at > clock_timestamp()
             FOR SHARE OF s",
        )
        .bind(&principal.principal_id)
        .bind(&decision.patient_id)
        .bind(principal.role.as_str())
        .bind(principal.session_id)
        .fetch_optional(&mut *tx)
        .await?;
        if assigned.is_none() {
            return Err(DbError::Forbidden(
                "session or assignment expired before decision commit".into(),
            ));
        }

        let stale = |msg: &str| DbError::StaleSource {
            expected: "captured_evidence".into(),
            current: msg.into(),
        };

        // 2. Verify no pending withdrawal arrived in-flight (unless this decision IS a verification_pending notice)
        if decision.outcome != "verification_pending" {
            let pending_withdrawal = sqlx::query(
                "SELECT 1 FROM publication_outbox o
                 JOIN approvals a ON a.publication_id = o.publication_id
                 WHERE o.patient_id = $1
                   AND a.decision = 'approved'
                   AND o.approved_payload_json->>'kind' = 'reaction_withdrawn'
                   AND o.state IN ('queued', 'publishing', 'ambiguous_reconciling', 'failed_retryable', 'failed_review_required')
                 LIMIT 1",
            )
            .bind(&decision.patient_id)
            .fetch_optional(&mut *tx)
            .await?;
            if pending_withdrawal.is_some() {
                return Err(stale("withdrawal_pending_during_flight"));
            }
        }

        // 3. Verify the captured active fact state is still current
        if let Some((ref fact_id, fact_version, ref fact_digest, ref pub_id)) = expected.active_fact
        {
            let still_active = sqlx::query(
                "SELECT 1 FROM fact_versions f
                 JOIN publication_outbox o
                   ON (o.fact_id, o.fact_version, o.patient_id) = (f.fact_id, f.version, f.patient_id)
                 JOIN approvals a
                   ON a.publication_id = o.publication_id
                  AND (a.fact_id, a.fact_version, a.patient_id) = (f.fact_id, f.version, f.patient_id)
                 JOIN workflow_runs r
                   ON r.run_id = f.created_by_run_id AND r.patient_id = f.patient_id
                 WHERE f.patient_id = $1 AND f.fact_id = $2 AND f.version = $3
                   AND f.approved_payload_sha256 = $4 AND o.publication_id = $5
                   AND r.mode = $6
                   AND a.decision = 'approved'
                   AND f.status = 'published_verified'
                   AND o.state = 'published_verified'
                   AND f.version = (
                       SELECT MAX(version) FROM fact_versions
                       WHERE patient_id = $1 AND fact_id = $2 AND status = 'published_verified'
                   )",
            )
            .bind(&decision.patient_id)
            .bind(fact_id)
            .bind(fact_version)
            .bind(fact_digest)
            .bind(pub_id)
            .bind(expected.mode.as_str())
            .fetch_optional(&mut *tx)
            .await?;
            if still_active.is_none() {
                return Err(stale("fact_version_superseded_in_flight"));
            }
        } else if decision.role == "pharmacy" && decision.outcome == "history_unresolved" {
            // If Pharmacy retrieved "no active fact", ensure no NEW published_verified version appeared in-flight
            let current_max: Option<i32> = sqlx::query_scalar(
                "SELECT MAX(f.version) FROM fact_versions f
                 JOIN workflow_runs r ON r.run_id = f.created_by_run_id
                 WHERE f.patient_id = $1 AND r.mode = $2 AND f.status = 'published_verified'",
            )
            .bind(&decision.patient_id)
            .bind(expected.mode.as_str())
            .fetch_one(&mut *tx)
            .await?;
            if current_max != expected.captured_max_published_version {
                return Err(stale("new_published_fact_appeared_in_flight"));
            }
        }

        // 4. Verify referenced parent decision (e.g., pharmacy alert cited by clinical handoff) is still current
        if let Some(parent_id) = expected.parent_decision_id {
            let parent_row = sqlx::query(
                "SELECT status, fact_id, fact_version, fact_digest, publication_id, mode
                 FROM decisions
                 WHERE decision_id = $1 AND patient_id = $2",
            )
            .bind(parent_id)
            .bind(&decision.patient_id)
            .fetch_optional(&mut *tx)
            .await?;
            let Some(pr) = parent_row else {
                return Err(stale("parent_decision_missing"));
            };
            let p_status: String = pr.get("status");
            let p_mode: String = pr.get("mode");
            if p_status != "current" || p_mode != expected.mode.as_str() {
                return Err(stale("parent_decision_outdated_in_flight"));
            }
            if let Some((ref fid, fv, ref fdig, ref pid)) = expected.active_fact {
                let p_fid: Option<String> = pr.get("fact_id");
                let p_fv: Option<i32> = pr.get("fact_version");
                let p_fdig: Option<String> = pr.get("fact_digest");
                let p_pid: Option<String> = pr.get("publication_id");
                if p_fid.as_deref() != Some(fid.as_str())
                    || p_fv != Some(fv)
                    || p_fdig.as_deref() != Some(fdig.as_str())
                    || p_pid.as_deref() != Some(pid.as_str())
                {
                    return Err(stale("parent_decision_fact_mismatch"));
                }
            }
        }

        // 5. Insert decision atomically
        let mode_str = expected.mode.as_str();
        let fixture_scope = if expected.mode == RuntimeMode::Fixture {
            Some(patient_fixture_scope(&decision.patient_id))
        } else {
            None
        };
        sqlx::query(
            "INSERT INTO decisions (
                decision_id, patient_id, run_id, role, order_id, rule_id, rule_version,
                outcome, fact_id, fact_version, fact_digest, receipt_json, status,
                meko_trace_ref, artifact_sha256, mode, fixture_scope, publication_id,
                evidence_snapshot_json, artifact_filename, artifact_content_hash
             ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21)",
        )
        .bind(decision.decision_id)
        .bind(&decision.patient_id)
        .bind(decision.run_id)
        .bind(&decision.role)
        .bind(&decision.order_id)
        .bind(&decision.rule_id)
        .bind(&decision.rule_version)
        .bind(&decision.outcome)
        .bind(&decision.fact_id)
        .bind(decision.fact_version)
        .bind(&decision.fact_digest)
        .bind(&decision.receipt_json)
        .bind(&decision.status)
        .bind(&decision.meko_trace_ref)
        .bind(&decision.artifact_sha256)
        .bind(mode_str)
        .bind(fixture_scope)
        .bind(&decision.publication_id)
        .bind(&decision.evidence_snapshot_json)
        .bind(&decision.artifact_filename)
        .bind(&decision.artifact_content_hash)
        .execute(&mut *tx)
        .await?;

        // 6. Insert immutable integrity seal in the same transaction
        sqlx::query(
            "INSERT INTO decision_integrity (
                decision_id, patient_id, role, seal_version, seal_sha256,
                dependencies_sha256, approval_id, approval_sha256, artifact_canonical_bytes
             ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
        )
        .bind(decision.decision_id)
        .bind(&decision.patient_id)
        .bind(&decision.role)
        .bind(&integrity.seal_version)
        .bind(&integrity.seal_sha256)
        .bind(&integrity.dependencies_sha256)
        .bind(integrity.approval_id)
        .bind(&integrity.approval_sha256)
        .bind(&integrity.artifact_canonical_bytes)
        .execute(&mut *tx)
        .await?;

        // 7. Insert dependency links in the same transaction
        for dep in dependencies {
            sqlx::query(
                "INSERT INTO decision_dependencies (
                    decision_id, depends_on_fact_id, depends_on_fact_version,
                    depends_on_publication_id, depends_on_decision_id, dependency_kind
                 ) VALUES ($1,$2,$3,$4,$5,$6)",
            )
            .bind(decision.decision_id)
            .bind(&dep.depends_on_fact_id)
            .bind(dep.depends_on_fact_version)
            .bind(&dep.depends_on_publication_id)
            .bind(dep.depends_on_decision_id)
            .bind(&dep.dependency_kind)
            .execute(&mut *tx)
            .await?;
        }

        // 8. Link replacement pointer on prior outdated decision if applicable
        if let Some(old_id) = expected.supersedes_decision_id {
            sqlx::query(
                "UPDATE decisions
                 SET superseded_by_decision_id = $1
                 WHERE decision_id = $2 AND patient_id = $3 AND role = $4 AND status = 'outdated'",
            )
            .bind(decision.decision_id)
            .bind(old_id)
            .bind(&decision.patient_id)
            .bind(&decision.role)
            .execute(&mut *tx)
            .await?;
        }

        // 9. Insert mandatory audit event in the SAME transaction (fail-closed rollback on audit failure)
        Self::insert_audit_tx(&mut tx, audit_event).await?;

        tx.commit().await?;
        Ok(())
    }

    /// Atomically persists an independent Billing claim decision, its immutable integrity seal,
    /// and its mandatory audit event in ONE transaction.
    pub async fn insert_billing_decision_with_audit(
        &self,
        decision: &DecisionRecord,
        integrity: &DecisionIntegrityInsert,
        audit_event: &AuditEventInsert,
    ) -> Result<(), DbError> {
        let mut tx = self
            .begin_scoped_tx(&decision.patient_id, &decision.role)
            .await?;
        let mode_str = if decision.mode.is_empty() {
            "fixture"
        } else {
            decision.mode.as_str()
        };
        let fixture_scope = if mode_str == "fixture" {
            Some(patient_fixture_scope(&decision.patient_id))
        } else {
            None
        };
        sqlx::query(
            "INSERT INTO decisions (
                decision_id, patient_id, run_id, role, order_id, rule_id, rule_version,
                outcome, fact_id, fact_version, fact_digest, receipt_json, status,
                meko_trace_ref, artifact_sha256, mode, fixture_scope, publication_id,
                evidence_snapshot_json, artifact_filename, artifact_content_hash
             ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21)",
        )
        .bind(decision.decision_id)
        .bind(&decision.patient_id)
        .bind(decision.run_id)
        .bind(&decision.role)
        .bind(&decision.order_id)
        .bind(&decision.rule_id)
        .bind(&decision.rule_version)
        .bind(&decision.outcome)
        .bind(&decision.fact_id)
        .bind(decision.fact_version)
        .bind(&decision.fact_digest)
        .bind(&decision.receipt_json)
        .bind(&decision.status)
        .bind(&decision.meko_trace_ref)
        .bind(&decision.artifact_sha256)
        .bind(mode_str)
        .bind(fixture_scope)
        .bind(&decision.publication_id)
        .bind(&decision.evidence_snapshot_json)
        .bind(&decision.artifact_filename)
        .bind(&decision.artifact_content_hash)
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            "INSERT INTO decision_integrity (
                decision_id, patient_id, role, seal_version, seal_sha256,
                dependencies_sha256, approval_id, approval_sha256, artifact_canonical_bytes
             ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
        )
        .bind(decision.decision_id)
        .bind(&decision.patient_id)
        .bind(&decision.role)
        .bind(&integrity.seal_version)
        .bind(&integrity.seal_sha256)
        .bind(&integrity.dependencies_sha256)
        .bind(integrity.approval_id)
        .bind(&integrity.approval_sha256)
        .bind(&integrity.artifact_canonical_bytes)
        .execute(&mut *tx)
        .await?;

        Self::insert_audit_tx(&mut tx, audit_event).await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn get_decision_integrity(
        &self,
        patient_id: &str,
        decision_id: Uuid,
        role: Role,
    ) -> Result<Option<DecisionIntegrityRecord>, DbError> {
        let mut tx = self.begin_scoped_tx(patient_id, role.as_str()).await?;
        let row = sqlx::query(
            "SELECT decision_id, patient_id, role, seal_version, seal_sha256,
                    dependencies_sha256, approval_id, approval_sha256,
                    artifact_canonical_bytes, sealed_at
             FROM decision_integrity
             WHERE patient_id = $1 AND decision_id = $2",
        )
        .bind(patient_id)
        .bind(decision_id)
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(row.map(|r| DecisionIntegrityRecord {
            decision_id: r.get("decision_id"),
            patient_id: r.get("patient_id"),
            role: r.get("role"),
            seal_version: r.get("seal_version"),
            seal_sha256: r.get("seal_sha256"),
            dependencies_sha256: r.get("dependencies_sha256"),
            approval_id: r.get("approval_id"),
            approval_sha256: r.get("approval_sha256"),
            artifact_canonical_bytes: r.get("artifact_canonical_bytes"),
            sealed_at: r.get("sealed_at"),
        }))
    }

    /// Exact scoped query for the current decision linked to an active verified fact + publication.
    /// Completely independent of recent activity pagination (`LIMIT 25`).
    #[allow(clippy::too_many_arguments)]
    pub async fn find_current_decision_for_fact(
        &self,
        patient_id: &str,
        viewer_role: Role,
        target_role: &str,
        outcome: Option<&str>,
        mode: RuntimeMode,
        order_id: &str,
        fact_id: &str,
        fact_version: i32,
        fact_digest: &str,
        publication_id: &str,
    ) -> Result<Option<DecisionRecord>, DbError> {
        let mut tx = self
            .begin_scoped_tx(patient_id, viewer_role.as_str())
            .await?;
        let row = sqlx::query(
            "SELECT decision_id, patient_id, run_id, role, order_id, rule_id, rule_version,
                    outcome, fact_id, fact_version, fact_digest, receipt_json, status,
                    meko_trace_ref, artifact_sha256, created_at, mode, publication_id,
                    evidence_snapshot_json, outdated_at, outdated_reason, outdated_by_fact_id,
                    outdated_by_fact_version, superseded_by_decision_id,
                    artifact_filename, artifact_content_hash
             FROM decisions
             WHERE patient_id = $1
               AND role = $2
               AND status = 'current'
               AND mode = $3
               AND order_id = $4
               AND fact_id = $5
               AND fact_version = $6
               AND fact_digest = $7
               AND publication_id = $8
               AND ($9::text IS NULL OR outcome = $9)
             ORDER BY created_at DESC
             LIMIT 1",
        )
        .bind(patient_id)
        .bind(target_role)
        .bind(mode.as_str())
        .bind(order_id)
        .bind(fact_id)
        .bind(fact_version)
        .bind(fact_digest)
        .bind(publication_id)
        .bind(outcome)
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(row.map(Self::map_decision_row))
    }

    /// Exact scoped query for the latest unreplaced outdated decision of a role/outcome/mode.
    pub async fn find_unreplaced_outdated_decision(
        &self,
        patient_id: &str,
        viewer_role: Role,
        target_role: &str,
        outcome: Option<&str>,
        mode: RuntimeMode,
    ) -> Result<Option<DecisionRecord>, DbError> {
        let mut tx = self
            .begin_scoped_tx(patient_id, viewer_role.as_str())
            .await?;
        let row = sqlx::query(
            "SELECT decision_id, patient_id, run_id, role, order_id, rule_id, rule_version,
                    outcome, fact_id, fact_version, fact_digest, receipt_json, status,
                    meko_trace_ref, artifact_sha256, created_at, mode, publication_id,
                    evidence_snapshot_json, outdated_at, outdated_reason, outdated_by_fact_id,
                    outdated_by_fact_version, superseded_by_decision_id,
                    artifact_filename, artifact_content_hash
             FROM decisions
             WHERE patient_id = $1
               AND role = $2
               AND mode = $3
               AND status = 'outdated'
               AND superseded_by_decision_id IS NULL
               AND ($4::text IS NULL OR outcome = $4)
             ORDER BY created_at DESC
             LIMIT 1",
        )
        .bind(patient_id)
        .bind(target_role)
        .bind(mode.as_str())
        .bind(outcome)
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(row.map(Self::map_decision_row))
    }

    /// Exact recursive dependency lookup returning all role-visible decisions (direct and indirect)
    /// that depend on `(fact_id, fact_version)` in `mode`, independent of recent activity pagination.
    pub async fn find_decisions_dependent_on_fact(
        &self,
        patient_id: &str,
        viewer_role: Role,
        mode: RuntimeMode,
        fact_id: &str,
        fact_version: i32,
    ) -> Result<Vec<DecisionRecord>, DbError> {
        let mut tx = self
            .begin_scoped_tx(patient_id, viewer_role.as_str())
            .await?;
        let rows = sqlx::query(
            "WITH RECURSIVE affected(decision_id) AS (
                SELECT dd.decision_id
                FROM decision_dependencies dd
                WHERE dd.depends_on_fact_id = $1 AND dd.depends_on_fact_version = $2
                UNION
                SELECT dd.decision_id
                FROM decision_dependencies dd
                JOIN affected a ON dd.depends_on_decision_id = a.decision_id
             )
             SELECT d.decision_id, d.patient_id, d.run_id, d.role, d.order_id, d.rule_id, d.rule_version,
                    d.outcome, d.fact_id, d.fact_version, d.fact_digest, d.receipt_json, d.status,
                    d.meko_trace_ref, d.artifact_sha256, d.created_at, d.mode, d.publication_id,
                    d.evidence_snapshot_json, d.outdated_at, d.outdated_reason, d.outdated_by_fact_id,
                    d.outdated_by_fact_version, d.superseded_by_decision_id,
                    d.artifact_filename, d.artifact_content_hash
             FROM decisions d
             WHERE d.decision_id IN (SELECT decision_id FROM affected)
               AND d.patient_id = $3
               AND d.mode = $4
             ORDER BY d.created_at DESC",
        )
        .bind(fact_id)
        .bind(fact_version)
        .bind(patient_id)
        .bind(mode.as_str())
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(rows.into_iter().map(Self::map_decision_row).collect())
    }

    /// Exact scoped lookup for the current independent Billing decision on a claim.
    pub async fn find_current_billing_decision(
        &self,
        patient_id: &str,
        claim_id: &str,
        mode: RuntimeMode,
    ) -> Result<Option<DecisionRecord>, DbError> {
        let mut tx = self.begin_scoped_tx(patient_id, "billing").await?;
        let row = sqlx::query(
            "SELECT decision_id, patient_id, run_id, role, order_id, rule_id, rule_version,
                    outcome, fact_id, fact_version, fact_digest, receipt_json, status,
                    meko_trace_ref, artifact_sha256, created_at, mode, publication_id,
                    evidence_snapshot_json, outdated_at, outdated_reason, outdated_by_fact_id,
                    outdated_by_fact_version, superseded_by_decision_id,
                    artifact_filename, artifact_content_hash
             FROM decisions
             WHERE patient_id = $1
               AND role = 'billing'
               AND status = 'current'
               AND mode = $2
               AND order_id = $3
             ORDER BY created_at DESC
             LIMIT 1",
        )
        .bind(patient_id)
        .bind(mode.as_str())
        .bind(claim_id)
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(row.map(Self::map_decision_row))
    }

    /// Exact scoped lookup for the latest decision for a role/mode (optionally filtered by status).
    pub async fn find_latest_decision_for_role(
        &self,
        patient_id: &str,
        viewer_role: Role,
        target_role: &str,
        mode: RuntimeMode,
        status: Option<&str>,
    ) -> Result<Option<DecisionRecord>, DbError> {
        let mut tx = self
            .begin_scoped_tx(patient_id, viewer_role.as_str())
            .await?;
        let row = sqlx::query(
            "SELECT decision_id, patient_id, run_id, role, order_id, rule_id, rule_version,
                    outcome, fact_id, fact_version, fact_digest, receipt_json, status,
                    meko_trace_ref, artifact_sha256, created_at, mode, publication_id,
                    evidence_snapshot_json, outdated_at, outdated_reason, outdated_by_fact_id,
                    outdated_by_fact_version, superseded_by_decision_id,
                    artifact_filename, artifact_content_hash
             FROM decisions
             WHERE patient_id = $1
               AND role = $2
               AND mode = $3
               AND ($4::text IS NULL OR status = $4)
             ORDER BY created_at DESC
             LIMIT 1",
        )
        .bind(patient_id)
        .bind(target_role)
        .bind(mode.as_str())
        .bind(status)
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(row.map(Self::map_decision_row))
    }

    pub async fn count_decision_dependencies(&self, decision_id: Uuid) -> Result<i64, DbError> {
        let count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM decision_dependencies WHERE decision_id = $1")
                .bind(decision_id)
                .fetch_one(&self.pool)
                .await?;
        Ok(count)
    }

    /// Counts Billing's own authorized `read_claim_status` audit records referencing `decision_id`.
    /// Reads only Billing-role audit rows — zero clinical or shared-care access.
    pub async fn count_billing_decision_lookups(
        &self,
        patient_id: &str,
        decision_id: Uuid,
    ) -> Result<i64, DbError> {
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM audit_events
             WHERE patient_id = $1
               AND actor_role = 'billing'
               AND action = 'read_claim_status'
               AND result = 'allowed'
               AND evidence_refs_json->>'decision_id' = $2",
        )
        .bind(patient_id)
        .bind(decision_id.to_string())
        .fetch_one(&self.pool)
        .await?;
        Ok(count)
    }

    pub async fn list_decisions(
        &self,
        patient_id: &str,
        role: Role,
    ) -> Result<Vec<DecisionRecord>, DbError> {
        self.list_decisions_paginated(patient_id, role, 25, 0).await
    }

    pub async fn list_decisions_paginated(
        &self,
        patient_id: &str,
        role: Role,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<DecisionRecord>, DbError> {
        let mut tx = self.begin_scoped_tx(patient_id, role.as_str()).await?;
        let rows = sqlx::query(
            "SELECT decision_id, patient_id, run_id, role, order_id, rule_id, rule_version,
                    outcome, fact_id, fact_version, fact_digest, receipt_json, status,
                    meko_trace_ref, artifact_sha256, created_at, mode, publication_id,
                    evidence_snapshot_json, outdated_at, outdated_reason, outdated_by_fact_id,
                    outdated_by_fact_version, superseded_by_decision_id,
                    artifact_filename, artifact_content_hash
             FROM decisions
             WHERE patient_id = $1
             ORDER BY created_at DESC
             LIMIT $2 OFFSET $3",
        )
        .bind(patient_id)
        .bind(limit.clamp(1, 100))
        .bind(offset.max(0))
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;

        Ok(rows.into_iter().map(Self::map_decision_row).collect())
    }

    pub async fn get_decision_by_id(
        &self,
        patient_id: &str,
        decision_id: Uuid,
        role: Role,
    ) -> Result<Option<DecisionRecord>, DbError> {
        let mut tx = self.begin_scoped_tx(patient_id, role.as_str()).await?;
        let row = sqlx::query(
            "SELECT decision_id, patient_id, run_id, role, order_id, rule_id, rule_version,
                    outcome, fact_id, fact_version, fact_digest, receipt_json, status,
                    meko_trace_ref, artifact_sha256, created_at, mode, publication_id,
                    evidence_snapshot_json, outdated_at, outdated_reason, outdated_by_fact_id,
                    outdated_by_fact_version, superseded_by_decision_id,
                    artifact_filename, artifact_content_hash
             FROM decisions
             WHERE patient_id = $1 AND decision_id = $2",
        )
        .bind(patient_id)
        .bind(decision_id)
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(row.map(Self::map_decision_row))
    }

    pub async fn list_decision_dependencies(
        &self,
        decision_id: Uuid,
    ) -> Result<Vec<DecisionDependencyRecord>, DbError> {
        let rows = sqlx::query(
            "SELECT decision_id, depends_on_fact_id, depends_on_fact_version,
                    depends_on_publication_id, depends_on_decision_id, dependency_kind, created_at
             FROM decision_dependencies
             WHERE decision_id = $1
             ORDER BY created_at ASC",
        )
        .bind(decision_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|r| DecisionDependencyRecord {
                decision_id: r.get("decision_id"),
                depends_on_fact_id: r.get("depends_on_fact_id"),
                depends_on_fact_version: r.get("depends_on_fact_version"),
                depends_on_publication_id: r.get("depends_on_publication_id"),
                depends_on_decision_id: r.get("depends_on_decision_id"),
                dependency_kind: r.get("dependency_kind"),
                created_at: r.get("created_at"),
            })
            .collect())
    }

    pub async fn get_approval_for_fact(
        &self,
        patient_id: &str,
        fact_id: &str,
        fact_version: i32,
    ) -> Result<Option<ApprovalRecord>, DbError> {
        let row = sqlx::query(
            "SELECT a.approval_id, a.publication_id, a.fact_id, a.fact_version, a.patient_id,
                    a.actor_principal_id, p.display_name AS actor_display_name,
                    a.decision, a.reason, a.destination_domain, a.policy_version,
                    a.expected_source_sha256, a.approved_payload_sha256, a.decided_at
             FROM approvals a
             LEFT JOIN principals p ON p.principal_id = a.actor_principal_id
             WHERE a.patient_id = $1 AND a.fact_id = $2 AND a.fact_version = $3 AND a.decision = 'approved'
             ORDER BY a.decided_at DESC
             LIMIT 1",
        )
        .bind(patient_id)
        .bind(fact_id)
        .bind(fact_version)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|r| ApprovalRecord {
            approval_id: r.get("approval_id"),
            publication_id: r.get("publication_id"),
            fact_id: r.get("fact_id"),
            fact_version: r.get("fact_version"),
            patient_id: r.get("patient_id"),
            actor_principal_id: r.get("actor_principal_id"),
            actor_display_name: r.try_get("actor_display_name").ok().flatten(),
            decision: r.get("decision"),
            reason: r.get("reason"),
            destination_domain: r.get("destination_domain"),
            policy_version: r.get("policy_version"),
            expected_source_sha256: r.get("expected_source_sha256"),
            approved_payload_sha256: r.get("approved_payload_sha256"),
            decided_at: r.get("decided_at"),
        }))
    }

    fn map_decision_row(r: sqlx::postgres::PgRow) -> DecisionRecord {
        DecisionRecord {
            decision_id: r.get("decision_id"),
            patient_id: r.get("patient_id"),
            run_id: r.get("run_id"),
            role: r.get("role"),
            order_id: r.get("order_id"),
            rule_id: r.get("rule_id"),
            rule_version: r.get("rule_version"),
            outcome: r.get("outcome"),
            fact_id: r.get("fact_id"),
            fact_version: r.get("fact_version"),
            fact_digest: r.get("fact_digest"),
            receipt_json: r.get("receipt_json"),
            status: r.get("status"),
            meko_trace_ref: r.get("meko_trace_ref"),
            artifact_sha256: r.get("artifact_sha256"),
            created_at: r.get("created_at"),
            mode: r.try_get("mode").unwrap_or_else(|_| "fixture".to_string()),
            publication_id: r.try_get("publication_id").ok().flatten(),
            evidence_snapshot_json: r
                .try_get("evidence_snapshot_json")
                .unwrap_or_else(|_| serde_json::json!({})),
            outdated_at: r.try_get("outdated_at").ok().flatten(),
            outdated_reason: r.try_get("outdated_reason").ok().flatten(),
            outdated_by_fact_id: r.try_get("outdated_by_fact_id").ok().flatten(),
            outdated_by_fact_version: r.try_get("outdated_by_fact_version").ok().flatten(),
            superseded_by_decision_id: r.try_get("superseded_by_decision_id").ok().flatten(),
            artifact_filename: r.try_get("artifact_filename").ok().flatten(),
            artifact_content_hash: r.try_get("artifact_content_hash").ok().flatten(),
        }
    }

    async fn insert_audit_tx(
        tx: &mut Transaction<'_, Postgres>,
        event: &AuditEventInsert,
    ) -> Result<Uuid, DbError> {
        let event_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO audit_events (
                event_id, run_id, session_id, actor_principal_id, actor_role, agent_name,
                action, patient_id, pack_domain, purpose, result, policy_version,
                evidence_refs_json, sanitized_summary, provider_request_id, meko_conversation_id,
                latency_ms, input_tokens, output_tokens
             ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19)",
        )
        .bind(event_id)
        .bind(event.run_id)
        .bind(event.session_id)
        .bind(&event.actor_principal_id)
        .bind(&event.actor_role)
        .bind(&event.agent_name)
        .bind(&event.action)
        .bind(&event.patient_id)
        .bind(&event.pack_domain)
        .bind(&event.purpose)
        .bind(&event.result)
        .bind(POLICY_VERSION)
        .bind(&event.evidence_refs_json)
        .bind(&event.sanitized_summary)
        .bind(&event.provider_request_id)
        .bind(&event.meko_conversation_id)
        .bind(event.latency_ms)
        .bind(event.input_tokens)
        .bind(event.output_tokens)
        .execute(&mut **tx)
        .await?;
        Ok(event_id)
    }

    pub async fn record_audit(&self, event: AuditEventInsert) -> Result<Uuid, DbError> {
        let mut tx = self.pool.begin().await?;
        let id = Self::insert_audit_tx(&mut tx, &event).await?;
        tx.commit().await?;
        Ok(id)
    }

    pub async fn access_event(
        &self,
        p: &AuthenticatedPrincipal,
        patient: &str,
        action: &str,
        allowed: bool,
    ) -> Result<(), DbError> {
        sqlx::query("INSERT INTO audit_events(event_id,session_id,actor_principal_id,actor_role,agent_name,action,patient_id,purpose,result,policy_version,sanitized_summary)
          VALUES($1,$2,$3,$4,'gateway_policy',$5,$6,'access_control',$7,$8,'Gateway access check')")
         .bind(Uuid::new_v4()).bind(p.session_id).bind(&p.principal_id).bind(p.role.as_str()).bind(action).bind(patient)
         .bind(if allowed{"allowed"}else{"denied"}).bind(POLICY_VERSION).execute(&self.pool).await?;
        Ok(())
    }

    /// Role-scoped audit listing (G05): billing only sees billing events;
    /// Pharmacy sees only its own role, clinical also sees publisher events.
    pub async fn list_audit_events(
        &self,
        patient_id: &str,
        principal: &AuthenticatedPrincipal,
    ) -> Result<Vec<AuditEventView>, DbError> {
        let role = principal.role;
        let allowed = self
            .verify_assignment(&principal.principal_id, role, patient_id)
            .await?;
        self.access_event(principal, patient_id, "audit_read", allowed)
            .await?;
        if !allowed {
            return Err(DbError::Forbidden("Access denied".into()));
        }
        let rows =
            match role {
                Role::Billing => sqlx::query(
                    "SELECT event_id, run_id, actor_principal_id, actor_role, agent_name, action,
                            patient_id, pack_domain, purpose, result, sanitized_summary,
                            provider_request_id, meko_conversation_id, latency_ms, created_at
                     FROM audit_events
                     WHERE patient_id = $1 AND actor_role = 'billing' AND action != 'audit_read'
                     ORDER BY created_at DESC LIMIT 50",
                )
                .bind(patient_id)
                .fetch_all(&self.pool)
                .await?,
                Role::Pharmacy => sqlx::query(
                    "SELECT event_id, run_id, actor_principal_id, actor_role, agent_name, action,
                            patient_id, pack_domain, purpose, result, sanitized_summary,
                            provider_request_id, meko_conversation_id, latency_ms, created_at
                     FROM audit_events
                     WHERE patient_id = $1
                       AND actor_role = 'pharmacy' AND action != 'audit_read'
                     ORDER BY created_at DESC LIMIT 50",
                )
                .bind(patient_id)
                .fetch_all(&self.pool)
                .await?,
                Role::Clinical => sqlx::query(
                    "SELECT event_id, run_id, actor_principal_id, actor_role, agent_name, action,
                            patient_id, pack_domain, purpose, result, sanitized_summary,
                            provider_request_id, meko_conversation_id, latency_ms, created_at
                     FROM audit_events
                     WHERE patient_id = $1
                       AND actor_role IN ('clinical', 'publisher') AND action != 'audit_read'
                     ORDER BY created_at DESC LIMIT 50",
                )
                .bind(patient_id)
                .fetch_all(&self.pool)
                .await?,
                Role::DemoCoordinator => {
                    return Err(DbError::Forbidden("Access denied".into()));
                }
            };

        Ok(rows.into_iter().map(Self::map_audit_event_row).collect())
    }

    /// Role-scoped single audit event lookup (G05).
    /// Re-verifies active session + assignment and filters by role BEFORE returning;
    /// records a final `"denied"` audit event on unauthorized/cross-role/unknown access.
    pub async fn get_audit_event_by_id(
        &self,
        patient_id: &str,
        event_id: Uuid,
        principal: &AuthenticatedPrincipal,
    ) -> Result<AuditEventView, DbError> {
        let session_and_assignment_ok = self
            .verify_active_session_and_assignment(principal, patient_id)
            .await?;
        if !session_and_assignment_ok {
            self.access_event(principal, patient_id, "audit_event_read", false)
                .await?;
            return Err(DbError::Forbidden("Access denied".into()));
        }

        let row = match principal.role {
            Role::Billing => sqlx::query(
                "SELECT event_id, run_id, actor_principal_id, actor_role, agent_name, action,
                        patient_id, pack_domain, purpose, result, sanitized_summary,
                        provider_request_id, meko_conversation_id, latency_ms, created_at
                 FROM audit_events
                 WHERE patient_id = $1 AND event_id = $2 AND actor_role = 'billing'",
            )
            .bind(patient_id)
            .bind(event_id)
            .fetch_optional(&self.pool)
            .await?,
            Role::Pharmacy => sqlx::query(
                "SELECT event_id, run_id, actor_principal_id, actor_role, agent_name, action,
                        patient_id, pack_domain, purpose, result, sanitized_summary,
                        provider_request_id, meko_conversation_id, latency_ms, created_at
                 FROM audit_events
                 WHERE patient_id = $1 AND event_id = $2 AND actor_role = 'pharmacy'",
            )
            .bind(patient_id)
            .bind(event_id)
            .fetch_optional(&self.pool)
            .await?,
            Role::Clinical => sqlx::query(
                "SELECT event_id, run_id, actor_principal_id, actor_role, agent_name, action,
                        patient_id, pack_domain, purpose, result, sanitized_summary,
                        provider_request_id, meko_conversation_id, latency_ms, created_at
                 FROM audit_events
                 WHERE patient_id = $1 AND event_id = $2 AND actor_role IN ('clinical', 'publisher')",
            )
            .bind(patient_id)
            .bind(event_id)
            .fetch_optional(&self.pool)
            .await?,
            Role::DemoCoordinator => None,
        };

        let Some(r) = row else {
            self.access_event(principal, patient_id, "audit_event_read", false)
                .await?;
            return Err(DbError::Forbidden("Access denied".into()));
        };

        self.access_event(principal, patient_id, "audit_event_read", true)
            .await?;
        Ok(Self::map_audit_event_row(r))
    }

    pub async fn list_approvals_for_patient(
        &self,
        patient_id: &str,
    ) -> Result<Vec<ApprovalRecord>, DbError> {
        let rows = sqlx::query(
            "SELECT a.approval_id, a.publication_id, a.fact_id, a.fact_version, a.patient_id,
                    a.actor_principal_id, p.display_name AS actor_display_name,
                    a.decision, a.reason, a.destination_domain, a.policy_version,
                    a.expected_source_sha256, a.approved_payload_sha256, a.decided_at
             FROM approvals a
             LEFT JOIN principals p ON p.principal_id = a.actor_principal_id
             WHERE a.patient_id = $1
             ORDER BY a.decided_at ASC",
        )
        .bind(patient_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|r| ApprovalRecord {
                approval_id: r.get("approval_id"),
                publication_id: r.get("publication_id"),
                fact_id: r.get("fact_id"),
                fact_version: r.get("fact_version"),
                patient_id: r.get("patient_id"),
                actor_principal_id: r.get("actor_principal_id"),
                actor_display_name: r.try_get("actor_display_name").ok().flatten(),
                decision: r.get("decision"),
                reason: r.get("reason"),
                destination_domain: r.get("destination_domain"),
                policy_version: r.get("policy_version"),
                expected_source_sha256: r.get("expected_source_sha256"),
                approved_payload_sha256: r.get("approved_payload_sha256"),
                decided_at: r.get("decided_at"),
            })
            .collect())
    }

    pub async fn list_outbox_for_patient(
        &self,
        patient_id: &str,
    ) -> Result<Vec<OutboxJob>, DbError> {
        let rows = sqlx::query(
            "SELECT outbox_id, publication_id, fact_id, fact_version, patient_id,
                    destination_pack_domain, approved_payload_json, approved_payload_sha256,
                    state, attempt_count, max_attempts, meko_conversation_id, remote_memory_id,
                    add_to_promote_ms, promote_to_visible_ms, last_error, delivery_started, updated_at
             FROM publication_outbox
             WHERE patient_id = $1
             ORDER BY created_at ASC",
        )
        .bind(patient_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(Self::map_outbox_row).collect())
    }

    pub async fn list_decisions_chronological(
        &self,
        patient_id: &str,
        role: Role,
        mode: RuntimeMode,
    ) -> Result<Vec<DecisionRecord>, DbError> {
        let mut tx = self.begin_scoped_tx(patient_id, role.as_str()).await?;
        let rows = sqlx::query(
            "SELECT decision_id, patient_id, run_id, role, order_id, rule_id, rule_version,
                    outcome, fact_id, fact_version, fact_digest, receipt_json, status,
                    meko_trace_ref, artifact_sha256, created_at, mode, publication_id,
                    evidence_snapshot_json, outdated_at, outdated_reason, outdated_by_fact_id,
                    outdated_by_fact_version, superseded_by_decision_id,
                    artifact_filename, artifact_content_hash
             FROM decisions
             WHERE patient_id = $1 AND mode = $2
             ORDER BY created_at ASC
             LIMIT 100",
        )
        .bind(patient_id)
        .bind(mode.as_str())
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(rows.into_iter().map(Self::map_decision_row).collect())
    }

    fn map_audit_event_row(r: sqlx::postgres::PgRow) -> AuditEventView {
        AuditEventView {
            event_id: r.get("event_id"),
            run_id: r.get("run_id"),
            actor_principal_id: r.get("actor_principal_id"),
            actor_role: r.get("actor_role"),
            agent_name: r.get("agent_name"),
            action: r.get("action"),
            patient_id: r.get("patient_id"),
            pack_domain: r.get("pack_domain"),
            purpose: r.get("purpose"),
            result: r.get("result"),
            sanitized_summary: r.get("sanitized_summary"),
            provider_request_id: r.get("provider_request_id"),
            meko_conversation_id: r.get("meko_conversation_id"),
            latency_ms: r.get("latency_ms"),
            created_at: r.get("created_at"),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn record_quota_usage(
        &self,
        provider: &str,
        operation: &str,
        datapack_id: Option<&str>,
        status: &str,
        input_tokens: i32,
        output_tokens: i32,
        latency_ms: i64,
    ) -> Result<(), DbError> {
        sqlx::query(
            "INSERT INTO api_quota_usage (provider, operation, datapack_id, status, input_tokens, output_tokens, latency_ms)
             VALUES ($1,$2,$3,$4,$5,$6,$7)",
        )
        .bind(provider)
        .bind(operation)
        .bind(datapack_id)
        .bind(status)
        .bind(input_tokens)
        .bind(output_tokens)
        .bind(latency_ms)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn get_quota_summary(&self) -> Result<QuotaSummary, DbError> {
        let row = sqlx::query(
            "SELECT
                COUNT(*) FILTER (WHERE provider = 'meko') AS meko_calls,
                COUNT(*) FILTER (WHERE provider = 'nebius') AS nebius_calls,
                COALESCE(SUM(input_tokens) FILTER (WHERE provider = 'nebius'), 0) AS neb_in,
                COALESCE(SUM(output_tokens) FILTER (WHERE provider = 'nebius'), 0) AS neb_out,
                COUNT(*) FILTER (WHERE provider = 'gemini') AS gemini_calls,
                COALESCE(SUM(input_tokens) FILTER (WHERE provider = 'gemini'), 0) AS gem_in,
                COALESCE(SUM(output_tokens) FILTER (WHERE provider = 'gemini'), 0) AS gem_out
             FROM api_quota_usage",
        )
        .fetch_one(&self.pool)
        .await?;

        Ok(QuotaSummary {
            meko_calls_total: row.get("meko_calls"),
            nebius_calls_total: row.get("nebius_calls"),
            nebius_input_tokens: row.get("neb_in"),
            nebius_output_tokens: row.get("neb_out"),
            gemini_calls_total: row.get("gemini_calls"),
            gemini_input_tokens: row.get("gem_in"),
            gemini_output_tokens: row.get("gem_out"),
        })
    }

    fn map_outbox_row(r: sqlx::postgres::PgRow) -> OutboxJob {
        OutboxJob {
            verified_run: r.try_get("verified_run").ok(),
            verified_destination: r.try_get("verified_destination").ok(),
            changed_at: r.get("updated_at"),
            delivery_started: r.get("delivery_started"),
            outbox_id: r.get("outbox_id"),
            publication_id: r.get("publication_id"),
            fact_id: r.get("fact_id"),
            fact_version: r.get("fact_version"),
            patient_id: r.get("patient_id"),
            destination_pack_domain: r.get("destination_pack_domain"),
            approved_payload_json: r.get("approved_payload_json"),
            approved_payload_sha256: r.get("approved_payload_sha256"),
            state: r.get("state"),
            attempt_count: r.get("attempt_count"),
            max_attempts: r.get("max_attempts"),
            meko_conversation_id: r.get("meko_conversation_id"),
            remote_memory_id: r.get("remote_memory_id"),
            add_to_promote_ms: r.get("add_to_promote_ms"),
            promote_to_visible_ms: r.get("promote_to_visible_ms"),
            last_error: r.get("last_error"),
        }
    }
}
