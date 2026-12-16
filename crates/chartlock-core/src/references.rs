use crate::sha256_hex;
use serde::{Deserialize, Serialize};

pub const DEMO_EGFR_FRESHNESS_WINDOW_DAYS: i64 = 180;
pub const DEMO_EGFR_FRESHNESS_POLICY_ID: &str = "DEMO-EGFR-FRESHNESS-180D";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrimaryReferenceRecord {
    pub reference_id: &'static str,
    pub rule_id: &'static str,
    pub title: &'static str,
    pub url: &'static str,
    pub revision: &'static str,
    pub verified_excerpt: &'static str,
    pub policy_distinction: &'static str,
}

impl PrimaryReferenceRecord {
    pub fn excerpt_sha256(&self) -> String {
        sha256_hex(self.verified_excerpt.as_bytes())
    }
}

pub const REF_DAILYMED_AMOX_CLAV: PrimaryReferenceRecord = PrimaryReferenceRecord {
    reference_id: "REF-DAILYMED-AMOX-CLAV",
    rule_id: "RULE-BETA-LACTAM-V1",
    title: "DailyMed Amoxicillin and Clavulanate Potassium Prescribing Information",
    url: "https://www.dailymed.nlm.nih.gov/dailymed/fda/fdaDrugXsl.cfm?setid=04a31a42-d79e-bbb4-e063-6394a90a63ee&type=display",
    revision: "2025-11",
    verified_excerpt: "Amoxicillin is an aminopenicillin in the beta-lactam penicillin class; history of serious hypersensitivity reaction to penicillins requires clinician and pharmacist review prior to administration.",
    policy_distinction: "Label-backed class membership (amoxicillin -> penicillin); flagging for human review preserves unconfirmed reaction uncertainty without prescribing or clearing.",
};

pub const REF_CDC_PENICILLIN: PrimaryReferenceRecord = PrimaryReferenceRecord {
    reference_id: "REF-CDC-PENICILLIN",
    rule_id: "RULE-BETA-LACTAM-V1",
    title: "CDC STI Treatment Guidelines — Penicillin Allergy Evaluation",
    url: "https://www.cdc.gov/std/treatment-guidelines/penicillin-allergy.htm",
    revision: "2021-07",
    verified_excerpt: "Patient-reported unverified penicillin reactions such as remote rash require structured allergy history evaluation rather than assuming either confirmed anaphylaxis or universal tolerance.",
    policy_distinction: "Guideline-backed requirement to preserve unconfirmed status and route to human evaluation.",
};

pub const REF_DAILYMED_IBUPROFEN: PrimaryReferenceRecord = PrimaryReferenceRecord {
    reference_id: "REF-DAILYMED-IBUPROFEN",
    rule_id: "RULE-WARFARIN-NSAID-V1",
    title: "DailyMed Ibuprofen Prescribing Information — Anticoagulant Interaction",
    url: "https://dailymed.nlm.nih.gov/dailymed/drugInfo.cfm?setid=ab2f1a30-611b-41b6-9baf-6a82305da845",
    revision: "2025-09",
    verified_excerpt: "Concomitant use of NSAIDs such as ibuprofen with anticoagulants such as warfarin carries an increased risk of serious gastrointestinal bleeding compared with either agent alone.",
    policy_distinction: "Label-backed concomitant warfarin-NSAID bleeding warning; distinguishes active reported overlap from historical ended use, orders without confirmed use, and conflicting medication statements.",
};

pub const REF_FDA_METFORMIN_EGFR: PrimaryReferenceRecord = PrimaryReferenceRecord {
    reference_id: "REF-FDA-METFORMIN-EGFR",
    rule_id: "RULE-METFORMIN-EGFR-V1",
    title: "FDA Metformin Hydrochloride Prescribing Information (NDA 021574s020, p. 8)",
    url: "https://www.accessdata.fda.gov/drugsatfda_docs/label/2017/021574s020lbl.pdf#page=8",
    revision: "2017-04",
    verified_excerpt: "Obtain an estimated glomerular filtration rate (eGFR) prior to initiating metformin and at least annually thereafter.",
    policy_distinction: "FDA label specifies a baseline eGFR check before initiation. The 180-day recency cutoff (DEMO-EGFR-FRESHNESS-180D) is an explicitly configured ChartLock fixture policy, not an FDA label cutoff.",
};

pub fn all_primary_references() -> Vec<PrimaryReferenceRecord> {
    vec![
        REF_DAILYMED_AMOX_CLAV,
        REF_CDC_PENICILLIN,
        REF_DAILYMED_IBUPROFEN,
        REF_FDA_METFORMIN_EGFR,
    ]
}
