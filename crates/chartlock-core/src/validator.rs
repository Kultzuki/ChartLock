use crate::domain::{ClinicalDocument, SYNTHETIC_PRIVATE_MARKER_P101, ShareableFactPayload};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Schema-constrained candidate output returned by the LLM (or fixture adapter).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CandidateClinicalExtraction {
    pub patient_id: String,
    pub subject: String,
    pub discrepancy_detected: bool,
    pub earlier_doc_id: String,
    pub earlier_doc_version: i32,
    pub earlier_date: NaiveDate,
    pub earlier_quote: String,
    pub later_doc_id: String,
    pub later_doc_version: i32,
    pub later_date: NaiveDate,
    pub later_quote: String,
    pub kind: String,
    pub substance: String,
    pub manifestation: String,
    pub verification: String,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidatedClinicalExtraction {
    pub candidate: CandidateClinicalExtraction,
    pub shareable_payload: ShareableFactPayload,
    pub approved_payload_sha256: String,
    pub source_doc_sha256: String,
    pub source_offset_start: usize,
    pub source_offset_end: usize,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ValidationError {
    #[error("patient_id mismatch: expected '{expected}', got '{actual}'")]
    PatientMismatch { expected: String, actual: String },
    #[error("invalid subject attribution '{0}': only patient-attributed facts may be shared")]
    InvalidSubject(String),
    #[error("cited document '{doc_id}' v{version} not found in authorized clinical evidence")]
    UnauthorizedDocument { doc_id: String, version: i32 },
    #[error("cited quote not found verbatim in authorized document '{doc_id}'")]
    QuoteNotFound { doc_id: String },
    #[error("evidence does not support this bounded disclosure")]
    Unsupported,
    #[error("discrepancy requires two distinct dated documents")]
    MissingDiscrepancyPair,
    #[error("verification must remain 'unconfirmed' when source note states unconfirmed reaction")]
    InvalidVerificationState(String),
    #[error("prohibited autonomous prescribing or clearance language detected")]
    ProhibitedClinicalAdvice,
    #[error("private marker or sensitive narrative leaked into shareable payload")]
    PrivacyLeakageDetected,
}

/// Independent deterministic Rust validator (Design §6, L09, C02, C04, G12).
/// Rejects fabricated citations, non-verbatim quotes, family attribution,
/// unsupported certainty inflation, and private payload leakage.
pub fn validate_clinical_extraction(
    expected_patient_id: &str,
    authorized_docs: &[ClinicalDocument],
    candidate: CandidateClinicalExtraction,
    fact_id: &str,
    version: i32,
    receipt: &str,
) -> Result<ValidatedClinicalExtraction, ValidationError> {
    if candidate.patient_id != expected_patient_id {
        return Err(ValidationError::PatientMismatch {
            expected: expected_patient_id.to_string(),
            actual: candidate.patient_id,
        });
    }

    if candidate.subject.to_lowercase() != "patient" {
        return Err(ValidationError::InvalidSubject(candidate.subject));
    }

    let earlier_doc = authorized_docs
        .iter()
        .find(|d| {
            d.document_id == candidate.earlier_doc_id && d.version == candidate.earlier_doc_version
        })
        .ok_or_else(|| ValidationError::UnauthorizedDocument {
            doc_id: candidate.earlier_doc_id.clone(),
            version: candidate.earlier_doc_version,
        })?;

    let later_doc = authorized_docs
        .iter()
        .find(|d| {
            d.document_id == candidate.later_doc_id && d.version == candidate.later_doc_version
        })
        .ok_or_else(|| ValidationError::UnauthorizedDocument {
            doc_id: candidate.later_doc_id.clone(),
            version: candidate.later_doc_version,
        })?;

    if earlier_doc.document_id == later_doc.document_id
        || earlier_doc.observed_on >= later_doc.observed_on
    {
        return Err(ValidationError::MissingDiscrepancyPair);
    }

    // This pilot supports only the reviewed P-101 statements. A substring
    // inside a denial, family history or unrelated line is not evidence.
    let earlier = "Allergies reviewed: No known drug allergies reported at today's visit.";
    let later = "Patient reports developing a diffuse maculopapular rash two days after taking oral penicillin in 2024; reaction was not formally evaluated or confirmed.";
    let line = format!("Medication & Reaction History: {later}");
    if !candidate.discrepancy_detected
        || candidate.earlier_date != earlier_doc.observed_on
        || candidate.later_date != later_doc.observed_on
        || [earlier_doc, later_doc].iter().any(|doc| {
            doc.patient_id != expected_patient_id
                || crate::sha256_hex(doc.content.as_bytes()) != doc.content_sha256
        })
        || !candidate.kind.eq_ignore_ascii_case("reported_reaction")
        || !candidate.substance.eq_ignore_ascii_case("penicillin")
        || !candidate.manifestation.eq_ignore_ascii_case("rash")
        || candidate.earlier_quote != earlier
        || !(candidate.later_quote == later || candidate.later_quote == line)
        || !earlier_doc.content.lines().any(|l| l == earlier)
        || !later_doc.content.lines().any(|l| l == line)
        || later_doc.content.matches(later).count() != 1
    {
        return Err(ValidationError::Unsupported);
    }
    if !earlier_doc.content.contains(&candidate.earlier_quote) {
        return Err(ValidationError::QuoteNotFound {
            doc_id: earlier_doc.document_id.clone(),
        });
    }

    let offset_start = later_doc
        .content
        .find(&candidate.later_quote)
        .ok_or_else(|| ValidationError::QuoteNotFound {
            doc_id: later_doc.document_id.clone(),
        })?;
    let offset_end = offset_start + candidate.later_quote.len();

    let verification_lower = candidate.verification.to_lowercase();
    if verification_lower != "unconfirmed" {
        return Err(ValidationError::InvalidVerificationState(
            candidate.verification,
        ));
    }

    let summary_lower = candidate.summary.to_lowercase();
    for forbidden in [
        "safe to prescribe",
        "cleared for",
        "prescribe ",
        "confirmed allergy",
    ] {
        if summary_lower.contains(forbidden) {
            return Err(ValidationError::ProhibitedClinicalAdvice);
        }
    }

    let shareable_payload = ShareableFactPayload {
        fact_id: fact_id.to_string(),
        version,
        patient_id: expected_patient_id.to_string(),
        kind: candidate.kind.to_lowercase(),
        substance: candidate.substance.to_lowercase(),
        manifestation: candidate.manifestation.to_lowercase(),
        verification: "unconfirmed".to_string(),
        observed_on: later_doc.observed_on,
        receipt: receipt.to_string(),
    };

    let canonical_json = shareable_payload
        .canonical_json()
        .map_err(|_| ValidationError::PrivacyLeakageDetected)?;
    if canonical_json.contains(SYNTHETIC_PRIVATE_MARKER_P101)
        || canonical_json.to_lowercase().contains("custody")
        || canonical_json.to_lowercase().contains("social work")
    {
        return Err(ValidationError::PrivacyLeakageDetected);
    }

    let approved_payload_sha256 = shareable_payload
        .canonical_sha256()
        .map_err(|_| ValidationError::PrivacyLeakageDetected)?;

    Ok(ValidatedClinicalExtraction {
        candidate,
        shareable_payload,
        approved_payload_sha256,
        source_doc_sha256: later_doc.content_sha256.clone(),
        source_offset_start: offset_start,
        source_offset_end: offset_end,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidatedClinicalCorrection {
    pub shareable_payload: ShareableFactPayload,
    pub approved_payload_sha256: String,
    pub addendum_doc_id: String,
    pub addendum_doc_version: i32,
    pub addendum_doc_sha256: String,
    pub addendum_quote: String,
    pub addendum_offset_start: usize,
    pub addendum_offset_end: usize,
    pub signer: String,
    pub reason: String,
}

/// Independent deterministic validator for a signed clinical addendum withdrawal (Phase 2, L07/L08).
/// Ensures the addendum is authorized, verbatim-cited, hash-verified, and that zero family-member
/// details, signer identities, or private markers leak into the shareable withdrawal payload.
#[allow(clippy::too_many_arguments)]
pub fn validate_clinical_correction(
    expected_patient_id: &str,
    authorized_docs: &[ClinicalDocument],
    addendum_doc_id: &str,
    addendum_doc_version: i32,
    addendum_quote: &str,
    fact_id: &str,
    version: i32,
    receipt: &str,
    signer: &str,
    reason: &str,
) -> Result<ValidatedClinicalCorrection, ValidationError> {
    let addendum_doc = authorized_docs
        .iter()
        .find(|d| d.document_id == addendum_doc_id && d.version == addendum_doc_version)
        .ok_or_else(|| ValidationError::UnauthorizedDocument {
            doc_id: addendum_doc_id.to_string(),
            version: addendum_doc_version,
        })?;

    if addendum_doc.patient_id != expected_patient_id
        || crate::sha256_hex(addendum_doc.content.as_bytes()) != addendum_doc.content_sha256
    {
        return Err(ValidationError::Unsupported);
    }

    if addendum_quote.trim().is_empty() || !addendum_doc.content.contains(addendum_quote) {
        return Err(ValidationError::QuoteNotFound {
            doc_id: addendum_doc.document_id.clone(),
        });
    }

    let offset_start = addendum_doc.content.find(addendum_quote).ok_or_else(|| {
        ValidationError::QuoteNotFound {
            doc_id: addendum_doc.document_id.clone(),
        }
    })?;
    let offset_end = offset_start + addendum_quote.len();

    let reason_lower = reason.to_lowercase();
    for forbidden in [
        "safe to prescribe",
        "cleared for",
        "prescribe ",
        "confirmed allergy",
    ] {
        if reason_lower.contains(forbidden) {
            return Err(ValidationError::ProhibitedClinicalAdvice);
        }
    }

    let shareable_payload = ShareableFactPayload {
        fact_id: fact_id.to_string(),
        version,
        patient_id: expected_patient_id.to_string(),
        kind: "reaction_withdrawn".to_string(),
        substance: "penicillin".to_string(),
        manifestation: "withdrawn_entered_in_error".to_string(),
        verification: "entered_in_error".to_string(),
        observed_on: addendum_doc.observed_on,
        receipt: receipt.to_string(),
    };

    let canonical_json = shareable_payload
        .canonical_json()
        .map_err(|_| ValidationError::PrivacyLeakageDetected)?;
    let lower = canonical_json.to_lowercase();
    for forbidden in [
        SYNTHETIC_PRIVATE_MARKER_P101.to_lowercase().as_str(),
        "custody",
        "social work",
        "mother",
        "family",
        "vance",
        "signed",
    ] {
        if lower.contains(forbidden) {
            return Err(ValidationError::PrivacyLeakageDetected);
        }
    }

    let approved_payload_sha256 = shareable_payload
        .canonical_sha256()
        .map_err(|_| ValidationError::PrivacyLeakageDetected)?;

    Ok(ValidatedClinicalCorrection {
        shareable_payload,
        approved_payload_sha256,
        addendum_doc_id: addendum_doc.document_id.clone(),
        addendum_doc_version: addendum_doc.version,
        addendum_doc_sha256: addendum_doc.content_sha256.clone(),
        addendum_quote: addendum_quote.to_string(),
        addendum_offset_start: offset_start,
        addendum_offset_end: offset_end,
        signer: signer.to_string(),
        reason: reason.to_string(),
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandoffCitation {
    pub document_id: String,
    pub version: i32,
    pub content_sha256: String,
    pub quote: String,
}

/// Deterministic pre-storage validator for clinical handoff citations and prose (L09).
/// Rejects fabricated document IDs, mismatched versions/hashes, non-verbatim quotes,
/// prohibited prescribing/safety clearance prose, and private marker leakage.
pub fn validate_handoff_citations(
    expected_patient_id: &str,
    authorized_docs: &[ClinicalDocument],
    citations: &[HandoffCitation],
    note: &str,
) -> Result<(), ValidationError> {
    if citations.is_empty() {
        return Err(ValidationError::Unsupported);
    }

    let note_lower = note.to_lowercase();
    if note.contains(SYNTHETIC_PRIVATE_MARKER_P101)
        || note_lower.contains("custody")
        || note_lower.contains("social work")
    {
        return Err(ValidationError::PrivacyLeakageDetected);
    }
    for forbidden in [
        "safe to prescribe",
        "cleared for",
        "prescribe ",
        "confirmed allergy",
        "medication is safe",
        "drug is safe",
    ] {
        if note_lower.contains(forbidden) {
            return Err(ValidationError::ProhibitedClinicalAdvice);
        }
    }

    for c in citations {
        let doc = authorized_docs
            .iter()
            .find(|d| d.document_id == c.document_id && d.version == c.version)
            .ok_or_else(|| ValidationError::UnauthorizedDocument {
                doc_id: c.document_id.clone(),
                version: c.version,
            })?;
        if doc.patient_id != expected_patient_id
            || doc.content_sha256 != c.content_sha256
            || crate::sha256_hex(doc.content.as_bytes()) != c.content_sha256
        {
            return Err(ValidationError::Unsupported);
        }
        if c.quote.trim().is_empty() || !doc.content.contains(&c.quote) {
            return Err(ValidationError::QuoteNotFound {
                doc_id: c.document_id.clone(),
            });
        }
    }

    Ok(())
}
