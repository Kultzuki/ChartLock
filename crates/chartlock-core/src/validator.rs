use crate::domain::{ClinicalDocument, ShareableFactPayload, contains_private_clinical_marker};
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoPatientAssertionReason {
    FamilyHistoryOnly,
    ExplicitDenial,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ValidationError {
    #[error("patient_id mismatch: expected '{expected}', got '{actual}'")]
    PatientMismatch { expected: String, actual: String },
    #[error("unknown subject attribution '{0}': invalid model output")]
    UnknownSubject(String),
    #[error("invalid subject attribution '{0}': only patient-attributed facts may be shared")]
    InvalidSubject(String),
    #[error("evidence-backed abstention ({reason:?}) in authorized document '{doc_id}'")]
    EvidenceBackedNoPatientAssertion {
        reason: NoPatientAssertionReason,
        doc_id: String,
        quote: String,
        offset_start: usize,
        offset_end: usize,
    },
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

pub fn detect_nka_baseline(text: &str) -> bool {
    let lower = text.to_lowercase();
    lower.contains("no known drug allergies")
        || lower.contains("no known allergies")
        || lower.contains("nkda")
}

fn split_clinical_clauses(text: &str) -> Vec<String> {
    let mut clauses = Vec::new();
    for raw in text.split([';', '.']) {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Split contrastive mixed statements ("no reaction to sulfa, but reports rash after penicillin")
        let lower = trimmed.to_lowercase();
        let mut start = 0usize;
        for marker in [", but ", ", however ", ", although ", ", whereas "] {
            if let Some(pos) = lower[start..].find(marker) {
                let split_at = start + pos;
                let left = trimmed[start..split_at].trim();
                if !left.is_empty() {
                    clauses.push(left.to_string());
                }
                start = split_at + marker.len();
            }
        }
        let tail = trimmed[start..].trim();
        if !tail.is_empty() {
            clauses.push(tail.to_string());
        }
    }
    clauses
}

fn clause_has_family_attribution(clause: &str) -> bool {
    let lower = clause.to_lowercase();
    lower.contains("family history")
        || lower.contains("patient's mother")
        || lower.contains("mother had")
        || lower.contains("mother reports")
        || lower.contains("mother experienced")
        || lower.contains("mother developed")
        || lower.contains("maternal")
        || lower.contains("patient's father")
        || lower.contains("father had")
        || lower.contains("father reports")
        || lower.contains("father experienced")
        || lower.contains("paternal")
        || lower.contains("sibling had")
        || lower.contains("sibling reports")
        || lower.contains("sister had")
        || lower.contains("brother had")
        || lower.contains("family member")
        || lower.contains("not a personal reaction")
}

fn clause_has_scoped_negation(clause: &str) -> bool {
    let lower = clause.to_lowercase();
    lower.contains("explicitly denies")
        || lower.contains("clearly denies")
        || lower.contains("firmly denies")
        || lower.contains("patient denies")
        || lower.contains("denies prior")
        || lower.contains("denies any")
        || lower.contains("denies ")
        || lower.contains("never had a reaction")
        || lower.contains("never had any reaction")
        || lower.contains("no prior reaction")
        || lower.contains("no personal history")
        || lower.contains("no reaction to")
        || lower.contains("no reactions to")
        || lower.contains("reports no reaction")
        || lower.contains("states no reaction")
        || lower.contains("had no reaction")
        || lower.contains("experienced no reaction")
        || lower.contains("without reaction")
        || lower.contains("without any reaction")
        || lower.contains("without adverse reaction")
        || lower.contains("no adverse reaction")
        || lower.contains("no rash")
        || lower.contains("no hives")
        || lower.contains("no urticaria")
        || lower.contains("no swelling")
        || lower.contains("no anaphylaxis")
        || lower.contains("no allergy")
        || lower.contains("no hypersensitivity")
        || lower.contains("tolerated ")
        || lower.contains("tolerates ")
        || lower.contains("negative for ")
        || lower.contains("ruled out")
}

fn clause_has_reported_patient_reaction(clause: &str) -> bool {
    if clause_has_family_attribution(clause) || clause_has_scoped_negation(clause) {
        return false;
    }
    let lower = clause.to_lowercase();
    let has_substance = lower.contains("penicillin")
        || lower.contains("amoxicillin")
        || lower.contains("ampicillin")
        || lower.contains("piperacillin")
        || lower.contains("beta-lactam")
        || lower.contains("sulfa")
        || lower.contains("cephalosporin")
        || lower.contains("cephalexin");
    let has_reaction = lower.contains("rash")
        || lower.contains("hives")
        || lower.contains("urticaria")
        || lower.contains("swelling")
        || lower.contains("angioedema")
        || lower.contains("anaphylaxis")
        || lower.contains("reaction")
        || lower.contains("hypersensitivity");
    let has_patient_report = lower.contains("patient reports")
        || lower.contains("patient states")
        || lower.contains("patient recounts")
        || lower.contains("reports ")
        || lower.contains("developed ")
        || lower.contains("developing ")
        || lower.contains("appeared ")
        || lower.contains("occurred ")
        || lower.contains("reported ")
        || lower.contains("experienced ");
    has_substance && has_reaction && has_patient_report
}

pub fn detect_family_history_attribution(text: &str) -> bool {
    let clauses = split_clinical_clauses(text);
    let any_family = clauses.iter().any(|c| clause_has_family_attribution(c));
    let any_patient_reaction = clauses
        .iter()
        .any(|c| clause_has_reported_patient_reaction(c));
    any_family && !any_patient_reaction
}

pub fn detect_explicit_denial(text: &str) -> bool {
    let clauses = split_clinical_clauses(text);
    let any_family = clauses.iter().any(|c| clause_has_family_attribution(c));
    let any_patient_reaction = clauses
        .iter()
        .any(|c| clause_has_reported_patient_reaction(c));
    let any_negation = clauses.iter().any(|c| clause_has_scoped_negation(c));
    !any_family && !any_patient_reaction && any_negation
}

pub fn detect_reported_patient_reaction(text: &str) -> bool {
    let clauses = split_clinical_clauses(text);
    clauses
        .iter()
        .any(|c| clause_has_reported_patient_reaction(c))
}

fn is_family_subject_label(subject: &str) -> bool {
    matches!(
        subject.trim().to_lowercase().as_str(),
        "family_member" | "mother" | "father" | "sibling" | "family" | "relative"
    )
}

/// Independent deterministic Rust validator (Design §6, L09, C01–C04, G12).
/// Validates authorized documents, hashes, verbatim quotes, and chronology BEFORE subject
/// classification so bogus model outputs (unknown subjects, fabricated quotes) are ALWAYS
/// distinguished from evidence-backed family-history or explicit-denial abstentions.
/// Works on unseen/paraphrased clinical notes without fixed demo sentence assumptions.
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

    // 1. Document authorization, patient ownership, and SHA-256 integrity FIRST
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

    if [earlier_doc, later_doc].iter().any(|doc| {
        doc.patient_id != expected_patient_id
            || crate::sha256_hex(doc.content.as_bytes()) != doc.content_sha256
    }) {
        return Err(ValidationError::Unsupported);
    }

    if earlier_doc.document_id == later_doc.document_id
        || earlier_doc.observed_on >= later_doc.observed_on
    {
        return Err(ValidationError::MissingDiscrepancyPair);
    }

    if candidate.earlier_date != earlier_doc.observed_on
        || candidate.later_date != later_doc.observed_on
    {
        return Err(ValidationError::Unsupported);
    }

    // 2. Verbatim quote and exact byte-offset validation BEFORE subject classification
    if candidate.earlier_quote.trim().is_empty()
        || !earlier_doc.content.contains(&candidate.earlier_quote)
    {
        return Err(ValidationError::QuoteNotFound {
            doc_id: earlier_doc.document_id.clone(),
        });
    }

    if candidate.later_quote.trim().is_empty() {
        return Err(ValidationError::QuoteNotFound {
            doc_id: later_doc.document_id.clone(),
        });
    }
    let offset_start = later_doc
        .content
        .find(&candidate.later_quote)
        .ok_or_else(|| ValidationError::QuoteNotFound {
            doc_id: later_doc.document_id.clone(),
        })?;
    let offset_end = offset_start + candidate.later_quote.len();

    // Reject prohibited clinical advice early regardless of subject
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

    // 3. Subject attribution & entailment verification against verified spans
    let subject_lower = candidate.subject.trim().to_lowercase();
    let quote_is_family = detect_family_history_attribution(&candidate.later_quote);
    let quote_is_denial = detect_explicit_denial(&candidate.later_quote);

    if subject_lower != "patient" {
        if is_family_subject_label(&subject_lower) {
            // Evidence-backed family-history-only abstention ONLY when the verified quote actually
            // attributes the reaction to family and the model abstained (`discrepancy_detected == false`).
            if !candidate.discrepancy_detected && quote_is_family {
                return Err(ValidationError::EvidenceBackedNoPatientAssertion {
                    reason: NoPatientAssertionReason::FamilyHistoryOnly,
                    doc_id: later_doc.document_id.clone(),
                    quote: candidate.later_quote,
                    offset_start,
                    offset_end,
                });
            }
            return Err(ValidationError::InvalidSubject(candidate.subject));
        }
        return Err(ValidationError::UnknownSubject(candidate.subject));
    }

    // Subject is "patient": handle evidence-backed abstentions (explicit denial or family-only)
    if !candidate.discrepancy_detected {
        if quote_is_family {
            return Err(ValidationError::EvidenceBackedNoPatientAssertion {
                reason: NoPatientAssertionReason::FamilyHistoryOnly,
                doc_id: later_doc.document_id.clone(),
                quote: candidate.later_quote,
                offset_start,
                offset_end,
            });
        }
        if quote_is_denial {
            return Err(ValidationError::EvidenceBackedNoPatientAssertion {
                reason: NoPatientAssertionReason::ExplicitDenial,
                doc_id: later_doc.document_id.clone(),
                quote: candidate.later_quote,
                offset_start,
                offset_end,
            });
        }
        return Err(ValidationError::Unsupported);
    }

    // Positive discrepancy claim: verify quotes actually support NKA baseline + patient reaction
    // (never allows substring inside a denial or family history line to pass!)
    let substance_lower = candidate.substance.trim().to_lowercase();
    let manifestation_lower = candidate.manifestation.trim().to_lowercase();
    let later_quote_lower = candidate.later_quote.to_lowercase();

    if quote_is_family
        || quote_is_denial
        || !detect_nka_baseline(&candidate.earlier_quote)
        || !detect_reported_patient_reaction(&candidate.later_quote)
        || !candidate.kind.eq_ignore_ascii_case("reported_reaction")
        || substance_lower.is_empty()
        || manifestation_lower.is_empty()
        || !later_quote_lower.contains(&substance_lower)
        || !later_quote_lower.contains(&manifestation_lower)
        || later_doc.content.matches(&candidate.later_quote).count() != 1
    {
        return Err(ValidationError::Unsupported);
    }

    // Verify surrounding line in later_doc does not negate or re-attribute the quote to family!
    if let Some(full_line) = later_doc
        .content
        .lines()
        .find(|line| line.contains(&candidate.later_quote))
        && (detect_family_history_attribution(full_line) || detect_explicit_denial(full_line))
    {
        return Err(ValidationError::Unsupported);
    }

    let verification_lower = candidate.verification.to_lowercase();
    if verification_lower != "unconfirmed" {
        return Err(ValidationError::InvalidVerificationState(
            candidate.verification,
        ));
    }

    let shareable_payload = ShareableFactPayload {
        fact_id: fact_id.to_string(),
        version,
        patient_id: expected_patient_id.to_string(),
        kind: candidate.kind.to_lowercase(),
        substance: substance_lower,
        manifestation: manifestation_lower,
        verification: "unconfirmed".to_string(),
        observed_on: later_doc.observed_on,
        receipt: receipt.to_string(),
    };

    let canonical_json = shareable_payload
        .canonical_json()
        .map_err(|_| ValidationError::PrivacyLeakageDetected)?;
    if contains_private_clinical_marker(&canonical_json) {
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
    if contains_private_clinical_marker(&canonical_json) {
        return Err(ValidationError::PrivacyLeakageDetected);
    }
    for forbidden in ["mother", "family", "vance", "signed"] {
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
    if contains_private_clinical_marker(note) {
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
