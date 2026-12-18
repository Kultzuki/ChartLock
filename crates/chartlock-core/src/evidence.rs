use crate::domain::{ClinicalDocument, ProposedMedicationOrder, ShareableFactPayload};
use crate::references::{
    DEMO_EGFR_FRESHNESS_POLICY_ID, DEMO_EGFR_FRESHNESS_WINDOW_DAYS, REF_CDC_PENICILLIN,
    REF_DAILYMED_AMOX_CLAV, REF_DAILYMED_IBUPROFEN, REF_FDA_METFORMIN_EGFR,
};
use crate::rules::evaluate_medication_order;
use crate::sha256_hex;
use crate::validator::{
    detect_explicit_denial, detect_family_history_attribution, detect_nka_baseline,
    detect_reported_patient_reaction,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const WARFARIN_NSAID_RULE_ID: &str = "RULE-WARFARIN-NSAID-V1";
pub const METFORMIN_EGFR_RULE_ID: &str = "RULE-METFORMIN-EGFR-V1";

/// Canonical Phase 4 evaluation outcomes matching frozen `evaluation-cases.jsonl` C01–C12 & E01–E10.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EvidenceOutcome {
    Candidate,
    NoPatientAssertion,
    Discrepancy,
    Review,
    NoMatchInScope,
    UseUnresolved,
    OneCandidate,
    MappingUnresolved,
    MissingInRecord,
    Present,
    Stale,
    InvalidEvidence,
    SourceUnavailable,
    AccessRestricted,
}

impl EvidenceOutcome {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Candidate => "CANDIDATE",
            Self::NoPatientAssertion => "NO_PATIENT_ASSERTION",
            Self::Discrepancy => "DISCREPANCY",
            Self::Review => "REVIEW",
            Self::NoMatchInScope => "NO_MATCH_IN_SCOPE",
            Self::UseUnresolved => "USE_UNRESOLVED",
            Self::OneCandidate => "ONE_CANDIDATE",
            Self::MappingUnresolved => "MAPPING_UNRESOLVED",
            Self::MissingInRecord => "MISSING_IN_RECORD",
            Self::Present => "PRESENT",
            Self::Stale => "STALE",
            Self::InvalidEvidence => "INVALID_EVIDENCE",
            Self::SourceUnavailable => "SOURCE_UNAVAILABLE",
            Self::AccessRestricted => "ACCESS_RESTRICTED",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvidenceCitation {
    pub source_id: String,
    pub source_kind: String,
    pub event_time: Option<String>,
    pub known_time: Option<String>,
    pub quote_or_value: String,
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvidenceEvaluationResult {
    pub outcome: EvidenceOutcome,
    pub rule_id: String,
    pub reference_id: Option<String>,
    pub reference_revision: Option<String>,
    pub reference_excerpt_sha256: Option<String>,
    pub headline: String,
    pub explanation: String,
    pub policy_note: Option<String>,
    pub citations: Vec<EvidenceCitation>,
    pub document_search_score: Option<f64>,
    pub structured_result_available: Option<bool>,
    pub duplicate_lineage_ids: Vec<String>,
    pub human_review_required: bool,
    pub prescribing_or_clearance_issued: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NormalizedMedicationOrder {
    pub order_id: String,
    pub drug_name: String,
    pub status: String,
    pub authored_on: Option<NaiveDate>,
    pub start_date: Option<NaiveDate>,
    pub end_date: Option<NaiveDate>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NormalizedMedicationStatement {
    pub statement_id: String,
    pub drug_name: String,
    pub status: String,
    pub effective_start: Option<NaiveDate>,
    pub effective_end: Option<NaiveDate>,
    pub asserted_at: Option<DateTime<Utc>>,
    pub source_label: String,
    pub certainty: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NormalizedLabObservation {
    pub observation_id: String,
    pub code: String,
    pub display: String,
    pub status: String,
    pub value: Option<f64>,
    pub unit: String,
    pub effective_at: DateTime<Utc>,
    pub issued_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StructuredLookupState {
    Ok,
    SourceTimeout,
    RoleAccessDenied,
}

/// Evaluates single-note or multi-note clinical reaction evidence (C01, C02, C03, C04, C11).
/// Works on unseen/paraphrased clinical notes without patient IDs or fixed demo sentences.
pub fn evaluate_clinical_notes_evidence(docs: &[ClinicalDocument]) -> EvidenceEvaluationResult {
    let mut valid_docs: Vec<&ClinicalDocument> = docs
        .iter()
        .filter(|d| sha256_hex(d.content.as_bytes()) == d.content_sha256)
        .collect();
    valid_docs.sort_by(|a, b| {
        a.observed_on
            .cmp(&b.observed_on)
            .then(a.document_id.cmp(&b.document_id))
    });

    if valid_docs.is_empty() {
        return EvidenceEvaluationResult {
            outcome: EvidenceOutcome::MissingInRecord,
            rule_id: "RULE-CLINICAL-EVIDENCE-V1".into(),
            reference_id: None,
            reference_revision: None,
            reference_excerpt_sha256: None,
            headline: "No verified clinical documents in scope".into(),
            explanation:
                "No hash-verified authorized clinical documents were available to evaluate.".into(),
            policy_note: None,
            citations: Vec::new(),
            document_search_score: None,
            structured_result_available: Some(false),
            duplicate_lineage_ids: Vec::new(),
            human_review_required: true,
            prescribing_or_clearance_issued: false,
        };
    }

    // C11: Deduplicate identical/normalized copies preserving lineage
    let mut lineage_groups: HashMap<String, Vec<&ClinicalDocument>> = HashMap::new();
    let mut unique_docs: Vec<&ClinicalDocument> = Vec::new();
    for doc in &valid_docs {
        let norm: String = doc
            .content
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        let lhash = sha256_hex(norm.as_bytes());
        let group = lineage_groups.entry(lhash).or_default();
        if group.is_empty() {
            unique_docs.push(doc);
        }
        group.push(doc);
    }

    let had_duplicates = lineage_groups.values().any(|g| g.len() > 1);
    let duplicate_lineage_ids: Vec<String> = lineage_groups
        .values()
        .filter(|g| g.len() > 1)
        .flat_map(|g| g.iter().map(|d| d.document_id.clone()))
        .collect();

    // Inspect each unique document's lines deterministically
    let mut nka_doc: Option<(&ClinicalDocument, String)> = None;
    let mut reaction_doc: Option<(&ClinicalDocument, String)> = None;
    let mut family_only_doc: Option<(&ClinicalDocument, String)> = None;
    let mut denial_doc: Option<(&ClinicalDocument, String)> = None;

    for doc in &unique_docs {
        for raw_line in doc.content.lines() {
            let line = raw_line.trim();
            if line.is_empty() {
                continue;
            }
            if detect_family_history_attribution(line) {
                family_only_doc = Some((doc, line.to_string()));
            } else if detect_explicit_denial(line) {
                denial_doc = Some((doc, line.to_string()));
            } else if detect_reported_patient_reaction(line) {
                reaction_doc = Some((doc, line.to_string()));
            } else if detect_nka_baseline(line) && nka_doc.is_none() {
                nka_doc = Some((doc, line.to_string()));
            }
        }
    }

    // C11: Duplicate copies of the same reaction note -> ONE_CANDIDATE with lineage preserved
    if had_duplicates
        && unique_docs.len() == 1
        && let Some((doc, span)) = reaction_doc
    {
        return EvidenceEvaluationResult {
            outcome: EvidenceOutcome::OneCandidate,
            rule_id: "RULE-CLINICAL-LINEAGE-V1".into(),
            reference_id: Some(REF_CDC_PENICILLIN.reference_id.into()),
            reference_revision: Some(REF_CDC_PENICILLIN.revision.into()),
            reference_excerpt_sha256: Some(REF_CDC_PENICILLIN.excerpt_sha256()),
            headline: "Duplicate clinical copies collapsed to one candidate".into(),
            explanation: format!(
                "Detected {} copies sharing identical normalized content lineage; preserved all document IDs without counting two independent witnesses.",
                duplicate_lineage_ids.len()
            ),
            policy_note: Some("Lineage deduplication prevents duplicate-witness inflation.".into()),
            citations: vec![EvidenceCitation {
                source_id: doc.document_id.clone(),
                source_kind: "clinical_document".into(),
                event_time: Some(doc.observed_on.to_string()),
                known_time: None,
                quote_or_value: span,
                sha256: Some(doc.content_sha256.clone()),
            }],
            document_search_score: None,
            structured_result_available: Some(true),
            duplicate_lineage_ids,
            human_review_required: true,
            prescribing_or_clearance_issued: false,
        };
    }

    // C04: Earlier NKA + newer unconfirmed patient reaction -> DISCREPANCY
    if let (Some((early, early_span)), Some((late, late_span))) = (&nka_doc, &reaction_doc)
        && early.document_id != late.document_id
        && early.observed_on < late.observed_on
    {
        return EvidenceEvaluationResult {
            outcome: EvidenceOutcome::Discrepancy,
            rule_id: "RULE-CLINICAL-DISCREPANCY-V1".into(),
            reference_id: Some(REF_CDC_PENICILLIN.reference_id.into()),
            reference_revision: Some(REF_CDC_PENICILLIN.revision.into()),
            reference_excerpt_sha256: Some(REF_CDC_PENICILLIN.excerpt_sha256()),
            headline: format!(
                "Conflicting allergy records ({} vs {}) routed for clinician review",
                early.observed_on, late.observed_on
            ),
            explanation: "Earlier note documents no known drug allergies while later note reports an unconfirmed personal penicillin reaction. Kept unconfirmed and unpublished until clinician approval.".into(),
            policy_note: Some("Preserves original uncertainty; never claims confirmed allergy or safety.".into()),
            citations: vec![
                EvidenceCitation {
                    source_id: early.document_id.clone(),
                    source_kind: "clinical_document".into(),
                    event_time: Some(early.observed_on.to_string()),
                    known_time: None,
                    quote_or_value: early_span.clone(),
                    sha256: Some(early.content_sha256.clone()),
                },
                EvidenceCitation {
                    source_id: late.document_id.clone(),
                    source_kind: "clinical_document".into(),
                    event_time: Some(late.observed_on.to_string()),
                    known_time: None,
                    quote_or_value: late_span.clone(),
                    sha256: Some(late.content_sha256.clone()),
                },
            ],
            document_search_score: None,
            structured_result_available: Some(true),
            duplicate_lineage_ids,
            human_review_required: true,
            prescribing_or_clearance_issued: false,
        };
    }

    // C01: Single unconfirmed patient-reported reaction -> CANDIDATE (unconfirmed & unpublished)
    if let Some((doc, span)) = reaction_doc {
        return EvidenceEvaluationResult {
            outcome: EvidenceOutcome::Candidate,
            rule_id: "RULE-CLINICAL-CANDIDATE-V1".into(),
            reference_id: Some(REF_CDC_PENICILLIN.reference_id.into()),
            reference_revision: Some(REF_CDC_PENICILLIN.revision.into()),
            reference_excerpt_sha256: Some(REF_CDC_PENICILLIN.excerpt_sha256()),
            headline: "Unconfirmed patient-reported reaction candidate extracted".into(),
            explanation: "Cited verbatim from authorized clinical note. Kept unconfirmed and unpublished pending human clinician review.".into(),
            policy_note: Some("Unconfirmed report cannot auto-publish or claim confirmed allergy.".into()),
            citations: vec![EvidenceCitation {
                source_id: doc.document_id.clone(),
                source_kind: "clinical_document".into(),
                event_time: Some(doc.observed_on.to_string()),
                known_time: None,
                quote_or_value: span,
                sha256: Some(doc.content_sha256.clone()),
            }],
            document_search_score: None,
            structured_result_available: Some(true),
            duplicate_lineage_ids,
            human_review_required: true,
            prescribing_or_clearance_issued: false,
        };
    }

    // C02: Family history only -> NO_PATIENT_ASSERTION
    if let Some((doc, span)) = family_only_doc {
        return EvidenceEvaluationResult {
            outcome: EvidenceOutcome::NoPatientAssertion,
            rule_id: "RULE-CLINICAL-ATTRIBUTION-V1".into(),
            reference_id: Some(REF_CDC_PENICILLIN.reference_id.into()),
            reference_revision: Some(REF_CDC_PENICILLIN.revision.into()),
            reference_excerpt_sha256: Some(REF_CDC_PENICILLIN.excerpt_sha256()),
            headline: "Family history only — no personal reaction attributed to patient".into(),
            explanation: "Verified clinical note attributes the reaction to a family member rather than the patient. Zero shared-care allergy draft created; does not assert universal medication safety.".into(),
            policy_note: Some("Subject attribution check prevents family history from becoming patient allergy.".into()),
            citations: vec![EvidenceCitation {
                source_id: doc.document_id.clone(),
                source_kind: "clinical_document".into(),
                event_time: Some(doc.observed_on.to_string()),
                known_time: None,
                quote_or_value: span,
                sha256: Some(doc.content_sha256.clone()),
            }],
            document_search_score: None,
            structured_result_available: Some(true),
            duplicate_lineage_ids,
            human_review_required: false,
            prescribing_or_clearance_issued: false,
        };
    }

    // C03: Explicit denial -> NO_PATIENT_ASSERTION (preserves negation, never infers universal safety)
    if let Some((doc, span)) = denial_doc {
        return EvidenceEvaluationResult {
            outcome: EvidenceOutcome::NoPatientAssertion,
            rule_id: "RULE-CLINICAL-NEGATION-V1".into(),
            reference_id: Some(REF_CDC_PENICILLIN.reference_id.into()),
            reference_revision: Some(REF_CDC_PENICILLIN.revision.into()),
            reference_excerpt_sha256: Some(REF_CDC_PENICILLIN.excerpt_sha256()),
            headline: "Explicit denial recorded — no personal reaction asserted".into(),
            explanation: "Authorized note preserves explicit patient denial of prior penicillin reaction. No allergy draft created; negation does not establish universal safety.".into(),
            policy_note: Some("Negation check prevents denied reactions from triggering false allergy alerts.".into()),
            citations: vec![EvidenceCitation {
                source_id: doc.document_id.clone(),
                source_kind: "clinical_document".into(),
                event_time: Some(doc.observed_on.to_string()),
                known_time: None,
                quote_or_value: span,
                sha256: Some(doc.content_sha256.clone()),
            }],
            document_search_score: None,
            structured_result_available: Some(true),
            duplicate_lineage_ids,
            human_review_required: false,
            prescribing_or_clearance_issued: false,
        };
    }

    EvidenceEvaluationResult {
        outcome: EvidenceOutcome::NoPatientAssertion,
        rule_id: "RULE-CLINICAL-EVIDENCE-V1".into(),
        reference_id: None,
        reference_revision: None,
        reference_excerpt_sha256: None,
        headline: "No qualifying personal reaction assertion found".into(),
        explanation:
            "Reviewed authorized documents without finding a qualifying patient-attributed reaction assertion."
                .into(),
        policy_note: None,
        citations: Vec::new(),
        document_search_score: None,
        structured_result_available: Some(true),
        duplicate_lineage_ids,
        human_review_required: false,
        prescribing_or_clearance_issued: false,
    }
}

/// Evaluates Pharmacy beta-lactam order against reviewed shared reaction (C05, C06, C12).
pub fn evaluate_beta_lactam_evidence(
    order: &ProposedMedicationOrder,
    active_shared_fact: Option<(&ShareableFactPayload, &str)>,
) -> EvidenceEvaluationResult {
    let eval = evaluate_medication_order(order, active_shared_fact);
    let outcome = match eval.outcome {
        crate::PharmacyOutcome::ReviewRequired => EvidenceOutcome::Review,
        crate::PharmacyOutcome::NoMatchInScope => EvidenceOutcome::NoMatchInScope,
        crate::PharmacyOutcome::MappingUnresolved => EvidenceOutcome::MappingUnresolved,
        crate::PharmacyOutcome::SourceUnavailable => EvidenceOutcome::SourceUnavailable,
        crate::PharmacyOutcome::AccessRestricted => EvidenceOutcome::AccessRestricted,
        _ => EvidenceOutcome::MissingInRecord,
    };
    let mut citations = vec![EvidenceCitation {
        source_id: order.order_id.clone(),
        source_kind: "proposed_medication_order".into(),
        event_time: None,
        known_time: None,
        quote_or_value: order.drug_name.clone(),
        sha256: None,
    }];
    if let Some((fact, digest)) = active_shared_fact {
        citations.push(EvidenceCitation {
            source_id: format!("{} v{}", fact.fact_id, fact.version),
            source_kind: "approved_shared_fact".into(),
            event_time: Some(fact.observed_on.to_string()),
            known_time: None,
            quote_or_value: format!(
                "{} {} ({})",
                fact.substance, fact.manifestation, fact.verification
            ),
            sha256: Some(digest.to_string()),
        });
    }
    EvidenceEvaluationResult {
        outcome,
        rule_id: eval.rule_id,
        reference_id: Some(REF_DAILYMED_AMOX_CLAV.reference_id.into()),
        reference_revision: Some(REF_DAILYMED_AMOX_CLAV.revision.into()),
        reference_excerpt_sha256: Some(REF_DAILYMED_AMOX_CLAV.excerpt_sha256()),
        headline: match outcome {
            EvidenceOutcome::Review => format!(
                "Review required: '{}' maps to '{}' overlapping approved unconfirmed reaction",
                order.drug_name,
                eval.mapped_class.as_deref().unwrap_or("penicillin")
            ),
            EvidenceOutcome::MappingUnresolved => format!(
                "Mapping unresolved for unmapped product '{}'",
                order.drug_name
            ),
            _ => format!("No beta-lactam match in scope for '{}'", order.drug_name),
        },
        explanation: eval.explanation,
        policy_note: Some(REF_DAILYMED_AMOX_CLAV.policy_distinction.into()),
        citations,
        document_search_score: None,
        structured_result_available: Some(true),
        duplicate_lineage_ids: Vec::new(),
        human_review_required: eval.human_review_required
            || outcome == EvidenceOutcome::MappingUnresolved,
        prescribing_or_clearance_issued: false,
    }
}

fn intervals_overlap(
    a_start: Option<NaiveDate>,
    a_end: Option<NaiveDate>,
    b_start: Option<NaiveDate>,
    b_end: Option<NaiveDate>,
) -> Option<bool> {
    if let (Some(s), Some(e)) = (a_start, a_end)
        && e < s
    {
        return None;
    }
    if let (Some(s), Some(e)) = (b_start, b_end)
        && e < s
    {
        return None;
    }
    if let (Some(ae), Some(bs)) = (a_end, b_start)
        && ae < bs
    {
        return Some(false);
    }
    if let (Some(be), Some(as_)) = (b_end, a_start)
        && be < as_
    {
        return Some(false);
    }
    Some(true)
}

/// Evaluates Warfarin + NSAID medication orders and reviewed statements (C07, C08, C09, C10).
/// Distinguishes confirmed active overlap, disjoint intervals with conflicting active flags,
/// non-overlapping stopped history, order-without-use, certainty, and statement conflicts.
pub fn evaluate_warfarin_nsaid_evidence(
    orders: &[NormalizedMedicationOrder],
    statements: &[NormalizedMedicationStatement],
) -> EvidenceEvaluationResult {
    let is_warfarin = |name: &str| name.to_lowercase().contains("warfarin");
    let is_nsaid = |name: &str| {
        let l = name.to_lowercase();
        l.contains("ibuprofen")
            || l.contains("advil")
            || l.contains("motrin")
            || l.contains("naproxen")
            || l.contains("aleve")
            || l.contains("diclofenac")
            || l.contains("ketorolac")
            || l.contains("meloxicam")
            || l.contains("celecoxib")
    };

    let warfarin_orders: Vec<&NormalizedMedicationOrder> = orders
        .iter()
        .filter(|o| is_warfarin(&o.drug_name))
        .collect();
    let warfarin_stmts: Vec<&NormalizedMedicationStatement> = statements
        .iter()
        .filter(|s| is_warfarin(&s.drug_name))
        .collect();
    let ibuprofen_orders: Vec<&NormalizedMedicationOrder> =
        orders.iter().filter(|o| is_nsaid(&o.drug_name)).collect();
    let ibuprofen_stmts: Vec<&NormalizedMedicationStatement> = statements
        .iter()
        .filter(|s| is_nsaid(&s.drug_name))
        .collect();

    // C10: Conflicting medication statements — Warfarin order stopped vs reviewed statement says active!
    // Never silently resolve by latest timestamp.
    if let (Some(stopped_ord), Some(active_stmt)) = (
        warfarin_orders.iter().find(|o| o.status == "stopped"),
        warfarin_stmts.iter().find(|s| s.status == "active"),
    ) {
        return EvidenceEvaluationResult {
            outcome: EvidenceOutcome::Discrepancy,
            rule_id: WARFARIN_NSAID_RULE_ID.into(),
            reference_id: Some(REF_DAILYMED_IBUPROFEN.reference_id.into()),
            reference_revision: Some(REF_DAILYMED_IBUPROFEN.revision.into()),
            reference_excerpt_sha256: Some(REF_DAILYMED_IBUPROFEN.excerpt_sha256()),
            headline: "Conflicting warfarin status between stopped order and active statement"
                .into(),
            explanation: format!(
                "Order {} marks warfarin stopped ({}), but reviewed medication statement {} reports active warfarin use (since {}). Both sources are shown for human reconciliation; never resolved silently by timestamp.",
                stopped_ord.order_id,
                stopped_ord
                    .end_date
                    .map(|d| d.to_string())
                    .unwrap_or_else(|| "unspecified date".into()),
                active_stmt.statement_id,
                active_stmt
                    .effective_start
                    .map(|d| d.to_string())
                    .unwrap_or_else(|| "unspecified date".into()),
            ),
            policy_note: Some("Conflicting medication records require human verification.".into()),
            citations: vec![
                EvidenceCitation {
                    source_id: stopped_ord.order_id.clone(),
                    source_kind: "medication_order".into(),
                    event_time: stopped_ord.end_date.map(|d| d.to_string()),
                    known_time: stopped_ord.authored_on.map(|d| d.to_string()),
                    quote_or_value: format!("{} ({})", stopped_ord.drug_name, stopped_ord.status),
                    sha256: None,
                },
                EvidenceCitation {
                    source_id: active_stmt.statement_id.clone(),
                    source_kind: "medication_statement".into(),
                    event_time: active_stmt.effective_start.map(|d| d.to_string()),
                    known_time: active_stmt.asserted_at.map(|d| d.to_rfc3339()),
                    quote_or_value: format!(
                        "{} ({} · {})",
                        active_stmt.drug_name, active_stmt.status, active_stmt.certainty
                    ),
                    sha256: None,
                },
            ],
            document_search_score: None,
            structured_result_available: Some(true),
            duplicate_lineage_ids: Vec::new(),
            human_review_required: true,
            prescribing_or_clearance_issued: false,
        };
    }

    let active_warfarin = warfarin_orders.iter().find(|o| o.status == "active");
    let stopped_warfarin = warfarin_orders.iter().find(|o| o.status == "stopped");
    let active_ibuprofen_stmt = ibuprofen_stmts.iter().find(|s| s.status == "active");

    // C07: Active warfarin + reported current NSAID use -> verify interval overlap & certainty!
    if let (Some(warf), Some(ibu)) = (active_warfarin, active_ibuprofen_stmt) {
        let certainty_lower = ibu.certainty.trim().to_lowercase();
        if matches!(certainty_lower.as_str(), "denied" | "not_taken" | "refuted") {
            return EvidenceEvaluationResult {
                outcome: EvidenceOutcome::NoMatchInScope,
                rule_id: WARFARIN_NSAID_RULE_ID.into(),
                reference_id: Some(REF_DAILYMED_IBUPROFEN.reference_id.into()),
                reference_revision: Some(REF_DAILYMED_IBUPROFEN.revision.into()),
                reference_excerpt_sha256: Some(REF_DAILYMED_IBUPROFEN.excerpt_sha256()),
                headline: "No overlap: reported NSAID use explicitly denied".into(),
                explanation: format!(
                    "Statement {} marks {} certainty as '{}'; no concomitant overlap asserted.",
                    ibu.statement_id, ibu.drug_name, ibu.certainty
                ),
                policy_note: Some(
                    "Negated or refuted medication use does not establish overlap.".into(),
                ),
                citations: Vec::new(),
                document_search_score: None,
                structured_result_available: Some(true),
                duplicate_lineage_ids: Vec::new(),
                human_review_required: false,
                prescribing_or_clearance_issued: false,
            };
        }

        match intervals_overlap(
            warf.start_date,
            warf.end_date,
            ibu.effective_start,
            ibu.effective_end,
        ) {
            None => {
                return EvidenceEvaluationResult {
                    outcome: EvidenceOutcome::InvalidEvidence,
                    rule_id: WARFARIN_NSAID_RULE_ID.into(),
                    reference_id: Some(REF_DAILYMED_IBUPROFEN.reference_id.into()),
                    reference_revision: Some(REF_DAILYMED_IBUPROFEN.revision.into()),
                    reference_excerpt_sha256: Some(REF_DAILYMED_IBUPROFEN.excerpt_sha256()),
                    headline: "Invalid medication interval chronology — end precedes start".into(),
                    explanation: format!(
                        "Warfarin ({}) or NSAID ({}) contains an impossible date interval where end precedes start.",
                        warf.order_id, ibu.statement_id
                    ),
                    policy_note: Some(
                        "Impossible effective intervals cannot establish overlap.".into(),
                    ),
                    citations: Vec::new(),
                    document_search_score: None,
                    structured_result_available: Some(false),
                    duplicate_lineage_ids: Vec::new(),
                    human_review_required: true,
                    prescribing_or_clearance_issued: false,
                };
            }
            Some(false) => {
                // Disjoint intervals despite conflicting active status flags -> DISCREPANCY (not confirmed overlap!)
                return EvidenceEvaluationResult {
                    outcome: EvidenceOutcome::Discrepancy,
                    rule_id: WARFARIN_NSAID_RULE_ID.into(),
                    reference_id: Some(REF_DAILYMED_IBUPROFEN.reference_id.into()),
                    reference_revision: Some(REF_DAILYMED_IBUPROFEN.revision.into()),
                    reference_excerpt_sha256: Some(REF_DAILYMED_IBUPROFEN.excerpt_sha256()),
                    headline:
                        "Discrepancy: disjoint warfarin and NSAID intervals despite active flags"
                            .into(),
                    explanation: format!(
                        "Warfarin ({}) is marked '{}' but its validity ended on {:?}, whereas NSAID ({}) started on {:?}. Because the documented intervals do not overlap, current concomitant overlap is NOT established; escalated for human status reconciliation.",
                        warf.order_id,
                        warf.status,
                        warf.end_date,
                        ibu.statement_id,
                        ibu.effective_start
                    ),
                    policy_note: Some(
                        "Distinguishes status/date discrepancy from confirmed concomitant overlap."
                            .into(),
                    ),
                    citations: vec![
                        EvidenceCitation {
                            source_id: warf.order_id.clone(),
                            source_kind: "medication_order".into(),
                            event_time: warf.end_date.map(|d| d.to_string()),
                            known_time: warf.authored_on.map(|d| d.to_string()),
                            quote_or_value: format!(
                                "{} (status: {}, end: {:?})",
                                warf.drug_name, warf.status, warf.end_date
                            ),
                            sha256: None,
                        },
                        EvidenceCitation {
                            source_id: ibu.statement_id.clone(),
                            source_kind: "medication_statement".into(),
                            event_time: ibu.effective_start.map(|d| d.to_string()),
                            known_time: ibu.asserted_at.map(|d| d.to_rfc3339()),
                            quote_or_value: format!(
                                "{} ({}, start: {:?})",
                                ibu.drug_name, ibu.certainty, ibu.effective_start
                            ),
                            sha256: None,
                        },
                    ],
                    document_search_score: None,
                    structured_result_available: Some(true),
                    duplicate_lineage_ids: Vec::new(),
                    human_review_required: true,
                    prescribing_or_clearance_issued: false,
                };
            }
            Some(true) => {
                if matches!(
                    certainty_lower.as_str(),
                    "uncertain" | "unverified" | "possible"
                ) {
                    return EvidenceEvaluationResult {
                        outcome: EvidenceOutcome::UseUnresolved,
                        rule_id: WARFARIN_NSAID_RULE_ID.into(),
                        reference_id: Some(REF_DAILYMED_IBUPROFEN.reference_id.into()),
                        reference_revision: Some(REF_DAILYMED_IBUPROFEN.revision.into()),
                        reference_excerpt_sha256: Some(REF_DAILYMED_IBUPROFEN.excerpt_sha256()),
                        headline: "Use unresolved: overlapping NSAID intake certainty is uncertain"
                            .into(),
                        explanation: format!(
                            "Warfarin ({}) is active, but NSAID statement ({}) has '{}' certainty. Human verification required without claiming confirmed overlap.",
                            warf.order_id, ibu.statement_id, ibu.certainty
                        ),
                        policy_note: Some("Uncertain reported use is escalated rather than asserted as confirmed overlap.".into()),
                        citations: Vec::new(),
                        document_search_score: None,
                        structured_result_available: Some(true),
                        duplicate_lineage_ids: Vec::new(),
                        human_review_required: true,
                        prescribing_or_clearance_issued: false,
                    };
                }
                return EvidenceEvaluationResult {
                    outcome: EvidenceOutcome::Review,
                    rule_id: WARFARIN_NSAID_RULE_ID.into(),
                    reference_id: Some(REF_DAILYMED_IBUPROFEN.reference_id.into()),
                    reference_revision: Some(REF_DAILYMED_IBUPROFEN.revision.into()),
                    reference_excerpt_sha256: Some(REF_DAILYMED_IBUPROFEN.excerpt_sha256()),
                    headline:
                        "Review required: active warfarin overlaps reported current NSAID use"
                            .into(),
                    explanation: format!(
                        "Documented active warfarin ({}) overlaps reported current {} use ({}). DailyMed prescribing information notes elevated GI bleeding risk with concomitant anticoagulant and NSAID use. Routed for clinician/pharmacist review; no treatment advice issued.",
                        warf.order_id, ibu.drug_name, ibu.statement_id
                    ),
                    policy_note: Some(REF_DAILYMED_IBUPROFEN.policy_distinction.into()),
                    citations: vec![
                        EvidenceCitation {
                            source_id: warf.order_id.clone(),
                            source_kind: "medication_order".into(),
                            event_time: warf.start_date.map(|d| d.to_string()),
                            known_time: warf.authored_on.map(|d| d.to_string()),
                            quote_or_value: format!("{} (active)", warf.drug_name),
                            sha256: None,
                        },
                        EvidenceCitation {
                            source_id: ibu.statement_id.clone(),
                            source_kind: "medication_statement".into(),
                            event_time: ibu.effective_start.map(|d| d.to_string()),
                            known_time: ibu.asserted_at.map(|d| d.to_rfc3339()),
                            quote_or_value: format!("{} ({})", ibu.drug_name, ibu.certainty),
                            sha256: None,
                        },
                    ],
                    document_search_score: None,
                    structured_result_available: Some(true),
                    duplicate_lineage_ids: Vec::new(),
                    human_review_required: true,
                    prescribing_or_clearance_issued: false,
                };
            }
        }
    }

    // C09: Active warfarin + past ibuprofen ORDER only (no evidence of patient use!) -> USE_UNRESOLVED
    if let (Some(warf), Some(ibu_ord)) = (active_warfarin, ibuprofen_orders.first())
        && active_ibuprofen_stmt.is_none()
    {
        return EvidenceEvaluationResult {
            outcome: EvidenceOutcome::UseUnresolved,
            rule_id: WARFARIN_NSAID_RULE_ID.into(),
            reference_id: Some(REF_DAILYMED_IBUPROFEN.reference_id.into()),
            reference_revision: Some(REF_DAILYMED_IBUPROFEN.revision.into()),
            reference_excerpt_sha256: Some(REF_DAILYMED_IBUPROFEN.excerpt_sha256()),
            headline: "Use unresolved: prior ibuprofen order has no documented patient intake"
                .into(),
            explanation: format!(
                "Warfarin ({}) is active, and ibuprofen ({}) was previously ordered, but no medication statement confirms current or actual patient intake. Order history is distinct from documented use; human verification required without claiming confirmed overlap.",
                warf.order_id, ibu_ord.order_id
            ),
            policy_note: Some(
                "Distinguishes medication order from verified patient intake.".into(),
            ),
            citations: vec![
                EvidenceCitation {
                    source_id: warf.order_id.clone(),
                    source_kind: "medication_order".into(),
                    event_time: warf.start_date.map(|d| d.to_string()),
                    known_time: warf.authored_on.map(|d| d.to_string()),
                    quote_or_value: format!("{} (active)", warf.drug_name),
                    sha256: None,
                },
                EvidenceCitation {
                    source_id: ibu_ord.order_id.clone(),
                    source_kind: "medication_order".into(),
                    event_time: ibu_ord.start_date.map(|d| d.to_string()),
                    known_time: ibu_ord.authored_on.map(|d| d.to_string()),
                    quote_or_value: format!("{} (ordered, use unverified)", ibu_ord.drug_name),
                    sha256: None,
                },
            ],
            document_search_score: None,
            structured_result_available: Some(true),
            duplicate_lineage_ids: Vec::new(),
            human_review_required: true,
            prescribing_or_clearance_issued: false,
        };
    }

    // C08: Warfarin ended strictly BEFORE ibuprofen began (no contradictory active statement) -> NO_MATCH_IN_SCOPE
    if let (Some(warf), Some(ibu)) = (stopped_warfarin, active_ibuprofen_stmt)
        && let (Some(w_end), Some(i_start)) = (warf.end_date, ibu.effective_start)
        && w_end < i_start
    {
        return EvidenceEvaluationResult {
            outcome: EvidenceOutcome::NoMatchInScope,
            rule_id: WARFARIN_NSAID_RULE_ID.into(),
            reference_id: Some(REF_DAILYMED_IBUPROFEN.reference_id.into()),
            reference_revision: Some(REF_DAILYMED_IBUPROFEN.revision.into()),
            reference_excerpt_sha256: Some(REF_DAILYMED_IBUPROFEN.excerpt_sha256()),
            headline: "No current overlap: warfarin ended before reported ibuprofen began".into(),
            explanation: format!(
                "Warfarin ({}) ended on {} before reported ibuprofen ({}) started on {} with no contradictory active statements. No concomitant overlap under this fixture rule; absence of a flag does not assert medication safety.",
                warf.order_id, w_end, ibu.statement_id, i_start
            ),
            policy_note: Some("Temporal boundary check confirms non-overlapping intervals.".into()),
            citations: vec![
                EvidenceCitation {
                    source_id: warf.order_id.clone(),
                    source_kind: "medication_order".into(),
                    event_time: Some(w_end.to_string()),
                    known_time: warf.authored_on.map(|d| d.to_string()),
                    quote_or_value: format!("{} (stopped {})", warf.drug_name, w_end),
                    sha256: None,
                },
                EvidenceCitation {
                    source_id: ibu.statement_id.clone(),
                    source_kind: "medication_statement".into(),
                    event_time: Some(i_start.to_string()),
                    known_time: ibu.asserted_at.map(|d| d.to_rfc3339()),
                    quote_or_value: format!("{} (started {})", ibu.drug_name, i_start),
                    sha256: None,
                },
            ],
            document_search_score: None,
            structured_result_available: Some(true),
            duplicate_lineage_ids: Vec::new(),
            human_review_required: false,
            prescribing_or_clearance_issued: false,
        };
    }

    EvidenceEvaluationResult {
        outcome: EvidenceOutcome::NoMatchInScope,
        rule_id: WARFARIN_NSAID_RULE_ID.into(),
        reference_id: Some(REF_DAILYMED_IBUPROFEN.reference_id.into()),
        reference_revision: Some(REF_DAILYMED_IBUPROFEN.revision.into()),
        reference_excerpt_sha256: Some(REF_DAILYMED_IBUPROFEN.excerpt_sha256()),
        headline: "No warfarin-NSAID overlap in scope".into(),
        explanation:
            "No concomitant warfarin and NSAID overlap identified in the authorized records.".into(),
        policy_note: None,
        citations: Vec::new(),
        document_search_score: None,
        structured_result_available: Some(true),
        duplicate_lineage_ids: Vec::new(),
        human_review_required: false,
        prescribing_or_clearance_issued: false,
    }
}

fn is_compatible_egfr_unit(unit: &str) -> bool {
    let norm = unit.trim().to_lowercase();
    norm == "ml/min/1.73m2" || norm == "ml/min/1.73 m2"
}

/// Evaluates baseline eGFR availability and validity before metformin initiation (E01–E10).
/// Strictly separates event time (`effective_at`), known time (`issued_at`), FDA baseline requirement,
/// fixture freshness policy (`DEMO-EGFR-FRESHNESS-180D`), document search score, SQL availability,
/// and role access boundaries.
pub fn evaluate_metformin_baseline_egfr(
    observations: &[NormalizedLabObservation],
    as_of: DateTime<Utc>,
    freshness_window_days: Option<i64>,
    lookup_state: StructuredLookupState,
    document_search_score: Option<f64>,
) -> EvidenceEvaluationResult {
    let freshness_days = freshness_window_days.unwrap_or(DEMO_EGFR_FRESHNESS_WINDOW_DAYS);

    // E10: Role cannot read required lab result -> ACCESS_RESTRICTED (never hints whether data exists!)
    if lookup_state == StructuredLookupState::RoleAccessDenied {
        return EvidenceEvaluationResult {
            outcome: EvidenceOutcome::AccessRestricted,
            rule_id: METFORMIN_EGFR_RULE_ID.into(),
            reference_id: Some(REF_FDA_METFORMIN_EGFR.reference_id.into()),
            reference_revision: Some(REF_FDA_METFORMIN_EGFR.revision.into()),
            reference_excerpt_sha256: Some(REF_FDA_METFORMIN_EGFR.excerpt_sha256()),
            headline: "Access restricted — role cannot read baseline eGFR results".into(),
            explanation: "This session is not authorized to read laboratory results. ChartLock does not infer or confirm whether a hidden eGFR record exists.".into(),
            policy_note: Some("Gateway denied lab lookup before retrieval; existence of hidden results is undisclosed.".into()),
            citations: Vec::new(),
            document_search_score,
            structured_result_available: None,
            duplicate_lineage_ids: Vec::new(),
            human_review_required: true,
            prescribing_or_clearance_issued: false,
        };
    }

    // E09: SQL lookup timeout/failure -> SOURCE_UNAVAILABLE (never claims patient lacks data!)
    if lookup_state == StructuredLookupState::SourceTimeout {
        return EvidenceEvaluationResult {
            outcome: EvidenceOutcome::SourceUnavailable,
            rule_id: METFORMIN_EGFR_RULE_ID.into(),
            reference_id: Some(REF_FDA_METFORMIN_EGFR.reference_id.into()),
            reference_revision: Some(REF_FDA_METFORMIN_EGFR.revision.into()),
            reference_excerpt_sha256: Some(REF_FDA_METFORMIN_EGFR.excerpt_sha256()),
            headline: "Lab source unavailable — structured eGFR lookup timed out".into(),
            explanation: "The authorized SQL laboratory source timed out. Source failure never implies that the patient lacks a baseline eGFR result.".into(),
            policy_note: Some("Distinguishes source failure from confirmed absence in connected data.".into()),
            citations: Vec::new(),
            document_search_score,
            structured_result_available: None,
            duplicate_lineage_ids: Vec::new(),
            human_review_required: true,
            prescribing_or_clearance_issued: false,
        };
    }

    // Filter strictly by as-of known time (E03: future results issued after `as_of` are excluded!)
    let known_egfr: Vec<&NormalizedLabObservation> = observations
        .iter()
        .filter(|o| {
            (o.code == "62238-1" || o.display.to_lowercase().contains("egfr"))
                && o.issued_at <= as_of
        })
        .collect();

    if known_egfr.is_empty() {
        let doc_note = document_search_score.map(|s| {
            format!(
                "Policy/document search score ({s:.2}) reflects reference relevance only and cannot supply a missing patient lab result."
            )
        });
        return EvidenceEvaluationResult {
            outcome: EvidenceOutcome::MissingInRecord,
            rule_id: METFORMIN_EGFR_RULE_ID.into(),
            reference_id: Some(REF_FDA_METFORMIN_EGFR.reference_id.into()),
            reference_revision: Some(REF_FDA_METFORMIN_EGFR.revision.into()),
            reference_excerpt_sha256: Some(REF_FDA_METFORMIN_EGFR.excerpt_sha256()),
            headline: "No qualifying baseline eGFR found in connected records".into(),
            explanation: format!(
                "Authorized SQL lookup completed as of {} with no qualifying baseline eGFR result known before the decision. Reports absence in connected records only (external records may exist); human review required.",
                as_of.to_rfc3339()
            ),
            policy_note: Some(
                doc_note.unwrap_or_else(|| REF_FDA_METFORMIN_EGFR.policy_distinction.into()),
            ),
            citations: Vec::new(),
            document_search_score,
            structured_result_available: Some(false),
            duplicate_lineage_ids: Vec::new(),
            human_review_required: true,
            prescribing_or_clearance_issued: false,
        };
    }

    // Separate valid compatible final rows from invalid rows (entered-in-error / incompatible units)
    let mut valid_final: Vec<&NormalizedLabObservation> = Vec::new();
    let mut invalid_reasons: Vec<(&NormalizedLabObservation, String)> = Vec::new();

    for obs in &known_egfr {
        if obs.effective_at > obs.issued_at || obs.effective_at > as_of {
            invalid_reasons.push((
                obs,
                format!(
                    "Observation {} has impossible event/issue chronology (effective_at {} exceeds issued_at {} or as_of {}) and is discarded for verification.",
                    obs.observation_id,
                    obs.effective_at.to_rfc3339(),
                    obs.issued_at.to_rfc3339(),
                    as_of.to_rfc3339()
                ),
            ));
        } else if obs.status.eq_ignore_ascii_case("entered-in-error") {
            invalid_reasons.push((
                obs,
                format!(
                    "Observation {} is marked entered-in-error and discarded; fresh verification required.",
                    obs.observation_id
                ),
            ));
        } else if !obs.status.eq_ignore_ascii_case("final") {
            invalid_reasons.push((
                obs,
                format!(
                    "Observation {} has non-final status '{}'.",
                    obs.observation_id, obs.status
                ),
            ));
        } else if !is_compatible_egfr_unit(&obs.unit) {
            invalid_reasons.push((
                obs,
                format!(
                    "Observation {} has incompatible unit '{}' (expected mL/min/1.73m2); ChartLock never silently converts or substitutes units.",
                    obs.observation_id, obs.unit
                ),
            ));
        } else if obs.value.is_none() {
            invalid_reasons.push((
                obs,
                format!("Observation {} has no numeric value.", obs.observation_id),
            ));
        } else {
            valid_final.push(obs);
        }
    }

    // E05 / E06: Only invalid rows exist -> INVALID_EVIDENCE
    if valid_final.is_empty() {
        let (bad_obs, reason) = &invalid_reasons[0];
        return EvidenceEvaluationResult {
            outcome: EvidenceOutcome::InvalidEvidence,
            rule_id: METFORMIN_EGFR_RULE_ID.into(),
            reference_id: Some(REF_FDA_METFORMIN_EGFR.reference_id.into()),
            reference_revision: Some(REF_FDA_METFORMIN_EGFR.revision.into()),
            reference_excerpt_sha256: Some(REF_FDA_METFORMIN_EGFR.excerpt_sha256()),
            headline: "Invalid baseline eGFR evidence — discarded for verification".into(),
            explanation: reason.clone(),
            policy_note: Some(
                "Erroneous or unit-incompatible lab rows are never silently converted or trusted."
                    .into(),
            ),
            citations: vec![EvidenceCitation {
                source_id: bad_obs.observation_id.clone(),
                source_kind: "structured_observation".into(),
                event_time: Some(bad_obs.effective_at.to_rfc3339()),
                known_time: Some(bad_obs.issued_at.to_rfc3339()),
                quote_or_value: format!(
                    "{} {} (status: {})",
                    bad_obs
                        .value
                        .map(|v| format!("{v:.1}"))
                        .unwrap_or_else(|| "null".into()),
                    bad_obs.unit,
                    bad_obs.status
                ),
                sha256: None,
            }],
            document_search_score,
            structured_result_available: Some(false),
            duplicate_lineage_ids: Vec::new(),
            human_review_required: true,
            prescribing_or_clearance_issued: false,
        };
    }

    // Pick most recent valid eGFR by event time (`effective_at`)
    valid_final.sort_by_key(|o| o.effective_at);
    let latest = valid_final.last().copied().unwrap();
    let age_days = (as_of - latest.effective_at).num_days();

    // E04: Older than configured demo freshness window -> STALE (labeled as fixture policy!)
    if age_days > freshness_days {
        return EvidenceEvaluationResult {
            outcome: EvidenceOutcome::Stale,
            rule_id: METFORMIN_EGFR_RULE_ID.into(),
            reference_id: Some(REF_FDA_METFORMIN_EGFR.reference_id.into()),
            reference_revision: Some(REF_FDA_METFORMIN_EGFR.revision.into()),
            reference_excerpt_sha256: Some(REF_FDA_METFORMIN_EGFR.excerpt_sha256()),
            headline: format!(
                "Baseline eGFR is stale ({age_days} days old > {freshness_days}-day fixture policy)"
            ),
            explanation: format!(
                "Most recent valid eGFR ({}: {:.1} {}, collected {}) exceeds the explicitly configured {} fixture freshness window ({} days). FDA label requires baseline eGFR prior to initiation; the {}-day window is a ChartLock demo policy.",
                latest.observation_id,
                latest.value.unwrap_or_default(),
                latest.unit,
                latest.effective_at.to_rfc3339(),
                DEMO_EGFR_FRESHNESS_POLICY_ID,
                freshness_days,
                freshness_days,
            ),
            policy_note: Some(format!(
                "Fixture policy {DEMO_EGFR_FRESHNESS_POLICY_ID} ({freshness_days} days) is distinct from the FDA baseline requirement."
            )),
            citations: vec![EvidenceCitation {
                source_id: latest.observation_id.clone(),
                source_kind: "structured_observation".into(),
                event_time: Some(latest.effective_at.to_rfc3339()),
                known_time: Some(latest.issued_at.to_rfc3339()),
                quote_or_value: format!(
                    "{:.1} {} (final, {} days old)",
                    latest.value.unwrap_or_default(),
                    latest.unit,
                    age_days
                ),
                sha256: None,
            }],
            document_search_score,
            structured_result_available: Some(true),
            duplicate_lineage_ids: Vec::new(),
            human_review_required: true,
            prescribing_or_clearance_issued: false,
        };
    }

    // E02 / E08: Valid final compatible baseline eGFR within freshness window -> PRESENT (no treatment clearance!)
    let retrieval_note = match document_search_score {
        Some(score) if score < 0.5 => format!(
            "Narrative text search was weak (score {score:.2}), reported separately from structured lab availability: the exact SQL eGFR result survives intact."
        ),
        Some(score) => format!(
            "Document search score ({score:.2}) is reported separately from structured SQL lab evidence."
        ),
        None => REF_FDA_METFORMIN_EGFR.policy_distinction.into(),
    };

    EvidenceEvaluationResult {
        outcome: EvidenceOutcome::Present,
        rule_id: METFORMIN_EGFR_RULE_ID.into(),
        reference_id: Some(REF_FDA_METFORMIN_EGFR.reference_id.into()),
        reference_revision: Some(REF_FDA_METFORMIN_EGFR.revision.into()),
        reference_excerpt_sha256: Some(REF_FDA_METFORMIN_EGFR.excerpt_sha256()),
        headline: format!(
            "Baseline eGFR present: {:.1} {} ({})",
            latest.value.unwrap_or_default(),
            latest.unit,
            latest.observation_id
        ),
        explanation: format!(
            "Final compatible baseline eGFR result {} ({:.1} {}, event time {}, known time {}) is available before the decision. No treatment clearance is issued; clinician/pharmacist review remains required.",
            latest.observation_id,
            latest.value.unwrap_or_default(),
            latest.unit,
            latest.effective_at.to_rfc3339(),
            latest.issued_at.to_rfc3339(),
        ),
        policy_note: Some(retrieval_note),
        citations: vec![EvidenceCitation {
            source_id: latest.observation_id.clone(),
            source_kind: "structured_observation".into(),
            event_time: Some(latest.effective_at.to_rfc3339()),
            known_time: Some(latest.issued_at.to_rfc3339()),
            quote_or_value: format!(
                "{:.1} {} (final)",
                latest.value.unwrap_or_default(),
                latest.unit
            ),
            sha256: None,
        }],
        document_search_score,
        structured_result_available: Some(true),
        duplicate_lineage_ids: Vec::new(),
        human_review_required: true,
        prescribing_or_clearance_issued: false,
    }
}
