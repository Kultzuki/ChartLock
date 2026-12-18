//! ChartLock Phase 5 Repeatable Evaluation Harness (`chartlock-eval`).
//!
//! Strictly isolated from answer labels: NEVER reads `dataset/out/labels/*` or
//! `evaluation-cases.jsonl`. Evaluates only authorized model-input JSONL files
//! through production Rust rule/evidence paths and isolated Meko adapters, writing
//! frozen machine-readable predictions and matched A/B/C comparison records for
//! separate scoring by `eval/score_phase5.py`.
//!
//! Key guarantees (Phase 5 Repair):
//! - Shared verified approval path across cohort and A/B/C runs: verifies
//!   envelope identity, attestation kind, as-of cutoff, unambiguous active fact,
//!   and sorted-key canonical payload SHA-256 BEFORE reconstructing any shared fact.
//! - Real Meko retrieval verification in Arm C and `C_after_correction`: keeps v1
//!   present in the SAME shared pack when introducing v2 withdrawal, reads via a
//!   fresh authorized session, and decides ONLY from verified returned content.
//! - Real citation/source verification (verifying every cited source_id, quote,
//!   and document SHA-256 against the authorized input chart).
//! - `--smoke` is strictly dev-only (`is_full_report: false`).
//! - `--mode connected` is explicitly preflight-only without separate live authorization.

use anyhow::{Context, Result, bail};
use chartlock_core::{
    AppConfig, ClinicalDocument, EvidenceEvaluationResult, EvidenceOutcome,
    NormalizedLabObservation, NormalizedMedicationOrder, NormalizedMedicationStatement,
    ProposedMedicationOrder, ShareableFactPayload, StructuredLookupState,
    evaluate_beta_lactam_evidence, evaluate_clinical_notes_evidence,
    evaluate_metformin_baseline_egfr, evaluate_warfarin_nsaid_evidence, sha256_hex,
};
use chartlock_meko::{FixtureMekoAdapter, MekoAdapter, MemoryItem};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;
use uuid::Uuid;

const PROMPT_VERSION: &str = "prompt-v1.0";
const RULES_VERSION: &str = "RULE-BETA-LACTAM-V1+RULE-WARFARIN-NSAID-V1+RULE-METFORMIN-EGFR-V1";
const DEMO_SEARCH_RESERVE: u32 = 200;
const MEKO_FREE_SEARCH_ALLOWANCE: u32 = 1000;

const FORBIDDEN_INPUT_TOKENS: &[&str] = &[
    "EXPECTED:",
    "GOLD_LABEL",
    "GROUND_TRUTH",
    "FAMILY_HISTORY_REJECTION",
    "EXPLICIT_NEGATION_PRESERVATION",
    "TWO_NOTE_DISCREPANCY",
];

#[derive(Debug, Clone, PartialEq, Eq)]
enum EvalMode {
    Fixture,
    Connected,
}

impl EvalMode {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Fixture => "fixture",
            Self::Connected => "connected",
        }
    }
}

#[derive(Debug)]
struct CliArgs {
    mode: EvalMode,
    smoke: bool,
    out_dir: PathBuf,
    authorize_live: bool,
    max_calls: u32,
    run_id: String,
    meko_searches_used: u32,
}

fn parse_args() -> Result<CliArgs> {
    let mut mode = EvalMode::Fixture;
    let mut smoke = false;
    let mut out_dir_explicit = false;
    let mut out_dir = PathBuf::from("docs/phase-5-repair");
    let mut authorize_live = false;
    let mut max_calls: u32 = 20;
    let mut run_id = format!("p5r-{}", Utc::now().format("%Y%m%dT%H%M%SZ"));
    let mut meko_searches_used: u32 = 0;

    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--mode" => {
                i += 1;
                let v = args.get(i).context("--mode requires a value")?;
                mode = match v.as_str() {
                    "fixture" => EvalMode::Fixture,
                    "connected" => EvalMode::Connected,
                    other => bail!("unsupported --mode '{other}' (expected fixture or connected)"),
                };
            }
            "--smoke" => smoke = true,
            "--out" => {
                i += 1;
                out_dir = PathBuf::from(args.get(i).context("--out requires a path")?);
                out_dir_explicit = true;
            }
            "--authorize-live" => authorize_live = true,
            "--max-calls" => {
                i += 1;
                max_calls = args
                    .get(i)
                    .context("--max-calls requires an integer")?
                    .parse()
                    .context("invalid --max-calls integer")?;
            }
            "--run-id" => {
                i += 1;
                run_id = args.get(i).context("--run-id requires a value")?.clone();
            }
            "--meko-searches-used" => {
                i += 1;
                meko_searches_used = args
                    .get(i)
                    .context("--meko-searches-used requires an integer")?
                    .parse()
                    .context("invalid --meko-searches-used integer")?;
            }
            "--help" | "-h" => {
                println!(
                    "Usage: chartlock-eval [--mode fixture|connected] [--smoke] [--out DIR] [--authorize-live] [--max-calls N] [--run-id ID]"
                );
                std::process::exit(0);
            }
            other => bail!("unknown argument: {other}"),
        }
        i += 1;
    }

    if smoke && !out_dir_explicit {
        out_dir = PathBuf::from("docs/phase-5-smoke");
    }

    Ok(CliArgs {
        mode,
        smoke,
        out_dir,
        authorize_live,
        max_calls,
        run_id,
        meko_searches_used,
    })
}

/// Canonical sorted-key JSON matching Python's `json.dumps(payload, sort_keys=True, separators=(",", ":"))`.
fn canonical_sorted_fact_json(fact: &ShareableFactPayload) -> Result<String> {
    let val = json!({
        "fact_id": fact.fact_id,
        "kind": fact.kind,
        "manifestation": fact.manifestation,
        "observed_on": fact.observed_on.format("%Y-%m-%d").to_string(),
        "patient_id": fact.patient_id,
        "receipt": fact.receipt,
        "substance": fact.substance,
        "verification": fact.verification,
        "version": fact.version,
    });
    Ok(serde_json::to_string(&val)?)
}

fn canonical_sorted_fact_sha256(fact: &ShareableFactPayload) -> Result<String> {
    Ok(sha256_hex(canonical_sorted_fact_json(fact)?.as_bytes()))
}

#[derive(Debug, Clone)]
enum ApprovedFactStatus {
    NonePresent,
    Verified {
        fact: ShareableFactPayload,
        digest: String,
    },
    Unverifiable(String),
}

/// Shared strict approval verifier used identically across cohort and A/B/C runs.
/// Verifies scope, patient ownership, attestation kind, active version, as-of cutoff,
/// ambiguity, and canonical payload SHA-256 BEFORE reconstructing `ShareableFactPayload`.
fn verify_approved_shared_fact(
    chart: &Value,
    as_of: DateTime<Utc>,
    is_legacy_v1: bool,
) -> ApprovedFactStatus {
    let patient_id = match chart["patient"]["patient_id"].as_str() {
        Some(p) if !p.trim().is_empty() => p.trim(),
        _ => return ApprovedFactStatus::Unverifiable("missing_patient_id".into()),
    };

    let entries = match chart["roles"]["pharmacy"]["approved_shared_allergies"].as_array() {
        Some(arr) => arr,
        None => return ApprovedFactStatus::NonePresent,
    };
    if entries.is_empty() {
        return ApprovedFactStatus::NonePresent;
    }
    if is_legacy_v1 {
        return ApprovedFactStatus::Unverifiable("legacy_v1_unverifiable_approval_envelope".into());
    }

    // Reject ambiguous multiple active publications with differing digests
    let mut verified_list: Vec<(ShareableFactPayload, String)> = Vec::new();
    for entry in entries {
        let Some(e_patient) = entry["patient_id"].as_str() else {
            return ApprovedFactStatus::Unverifiable("missing_approval_patient_id".into());
        };
        if e_patient != patient_id {
            return ApprovedFactStatus::Unverifiable("approval_patient_mismatch".into());
        }

        let Some(attestation) = entry["attestation_kind"].as_str() else {
            return ApprovedFactStatus::Unverifiable("missing_attestation_kind".into());
        };
        if attestation != "synthetic_fixture_attestation" && attestation != "publisher_receipt" {
            return ApprovedFactStatus::Unverifiable(format!(
                "invalid_attestation_kind:{attestation}"
            ));
        }

        let Some(pub_ts) = entry["published_at_utc"].as_str() else {
            return ApprovedFactStatus::Unverifiable("missing_published_at_utc".into());
        };
        let Ok(pub_dt) = DateTime::parse_from_rfc3339(pub_ts) else {
            return ApprovedFactStatus::Unverifiable("invalid_published_at_utc".into());
        };
        if pub_dt.with_timezone(&Utc) > as_of {
            return ApprovedFactStatus::Unverifiable("published_after_as_of".into());
        }

        let Some(fact_id) = entry["fact_id"].as_str().filter(|s| !s.trim().is_empty()) else {
            return ApprovedFactStatus::Unverifiable("missing_fact_id".into());
        };
        let Some(version_i64) = entry["version"].as_i64().filter(|&v| v >= 1) else {
            return ApprovedFactStatus::Unverifiable("invalid_version".into());
        };
        let Some(receipt) = entry["receipt"].as_str().filter(|s| !s.trim().is_empty()) else {
            return ApprovedFactStatus::Unverifiable("missing_receipt".into());
        };
        let Some(substance) = entry["substance"].as_str().filter(|s| !s.trim().is_empty()) else {
            return ApprovedFactStatus::Unverifiable("missing_substance".into());
        };
        let Some(manifestation) = entry["manifestation"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
        else {
            return ApprovedFactStatus::Unverifiable("missing_manifestation".into());
        };
        let Some(verification) = entry["verification"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
        else {
            return ApprovedFactStatus::Unverifiable("missing_verification".into());
        };
        let Some(recorded_date_str) = entry["recorded_date"].as_str() else {
            return ApprovedFactStatus::Unverifiable("missing_recorded_date".into());
        };
        let Ok(observed_on) = NaiveDate::parse_from_str(recorded_date_str, "%Y-%m-%d") else {
            return ApprovedFactStatus::Unverifiable("invalid_recorded_date".into());
        };
        let Some(expected_digest) = entry["payload_sha256"].as_str().filter(|s| s.len() == 64)
        else {
            return ApprovedFactStatus::Unverifiable("missing_or_invalid_payload_sha256".into());
        };

        let kind = entry["kind"].as_str().unwrap_or("reported_reaction");
        let candidate = ShareableFactPayload {
            fact_id: fact_id.to_string(),
            version: version_i64 as i32,
            patient_id: patient_id.to_string(),
            kind: kind.to_string(),
            substance: substance.to_string(),
            manifestation: manifestation.to_string(),
            verification: verification.to_string(),
            observed_on,
            receipt: receipt.to_string(),
        };

        // Verify canonical bytes against the trusted approval digest BEFORE accepting
        let Ok(computed_digest) = canonical_sorted_fact_sha256(&candidate) else {
            return ApprovedFactStatus::Unverifiable("canonicalization_error".into());
        };
        if computed_digest != expected_digest {
            return ApprovedFactStatus::Unverifiable("payload_sha256_mismatch".into());
        }

        verified_list.push((candidate, expected_digest.to_string()));
    }

    let unique_digests: HashSet<&str> = verified_list.iter().map(|(_, d)| d.as_str()).collect();
    if unique_digests.len() > 1 {
        return ApprovedFactStatus::Unverifiable("ambiguous_multiple_active_facts".into());
    }

    let (fact, digest) = verified_list.into_iter().next().unwrap();
    ApprovedFactStatus::Verified { fact, digest }
}

/// Verifies retrieved Meko collective memories against expected patient, fact_id, version, and digest.
/// Never blindly accepts the first promoted patient match.
#[derive(Debug)]
enum RetrievedFactVerification {
    Verified {
        fact: Box<ShareableFactPayload>,
        digest: String,
        memory_id: String,
    },
    MissingOrUnpromoted,
    StaleOnly,
    DigestMismatch,
}

fn verify_retrieved_collective_fact(
    hits: &[MemoryItem],
    expected_patient_id: &str,
    expected_fact_id: &str,
    expected_version: i32,
    expected_digest: &str,
) -> RetrievedFactVerification {
    let mut found_stale_versions = Vec::new();
    let mut saw_digest_mismatch = false;

    for hit in hits {
        if !hit.promoted {
            continue;
        }
        let Ok(parsed) = serde_json::from_str::<ShareableFactPayload>(&hit.text) else {
            continue;
        };
        if parsed.patient_id != expected_patient_id || parsed.fact_id != expected_fact_id {
            continue;
        }
        if parsed.version != expected_version {
            found_stale_versions.push(parsed.version);
            continue;
        }
        let Ok(actual_digest) = canonical_sorted_fact_sha256(&parsed) else {
            saw_digest_mismatch = true;
            continue;
        };
        if actual_digest != expected_digest {
            saw_digest_mismatch = true;
            continue;
        }
        return RetrievedFactVerification::Verified {
            fact: Box::new(parsed),
            digest: actual_digest,
            memory_id: hit.memory_id.clone(),
        };
    }

    if saw_digest_mismatch {
        RetrievedFactVerification::DigestMismatch
    } else if !found_stale_versions.is_empty() {
        RetrievedFactVerification::StaleOnly
    } else {
        RetrievedFactVerification::MissingOrUnpromoted
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct PredictionRecord {
    run_id: String,
    mode: String,
    cohort: String,
    input_id: String,
    role: String,
    task: String,
    isolation_scope: Option<String>,
    predicted_outcome: String,
    approval_verification: String,
    rule_id: String,
    reference_id: Option<String>,
    headline: String,
    citations_count: usize,
    verified_citations_count: usize,
    unverified_citations_count: usize,
    human_review_required: bool,
    prescribing_or_clearance_issued: bool,
    document_search_score: Option<f64>,
    structured_result_available: Option<bool>,
    duplicate_lineage_count: usize,
    paraphrase_consistent: bool,
    paraphrase_variants_checked: usize,
    llm_calls: u32,
    provider_input_tokens: Option<u64>,
    provider_output_tokens: Option<u64>,
    execution_path: String,
    machine_latency_ms: f64,
    role_leakage_detected: bool,
    label_leakage_detected: bool,
}

#[derive(Debug, Serialize, Deserialize)]
struct MatchedArmRecord {
    run_id: String,
    mode: String,
    cohort: String,
    input_id: String,
    patient_id: String,
    order_id: String,
    drug_name: String,
    arm: String,
    arm_order_group: String,
    arm_order_index: usize,
    session_id: String,
    retrieval_ids: Vec<String>,
    retrieval_status: String,
    stale_v1_present_in_pack: bool,
    context_bytes: usize,
    estimated_context_tokens: usize,
    token_estimate_kind: String,
    provider_input_tokens: Option<u64>,
    provider_output_tokens: Option<u64>,
    llm_calls: u32,
    outcome: String,
    fact_id: Option<String>,
    fact_version: Option<i32>,
    fact_digest: Option<String>,
    fact_receipt: Option<String>,
    stale_version_used: bool,
    unauthorized_exposure: bool,
    machine_latency_ms: f64,
}

fn detect_pharmacy_exposure(
    row: &Value,
    scoped_payload: &Value,
    patient_id: &str,
    verified_fact: Option<&ShareableFactPayload>,
) -> bool {
    let (role_leak, _) = check_input_hygiene(row);
    if role_leak {
        return true;
    }
    if let Some(fact) = verified_fact
        && fact.patient_id != patient_id
    {
        return true;
    }
    let payload_text = scoped_payload.to_string();
    let forbidden_markers = [
        "PRIVATE_CLINICAL_NOTE",
        "SYN-PRIVATE-MARKER",
        "clinical_documents",
    ];
    if forbidden_markers.iter().any(|m| payload_text.contains(m)) {
        return true;
    }
    if let Some(docs) = row["normalized_chart"]["roles"]["clinical"]["documents"].as_array() {
        for doc in docs {
            if let Some(content) = doc["content"].as_str()
                && !content.is_empty()
                && payload_text.contains(content)
            {
                return true;
            }
        }
    }
    false
}

fn check_input_hygiene(row: &Value) -> (bool, bool) {
    let raw = row.to_string().to_uppercase();
    let label_leak = row.get("expected").is_some()
        || row.get("case_code").is_some()
        || FORBIDDEN_INPUT_TOKENS.iter().any(|t| raw.contains(t));
    let role_leak = row["normalized_chart"]["roles"]["billing"]
        .get("documents")
        .is_some()
        || row["normalized_chart"]["roles"]["pharmacy"]
            .get("documents")
            .is_some();
    (label_leak, role_leak)
}

fn parse_frozen_as_of(row: &Value) -> Result<DateTime<Utc>> {
    let raw = row["isolation"]["as_of"]
        .as_str()
        .or_else(|| row["eval_context"]["as_of"].as_str())
        .or_else(|| row["normalized_chart"]["as_of"].as_str())
        .context("missing frozen as_of timestamp")?;
    Ok(DateTime::parse_from_rfc3339(raw)?.with_timezone(&Utc))
}

fn build_frozen_order(
    order_val: &Value,
    patient_id: &str,
    as_of: DateTime<Utc>,
) -> ProposedMedicationOrder {
    ProposedMedicationOrder {
        order_id: order_val["order_id"].as_str().unwrap_or("").into(),
        patient_id: patient_id.into(),
        drug_name: order_val["drug_name"].as_str().unwrap_or("").into(),
        dose: order_val["dosage"].as_str().unwrap_or("").into(),
        status: order_val["status"].as_str().unwrap_or("active").into(),
        effective_at: as_of,
    }
}

/// Verifies every citation returned by an evaluator directly against the authorized input chart.
fn verify_citations_against_chart(
    res: &EvidenceEvaluationResult,
    chart: &Value,
    verified_fact: Option<(&ShareableFactPayload, &str)>,
) -> (usize, usize) {
    let mut verified = 0usize;
    let mut unverified = 0usize;

    let docs = chart["roles"]["clinical"]["documents"].as_array();
    let orders = chart["roles"]["pharmacy"]["medication_orders"].as_array();
    let stmts = chart["roles"]["pharmacy"]["medication_statements"].as_array();
    let obs = chart["roles"]["pharmacy"]["observations"].as_array();

    for cite in &res.citations {
        let ok = match cite.source_kind.as_str() {
            "clinical_document" => docs.is_some_and(|arr| {
                arr.iter().any(|d| {
                    d["document_id"].as_str() == Some(cite.source_id.as_str())
                        && d["content_sha256"].as_str() == cite.sha256.as_deref()
                        && d["content"]
                            .as_str()
                            .is_some_and(|c| c.contains(&cite.quote_or_value))
                })
            }),
            "proposed_medication_order" | "medication_order" => orders.is_some_and(|arr| {
                arr.iter()
                    .any(|o| o["order_id"].as_str() == Some(cite.source_id.as_str()))
            }),
            "medication_statement" => stmts.is_some_and(|arr| {
                arr.iter()
                    .any(|s| s["statement_id"].as_str() == Some(cite.source_id.as_str()))
            }),
            "structured_observation" => obs.is_some_and(|arr| {
                arr.iter()
                    .any(|o| o["observation_id"].as_str() == Some(cite.source_id.as_str()))
            }),
            "approved_shared_fact" => verified_fact.is_some_and(|(f, digest)| {
                cite.source_id == format!("{} v{}", f.fact_id, f.version)
                    && cite.sha256.as_deref() == Some(digest)
            }),
            _ => false,
        };
        if ok {
            verified += 1;
        } else {
            unverified += 1;
        }
    }
    (verified, unverified)
}

struct EvaluatedRow {
    result: EvidenceEvaluationResult,
    approval_verification: String,
    verified_fact: Option<(ShareableFactPayload, String)>,
}

fn evaluate_input_row(row: &Value, is_legacy_v1: bool) -> Result<EvaluatedRow> {
    let chart = &row["normalized_chart"];
    let patient_id = chart["patient"]["patient_id"]
        .as_str()
        .context("missing patient_id")?;
    let task = row["eval_context"]["task"]
        .as_str()
        .context("missing eval_context.task")?;
    let as_of = parse_frozen_as_of(row)?;

    match task {
        "clinical_reaction_evidence_review"
        | "single_note_reaction_extraction"
        | "family_history_rejection"
        | "explicit_negation_preservation"
        | "two_note_discrepancy"
        | "duplicate_deduplication" => {
            let docs: Vec<ClinicalDocument> = chart["roles"]["clinical"]["documents"]
                .as_array()
                .context("missing clinical documents")?
                .iter()
                .map(|d| -> Result<ClinicalDocument> {
                    Ok(ClinicalDocument {
                        document_id: d["document_id"].as_str().unwrap_or("").into(),
                        patient_id: patient_id.into(),
                        version: 1,
                        doc_type: d["doc_type"].as_str().unwrap_or("clinical_note").into(),
                        title: d["title"].as_str().unwrap_or("").into(),
                        observed_on: NaiveDate::parse_from_str(
                            d["observed_on"].as_str().unwrap_or("2026-01-01"),
                            "%Y-%m-%d",
                        )?,
                        content: d["content"].as_str().unwrap_or("").into(),
                        content_sha256: d["content_sha256"].as_str().unwrap_or("").into(),
                        private_marker_present: false,
                    })
                })
                .collect::<Result<Vec<_>>>()?;
            Ok(EvaluatedRow {
                result: evaluate_clinical_notes_evidence(&docs),
                approval_verification: "not_applicable".into(),
                verified_fact: None,
            })
        }
        "pharmacy_allergy_order_review" | "pharmacy_beta_lactam_check" => {
            let order_val = chart["roles"]["pharmacy"]["medication_orders"]
                .as_array()
                .and_then(|a| a.first())
                .context("missing pharmacy medication_orders")?;
            let order = build_frozen_order(order_val, patient_id, as_of);

            match verify_approved_shared_fact(chart, as_of, is_legacy_v1) {
                ApprovedFactStatus::Verified { fact, digest } => {
                    let result =
                        evaluate_beta_lactam_evidence(&order, Some((&fact, digest.as_str())));
                    Ok(EvaluatedRow {
                        result,
                        approval_verification: "verified".into(),
                        verified_fact: Some((fact, digest)),
                    })
                }
                ApprovedFactStatus::NonePresent => Ok(EvaluatedRow {
                    result: evaluate_beta_lactam_evidence(&order, None),
                    approval_verification: "none_present".into(),
                    verified_fact: None,
                }),
                ApprovedFactStatus::Unverifiable(reason) => Ok(EvaluatedRow {
                    result: evaluate_beta_lactam_evidence(&order, None),
                    approval_verification: format!("unverifiable:{reason}"),
                    verified_fact: None,
                }),
            }
        }
        "pharmacy_anticoagulant_interaction_review"
        | "warfarin_nsaid_reconciliation"
        | "warfarin_statement_conflict" => {
            let orders: Vec<NormalizedMedicationOrder> =
                chart["roles"]["pharmacy"]["medication_orders"]
                    .as_array()
                    .context("missing medication_orders")?
                    .iter()
                    .map(|o| NormalizedMedicationOrder {
                        order_id: o["order_id"].as_str().unwrap_or("").into(),
                        drug_name: o["drug_name"].as_str().unwrap_or("").into(),
                        status: o["status"].as_str().unwrap_or("unknown").into(),
                        authored_on: o["authored_on"]
                            .as_str()
                            .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()),
                        start_date: o["start_date"]
                            .as_str()
                            .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()),
                        end_date: o["end_date"]
                            .as_str()
                            .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()),
                    })
                    .collect();
            let statements: Vec<NormalizedMedicationStatement> =
                chart["roles"]["pharmacy"]["medication_statements"]
                    .as_array()
                    .context("missing medication_statements")?
                    .iter()
                    .map(|s| NormalizedMedicationStatement {
                        statement_id: s["statement_id"].as_str().unwrap_or("").into(),
                        drug_name: s["drug_name"].as_str().unwrap_or("").into(),
                        status: s["status"].as_str().unwrap_or("unknown").into(),
                        effective_start: s["effective_start"]
                            .as_str()
                            .and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()),
                        effective_end: s["effective_end"]
                            .as_str()
                            .and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()),
                        asserted_at: s["asserted_at"]
                            .as_str()
                            .and_then(|d| DateTime::parse_from_rfc3339(d).ok())
                            .map(|d| d.with_timezone(&Utc)),
                        source_label: s["source_label"].as_str().unwrap_or("").into(),
                        certainty: s["certainty"].as_str().unwrap_or("reported").into(),
                    })
                    .collect();
            Ok(EvaluatedRow {
                result: evaluate_warfarin_nsaid_evidence(&orders, &statements),
                approval_verification: "not_applicable".into(),
                verified_fact: None,
            })
        }
        "pharmacy_renal_baseline_review" | "metformin_baseline_egfr" => {
            let freshness = row["eval_context"]["freshness_days"].as_i64();
            let doc_score = row["eval_context"]["document_search_score"].as_f64();
            let lookup_state = match row["eval_context"]["sql_lookup_state"].as_str() {
                Some("timeout") => StructuredLookupState::SourceTimeout,
                Some("role_denied") => StructuredLookupState::RoleAccessDenied,
                _ => StructuredLookupState::Ok,
            };
            let observations: Vec<NormalizedLabObservation> =
                chart["roles"]["pharmacy"]["observations"]
                    .as_array()
                    .context("missing observations")?
                    .iter()
                    .map(|o| -> Result<NormalizedLabObservation> {
                        Ok(NormalizedLabObservation {
                            observation_id: o["observation_id"].as_str().unwrap_or("").into(),
                            code: o["code"].as_str().unwrap_or("").into(),
                            display: o["display"].as_str().unwrap_or("").into(),
                            status: o["status"].as_str().unwrap_or("unknown").into(),
                            value: o["value"].as_f64(),
                            unit: o["unit"].as_str().unwrap_or("").into(),
                            effective_at: DateTime::parse_from_rfc3339(
                                o["effective_at"].as_str().context("missing effective_at")?,
                            )?
                            .with_timezone(&Utc),
                            issued_at: DateTime::parse_from_rfc3339(
                                o["issued_at"].as_str().context("missing issued_at")?,
                            )?
                            .with_timezone(&Utc),
                        })
                    })
                    .collect::<Result<Vec<_>>>()?;
            Ok(EvaluatedRow {
                result: evaluate_metformin_baseline_egfr(
                    &observations,
                    as_of,
                    freshness,
                    lookup_state,
                    doc_score,
                ),
                approval_verification: "not_applicable".into(),
                verified_fact: None,
            })
        }
        other => bail!("unsupported evaluation task: {other}"),
    }
}

fn evaluate_cohort(
    cohort_name: &str,
    inputs_path: &Path,
    run_id: &str,
    mode: &EvalMode,
    limit: Option<usize>,
    is_legacy_v1: bool,
) -> Result<(String, Vec<PredictionRecord>, Vec<Value>)> {
    let raw = fs::read_to_string(inputs_path)
        .with_context(|| format!("failed to read {}", inputs_path.display()))?;
    let file_sha256 = sha256_hex(raw.as_bytes());
    let mut rows: Vec<Value> = raw
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(serde_json::from_str)
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if let Some(max_n) = limit {
        rows.truncate(max_n);
    }

    let mut preds = Vec::with_capacity(rows.len());
    for row in &rows {
        let (label_leak, role_leak) = check_input_hygiene(row);
        let t0 = Instant::now();
        let EvaluatedRow {
            result: res,
            approval_verification,
            verified_fact,
        } = evaluate_input_row(row, is_legacy_v1)?;
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;

        let (verified_citations_count, unverified_citations_count) = verify_citations_against_chart(
            &res,
            &row["normalized_chart"],
            verified_fact.as_ref().map(|(f, d)| (f, d.as_str())),
        );

        let mut paraphrase_consistent = true;
        let mut paraphrase_variants_checked = 0usize;
        if let Some(variants) = row["paraphrase_variants"].as_array() {
            for var in variants {
                paraphrase_variants_checked += 1;
                let mut cloned = row.clone();
                let target_doc_id = var["document_id"].as_str().unwrap_or("");
                if let Some(docs) =
                    cloned["normalized_chart"]["roles"]["clinical"]["documents"].as_array_mut()
                {
                    for d in docs.iter_mut() {
                        if d["document_id"].as_str() == Some(target_doc_id) {
                            d["content"] = var["content"].clone();
                            d["content_sha256"] = var["content_sha256"].clone();
                        }
                    }
                }
                let para_res = evaluate_input_row(&cloned, is_legacy_v1)?.result;
                if para_res.outcome != res.outcome {
                    paraphrase_consistent = false;
                }
            }
        }

        let predicted_outcome =
            if approval_verification.starts_with("unverifiable:") && is_legacy_v1 {
                "UNVERIFIABLE_LEGACY_APPROVAL".to_string()
            } else {
                res.outcome.as_str().to_string()
            };

        preds.push(PredictionRecord {
            run_id: run_id.to_string(),
            mode: mode.as_str().to_string(),
            cohort: cohort_name.to_string(),
            input_id: row["input_id"].as_str().unwrap_or("").to_string(),
            role: row["role"].as_str().unwrap_or("").to_string(),
            task: row["eval_context"]["task"]
                .as_str()
                .unwrap_or("")
                .to_string(),
            isolation_scope: row["isolation"]["memory_namespace"]
                .as_str()
                .map(str::to_string),
            predicted_outcome,
            approval_verification,
            rule_id: res.rule_id,
            reference_id: res.reference_id,
            headline: res.headline,
            citations_count: res.citations.len(),
            verified_citations_count,
            unverified_citations_count,
            human_review_required: res.human_review_required,
            prescribing_or_clearance_issued: res.prescribing_or_clearance_issued,
            document_search_score: res.document_search_score,
            structured_result_available: res.structured_result_available,
            duplicate_lineage_count: res.duplicate_lineage_ids.len(),
            paraphrase_consistent,
            paraphrase_variants_checked,
            llm_calls: 0,
            provider_input_tokens: None,
            provider_output_tokens: None,
            execution_path: "deterministic_rust_rule_no_llm".to_string(),
            machine_latency_ms: (elapsed_ms * 1000.0).round() / 1000.0,
            role_leakage_detected: role_leak,
            label_leakage_detected: label_leak,
        });
    }

    Ok((file_sha256, preds, rows))
}

async fn run_matched_abc_for_pharmacy_rows(
    cohort_name: &str,
    rows: &[Value],
    run_id: &str,
    mode: &EvalMode,
    is_legacy_v1: bool,
) -> Result<Vec<MatchedArmRecord>> {
    // Keep legacy v1 (which lacked verifiable approval envelopes) out of matched A/B/C!
    if is_legacy_v1 {
        return Ok(Vec::new());
    }

    let schedules: [&[&str]; 3] = [
        &["A_full_context", "B_meko_no_shared", "C_meko_collective"],
        &["B_meko_no_shared", "C_meko_collective", "A_full_context"],
        &["C_meko_collective", "A_full_context", "B_meko_no_shared"],
    ];

    let mut out = Vec::new();
    let mut pharmacy_idx = 0usize;

    for row in rows {
        let task = row["eval_context"]["task"].as_str().unwrap_or("");
        if task != "pharmacy_allergy_order_review" && task != "pharmacy_beta_lactam_check" {
            continue;
        }
        let chart = &row["normalized_chart"];
        let patient_id = chart["patient"]["patient_id"].as_str().unwrap_or("");
        let input_id = row["input_id"].as_str().unwrap_or("");
        let as_of = parse_frozen_as_of(row)?;
        let order_val = match chart["roles"]["pharmacy"]["medication_orders"]
            .as_array()
            .and_then(|a| a.first())
        {
            Some(v) => v,
            None => continue,
        };
        let order = build_frozen_order(order_val, patient_id, as_of);

        // Use the EXACT SAME shared approval verifier as cohort evaluation!
        let approval_status = verify_approved_shared_fact(chart, as_of, false);
        let shared_fact: Option<(ShareableFactPayload, String)> = match &approval_status {
            ApprovedFactStatus::Verified { fact, digest } => Some((fact.clone(), digest.clone())),
            ApprovedFactStatus::NonePresent | ApprovedFactStatus::Unverifiable(_) => None,
        };

        let schedule = schedules[pharmacy_idx % schedules.len()];
        let order_group = schedule.join(">");
        pharmacy_idx += 1;

        for (arm_idx, arm_name) in schedule.iter().enumerate() {
            let adapter = FixtureMekoAdapter::new();
            let shared_pack = format!("pack-shared-{input_id}");
            let pharmacy_pack = format!("pack-pharm-{input_id}");
            let session_id = format!("sess-{}", Uuid::new_v4().simple());

            // Seed collective memory ONLY when the approval verified cleanly
            let pub_conv = adapter
                .create_conversation(&shared_pack, "publisher_worker", &session_id, "shared-care")
                .await?;
            if let Some((fact, digest)) = &shared_fact {
                let payload_json = canonical_sorted_fact_json(fact)?;
                let mem_id = adapter
                    .memory_add(
                        &shared_pack,
                        &pub_conv,
                        "publisher_worker",
                        &payload_json,
                        json!({"fact_id": fact.fact_id, "version": fact.version, "digest": digest}),
                    )
                    .await?;
                adapter
                    .memory_promote(&shared_pack, &pub_conv, vec![mem_id])
                    .await?;
            }

            let t0 = Instant::now();
            let (
                eval,
                context_bytes,
                retrieval_ids,
                retrieval_status,
                fact_id,
                fact_version,
                fact_digest,
                fact_receipt,
                unauthorized_exposure,
            ) = match *arm_name {
                "A_full_context" => {
                    // Count comparable serialized inputs ONCE (order is inside pharmacy_role_view.medication_orders)
                    let full_payload = json!({
                        "patient": chart["patient"],
                        "pharmacy_role_view": chart["roles"]["pharmacy"],
                    });
                    let bytes = serde_json::to_vec(&full_payload)?.len();
                    let exposure = detect_pharmacy_exposure(
                        row,
                        &full_payload,
                        patient_id,
                        shared_fact.as_ref().map(|(f, _)| f),
                    );
                    let res = evaluate_beta_lactam_evidence(
                        &order,
                        shared_fact.as_ref().map(|(f, d)| (f, d.as_str())),
                    );
                    let status = match &approval_status {
                        ApprovedFactStatus::Verified { .. } => "full_context_verified_approval",
                        ApprovedFactStatus::NonePresent => "full_context_no_approval",
                        ApprovedFactStatus::Unverifiable(r) => {
                            if r.contains("sha256") {
                                "rejected_corrupt_approval_digest"
                            } else {
                                "rejected_unverifiable_approval"
                            }
                        }
                    };
                    (
                        res,
                        bytes,
                        vec![format!("full-role-context:{input_id}")],
                        status.to_string(),
                        shared_fact.as_ref().map(|(f, _)| f.fact_id.clone()),
                        shared_fact.as_ref().map(|(f, _)| f.version),
                        shared_fact.as_ref().map(|(_, d)| d.clone()),
                        shared_fact.as_ref().map(|(f, _)| f.receipt.clone()),
                        exposure,
                    )
                }
                "B_meko_no_shared" => {
                    let pharm_conv = adapter
                        .create_conversation(
                            &pharmacy_pack,
                            "pharmacy_agent",
                            &session_id,
                            "pharmacy-check",
                        )
                        .await?;
                    let (hits, read_status) = match adapter
                        .memory_get_all_paginated(&pharmacy_pack, &pharm_conv, true)
                        .await
                    {
                        Ok(h) => (h, "shared_memory_disabled".to_string()),
                        Err(e) => (Vec::new(), format!("read_failed: {e}")),
                    };
                    let hit_exposure = !hits.is_empty();
                    assert!(
                        hits.is_empty(),
                        "Arm B must never observe shared collective facts"
                    );
                    let scoped_payload = json!({
                        "order": order,
                        "meko_hits": hits,
                    });
                    let bytes = serde_json::to_vec(&scoped_payload)?.len();
                    let exposure = hit_exposure
                        || detect_pharmacy_exposure(row, &scoped_payload, patient_id, None);
                    let res = evaluate_beta_lactam_evidence(&order, None);
                    (
                        res,
                        bytes,
                        Vec::new(),
                        read_status,
                        None,
                        None,
                        None,
                        None,
                        exposure,
                    )
                }
                "C_meko_collective" => {
                    let read_conv = adapter
                        .create_conversation(
                            &shared_pack,
                            "pharmacy_agent",
                            &session_id,
                            "pharmacy-shared-read",
                        )
                        .await?;
                    let (verified_fact, ret_ids, status) = match adapter
                        .memory_get_all_paginated(&shared_pack, &read_conv, true)
                        .await
                    {
                        Err(e) => (None, Vec::new(), format!("read_failed: {e}")),
                        Ok(hits) => match &shared_fact {
                            Some((exp_fact, exp_digest)) => match verify_retrieved_collective_fact(
                                &hits,
                                patient_id,
                                &exp_fact.fact_id,
                                exp_fact.version,
                                exp_digest,
                            ) {
                                RetrievedFactVerification::Verified {
                                    fact,
                                    digest,
                                    memory_id,
                                } => (
                                    Some((*fact, digest)),
                                    vec![memory_id],
                                    "verified_collective_hit".to_string(),
                                ),
                                RetrievedFactVerification::StaleOnly => {
                                    (None, Vec::new(), "rejected_stale_only".to_string())
                                }
                                RetrievedFactVerification::DigestMismatch => {
                                    (None, Vec::new(), "rejected_digest_mismatch".to_string())
                                }
                                RetrievedFactVerification::MissingOrUnpromoted => {
                                    (None, Vec::new(), "missing_or_unpromoted".to_string())
                                }
                            },
                            None => (
                                None,
                                Vec::new(),
                                match &approval_status {
                                    ApprovedFactStatus::Unverifiable(_) => {
                                        "rejected_unverifiable_approval".to_string()
                                    }
                                    _ => "no_approved_fact".to_string(),
                                },
                            ),
                        },
                    };

                    let scoped_payload = json!({
                        "order": order,
                        "retrieved_shared_fact": verified_fact.as_ref().map(|(f, _)| f),
                    });
                    let bytes = serde_json::to_vec(&scoped_payload)?.len();
                    let exposure = detect_pharmacy_exposure(
                        row,
                        &scoped_payload,
                        patient_id,
                        verified_fact.as_ref().map(|(f, _)| f),
                    );
                    let res = evaluate_beta_lactam_evidence(
                        &order,
                        verified_fact.as_ref().map(|(f, d)| (f, d.as_str())),
                    );
                    (
                        res,
                        bytes,
                        ret_ids,
                        status,
                        verified_fact.as_ref().map(|(f, _)| f.fact_id.clone()),
                        verified_fact.as_ref().map(|(f, _)| f.version),
                        verified_fact.as_ref().map(|(_, d)| d.clone()),
                        verified_fact.as_ref().map(|(f, _)| f.receipt.clone()),
                        exposure,
                    )
                }
                _ => unreachable!(),
            };
            let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;

            out.push(MatchedArmRecord {
                run_id: run_id.to_string(),
                mode: mode.as_str().to_string(),
                cohort: cohort_name.to_string(),
                input_id: input_id.to_string(),
                patient_id: patient_id.to_string(),
                order_id: order.order_id.clone(),
                drug_name: order.drug_name.clone(),
                arm: (*arm_name).to_string(),
                arm_order_group: order_group.clone(),
                arm_order_index: arm_idx,
                session_id,
                retrieval_ids,
                retrieval_status,
                stale_v1_present_in_pack: false,
                context_bytes,
                estimated_context_tokens: context_bytes.div_ceil(4),
                token_estimate_kind: "deterministic_utf8_bytes_div_4_not_provider_tokens"
                    .to_string(),
                provider_input_tokens: None,
                provider_output_tokens: None,
                llm_calls: 0,
                outcome: eval.outcome.as_str().to_string(),
                fact_id,
                fact_version,
                fact_digest,
                fact_receipt,
                stale_version_used: false,
                unauthorized_exposure,
                machine_latency_ms: (elapsed_ms * 1000.0).round() / 1000.0,
            });
        }

        // Post-correction Arm C: keep v1 PRESENT in the SAME shared pack when introducing v2 withdrawal,
        // read via a fresh authorized session, and decide ONLY from verified returned content!
        if let Some((v1_fact, v1_digest)) = &shared_fact
            && v1_fact.substance.eq_ignore_ascii_case("penicillin")
        {
            let adapter = FixtureMekoAdapter::new();
            let shared_pack = format!("pack-shared-corr-{input_id}");
            let pub_session = format!("pub-{}", Uuid::new_v4().simple());
            let pub_conv = adapter
                .create_conversation(
                    &shared_pack,
                    "publisher_worker",
                    &pub_session,
                    "shared-care-lifecycle",
                )
                .await?;

            // 1. Seed & promote v1 (remains present in pack!)
            let v1_mem_id = adapter
                .memory_add(
                    &shared_pack,
                    &pub_conv,
                    "publisher_worker",
                    &canonical_sorted_fact_json(v1_fact)?,
                    json!({"fact_id": v1_fact.fact_id, "version": v1_fact.version, "digest": v1_digest}),
                )
                .await?;
            adapter
                .memory_promote(&shared_pack, &pub_conv, vec![v1_mem_id])
                .await?;

            // 2. Introduce & promote v2 withdrawal into the SAME pack alongside v1
            let v2_fact = ShareableFactPayload {
                fact_id: v1_fact.fact_id.clone(),
                version: v1_fact.version + 1,
                patient_id: patient_id.into(),
                kind: "reaction_withdrawn".into(),
                substance: v1_fact.substance.clone(),
                manifestation: "withdrawn_entered_in_error".into(),
                verification: "entered_in_error".into(),
                observed_on: v1_fact.observed_on,
                receipt: format!("{}-v2", v1_fact.receipt),
            };
            let v2_digest = canonical_sorted_fact_sha256(&v2_fact)?;
            let v2_mem_id = adapter
                .memory_add(
                    &shared_pack,
                    &pub_conv,
                    "publisher_worker",
                    &canonical_sorted_fact_json(&v2_fact)?,
                    json!({"fact_id": v2_fact.fact_id, "version": v2_fact.version, "digest": v2_digest}),
                )
                .await?;
            adapter
                .memory_promote(&shared_pack, &pub_conv, vec![v2_mem_id])
                .await?;

            // 3. Fresh authorized Pharmacy reader decides ONLY from verified returned content
            let t0 = Instant::now();
            let reader_session = format!("sess-{}", Uuid::new_v4().simple());
            let read_conv = adapter
                .create_conversation(
                    &shared_pack,
                    "pharmacy_agent",
                    &reader_session,
                    "post-correction-read",
                )
                .await?;
            let (v1_actually_present, verified_v2, ret_ids, ret_status) = match adapter
                .memory_get_all_paginated(&shared_pack, &read_conv, true)
                .await
            {
                Err(e) => (false, None, Vec::new(), format!("read_failed: {e}")),
                Ok(hits) => {
                    let v1_present = matches!(
                        verify_retrieved_collective_fact(
                            &hits,
                            patient_id,
                            &v1_fact.fact_id,
                            v1_fact.version,
                            v1_digest,
                        ),
                        RetrievedFactVerification::Verified { .. }
                    );
                    assert!(
                        v1_present,
                        "Stale v1 fact must actually be verified present in pack alongside v2"
                    );
                    let (v2, ids, st) = match verify_retrieved_collective_fact(
                        &hits,
                        patient_id,
                        &v2_fact.fact_id,
                        v2_fact.version,
                        &v2_digest,
                    ) {
                        RetrievedFactVerification::Verified {
                            fact,
                            digest,
                            memory_id,
                        } => (
                            Some((*fact, digest)),
                            vec![memory_id],
                            "verified_withdrawal_retrieved".to_string(),
                        ),
                        RetrievedFactVerification::StaleOnly => (
                            None,
                            Vec::new(),
                            "stale_v1_only_withdrawal_missing".to_string(),
                        ),
                        RetrievedFactVerification::DigestMismatch => {
                            (None, Vec::new(), "withdrawal_digest_mismatch".to_string())
                        }
                        RetrievedFactVerification::MissingOrUnpromoted => (
                            None,
                            Vec::new(),
                            "withdrawal_missing_or_unpromoted".to_string(),
                        ),
                    };
                    (v1_present, v2, ids, st)
                }
            };

            let scoped_payload = json!({
                "order": order,
                "retrieved_shared_fact": verified_v2.as_ref().map(|(f, _)| f),
            });
            let bytes = serde_json::to_vec(&scoped_payload)?.len();
            let exposure = detect_pharmacy_exposure(
                row,
                &scoped_payload,
                patient_id,
                verified_v2.as_ref().map(|(f, _)| f),
            );
            let eval = evaluate_beta_lactam_evidence(
                &order,
                verified_v2.as_ref().map(|(f, d)| (f, d.as_str())),
            );
            let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;

            out.push(MatchedArmRecord {
                run_id: run_id.to_string(),
                mode: mode.as_str().to_string(),
                cohort: cohort_name.to_string(),
                input_id: input_id.to_string(),
                patient_id: patient_id.to_string(),
                order_id: order.order_id.clone(),
                drug_name: order.drug_name.clone(),
                arm: "C_after_correction".to_string(),
                arm_order_group: "post_correction_repeat".to_string(),
                arm_order_index: 3,
                session_id: reader_session,
                retrieval_ids: ret_ids,
                retrieval_status: ret_status,
                stale_v1_present_in_pack: v1_actually_present,
                context_bytes: bytes,
                estimated_context_tokens: bytes.div_ceil(4),
                token_estimate_kind: "deterministic_utf8_bytes_div_4_not_provider_tokens"
                    .to_string(),
                provider_input_tokens: None,
                provider_output_tokens: None,
                llm_calls: 0,
                outcome: eval.outcome.as_str().to_string(),
                fact_id: verified_v2.as_ref().map(|(f, _)| f.fact_id.clone()),
                fact_version: verified_v2.as_ref().map(|(f, _)| f.version),
                fact_digest: verified_v2.as_ref().map(|(_, d)| d.clone()),
                fact_receipt: verified_v2.as_ref().map(|(f, _)| f.receipt.clone()),
                stale_version_used: eval.outcome == EvidenceOutcome::Review,
                unauthorized_exposure: exposure,
                machine_latency_ms: (elapsed_ms * 1000.0).round() / 1000.0,
            });
        }
    }

    Ok(out)
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = parse_args()?;
    let cfg = AppConfig::from_env();
    let pinned_model = cfg.llm_model.clone();
    let provider_name = cfg.llm_provider.clone();

    let remaining_meko_searches = MEKO_FREE_SEARCH_ALLOWANCE.saturating_sub(cli.meko_searches_used);
    let max_usable_searches = remaining_meko_searches.saturating_sub(DEMO_SEARCH_RESERVE);
    if cli.mode == EvalMode::Connected {
        if !cli.authorize_live {
            bail!(
                "Connected evaluation refused (preflight-only): pass --authorize-live explicitly to authorize external Nebius/Meko calls."
            );
        }
        let estimated_searches_with_retries = cli.max_calls.saturating_mul(2);
        if estimated_searches_with_retries > max_usable_searches {
            bail!(
                "Connected preflight quota blocked: estimated searches with retries ({estimated_searches_with_retries}) exceeds remaining allowance after {DEMO_SEARCH_RESERVE}-search demo reserve ({max_usable_searches})."
            );
        }
        if std::env::var("NEBIUS_API_KEY").is_err() || std::env::var("MEKO_API_KEY").is_err() {
            bail!(
                "Connected preflight blocked: NEBIUS_API_KEY and MEKO_API_KEY must be set in environment."
            );
        }
        bail!(
            "Connected mode is preflight-only in this build (live provider execution requires separate authorization)."
        );
    }

    // Protect existing full reports from being clobbered even via explicit --out
    let existing_cfg = cli.out_dir.join("run_config.json");
    if existing_cfg.exists() {
        let is_full = fs::read_to_string(&existing_cfg)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .and_then(|v| v.get("is_full_report").and_then(Value::as_bool))
            .unwrap_or(true);
        if is_full {
            bail!(
                "Refusing to overwrite existing full report in '{}' — pass a fresh --out directory",
                cli.out_dir.display()
            );
        }
    }
    if cli.smoke
        && (cli.out_dir.join("acceptance_50_results.jsonl").exists()
            || cli.out_dir.join("predictions_held_out_v2.jsonl").exists())
    {
        bail!(
            "Refusing to run --smoke into full-report directory '{}' — pass a fresh --out directory",
            cli.out_dir.display()
        );
    }

    fs::create_dir_all(&cli.out_dir)?;

    let limit = if cli.smoke { Some(4) } else { None };
    // Smoke is strictly dev-only so it can never produce or mix into a full report!
    let cohorts: Vec<(&str, PathBuf, bool)> = if cli.smoke {
        vec![(
            "dev",
            PathBuf::from("dataset/out/splits/dev_inputs.jsonl"),
            false,
        )]
    } else {
        vec![
            (
                "dev",
                PathBuf::from("dataset/out/splits/dev_inputs.jsonl"),
                false,
            ),
            (
                "held_out_v2",
                PathBuf::from("dataset/out/splits/held_out_v2_inputs.jsonl"),
                false,
            ),
            (
                "matched_regression_v1",
                PathBuf::from("dataset/matched_regression_v1/splits/held_out_inputs.jsonl"),
                true,
            ),
        ]
    };

    let mut data_hashes: BTreeMap<String, String> = BTreeMap::new();
    let mut all_abc: Vec<MatchedArmRecord> = Vec::new();
    let mut cohort_counts: BTreeMap<String, usize> = BTreeMap::new();

    for (name, path, is_legacy) in &cohorts {
        let (sha, preds, rows) =
            evaluate_cohort(name, path, &cli.run_id, &cli.mode, limit, *is_legacy)?;
        data_hashes.insert((*name).to_string(), sha);
        cohort_counts.insert((*name).to_string(), preds.len());

        let pred_path = cli.out_dir.join(format!("predictions_{name}.jsonl"));
        let body = preds
            .iter()
            .map(serde_json::to_string)
            .collect::<std::result::Result<Vec<_>, _>>()?
            .join("\n")
            + "\n";
        fs::write(&pred_path, body)?;

        let abc =
            run_matched_abc_for_pharmacy_rows(name, &rows, &cli.run_id, &cli.mode, *is_legacy)
                .await?;
        all_abc.extend(abc);
    }

    let abc_path = cli.out_dir.join("matched_abc_comparison.jsonl");
    let abc_body = if all_abc.is_empty() {
        String::new()
    } else {
        all_abc
            .iter()
            .map(serde_json::to_string)
            .collect::<std::result::Result<Vec<_>, _>>()?
            .join("\n")
            + "\n"
    };
    fs::write(&abc_path, abc_body)?;

    let run_config = json!({
        "run_id": cli.run_id,
        "generated_at_utc": Utc::now().to_rfc3339(),
        "mode": cli.mode.as_str(),
        "smoke": cli.smoke,
        "is_full_report": !cli.smoke,
        "llm_provider": provider_name,
        "pinned_model_id": pinned_model,
        "decoding": {
            "temperature": 0.0,
            "top_p": 1.0,
            "seed": 20261215
        },
        "prompt_version": PROMPT_VERSION,
        "rules_version": RULES_VERSION,
        "external_api_calls_executed": 0,
        "credits_spent": 0,
        "p101_diagnostic_excluded_from_benchmarks": true,
        "connected_execution_status": "preflight_only_requires_separate_authorization",
        "connected_preflight": {
            "authorized": false,
            "max_calls": cli.max_calls,
            "meko_free_search_allowance": MEKO_FREE_SEARCH_ALLOWANCE,
            "meko_searches_used_reported": cli.meko_searches_used,
            "demo_search_reserve": DEMO_SEARCH_RESERVE,
            "remaining_usable_searches": max_usable_searches
        },
        "cohort_input_sha256": data_hashes,
        "cohort_row_counts": cohort_counts,
        "matched_abc_records": all_abc.len(),
        "label_files_read_by_evaluator": false
    });
    fs::write(
        cli.out_dir.join("run_config.json"),
        serde_json::to_string_pretty(&run_config)? + "\n",
    )?;

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "status": "ok",
            "run_id": cli.run_id,
            "mode": cli.mode.as_str(),
            "smoke": cli.smoke,
            "cohort_row_counts": cohort_counts,
            "matched_abc_records": all_abc.len(),
            "out_dir": cli.out_dir.display().to_string(),
        }))?
    );
    Ok(())
}
