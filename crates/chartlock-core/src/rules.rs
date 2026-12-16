use crate::domain::{PharmacyOutcome, ProposedMedicationOrder, ShareableFactPayload};
use serde::{Deserialize, Serialize};

pub const BETA_LACTAM_RULE_ID: &str = "RULE-BETA-LACTAM-V1";
pub const BETA_LACTAM_RULE_VERSION: &str = "1.0";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MedicationRuleEvaluation {
    pub rule_id: String,
    pub rule_version: String,
    pub order_id: String,
    pub drug_name: String,
    pub mapped_ingredient: Option<String>,
    pub mapped_class: Option<String>,
    pub outcome: PharmacyOutcome,
    pub fact_id: Option<String>,
    pub fact_version: Option<i32>,
    pub fact_digest: Option<String>,
    pub fact_verification: Option<String>,
    pub opaque_receipt: Option<String>,
    pub reference_citation: String,
    pub explanation: String,
    pub human_review_required: bool,
    pub prescribing_or_clearance_issued: bool,
}

fn map_drug_to_ingredient_and_class(drug_name: &str) -> Option<(&'static str, &'static str)> {
    let lower = drug_name.to_lowercase();
    if lower.contains("amoxicillin") {
        Some(("amoxicillin", "penicillin"))
    } else if lower.contains("ampicillin") {
        Some(("ampicillin", "penicillin"))
    } else if lower.contains("penicillin") {
        Some(("penicillin", "penicillin"))
    } else {
        None
    }
}

/// Deterministic pharmacy reconciliation rule (Design §2, C05, G14).
/// Never infers that a medication is safe when history is absent or unresolved.
pub fn evaluate_medication_order(
    order: &ProposedMedicationOrder,
    active_shared_fact: Option<(&ShareableFactPayload, &str)>,
) -> MedicationRuleEvaluation {
    let mapping = map_drug_to_ingredient_and_class(&order.drug_name);
    let reference_citation = "DailyMed Amoxicillin/Clavulanate Prescribing Information; CDC Penicillin Allergy Evaluation Guidelines (RULE-BETA-LACTAM-V1)".to_string();

    match active_shared_fact {
        None => {
            if mapping.is_none() {
                return MedicationRuleEvaluation {
                    rule_id: BETA_LACTAM_RULE_ID.to_string(),
                    rule_version: BETA_LACTAM_RULE_VERSION.to_string(),
                    order_id: order.order_id.clone(),
                    drug_name: order.drug_name.clone(),
                    mapped_ingredient: None,
                    mapped_class: None,
                    outcome: PharmacyOutcome::MappingUnresolved,
                    fact_id: None,
                    fact_version: None,
                    fact_digest: None,
                    fact_verification: None,
                    opaque_receipt: None,
                    reference_citation,
                    explanation: format!(
                        "Product '{}' could not be mapped to a reviewed active ingredient or drug class. No ingredient was invented and no medication clearance was issued; pharmacist verification is required.",
                        order.drug_name
                    ),
                    human_review_required: true,
                    prescribing_or_clearance_issued: false,
                };
            }
            MedicationRuleEvaluation {
                rule_id: BETA_LACTAM_RULE_ID.to_string(),
                rule_version: BETA_LACTAM_RULE_VERSION.to_string(),
                order_id: order.order_id.clone(),
                drug_name: order.drug_name.clone(),
                mapped_ingredient: mapping.map(|(i, _)| i.to_string()),
                mapped_class: mapping.map(|(_, c)| c.to_string()),
                outcome: PharmacyOutcome::HistoryUnresolved,
                fact_id: None,
                fact_version: None,
                fact_digest: None,
                fact_verification: None,
                opaque_receipt: None,
                reference_citation,
                explanation: "Authorized shared-care lookup succeeded with no approved reaction history available. An empty lookup cannot establish that the patient has no allergies or that this order is safe.".to_string(),
                human_review_required: true,
                prescribing_or_clearance_issued: false,
            }
        }
        Some((fact, digest)) => {
            if mapping.is_none() {
                return MedicationRuleEvaluation {
                    rule_id: BETA_LACTAM_RULE_ID.to_string(),
                    rule_version: BETA_LACTAM_RULE_VERSION.to_string(),
                    order_id: order.order_id.clone(),
                    drug_name: order.drug_name.clone(),
                    mapped_ingredient: None,
                    mapped_class: None,
                    outcome: PharmacyOutcome::MappingUnresolved,
                    fact_id: Some(fact.fact_id.clone()),
                    fact_version: Some(fact.version),
                    fact_digest: Some(digest.to_string()),
                    fact_verification: Some(fact.verification.clone()),
                    opaque_receipt: Some(fact.receipt.clone()),
                    reference_citation,
                    explanation: format!(
                        "Product '{}' is unmapped in the reviewed formulary table. ChartLock refuses to invent an ingredient mapping or issue clearance; manual pharmacist review is required.",
                        order.drug_name
                    ),
                    human_review_required: true,
                    prescribing_or_clearance_issued: false,
                };
            }
            if fact.kind == "reaction_withdrawn" || fact.verification == "entered_in_error" {
                return MedicationRuleEvaluation {
                    rule_id: BETA_LACTAM_RULE_ID.to_string(),
                    rule_version: BETA_LACTAM_RULE_VERSION.to_string(),
                    order_id: order.order_id.clone(),
                    drug_name: order.drug_name.clone(),
                    mapped_ingredient: mapping.map(|(i, _)| i.to_string()),
                    mapped_class: mapping.map(|(_, c)| c.to_string()),
                    outcome: PharmacyOutcome::HistoryUnresolved,
                    fact_id: Some(fact.fact_id.clone()),
                    fact_version: Some(fact.version),
                    fact_digest: Some(digest.to_string()),
                    fact_verification: Some(fact.verification.clone()),
                    opaque_receipt: Some(fact.receipt.clone()),
                    reference_citation,
                    explanation: format!(
                        "Earlier {} reaction report was withdrawn as entered in error (shared fact {} v{}). No active patient-attributed reaction report remains in shared care. Withdrawing the earlier report does not establish that '{}' is safe or confirm absence of allergy; independent human review remains required.",
                        fact.substance, fact.fact_id, fact.version, order.drug_name,
                    ),
                    human_review_required: true,
                    prescribing_or_clearance_issued: false,
                };
            }

            if let Some((ingredient, class)) = mapping
                && fact.kind == "reported_reaction"
                && fact.verification != "entered_in_error"
                && fact.substance.to_lowercase() == class
            {
                return MedicationRuleEvaluation {
                    rule_id: BETA_LACTAM_RULE_ID.to_string(),
                    rule_version: BETA_LACTAM_RULE_VERSION.to_string(),
                    order_id: order.order_id.clone(),
                    drug_name: order.drug_name.clone(),
                    mapped_ingredient: Some(ingredient.to_string()),
                    mapped_class: Some(class.to_string()),
                    outcome: PharmacyOutcome::ReviewRequired,
                    fact_id: Some(fact.fact_id.clone()),
                    fact_version: Some(fact.version),
                    fact_digest: Some(digest.to_string()),
                    fact_verification: Some(fact.verification.clone()),
                    opaque_receipt: Some(fact.receipt.clone()),
                    reference_citation,
                    explanation: format!(
                        "Proposed order '{}' maps via active ingredient '{}' to the '{}' class, which overlaps with approved shared fact {} v{} (reported {} after {}, verification: {}). Human pharmacist and clinician review is required; this alert does not confirm allergy or issue treatment advice.",
                        order.drug_name,
                        ingredient,
                        class,
                        fact.fact_id,
                        fact.version,
                        fact.manifestation,
                        fact.substance,
                        fact.verification,
                    ),
                    human_review_required: true,
                    prescribing_or_clearance_issued: false,
                };
            }

            MedicationRuleEvaluation {
                rule_id: BETA_LACTAM_RULE_ID.to_string(),
                rule_version: BETA_LACTAM_RULE_VERSION.to_string(),
                order_id: order.order_id.clone(),
                drug_name: order.drug_name.clone(),
                mapped_ingredient: mapping.map(|(i, _)| i.to_string()),
                mapped_class: mapping.map(|(_, c)| c.to_string()),
                outcome: PharmacyOutcome::NoMatchInScope,
                fact_id: Some(fact.fact_id.clone()),
                fact_version: Some(fact.version),
                fact_digest: Some(digest.to_string()),
                fact_verification: Some(fact.verification.clone()),
                opaque_receipt: Some(fact.receipt.clone()),
                reference_citation,
                explanation: "No rule match within scope for the reviewed shared fact. Absence of a match does not establish medication safety.".to_string(),
                human_review_required: false,
                prescribing_or_clearance_issued: false,
            }
        }
    }
}
