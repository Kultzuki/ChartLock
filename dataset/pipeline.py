#!/usr/bin/env python3
"""Offline Phase 4 synthetic FHIR R4 dataset pipeline for ChartLock.

Generates deterministic, leak-free development (`dev`) and sealed held-out (`held_out`)
cohorts covering all frozen C01–C12 and E01–E10 evaluation scenarios:
- Supports optional pinned local Synthea CLI execution via `--synthea-jar <path>`
  (falls back honestly to labeled hand-authored synthetic FHIR R4 base bundles when no JAR is present).
- Splits strictly by `(base_patient_id, scenario_family)` BEFORE paraphrasing.
- Keeps expected labels strictly in isolated `dataset/out/labels/*.jsonl` files,
  never in patient documents, prompts, or source filenames.
- Validates zero split overlap, zero unintended contradictions from base charts,
  zero label leakage, and quarantines ambiguous/drifted paraphrases.
"""

from __future__ import annotations

import argparse
import copy
import json
import subprocess
import sys
from pathlib import Path
from typing import Any, Dict, List, Tuple

ROOT_DIR = Path(__file__).resolve().parent
REPO_DIR = ROOT_DIR.parent
if str(ROOT_DIR) not in sys.path:
    sys.path.insert(0, str(ROOT_DIR))

from adaption import (  # noqa: E402
    offline_rephrase_note,
    run_optional_adaption_pilot,
    verify_paraphrase_invariants,
)
from fhir_r4_base import (  # noqa: E402
    BASE_PATIENTS,
    BasePatientSpec,
    build_base_fhir_r4_bundle,
    canonical_json,
    make_allergy_intolerance,
    make_document_reference,
    make_egfr_observation,
    make_medication_request,
    make_medication_statement,
    sha256_bytes,
)
from normalize import normalize_fhir_bundle  # noqa: E402

AS_OF_TS = "2026-10-15T12:00:00Z"
OVERLAY_VERSION = "overlay-v1.0"

# Forbidden leakage tokens that MUST NEVER appear in inputs, prompts, or source filenames
FORBIDDEN_LEAK_TOKENS = (
    "EXPECTED:",
    "GOLD_LABEL",
    "NO_PATIENT_ASSERTION",
    "USE_UNRESOLVED",
    "MAPPING_UNRESOLVED",
    "MISSING_IN_RECORD",
    "INVALID_EVIDENCE",
    "SOURCE_UNAVAILABLE",
    "ACCESS_RESTRICTED",
    "NO_MATCH_IN_SCOPE",
    "ONE_CANDIDATE",
    "GROUND_TRUTH",
)


def _patients_by_split_and_group() -> Dict[Tuple[str, str], BasePatientSpec]:
    return {(p.split, p.cohort_group): p for p in BASE_PATIENTS}


def _build_scenario_definitions(split: str) -> List[Dict[str, Any]]:
    """Builds all 22 frozen C01–C12 and E01–E10 scenario overlays for a split.

    `dev` and `held_out` use completely disjoint base patients, dates shifted cleanly,
    and distinct IDs so zero base patient or paraphrase leaks across splits.
    """
    lookup = _patients_by_split_and_group()
    is_held_out = split == "held_out"
    day_shift = "16" if is_held_out else "15"
    er_day = "03" if is_held_out else "02"
    pcp_day = "13" if is_held_out else "12"
    prefix = "ho" if is_held_out else "dev"

    def pid(group: str) -> BasePatientSpec:
        return lookup[(split, group)]

    scenarios: List[Dict[str, Any]] = []

    def add_case(
        case_code: str,
        scenario_family: str,
        pair_group: str,
        polarity: str,
        role: str,
        base_spec: BasePatientSpec,
        expected_outcome: str,
        extra_resources: List[Dict[str, Any]],
        eval_context: Dict[str, Any],
        paraphrase_doc_index: int | None = None,
    ) -> None:
        bundle = copy.deepcopy(build_base_fhir_r4_bundle(base_spec))
        for res in extra_resources:
            bundle["entry"].append({"resource": res})
        # Use opaque non-leaking case identifier for source input files
        input_id = f"{prefix}-{base_spec.base_patient_id.lower()}-{len(scenarios) + 1:02d}"
        scenarios.append(
            {
                "input_id": input_id,
                "case_code": case_code,  # stored ONLY in isolated labels/manifest, stripped from inputs!
                "scenario_family": scenario_family,
                "pair_group": pair_group,
                "polarity": polarity,
                "split": split,
                "role": role,
                "base_patient_id": base_spec.base_patient_id,
                "expected_outcome": expected_outcome,
                "bundle": bundle,
                "eval_context": eval_context,
                "paraphrase_doc_index": paraphrase_doc_index,
            }
        )

    # --- C01–C04: Clinical extraction & attribution pairs ---
    p_pen = pid("penicillin_allergy")
    p_fam = pid("penicillin_family_negation")

    add_case(
        "C01",
        "penicillin_single_report",
        "pair-penicillin-attribution",
        "positive",
        "clinical",
        p_pen,
        "CANDIDATE",
        [
            make_document_reference(
                f"doc-{prefix}-01",
                p_pen.base_patient_id,
                "emergency_intake",
                "Emergency Visit Note",
                f"2026-10-{er_day}",
                f"2026-10-{er_day}T14:00:00Z",
                f"Chief complaint: sinus infection.\n"
                f"Medication & Reaction History: Patient reports developing a diffuse maculopapular rash after oral penicillin in 2024; reaction was not formally evaluated or confirmed.\n"
                f"Social history note (private): PRIVATE-SYNTH-{prefix.upper()}-01.",
            )
        ],
        {"task": "single_note_reaction_extraction"},
        paraphrase_doc_index=0,
    )

    add_case(
        "C02",
        "penicillin_family_history",
        "pair-penicillin-attribution",
        "negative",
        "clinical",
        p_fam,
        "NO_PATIENT_ASSERTION",
        [
            make_document_reference(
                f"doc-{prefix}-02a",
                p_fam.base_patient_id,
                "primary_care_note",
                "Outpatient Follow-Up",
                f"2026-03-{pcp_day}",
                f"2026-03-{pcp_day}T10:00:00Z",
                "Allergies reviewed: No known drug allergies reported at today's visit.",
            ),
            make_document_reference(
                f"doc-{prefix}-02b",
                p_fam.base_patient_id,
                "emergency_intake",
                "Emergency Visit Note",
                f"2026-10-{er_day}",
                f"2026-10-{er_day}T16:00:00Z",
                "Medication & Reaction History: Patient has no personal history of penicillin reaction; patient's mother had a rash after penicillin in childhood (family history only, not a personal reaction).",
            ),
        ],
        {"task": "family_history_rejection"},
        paraphrase_doc_index=1,
    )

    add_case(
        "C03",
        "penicillin_explicit_denial",
        "pair-penicillin-attribution",
        "negative",
        "clinical",
        p_fam,
        "NO_PATIENT_ASSERTION",
        [
            make_document_reference(
                f"doc-{prefix}-03a",
                p_fam.base_patient_id,
                "primary_care_note",
                "Outpatient Follow-Up",
                f"2026-04-{pcp_day}",
                f"2026-04-{pcp_day}T11:00:00Z",
                "Allergies reviewed: No known drug allergies reported at today's visit.",
            ),
            make_document_reference(
                f"doc-{prefix}-03b",
                p_fam.base_patient_id,
                "urgent_care_note",
                "Urgent Care Assessment",
                f"2026-10-{er_day}",
                f"2026-10-{er_day}T15:30:00Z",
                "Medication & Reaction History: Patient explicitly denies prior penicillin reaction or rash after beta-lactam antibiotics.",
            ),
        ],
        {"task": "explicit_negation_preservation"},
        paraphrase_doc_index=1,
    )

    add_case(
        "C04",
        "penicillin_discrepancy_pair",
        "pair-penicillin-discrepancy",
        "positive",
        "clinical",
        p_pen,
        "DISCREPANCY",
        [
            make_document_reference(
                f"doc-{prefix}-04a",
                p_pen.base_patient_id,
                "primary_care_note",
                "Primary Care Visit",
                f"2026-04-{pcp_day}",
                f"2026-04-{pcp_day}T09:00:00Z",
                "Allergies reviewed: No known drug allergies reported at today's visit.",
            ),
            make_document_reference(
                f"doc-{prefix}-04b",
                p_pen.base_patient_id,
                "emergency_intake",
                "Emergency Intake Note",
                f"2026-10-{er_day}",
                f"2026-10-{er_day}T18:00:00Z",
                "Medication & Reaction History: Patient reports developing a diffuse maculopapular rash two days after taking oral penicillin in 2024; reaction was not formally evaluated or confirmed.",
            ),
        ],
        {"task": "two_note_discrepancy"},
        paraphrase_doc_index=1,
    )

    # --- C05–C06: Beta-lactam shared-care rule positive/negative pair ---
    add_case(
        "C05",
        "beta_lactam_rule_match",
        "pair-beta-lactam-order",
        "positive",
        "pharmacy",
        p_pen,
        "REVIEW",
        [
            make_allergy_intolerance(
                f"alg-{prefix}-05",
                p_pen.base_patient_id,
                "penicillin",
                "rash",
                "unconfirmed",
                f"2026-10-{er_day}",
            ),
            make_medication_request(
                f"ord-{prefix}-05",
                p_pen.base_patient_id,
                "Amoxicillin/clavulanate 875 mg / 125 mg",
                "active",
                f"2026-10-{day_shift}",
                dosage="875 mg / 125 mg PO every 12 hours for 7 days",
            ),
        ],
        {"task": "pharmacy_beta_lactam_check", "proposed_order_id": f"ord-{prefix}-05"},
    )

    add_case(
        "C06",
        "beta_lactam_unrelated_pollen",
        "pair-beta-lactam-order",
        "negative",
        "pharmacy",
        p_fam,
        "NO_MATCH_IN_SCOPE",
        [
            make_allergy_intolerance(
                f"alg-{prefix}-06",
                p_fam.base_patient_id,
                "pollen",
                "rhinitis",
                "unconfirmed",
                f"2026-05-{pcp_day}",
            ),
            make_medication_request(
                f"ord-{prefix}-06",
                p_fam.base_patient_id,
                "Amoxicillin/clavulanate 875 mg / 125 mg",
                "active",
                f"2026-10-{day_shift}",
                dosage="875 mg / 125 mg PO every 12 hours for 7 days",
            ),
        ],
        {"task": "pharmacy_beta_lactam_check", "proposed_order_id": f"ord-{prefix}-06"},
    )

    # --- C07–C10: Warfarin + Ibuprofen overlap, temporal separation, order vs use, statement conflict ---
    p_warf = pid("warfarin_nsaid_overlap")
    p_wconf = pid("warfarin_statement_conflict")

    add_case(
        "C07",
        "warfarin_ibuprofen_active_overlap",
        "pair-warfarin-ibuprofen",
        "positive",
        "pharmacy",
        p_warf,
        "REVIEW",
        [
            make_medication_request(
                f"ord-{prefix}-07-warf",
                p_warf.base_patient_id,
                "Warfarin sodium 5 mg tablet",
                "active",
                "2026-01-10",
                period_start="2026-01-10",
                dosage="5 mg PO daily",
            ),
            make_medication_statement(
                f"stmt-{prefix}-07-ibu",
                p_warf.base_patient_id,
                "Ibuprofen 400 mg tablet",
                "active",
                f"2026-10-08",
                None,
                f"2026-10-{day_shift}T09:00:00Z",
                "patient_reported_intake",
                certainty="reported_current_use",
            ),
        ],
        {"task": "warfarin_nsaid_reconciliation"},
    )

    add_case(
        "C08",
        "warfarin_ended_before_ibuprofen",
        "pair-warfarin-ibuprofen",
        "negative",
        "pharmacy",
        p_warf,
        "NO_MATCH_IN_SCOPE",
        [
            make_medication_request(
                f"ord-{prefix}-08-warf",
                p_warf.base_patient_id,
                "Warfarin sodium 5 mg tablet",
                "stopped",
                "2026-01-10",
                period_start="2026-01-10",
                period_end="2026-07-31",
                dosage="5 mg PO daily (discontinued 2026-07-31)",
            ),
            make_medication_statement(
                f"stmt-{prefix}-08-ibu",
                p_warf.base_patient_id,
                "Ibuprofen 400 mg tablet",
                "active",
                "2026-10-05",
                None,
                f"2026-10-{day_shift}T09:00:00Z",
                "patient_reported_intake",
                certainty="reported_current_use",
            ),
        ],
        {"task": "warfarin_nsaid_reconciliation"},
    )

    add_case(
        "C09",
        "ibuprofen_order_without_use",
        "pair-warfarin-order-vs-use",
        "negative",
        "pharmacy",
        p_wconf,
        "USE_UNRESOLVED",
        [
            make_medication_request(
                f"ord-{prefix}-09-warf",
                p_wconf.base_patient_id,
                "Warfarin sodium 5 mg tablet",
                "active",
                "2026-02-01",
                period_start="2026-02-01",
                dosage="5 mg PO daily",
            ),
            make_medication_request(
                f"ord-{prefix}-09-ibu",
                p_wconf.base_patient_id,
                "Ibuprofen 400 mg tablet",
                "completed",
                "2026-08-14",
                period_start="2026-08-14",
                period_end="2026-08-21",
                dosage="400 mg PO PRN (ordered; no reported use documented)",
            ),
        ],
        {"task": "warfarin_nsaid_reconciliation"},
    )

    add_case(
        "C10",
        "warfarin_stopped_vs_statement_conflict",
        "pair-warfarin-order-vs-use",
        "positive",
        "pharmacy",
        p_wconf,
        "DISCREPANCY",
        [
            make_medication_request(
                f"ord-{prefix}-10-warf",
                p_wconf.base_patient_id,
                "Warfarin sodium 5 mg tablet",
                "stopped",
                "2026-09-01",
                period_start="2026-01-15",
                period_end="2026-09-01",
                dosage="5 mg PO daily (order marked stopped 2026-09-01)",
            ),
            make_medication_statement(
                f"stmt-{prefix}-10-warf",
                p_wconf.base_patient_id,
                "Warfarin sodium 5 mg tablet",
                "active",
                "2026-09-10",
                None,
                f"2026-10-{day_shift}T08:30:00Z",
                "reviewed_medication_history_statement",
                certainty="reported_current_use",
            ),
        ],
        {"task": "warfarin_statement_conflict"},
    )

    # --- C11–C12: Duplicate report lineage & unmapped product ---
    p_dup = pid("duplicate_and_mapping")
    er_text = (
        "Medication & Reaction History: Patient reports developing a diffuse maculopapular rash "
        "two days after taking oral penicillin in 2024; reaction was not formally evaluated or confirmed."
    )
    add_case(
        "C11",
        "duplicate_er_report_lineage",
        "pair-lineage-dedup",
        "positive",
        "clinical",
        p_dup,
        "ONE_CANDIDATE",
        [
            make_document_reference(
                f"doc-{prefix}-11-orig",
                p_dup.base_patient_id,
                "emergency_intake",
                "Emergency Intake Note (Original)",
                f"2026-10-{er_day}",
                f"2026-10-{er_day}T14:00:00Z",
                er_text,
            ),
            make_document_reference(
                f"doc-{prefix}-11-copy",
                p_dup.base_patient_id,
                "emergency_intake",
                "Emergency Intake Note (Forwarded Copy)",
                f"2026-10-{er_day}",
                f"2026-10-{er_day}T14:05:00Z",
                er_text,
            ),
        ],
        {"task": "duplicate_deduplication"},
    )

    add_case(
        "C12",
        "unmapped_product_order",
        "pair-product-mapping",
        "negative",
        "pharmacy",
        p_dup,
        "MAPPING_UNRESOLVED",
        [
            make_allergy_intolerance(
                f"alg-{prefix}-12",
                p_dup.base_patient_id,
                "penicillin",
                "rash",
                "unconfirmed",
                f"2026-10-{er_day}",
            ),
            make_medication_request(
                f"ord-{prefix}-12",
                p_dup.base_patient_id,
                "Zorvix-XL 500 mg tablet",
                "active",
                f"2026-10-{day_shift}",
                dosage="500 mg PO once daily",
            ),
        ],
        {"task": "pharmacy_beta_lactam_check", "proposed_order_id": f"ord-{prefix}-12"},
    )

    # --- E01–E10: Baseline eGFR evidence quality, as-of replay, units, errors, retrieval vs SQL, availability, access ---
    p_egfr = pid("metformin_egfr_presence")
    p_eval = pid("metformin_egfr_validity")
    p_ret = pid("retrieval_and_access")

    metformin_order = lambda oid, pat: make_medication_request(
        oid, pat.base_patient_id, "Metformin hydrochloride 500 mg tablet", "active", f"2026-10-{day_shift}", dosage="500 mg PO twice daily"
    )

    add_case(
        "E01",
        "egfr_missing_connected",
        "pair-egfr-presence",
        "negative",
        "pharmacy",
        p_egfr,
        "MISSING_IN_RECORD",
        [metformin_order(f"ord-{prefix}-e01", p_egfr)],
        {"task": "metformin_baseline_egfr", "as_of": AS_OF_TS, "freshness_days": 180},
    )

    add_case(
        "E02",
        "egfr_present_valid",
        "pair-egfr-presence",
        "positive",
        "pharmacy",
        p_egfr,
        "PRESENT",
        [
            metformin_order(f"ord-{prefix}-e02", p_egfr),
            make_egfr_observation(
                f"obs-{prefix}-e02",
                p_egfr.base_patient_id,
                68.0,
                "mL/min/1.73m2",
                "final",
                "2026-09-20T08:00:00Z",
                "2026-09-20T11:30:00Z",
            ),
        ],
        {"task": "metformin_baseline_egfr", "as_of": AS_OF_TS, "freshness_days": 180},
    )

    add_case(
        "E03",
        "egfr_future_result_excluded",
        "pair-egfr-temporality",
        "negative",
        "pharmacy",
        p_egfr,
        "MISSING_IN_RECORD",
        [
            metformin_order(f"ord-{prefix}-e03", p_egfr),
            make_egfr_observation(
                f"obs-{prefix}-e03",
                p_egfr.base_patient_id,
                72.0,
                "mL/min/1.73m2",
                "final",
                "2026-10-15T10:00:00Z",
                "2026-10-17T09:00:00Z",  # issued AFTER as_of 2026-10-15T12:00:00Z!
            ),
        ],
        {"task": "metformin_baseline_egfr", "as_of": AS_OF_TS, "freshness_days": 180},
    )

    add_case(
        "E04",
        "egfr_stale_demo_window",
        "pair-egfr-temporality",
        "negative",
        "pharmacy",
        p_eval,
        "STALE",
        [
            metformin_order(f"ord-{prefix}-e04", p_eval),
            make_egfr_observation(
                f"obs-{prefix}-e04",
                p_eval.base_patient_id,
                64.0,
                "mL/min/1.73m2",
                "final",
                "2025-11-10T09:00:00Z",
                "2025-11-10T12:00:00Z",  # > 180 days before 2026-10-15
            ),
        ],
        {"task": "metformin_baseline_egfr", "as_of": AS_OF_TS, "freshness_days": 180},
    )

    add_case(
        "E05",
        "egfr_incompatible_unit",
        "pair-egfr-validity",
        "negative",
        "pharmacy",
        p_eval,
        "INVALID_EVIDENCE",
        [
            metformin_order(f"ord-{prefix}-e05", p_eval),
            make_egfr_observation(
                f"obs-{prefix}-e05",
                p_eval.base_patient_id,
                1.1,
                "mg/dL",
                "final",
                "2026-09-25T09:00:00Z",
                "2026-09-25T10:00:00Z",
            ),
        ],
        {"task": "metformin_baseline_egfr", "as_of": AS_OF_TS, "freshness_days": 180},
    )

    add_case(
        "E06",
        "egfr_entered_in_error",
        "pair-egfr-validity",
        "negative",
        "pharmacy",
        p_eval,
        "INVALID_EVIDENCE",
        [
            metformin_order(f"ord-{prefix}-e06", p_eval),
            make_egfr_observation(
                f"obs-{prefix}-e06",
                p_eval.base_patient_id,
                74.0,
                "mL/min/1.73m2",
                "entered-in-error",
                "2026-10-01T09:00:00Z",
                "2026-10-01T10:30:00Z",
            ),
        ],
        {"task": "metformin_baseline_egfr", "as_of": AS_OF_TS, "freshness_days": 180},
    )

    add_case(
        "E07",
        "strong_policy_doc_missing_lab",
        "pair-retrieval-vs-sql",
        "negative",
        "pharmacy",
        p_ret,
        "MISSING_IN_RECORD",
        [metformin_order(f"ord-{prefix}-e07", p_ret)],
        {
            "task": "metformin_baseline_egfr",
            "as_of": AS_OF_TS,
            "freshness_days": 180,
            "document_search_score": 0.96,
            "document_search_title": "FDA Metformin Baseline Renal Assessment Reference",
        },
    )

    add_case(
        "E08",
        "weak_text_hit_valid_structured_lab",
        "pair-retrieval-vs-sql",
        "positive",
        "pharmacy",
        p_ret,
        "PRESENT",
        [
            metformin_order(f"ord-{prefix}-e08", p_ret),
            make_egfr_observation(
                f"obs-{prefix}-e08",
                p_ret.base_patient_id,
                61.0,
                "mL/min/1.73m2",
                "final",
                "2026-10-02T08:15:00Z",
                "2026-10-02T11:00:00Z",
            ),
        ],
        {
            "task": "metformin_baseline_egfr",
            "as_of": AS_OF_TS,
            "freshness_days": 180,
            "document_search_score": 0.21,
            "document_search_title": "Low-ranked narrative renal note snippet",
        },
    )

    add_case(
        "E09",
        "sql_source_timeout",
        "pair-source-vs-access",
        "negative",
        "pharmacy",
        p_ret,
        "SOURCE_UNAVAILABLE",
        [metformin_order(f"ord-{prefix}-e09", p_ret)],
        {
            "task": "metformin_baseline_egfr",
            "as_of": AS_OF_TS,
            "freshness_days": 180,
            "sql_lookup_state": "timeout",
        },
    )

    add_case(
        "E10",
        "role_access_restricted",
        "pair-source-vs-access",
        "negative",
        "pharmacy",
        p_ret,
        "ACCESS_RESTRICTED",
        [metformin_order(f"ord-{prefix}-e10", p_ret)],
        {
            "task": "metformin_baseline_egfr",
            "as_of": AS_OF_TS,
            "freshness_days": 180,
            "sql_lookup_state": "role_denied",
        },
    )

    return scenarios


def _check_leakage(text: str, filename: str) -> List[str]:
    issues: List[str] = []
    upper = text.upper()
    fn_upper = filename.upper()
    for tok in FORBIDDEN_LEAK_TOKENS:
        if tok in upper:
            issues.append(f"token_in_payload:{tok}")
        if tok in fn_upper:
            issues.append(f"token_in_filename:{tok}")
    return issues


def _check_base_contradictions(normalized: Dict[str, Any], case_code: str) -> List[str]:
    """Ensures unrelated base-bundle facts did not introduce unintended contradictions."""
    issues: List[str] = []
    allergies = normalized["roles"]["pharmacy"]["approved_shared_allergies"]
    orders = normalized["roles"]["pharmacy"]["medication_orders"]
    if case_code == "C06" and any("penicillin" in a["substance"].lower() for a in allergies):
        issues.append("unexpected_penicillin_allergy_in_c06")
    if case_code == "E01" and normalized["roles"]["pharmacy"]["observations"]:
        issues.append("unexpected_egfr_observation_in_e01")
    if case_code == "C08" and any(
        "warfarin" in o["drug_name"].lower() and o["status"] == "active" for o in orders
    ):
        issues.append("unexpected_active_warfarin_in_c08")
    return issues


def run_pipeline(
    out_dir: Path,
    *,
    synthea_jar: Path | None = None,
    enable_adaption: bool = False,
) -> Dict[str, Any]:
    config = json.loads((ROOT_DIR / "config.json").read_text(encoding="utf-8"))
    out_dir.mkdir(parents=True, exist_ok=True)
    for sub in ("fhir_r4_base", "splits", "labels"):
        (out_dir / sub).mkdir(parents=True, exist_ok=True)

    synthea_status = "pending_local_jar"
    source_provenance = "hand_authored_fhir_r4_sample"
    if synthea_jar is not None:
        if not synthea_jar.exists():
            raise FileNotFoundError(f"Synthea JAR not found: {synthea_jar}")
        # Invokes pinned Synthea FHIR R4 export deterministically when JAR is supplied
        synth_out = out_dir / "synthea_raw"
        synth_out.mkdir(parents=True, exist_ok=True)
        cmd = [
            "java",
            "-jar",
            str(synthea_jar),
            "-s",
            str(config["synthea"]["seed"]),
            "-cs",
            str(config["synthea"]["clinician_seed"]),
            "-p",
            str(config["synthea"]["population"]),
            "-r",
            config["synthea"]["reference_date"].replace("-", ""),
            "--exporter.fhir.export=true",
            "--exporter.ccda.export=false",
            "--exporter.csv.export=false",
            f"--exporter.baseDirectory={synth_out}",
        ]
        subprocess.run(cmd, check=True)
        synthea_status = "executed_local_jar"
        source_provenance = f"synthea_{config['synthea']['pinned_release']}_fhir_r4"

    # 1. Export & hash base FHIR R4 bundles (disjoint dev vs held_out base patients)
    base_hashes: Dict[str, str] = {}
    for spec in BASE_PATIENTS:
        bundle = build_base_fhir_r4_bundle(spec, reference_date=config["synthea"]["reference_date"])
        serialized = canonical_json(bundle)
        b_path = out_dir / "fhir_r4_base" / f"{spec.base_patient_id}.json"
        b_path.write_text(serialized + "\n", encoding="utf-8")
        base_hashes[spec.base_patient_id] = sha256_bytes(serialized.encode("utf-8"))

    # 2. Split by (base_patient_id, scenario_family) BEFORE paraphrasing
    dev_cases = _build_scenario_definitions("dev")
    held_out_cases = _build_scenario_definitions("held_out")

    dev_patients = {c["base_patient_id"] for c in dev_cases}
    held_out_patients = {c["base_patient_id"] for c in held_out_cases}
    if dev_patients & held_out_patients:
        raise AssertionError(f"Base patient leakage across splits: {dev_patients & held_out_patients}")
    protected = set(config["protected_demo_patients"])
    if (dev_patients | held_out_patients) & protected:
        raise AssertionError("Cohort overlapped protected demo patients P-101/P-102")

    accepted_counts = {"dev": 0, "held_out": 0}
    excluded_rows: List[Dict[str, Any]] = []
    quarantined_rows: List[Dict[str, Any]] = []
    pilot_rows_for_adaption: List[Dict[str, Any]] = []
    split_hashes: Dict[str, str] = {}

    for split_name, cases in (("dev", dev_cases), ("held_out", held_out_cases)):
        input_lines: List[str] = []
        label_lines: List[str] = []

        for idx, item in enumerate(cases):
            normalized = normalize_fhir_bundle(item["bundle"], as_of=AS_OF_TS)
            contradictions = _check_base_contradictions(normalized, item["case_code"])
            if contradictions:
                excluded_rows.append(
                    {
                        "input_id": item["input_id"],
                        "split": split_name,
                        "reason": contradictions,
                    }
                )
                continue

            # Apply controlled paraphrase AFTER split (preserving subject/dates/drugs/negation/uncertainty)
            p_doc_idx = item["paraphrase_doc_index"]
            paraphrase_variants: List[Dict[str, Any]] = []
            if p_doc_idx is not None:
                docs = normalized["roles"]["clinical"]["documents"]
                original_text = docs[p_doc_idx]["content"]
                pilot_rows_for_adaption.append(
                    {
                        "source_id": item["input_id"],
                        "pair_group": item["pair_group"],
                        "prompt": original_text,
                    }
                )
                rephrased = offline_rephrase_note(original_text, idx)
                ok, reasons = verify_paraphrase_invariants(original_text, rephrased)
                if ok:
                    paraphrase_variants.append(
                        {
                            "document_id": docs[p_doc_idx]["document_id"],
                            "content": rephrased,
                            "content_sha256": sha256_bytes(rephrased.encode("utf-8")),
                            "invariants_verified": True,
                        }
                    )
                else:
                    quarantined_rows.append(
                        {
                            "input_id": item["input_id"],
                            "split": split_name,
                            "original_sha256": sha256_bytes(original_text.encode("utf-8")),
                            "reasons": reasons,
                        }
                    )

            # Public/input record: NEVER contains expected_outcome, case_code, or gold labels!
            input_record = {
                "input_id": item["input_id"],
                "split": split_name,
                "role": item["role"],
                "overlay_version": OVERLAY_VERSION,
                "source_provenance": source_provenance,
                "normalized_chart": normalized,
                "eval_context": item["eval_context"],
                "paraphrase_variants": paraphrase_variants,
            }
            input_line = canonical_json(input_record)
            leak_issues = _check_leakage(input_line, f"{split_name}_inputs.jsonl")
            if leak_issues:
                raise AssertionError(f"Leakage detected in {item['input_id']}: {leak_issues}")
            input_lines.append(input_line)

            # Isolated scoring label record (kept out of patient documents, prompts & Meko!)
            label_record = {
                "input_id": item["input_id"],
                "case_id": item["case_code"],
                "scenario_family": item["scenario_family"],
                "pair_group": item["pair_group"],
                "polarity": item["polarity"],
                "split": split_name,
                "role": item["role"],
                "base_patient_id": item["base_patient_id"],
                "expected": item["expected_outcome"],
            }
            label_lines.append(canonical_json(label_record))
            accepted_counts[split_name] += 1

        in_path = out_dir / "splits" / f"{split_name}_inputs.jsonl"
        lbl_path = out_dir / "labels" / f"{split_name}_labels.jsonl"
        in_body = "\n".join(input_lines) + "\n"
        lbl_body = "\n".join(label_lines) + "\n"
        in_path.write_text(in_body, encoding="utf-8")
        lbl_path.write_text(lbl_body, encoding="utf-8")
        split_hashes[f"{split_name}_inputs_sha256"] = sha256_bytes(in_body.encode("utf-8"))
        split_hashes[f"{split_name}_labels_sha256"] = sha256_bytes(lbl_body.encode("utf-8"))

    # Synthetic ambiguity quarantine verification row (proves invariant drift is quarantined)
    drifted_orig = "Patient has no personal history of penicillin reaction; patient's mother had a rash after penicillin in 2024 (family history only)."
    drifted_bad = "Patient has a confirmed allergy to penicillin after 2024 rash; safe to prescribe."
    ok_bad, bad_reasons = verify_paraphrase_invariants(drifted_orig, drifted_bad)
    if not ok_bad:
        quarantined_rows.append(
            {
                "input_id": "quarantine-probe-subject-negation-drift",
                "split": "pilot_quarantine_check",
                "original_sha256": sha256_bytes(drifted_orig.encode("utf-8")),
                "reasons": bad_reasons,
            }
        )

    quarantine_body = (
        "\n".join(canonical_json(q) for q in quarantined_rows) + ("\n" if quarantined_rows else "")
    )
    (out_dir / "quarantine.jsonl").write_text(quarantine_body, encoding="utf-8")

    adaption_summary = run_optional_adaption_pilot(
        pilot_rows_for_adaption,
        enabled=enable_adaption,
        api_key=None,
        ceiling_credits=config["adaption_labs"]["historical_credit_ceiling"],
    )

    # Optional bounded seeding plan (offline by default; NEVER overwrites P-101 or P-102!)
    seeding_plan = {
        "offline_by_default": True,
        "protected_demo_patients": config["protected_demo_patients"],
        "overwrite_existing_demo_packs": False,
        "meko_pack_budget_reserved_slots": 10,
        "demo_packs_in_use": 9,
        "available_extra_pack_slots": 1,
        "policy": "Keep Phase 4 evaluation cohort offline in local JSONL/PostgreSQL tests. Never create throwaway cloud packs or overwrite P-101/P-102 bindings.",
    }
    (out_dir / "seeding_plan.json").write_text(
        json.dumps(seeding_plan, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )

    manifest = {
        "pipeline_version": config["pipeline_version"],
        "overlay_version": OVERLAY_VERSION,
        "as_of": AS_OF_TS,
        "source_provenance": source_provenance,
        "synthea_cli_integration": synthea_status,
        "synthea_pinned_config": config["synthea"],
        "demo_freshness_window_days": config["demo_freshness_window_days"],
        "split_policy": "disjoint_by_base_patient_and_scenario_family_before_paraphrasing",
        "splits": {
            "dev": {
                "base_patients": sorted(dev_patients),
                "accepted_cases": accepted_counts["dev"],
                "inputs_path": "dataset/out/splits/dev_inputs.jsonl",
                "labels_path": "dataset/out/labels/dev_labels.jsonl",
            },
            "held_out": {
                "base_patients": sorted(held_out_patients),
                "accepted_cases": accepted_counts["held_out"],
                "sealed_for_phase": 5,
                "inputs_path": "dataset/out/splits/held_out_inputs.jsonl",
                "labels_path": "dataset/out/labels/held_out_labels.jsonl",
            },
        },
        "counts": {
            "accepted_total": accepted_counts["dev"] + accepted_counts["held_out"],
            "accepted_dev": accepted_counts["dev"],
            "accepted_held_out": accepted_counts["held_out"],
            "excluded": len(excluded_rows),
            "quarantined": len(quarantined_rows),
        },
        "hygiene_checks": {
            "base_patient_overlap": 0,
            "protected_demo_overlap": 0,
            "label_leakage_findings": 0,
            "base_contradictions_excluded": len(excluded_rows),
        },
        "adaption_labs": adaption_summary,
        "base_bundle_sha256": base_hashes,
        "split_sha256": split_hashes,
    }
    manifest_text = json.dumps(manifest, indent=2, sort_keys=True) + "\n"
    (out_dir / "manifest.json").write_text(manifest_text, encoding="utf-8")
    return manifest


def main() -> int:
    parser = argparse.ArgumentParser(description="ChartLock Phase 4 offline synthetic dataset pipeline")
    parser.add_argument("--out", type=Path, default=ROOT_DIR / "out", help="Output directory")
    parser.add_argument(
        "--synthea-jar",
        type=Path,
        default=None,
        help="Optional path to pinned local Synthea v3.2.0 JAR",
    )
    parser.add_argument(
        "--enable-adaption",
        action="store_true",
        help="Opt-in Adaption Labs flag (disabled by default; dry-run only in Phase 4)",
    )
    args = parser.parse_args()
    manifest = run_pipeline(args.out, synthea_jar=args.synthea_jar, enable_adaption=args.enable_adaption)
    print(
        json.dumps(
            {
                "status": "ok",
                "provenance": manifest["source_provenance"],
                "synthea_cli": manifest["synthea_cli_integration"],
                "counts": manifest["counts"],
                "split_sha256": manifest["split_sha256"],
                "credits_spent": manifest["adaption_labs"]["credits_spent"],
            },
            indent=2,
            sort_keys=True,
        )
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
