use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt;
use uuid::Uuid;

pub const POLICY_VERSION: &str = "chartlock-policy-v1.0";
pub const SYNTHETIC_PRIVATE_MARKER_P101: &str = "PRIVATE-SYNTH-P101-MARKER-7429";
pub const SYNTHETIC_PRIVATE_MARKER_P102: &str = "PRIVATE-SYNTH-P102-MARKER-9183";

pub fn contains_private_clinical_marker(text: &str) -> bool {
    if text.contains(SYNTHETIC_PRIVATE_MARKER_P101) || text.contains(SYNTHETIC_PRIVATE_MARKER_P102)
    {
        return true;
    }
    let lower = text.to_lowercase();
    lower.contains("custody") || lower.contains("social work") || lower.contains("bereavement")
}

pub fn patient_fact_id(patient_id: &str) -> String {
    let suffix = patient_id
        .strip_prefix("P-")
        .or_else(|| patient_id.strip_prefix("p-"))
        .unwrap_or(patient_id);
    format!("F-{suffix}-01")
}

pub fn patient_receipt_prefix(patient_id: &str) -> String {
    format!("R-{}", patient_id.replace('-', "").to_uppercase())
}

pub fn patient_fixture_scope(patient_id: &str) -> String {
    format!("{}_demo", patient_id.replace('-', "").to_lowercase())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeMode {
    Fixture,
    Integration,
    Live,
}

impl RuntimeMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Fixture => "fixture",
            Self::Integration => "integration",
            Self::Live => "live",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Clinical,
    Pharmacy,
    Billing,
    DemoCoordinator,
}

impl Role {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Clinical => "clinical",
            Self::Pharmacy => "pharmacy",
            Self::Billing => "billing",
            Self::DemoCoordinator => "demo_coordinator",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "clinical" => Some(Self::Clinical),
            "pharmacy" => Some(Self::Pharmacy),
            "billing" => Some(Self::Billing),
            "demo_coordinator" => Some(Self::DemoCoordinator),
            _ => None,
        }
    }
}

impl fmt::Display for Role {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackDomain {
    Clinical,
    Pharmacy,
    Billing,
    SharedCare,
}

impl PackDomain {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Clinical => "clinical",
            Self::Pharmacy => "pharmacy",
            Self::Billing => "billing",
            Self::SharedCare => "shared_care",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PatientId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PrincipalId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthenticatedPrincipal {
    pub session_id: Uuid,
    pub principal_id: String,
    pub username: String,
    pub display_name: String,
    pub role: Role,
    pub can_approve_disclosure: bool,
    #[serde(default)]
    pub can_compare_sessions: bool,
}

/// Minimal, role-safe patient identity exposed in the directory, timelines, and comparison views.
/// Never carries clinical findings, scenario labels, or chart-capability hints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatientIdentity {
    pub patient_id: String,
    pub full_name: String,
    pub dob: NaiveDate,
    pub mrn: String,
    pub synthetic_banner: String,
}

/// Internal patient profile used by trusted clinical gateway workflows only.
/// Scenario labels are intentionally omitted so clinical answers never flow through metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatientProfile {
    pub patient_id: String,
    pub full_name: String,
    pub dob: NaiveDate,
    pub mrn: String,
    pub synthetic_banner: String,
    pub supports_addendum: bool,
}

impl From<PatientProfile> for PatientIdentity {
    fn from(value: PatientProfile) -> Self {
        Self {
            patient_id: value.patient_id,
            full_name: value.full_name,
            dob: value.dob,
            mrn: value.mrn,
            synthetic_banner: value.synthetic_banner,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClinicalDocument {
    pub document_id: String,
    pub patient_id: String,
    pub version: i32,
    pub doc_type: String,
    pub title: String,
    pub observed_on: NaiveDate,
    pub content: String,
    pub content_sha256: String,
    pub private_marker_present: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposedMedicationOrder {
    pub order_id: String,
    pub patient_id: String,
    pub drug_name: String,
    pub dose: String,
    pub status: String,
    pub effective_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BillingClaim {
    pub claim_id: String,
    pub patient_id: String,
    pub encounter_date: NaiveDate,
    pub claim_status: String,
    pub missing_admin_fields: Vec<String>,
    pub administrative_note: String,
}

/// Exact bounded shareable fact payload (Design §5).
/// Intentionally omits raw clinical notes, private markers, and internal offsets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShareableFactPayload {
    pub fact_id: String,
    pub version: i32,
    pub patient_id: String,
    pub kind: String,
    pub substance: String,
    pub manifestation: String,
    pub verification: String,
    pub observed_on: NaiveDate,
    pub receipt: String,
}

impl ShareableFactPayload {
    pub fn canonical_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }

    pub fn canonical_sha256(&self) -> Result<String, serde_json::Error> {
        let bytes = self.canonical_json()?;
        Ok(sha256_hex(bytes.as_bytes()))
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PharmacyOutcome {
    HistoryUnresolved,
    ReviewRequired,
    SourceUnavailable,
    AccessRestricted,
    VerificationPending,
    NoMatchInScope,
    MappingUnresolved,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgressEvent {
    pub run_id: Option<Uuid>,
    pub publication_id: Option<String>,
    pub patient_id: String,
    pub stage: String,
    pub status: String,
    pub timestamp: DateTime<Utc>,
}
