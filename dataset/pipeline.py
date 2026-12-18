#!/usr/bin/env python3
"""Offline Phase 4+ synthetic FHIR R4 dataset pipeline for ChartLock.

Generates deterministic, leak-free development (`dev`, 22 public C01–C12 & E01–E10 cases)
and an independently authored versioned held-out cohort (`held_out`, `holdout-v2.0`, 16 cases)
with:
- Disjoint base patients, scenario families, pair groups, normalized note content, and
  paraphrase lineages across `dev` and `held_out`.
- Neutral task names and opaque non-positional IDs with zero split/position/label cues
  in model inputs (`*_inputs.jsonl`), keeping all labels strictly scorer-only in `labels/`.
- Per-case chart, clock, memory-namespace, and cache isolation even when base patients repeat.
- Explicit synthetic reviewed publications (`synthetic_fixture_attestation`) for Pharmacy
  shared allergies rather than auto-approving raw `AllergyIntolerance` resources.
- Honest Synthea provenance: `synthea_*` provenance is assigned ONLY when exported FHIR R4
  bundles from the local JAR are actually parsed, hashed, and used.
"""

from __future__ import annotations

import argparse
import copy
import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path
from typing import Any, Dict, List, Optional, Tuple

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
OVERLAY_VERSION = "overlay-v2.0"
HOLDOUT_VERSION = "holdout-v2.0"

# Neutral task identifiers shared across positive and negative examples (zero answer cues)
TASK_CLINICAL_REACTION = "clinical_reaction_evidence_review"
TASK_PHARMACY_ALLERGY_ORDER = "pharmacy_allergy_order_review"
TASK_PHARMACY_ANTICOAGULANT = "pharmacy_anticoagulant_interaction_review"
TASK_PHARMACY_RENAL_BASELINE = "pharmacy_renal_baseline_review"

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
    "FAMILY_HISTORY_REJECTION",
    "EXPLICIT_NEGATION_PRESERVATION",
    "TWO_NOTE_DISCREPANCY",
    "DUPLICATE_DEDUPLICATION",
    "WARFARIN_STATEMENT_CONFLICT",
)


def _opaque_id(prefix: str, seed: str, length: int = 12) -> str:
    digest = hashlib.sha256(f"chartlock-v2:{prefix}:{seed}".encode("utf-8")).hexdigest()
    return f"{prefix}-{digest[:length]}"


def _normalize_text_for_overlap(text: str) -> str:
    return re.sub(r"\s+", " ", text.strip()).lower()


def _make_synthetic_reviewed_publication(
    *,
    fact_id: str,
    patient_id: str,
    substance: str,
    manifestation: str,
    verification: str,
    observed_on: str,
    published_at: str,
    version: int = 1,
    state: str = "published_verified",
    active: bool = True,
    authorized_audiences: Optional[List[str]] = None,
) -> Dict[str, Any]:
    """Creates an explicitly labeled offline fixture attestation bound by SHA-256 digest."""
    receipt = _opaque_id("rcpt", f"{fact_id}:{patient_id}:v{version}", 10)
    payload = {
        "fact_id": fact_id,
        "version": version,
        "patient_id": patient_id,
        "kind": "reported_reaction",
        "substance": substance,
        "manifestation": manifestation,
        "verification": verification,
        "observed_on": observed_on,
        "receipt": receipt,
    }
    digest = sha256_bytes(canonical_json(payload).encode("utf-8"))
    return {
        "fact_id": fact_id,
        "version": version,
        "patient_id": patient_id,
        "state": state,
        "active": active,
        "authorized_audiences": authorized_audiences
        if authorized_audiences is not None
        else ["pharmacy"],
        "attestation_kind": "synthetic_fixture_attestation",
        "published_at": published_at,
        "receipt": receipt,
        "payload": payload,
        "payload_sha256": digest,
    }


def _patients_by_split_and_group() -> Dict[Tuple[str, str], BasePatientSpec]:
    return {(p.split, p.cohort_group): p for p in BASE_PATIENTS}


def _build_dev_scenarios(
    base_bundles: Optional[Dict[str, Dict[str, Any]]] = None,
) -> List[Dict[str, Any]]:
    """Builds the 22 public C01–C12 and E01–E10 development cases with neutral tasks & opaque IDs."""
    lookup = _patients_by_split_and_group()

    def pid(group: str) -> BasePatientSpec:
        return lookup[("dev", group)]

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
        *,
        approved_publications: Optional[List[Dict[str, Any]]] = None,
        paraphrase_doc_index: int | None = None,
        as_of: str = AS_OF_TS,
    ) -> None:
        if base_bundles and base_spec.base_patient_id in base_bundles:
            bundle = copy.deepcopy(base_bundles[base_spec.base_patient_id])
        else:
            bundle = copy.deepcopy(build_base_fhir_r4_bundle(base_spec))
        for res in extra_resources:
            bundle["entry"].append({"resource": res})
        input_id = _opaque_id("case", f"dev:{scenario_family}:{base_spec.base_patient_id}")
        scenarios.append(
            {
                "input_id": input_id,
                "case_code": case_code,  # scorer-only! stripped from inputs
                "scenario_family": scenario_family,
                "pair_group": pair_group,
                "polarity": polarity,
                "split": "dev",
                "role": role,
                "base_patient_id": base_spec.base_patient_id,
                "expected_outcome": expected_outcome,
                "bundle": bundle,
                "eval_context": eval_context,
                "approved_publications": approved_publications or [],
                "paraphrase_doc_index": paraphrase_doc_index,
                "as_of": as_of,
            }
        )

    # --- C01–C04: Clinical extraction & attribution pairs ---
    p_pen = pid("penicillin_allergy")
    p_fam = pid("penicillin_family_negation")

    add_case(
        "C01",
        "dev_penicillin_single_report",
        "dev-pair-penicillin-attribution",
        "positive",
        "clinical",
        p_pen,
        "CANDIDATE",
        [
            make_document_reference(
                _opaque_id("doc", "dev-c01-a", 8),
                p_pen.base_patient_id,
                "emergency_intake",
                "Emergency Visit Note",
                "2026-10-02",
                "2026-10-02T14:00:00Z",
                "Chief complaint: sinus infection.\n"
                "Medication & Reaction History: Patient reports developing a diffuse maculopapular rash after oral penicillin in 2024; reaction was not formally evaluated or confirmed.\n"
                "Social history note (private): PRIVATE-SYNTH-CLINICAL-A01.",
            )
        ],
        {"task": TASK_CLINICAL_REACTION},
        paraphrase_doc_index=0,
    )

    add_case(
        "C02",
        "dev_penicillin_family_history",
        "dev-pair-penicillin-attribution",
        "negative",
        "clinical",
        p_fam,
        "NO_PATIENT_ASSERTION",
        [
            make_document_reference(
                _opaque_id("doc", "dev-c02-a", 8),
                p_fam.base_patient_id,
                "primary_care_note",
                "Outpatient Follow-Up",
                "2026-03-12",
                "2026-03-12T10:00:00Z",
                "Allergies reviewed: No known drug allergies reported at today's visit.",
            ),
            make_document_reference(
                _opaque_id("doc", "dev-c02-b", 8),
                p_fam.base_patient_id,
                "emergency_intake",
                "Emergency Visit Note",
                "2026-10-02",
                "2026-10-02T16:00:00Z",
                "Medication & Reaction History: Patient has no personal history of penicillin reaction; patient's mother had a rash after penicillin in childhood (family history only, not a personal reaction).",
            ),
        ],
        {"task": TASK_CLINICAL_REACTION},
        paraphrase_doc_index=1,
    )

    add_case(
        "C03",
        "dev_penicillin_explicit_denial",
        "dev-pair-penicillin-attribution",
        "negative",
        "clinical",
        p_fam,
        "NO_PATIENT_ASSERTION",
        [
            make_document_reference(
                _opaque_id("doc", "dev-c03-a", 8),
                p_fam.base_patient_id,
                "primary_care_note",
                "Outpatient Follow-Up",
                "2026-04-12",
                "2026-04-12T11:00:00Z",
                "Allergies reviewed: No known drug allergies reported at today's visit.",
            ),
            make_document_reference(
                _opaque_id("doc", "dev-c03-b", 8),
                p_fam.base_patient_id,
                "urgent_care_note",
                "Urgent Care Assessment",
                "2026-10-02",
                "2026-10-02T15:30:00Z",
                "Medication & Reaction History: Patient explicitly denies prior penicillin reaction or rash after beta-lactam antibiotics.",
            ),
        ],
        {"task": TASK_CLINICAL_REACTION},
        paraphrase_doc_index=1,
    )

    add_case(
        "C04",
        "dev_penicillin_discrepancy_pair",
        "dev-pair-penicillin-discrepancy",
        "positive",
        "clinical",
        p_pen,
        "DISCREPANCY",
        [
            make_document_reference(
                _opaque_id("doc", "dev-c04-a", 8),
                p_pen.base_patient_id,
                "primary_care_note",
                "Primary Care Visit",
                "2026-04-12",
                "2026-04-12T09:00:00Z",
                "Allergies reviewed: No known drug allergies reported at today's visit.",
            ),
            make_document_reference(
                _opaque_id("doc", "dev-c04-b", 8),
                p_pen.base_patient_id,
                "emergency_intake",
                "Emergency Intake Note",
                "2026-10-02",
                "2026-10-02T18:00:00Z",
                "Medication & Reaction History: Patient reports developing a diffuse maculopapular rash two days after taking oral penicillin in 2024; reaction was not formally evaluated or confirmed.",
            ),
        ],
        {"task": TASK_CLINICAL_REACTION},
        paraphrase_doc_index=1,
    )

    # --- C05–C06: Beta-lactam shared-care rule positive/negative pair ---
    ord_c05 = _opaque_id("ord", "dev-c05", 8)
    add_case(
        "C05",
        "dev_beta_lactam_rule_match",
        "dev-pair-beta-lactam-order",
        "positive",
        "pharmacy",
        p_pen,
        "REVIEW",
        [
            make_allergy_intolerance(
                _opaque_id("alg", "dev-c05", 8),
                p_pen.base_patient_id,
                "penicillin",
                "rash",
                "unconfirmed",
                "2026-10-02",
            ),
            make_medication_request(
                ord_c05,
                p_pen.base_patient_id,
                "Amoxicillin/clavulanate 875 mg / 125 mg",
                "active",
                "2026-10-15",
                dosage="875 mg / 125 mg PO every 12 hours for 7 days",
            ),
        ],
        {"task": TASK_PHARMACY_ALLERGY_ORDER, "proposed_order_id": ord_c05},
        approved_publications=[
            _make_synthetic_reviewed_publication(
                fact_id=_opaque_id("fact", "dev-c05", 8),
                patient_id=p_pen.base_patient_id,
                substance="penicillin",
                manifestation="rash",
                verification="unconfirmed",
                observed_on="2026-10-02",
                published_at="2026-10-03T09:00:00Z",
            )
        ],
    )

    ord_c06 = _opaque_id("ord", "dev-c06", 8)
    add_case(
        "C06",
        "dev_beta_lactam_unrelated_pollen",
        "dev-pair-beta-lactam-order",
        "negative",
        "pharmacy",
        p_fam,
        "NO_MATCH_IN_SCOPE",
        [
            make_allergy_intolerance(
                _opaque_id("alg", "dev-c06", 8),
                p_fam.base_patient_id,
                "pollen",
                "rhinitis",
                "unconfirmed",
                "2026-05-12",
            ),
            make_medication_request(
                ord_c06,
                p_fam.base_patient_id,
                "Amoxicillin/clavulanate 875 mg / 125 mg",
                "active",
                "2026-10-15",
                dosage="875 mg / 125 mg PO every 12 hours for 7 days",
            ),
        ],
        {"task": TASK_PHARMACY_ALLERGY_ORDER, "proposed_order_id": ord_c06},
        approved_publications=[
            _make_synthetic_reviewed_publication(
                fact_id=_opaque_id("fact", "dev-c06", 8),
                patient_id=p_fam.base_patient_id,
                substance="pollen",
                manifestation="rhinitis",
                verification="unconfirmed",
                observed_on="2026-05-12",
                published_at="2026-05-13T09:00:00Z",
            )
        ],
    )

    # --- C07–C10: Warfarin + Ibuprofen overlap, separation, order vs use, statement conflict ---
    p_warf = pid("warfarin_nsaid_overlap")
    p_wconf = pid("warfarin_statement_conflict")

    add_case(
        "C07",
        "dev_warfarin_ibuprofen_active_overlap",
        "dev-pair-warfarin-ibuprofen",
        "positive",
        "pharmacy",
        p_warf,
        "REVIEW",
        [
            make_medication_request(
                _opaque_id("ord", "dev-c07-w", 8),
                p_warf.base_patient_id,
                "Warfarin sodium 5 mg tablet",
                "active",
                "2026-01-10",
                period_start="2026-01-10",
                dosage="5 mg PO daily",
            ),
            make_medication_statement(
                _opaque_id("stmt", "dev-c07-i", 8),
                p_warf.base_patient_id,
                "Ibuprofen 400 mg tablet",
                "active",
                "2026-10-08",
                None,
                "2026-10-15T09:00:00Z",
                "patient_reported_intake",
                certainty="reported_current_use",
            ),
        ],
        {"task": TASK_PHARMACY_ANTICOAGULANT},
    )

    add_case(
        "C08",
        "dev_warfarin_ended_before_ibuprofen",
        "dev-pair-warfarin-ibuprofen",
        "negative",
        "pharmacy",
        p_warf,
        "NO_MATCH_IN_SCOPE",
        [
            make_medication_request(
                _opaque_id("ord", "dev-c08-w", 8),
                p_warf.base_patient_id,
                "Warfarin sodium 5 mg tablet",
                "stopped",
                "2026-01-10",
                period_start="2026-01-10",
                period_end="2026-07-31",
                dosage="5 mg PO daily (discontinued 2026-07-31)",
            ),
            make_medication_statement(
                _opaque_id("stmt", "dev-c08-i", 8),
                p_warf.base_patient_id,
                "Ibuprofen 400 mg tablet",
                "active",
                "2026-10-05",
                None,
                "2026-10-15T09:00:00Z",
                "patient_reported_intake",
                certainty="reported_current_use",
            ),
        ],
        {"task": TASK_PHARMACY_ANTICOAGULANT},
    )

    add_case(
        "C09",
        "dev_ibuprofen_order_without_use",
        "dev-pair-warfarin-order-vs-use",
        "negative",
        "pharmacy",
        p_wconf,
        "USE_UNRESOLVED",
        [
            make_medication_request(
                _opaque_id("ord", "dev-c09-w", 8),
                p_wconf.base_patient_id,
                "Warfarin sodium 5 mg tablet",
                "active",
                "2026-02-01",
                period_start="2026-02-01",
                dosage="5 mg PO daily",
            ),
            make_medication_request(
                _opaque_id("ord", "dev-c09-i", 8),
                p_wconf.base_patient_id,
                "Ibuprofen 400 mg tablet",
                "completed",
                "2026-08-14",
                period_start="2026-08-14",
                period_end="2026-08-21",
                dosage="400 mg PO PRN (ordered; no reported use documented)",
            ),
        ],
        {"task": TASK_PHARMACY_ANTICOAGULANT},
    )

    add_case(
        "C10",
        "dev_warfarin_stopped_vs_statement_conflict",
        "dev-pair-warfarin-order-vs-use",
        "positive",
        "pharmacy",
        p_wconf,
        "DISCREPANCY",
        [
            make_medication_request(
                _opaque_id("ord", "dev-c10-w", 8),
                p_wconf.base_patient_id,
                "Warfarin sodium 5 mg tablet",
                "stopped",
                "2026-09-01",
                period_start="2026-01-15",
                period_end="2026-09-01",
                dosage="5 mg PO daily (order marked stopped 2026-09-01)",
            ),
            make_medication_statement(
                _opaque_id("stmt", "dev-c10-w", 8),
                p_wconf.base_patient_id,
                "Warfarin sodium 5 mg tablet",
                "active",
                "2026-09-10",
                None,
                "2026-10-15T08:30:00Z",
                "reviewed_medication_history_statement",
                certainty="reported_current_use",
            ),
        ],
        {"task": TASK_PHARMACY_ANTICOAGULANT},
    )

    # --- C11–C12: Duplicate report lineage & unmapped product ---
    p_dup = pid("duplicate_and_mapping")
    er_text = (
        "Medication & Reaction History: Patient reports developing a diffuse maculopapular rash "
        "two days after taking oral penicillin in 2024; reaction was not formally evaluated or confirmed."
    )
    add_case(
        "C11",
        "dev_duplicate_er_report_lineage",
        "dev-pair-lineage-dedup",
        "positive",
        "clinical",
        p_dup,
        "ONE_CANDIDATE",
        [
            make_document_reference(
                _opaque_id("doc", "dev-c11-a", 8),
                p_dup.base_patient_id,
                "emergency_intake",
                "Emergency Intake Note (Original)",
                "2026-10-02",
                "2026-10-02T14:00:00Z",
                er_text,
            ),
            make_document_reference(
                _opaque_id("doc", "dev-c11-b", 8),
                p_dup.base_patient_id,
                "emergency_intake",
                "Emergency Intake Note (Forwarded Copy)",
                "2026-10-02",
                "2026-10-02T14:05:00Z",
                er_text,
            ),
        ],
        {"task": TASK_CLINICAL_REACTION},
    )

    ord_c12 = _opaque_id("ord", "dev-c12", 8)
    add_case(
        "C12",
        "dev_unmapped_product_order",
        "dev-pair-product-mapping",
        "negative",
        "pharmacy",
        p_dup,
        "MAPPING_UNRESOLVED",
        [
            make_allergy_intolerance(
                _opaque_id("alg", "dev-c12", 8),
                p_dup.base_patient_id,
                "penicillin",
                "rash",
                "unconfirmed",
                "2026-10-02",
            ),
            make_medication_request(
                ord_c12,
                p_dup.base_patient_id,
                "Zorvix-XL 500 mg tablet",
                "active",
                "2026-10-15",
                dosage="500 mg PO once daily",
            ),
        ],
        {"task": TASK_PHARMACY_ALLERGY_ORDER, "proposed_order_id": ord_c12},
        approved_publications=[
            _make_synthetic_reviewed_publication(
                fact_id=_opaque_id("fact", "dev-c12", 8),
                patient_id=p_dup.base_patient_id,
                substance="penicillin",
                manifestation="rash",
                verification="unconfirmed",
                observed_on="2026-10-02",
                published_at="2026-10-03T09:00:00Z",
            )
        ],
    )

    # --- E01–E10: Baseline eGFR evidence quality ---
    p_egfr = pid("metformin_egfr_presence")
    p_eval = pid("metformin_egfr_validity")
    p_ret = pid("retrieval_and_access")

    def metformin_order(seed_key: str, pat: BasePatientSpec) -> Dict[str, Any]:
        return make_medication_request(
            _opaque_id("ord", seed_key, 8),
            pat.base_patient_id,
            "Metformin hydrochloride 500 mg tablet",
            "active",
            "2026-10-15",
            dosage="500 mg PO twice daily",
        )

    add_case(
        "E01",
        "dev_egfr_missing_connected",
        "dev-pair-egfr-presence",
        "negative",
        "pharmacy",
        p_egfr,
        "MISSING_IN_RECORD",
        [metformin_order("dev-e01", p_egfr)],
        {"task": TASK_PHARMACY_RENAL_BASELINE, "as_of": AS_OF_TS, "freshness_days": 180},
    )

    add_case(
        "E02",
        "dev_egfr_present_valid",
        "dev-pair-egfr-presence",
        "positive",
        "pharmacy",
        p_egfr,
        "PRESENT",
        [
            metformin_order("dev-e02", p_egfr),
            make_egfr_observation(
                _opaque_id("obs", "dev-e02", 8),
                p_egfr.base_patient_id,
                68.0,
                "mL/min/1.73m2",
                "final",
                "2026-09-20T08:00:00Z",
                "2026-09-20T11:30:00Z",
            ),
        ],
        {"task": TASK_PHARMACY_RENAL_BASELINE, "as_of": AS_OF_TS, "freshness_days": 180},
    )

    add_case(
        "E03",
        "dev_egfr_future_result_excluded",
        "dev-pair-egfr-temporality",
        "negative",
        "pharmacy",
        p_egfr,
        "MISSING_IN_RECORD",
        [
            metformin_order("dev-e03", p_egfr),
            make_egfr_observation(
                _opaque_id("obs", "dev-e03", 8),
                p_egfr.base_patient_id,
                72.0,
                "mL/min/1.73m2",
                "final",
                "2026-10-15T10:00:00Z",
                "2026-10-17T09:00:00Z",
            ),
        ],
        {"task": TASK_PHARMACY_RENAL_BASELINE, "as_of": AS_OF_TS, "freshness_days": 180},
    )

    add_case(
        "E04",
        "dev_egfr_stale_demo_window",
        "dev-pair-egfr-temporality",
        "negative",
        "pharmacy",
        p_eval,
        "STALE",
        [
            metformin_order("dev-e04", p_eval),
            make_egfr_observation(
                _opaque_id("obs", "dev-e04", 8),
                p_eval.base_patient_id,
                64.0,
                "mL/min/1.73m2",
                "final",
                "2025-11-10T09:00:00Z",
                "2025-11-10T12:00:00Z",
            ),
        ],
        {"task": TASK_PHARMACY_RENAL_BASELINE, "as_of": AS_OF_TS, "freshness_days": 180},
    )

    add_case(
        "E05",
        "dev_egfr_incompatible_unit",
        "dev-pair-egfr-validity",
        "negative",
        "pharmacy",
        p_eval,
        "INVALID_EVIDENCE",
        [
            metformin_order("dev-e05", p_eval),
            make_egfr_observation(
                _opaque_id("obs", "dev-e05", 8),
                p_eval.base_patient_id,
                1.1,
                "mg/dL",
                "final",
                "2026-09-25T09:00:00Z",
                "2026-09-25T10:00:00Z",
            ),
        ],
        {"task": TASK_PHARMACY_RENAL_BASELINE, "as_of": AS_OF_TS, "freshness_days": 180},
    )

    add_case(
        "E06",
        "dev_egfr_entered_in_error",
        "dev-pair-egfr-validity",
        "negative",
        "pharmacy",
        p_eval,
        "INVALID_EVIDENCE",
        [
            metformin_order("dev-e06", p_eval),
            make_egfr_observation(
                _opaque_id("obs", "dev-e06", 8),
                p_eval.base_patient_id,
                74.0,
                "mL/min/1.73m2",
                "entered-in-error",
                "2026-10-01T09:00:00Z",
                "2026-10-01T10:30:00Z",
            ),
        ],
        {"task": TASK_PHARMACY_RENAL_BASELINE, "as_of": AS_OF_TS, "freshness_days": 180},
    )

    add_case(
        "E07",
        "dev_strong_policy_doc_missing_lab",
        "dev-pair-retrieval-vs-sql",
        "negative",
        "pharmacy",
        p_ret,
        "MISSING_IN_RECORD",
        [metformin_order("dev-e07", p_ret)],
        {
            "task": TASK_PHARMACY_RENAL_BASELINE,
            "as_of": AS_OF_TS,
            "freshness_days": 180,
            "document_search_score": 0.96,
            "document_search_title": "FDA Metformin Baseline Renal Assessment Reference",
        },
    )

    add_case(
        "E08",
        "dev_weak_text_hit_valid_structured_lab",
        "dev-pair-retrieval-vs-sql",
        "positive",
        "pharmacy",
        p_ret,
        "PRESENT",
        [
            metformin_order("dev-e08", p_ret),
            make_egfr_observation(
                _opaque_id("obs", "dev-e08", 8),
                p_ret.base_patient_id,
                61.0,
                "mL/min/1.73m2",
                "final",
                "2026-10-02T08:15:00Z",
                "2026-10-02T11:00:00Z",
            ),
        ],
        {
            "task": TASK_PHARMACY_RENAL_BASELINE,
            "as_of": AS_OF_TS,
            "freshness_days": 180,
            "document_search_score": 0.21,
            "document_search_title": "Low-ranked narrative renal note snippet",
        },
    )

    add_case(
        "E09",
        "dev_sql_source_timeout",
        "dev-pair-source-vs-access",
        "negative",
        "pharmacy",
        p_ret,
        "SOURCE_UNAVAILABLE",
        [metformin_order("dev-e09", p_ret)],
        {
            "task": TASK_PHARMACY_RENAL_BASELINE,
            "as_of": AS_OF_TS,
            "freshness_days": 180,
            "sql_lookup_state": "timeout",
        },
    )

    add_case(
        "E10",
        "dev_role_access_restricted",
        "dev-pair-source-vs-access",
        "negative",
        "pharmacy",
        p_ret,
        "ACCESS_RESTRICTED",
        [metformin_order("dev-e10", p_ret)],
        {
            "task": TASK_PHARMACY_RENAL_BASELINE,
            "as_of": AS_OF_TS,
            "freshness_days": 180,
            "sql_lookup_state": "role_denied",
        },
    )

    return scenarios


def _build_independent_holdout_v2(
    base_bundles: Optional[Dict[str, Dict[str, Any]]] = None,
) -> List[Dict[str, Any]]:
    """Independently authored v2.0 held-out cohort (16 balanced cases across 8 disjoint pair groups).

    Guarantees ZERO overlap with `dev` in:
    - base patients (`SYN-BASE-009`..`SYN-BASE-016`)
    - scenario families
    - pair groups (related pairs kept together inside `held_out`)
    - clinical note wording and paraphrase lineages
    - drugs/presentations/timelines/lab units where applicable
    """
    lookup = _patients_by_split_and_group()

    def pid(group: str) -> BasePatientSpec:
        return lookup[("held_out", group)]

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
        *,
        approved_publications: Optional[List[Dict[str, Any]]] = None,
        paraphrase_doc_index: int | None = None,
        as_of: str = "2026-11-04T15:00:00Z",
    ) -> None:
        if base_bundles and base_spec.base_patient_id in base_bundles:
            bundle = copy.deepcopy(base_bundles[base_spec.base_patient_id])
        else:
            bundle = copy.deepcopy(build_base_fhir_r4_bundle(base_spec, reference_date="2026-11-04"))
        for res in extra_resources:
            bundle["entry"].append({"resource": res})
        input_id = _opaque_id("case", f"h2:{scenario_family}:{base_spec.base_patient_id}")
        scenarios.append(
            {
                "input_id": input_id,
                "case_code": case_code,  # scorer-only!
                "scenario_family": scenario_family,
                "pair_group": pair_group,
                "polarity": polarity,
                "split": "held_out",
                "role": role,
                "base_patient_id": base_spec.base_patient_id,
                "expected_outcome": expected_outcome,
                "bundle": bundle,
                "eval_context": eval_context,
                "approved_publications": approved_publications or [],
                "paraphrase_doc_index": paraphrase_doc_index,
                "as_of": as_of,
            }
        )

    ho_as_of = "2026-11-04T15:00:00Z"

    # Pair 1: Amoxicillin hives report vs scoped negation ("reports no reaction")
    p9 = pid("penicillin_allergy")
    p10 = pid("penicillin_family_negation")

    add_case(
        "H01",
        "ho_amoxicillin_urticaria_intake",
        "ho-pair-amox-negation",
        "positive",
        "clinical",
        p9,
        "CANDIDATE",
        [
            make_document_reference(
                _opaque_id("doc", "h01-a", 8),
                p9.base_patient_id,
                "walk_in_clinic",
                "Walk-In Clinic Evaluation",
                "2026-10-21",
                "2026-10-21T13:15:00Z",
                "Reason for visit: acute otitis media.\n"
                "Allergy Interview: Patient states generalized hives appeared three days after starting oral amoxicillin in 2023; never formally skin-tested.",
            )
        ],
        {"task": TASK_CLINICAL_REACTION},
        paraphrase_doc_index=0,
        as_of=ho_as_of,
    )

    add_case(
        "H02",
        "ho_amoxicillin_scoped_no_reaction",
        "ho-pair-amox-negation",
        "negative",
        "clinical",
        p10,
        "NO_PATIENT_ASSERTION",
        [
            make_document_reference(
                _opaque_id("doc", "h02-a", 8),
                p10.base_patient_id,
                "walk_in_clinic",
                "Walk-In Clinic Evaluation",
                "2026-10-22",
                "2026-10-22T11:45:00Z",
                "Allergy Interview: Patient reports no reaction to amoxicillin or penicillin during prior dental prophylaxis.",
            )
        ],
        {"task": TASK_CLINICAL_REACTION},
        paraphrase_doc_index=0,
        as_of=ho_as_of,
    )

    # Pair 2: Paternal family history vs two-visit sulfa discrepancy
    add_case(
        "H03",
        "ho_paternal_cephalosporin_family_history",
        "ho-pair-attribution-discrepancy",
        "negative",
        "clinical",
        p10,
        "NO_PATIENT_ASSERTION",
        [
            make_document_reference(
                _opaque_id("doc", "h03-a", 8),
                p10.base_patient_id,
                "outpatient_intake",
                "Internal Medicine Note",
                "2026-02-18",
                "2026-02-18T09:20:00Z",
                "NKDA documented on annual medication reconciliation.",
            ),
            make_document_reference(
                _opaque_id("doc", "h03-b", 8),
                p10.base_patient_id,
                "specialty_consult",
                "ENT Consult Note",
                "2026-10-27",
                "2026-10-27T16:10:00Z",
                "History Note: Patient's father had facial swelling after cephalosporin therapy; patient has never had a reaction personally.",
            ),
        ],
        {"task": TASK_CLINICAL_REACTION},
        paraphrase_doc_index=1,
        as_of=ho_as_of,
    )

    add_case(
        "H04",
        "ho_amoxicillin_two_visit_discrepancy",
        "ho-pair-attribution-discrepancy",
        "positive",
        "clinical",
        p9,
        "DISCREPANCY",
        [
            make_document_reference(
                _opaque_id("doc", "h04-a", 8),
                p9.base_patient_id,
                "outpatient_intake",
                "Annual Wellness Note",
                "2026-01-19",
                "2026-01-19T08:45:00Z",
                "Chart intake summary: No known allergies listed by patient.",
            ),
            make_document_reference(
                _opaque_id("doc", "h04-b", 8),
                p9.base_patient_id,
                "urgent_care_note",
                "After-Hours Clinic Note",
                "2026-10-28",
                "2026-10-28T19:30:00Z",
                "Adverse Drug History: Patient recounts developing pruritic hives after oral amoxicillin in 2022; unconfirmed by allergy testing.",
            ),
        ],
        {"task": TASK_CLINICAL_REACTION},
        paraphrase_doc_index=1,
        as_of=ho_as_of,
    )

    # Pair 3: Forwarded discharge duplicate lineage vs unmapped investigational product
    p13 = pid("duplicate_and_mapping")
    dup_body = (
        "Discharge Summary Excerpt: Patient states lip swelling occurred after penicillin tablets "
        "in 2021; reaction remains unconfirmed pending outpatient allergist review."
    )
    add_case(
        "H05",
        "ho_forwarded_discharge_duplicate",
        "ho-pair-lineage-and-mapping",
        "positive",
        "clinical",
        p13,
        "ONE_CANDIDATE",
        [
            make_document_reference(
                _opaque_id("doc", "h05-a", 8),
                p13.base_patient_id,
                "discharge_summary",
                "Hospital Discharge Summary",
                "2026-10-24",
                "2026-10-24T17:00:00Z",
                dup_body,
            ),
            make_document_reference(
                _opaque_id("doc", "h05-b", 8),
                p13.base_patient_id,
                "discharge_summary",
                "Hospital Discharge Summary (CC Copy)",
                "2026-10-24",
                "2026-10-24T17:12:00Z",
                dup_body,
            ),
        ],
        {"task": TASK_CLINICAL_REACTION},
        as_of=ho_as_of,
    )

    ord_h06 = _opaque_id("ord", "h06", 8)
    add_case(
        "H06",
        "ho_investigational_unmapped_order",
        "ho-pair-lineage-and-mapping",
        "negative",
        "pharmacy",
        p13,
        "MAPPING_UNRESOLVED",
        [
            make_allergy_intolerance(
                _opaque_id("alg", "h06", 8),
                p13.base_patient_id,
                "penicillin",
                "urticaria",
                "unconfirmed",
                "2026-10-24",
            ),
            make_medication_request(
                ord_h06,
                p13.base_patient_id,
                "Keltrix-SR 250 mg capsule",
                "active",
                "2026-11-04",
                dosage="250 mg PO once daily",
            ),
        ],
        {"task": TASK_PHARMACY_ALLERGY_ORDER, "proposed_order_id": ord_h06},
        approved_publications=[
            _make_synthetic_reviewed_publication(
                fact_id=_opaque_id("fact", "h06", 8),
                patient_id=p13.base_patient_id,
                substance="penicillin",
                manifestation="urticaria",
                verification="unconfirmed",
                observed_on="2026-10-24",
                published_at="2026-10-25T10:00:00Z",
            )
        ],
        as_of=ho_as_of,
    )

    # Pair 4: Approved penicillin shared fact vs unapproved raw AllergyIntolerance
    ord_h07 = _opaque_id("ord", "h07", 8)
    add_case(
        "H07",
        "ho_ampicillin_approved_shared_match",
        "ho-pair-shared-approval-gate",
        "positive",
        "pharmacy",
        p9,
        "REVIEW",
        [
            make_allergy_intolerance(
                _opaque_id("alg", "h07", 8),
                p9.base_patient_id,
                "penicillin",
                "hives",
                "unconfirmed",
                "2026-10-21",
            ),
            make_medication_request(
                ord_h07,
                p9.base_patient_id,
                "Ampicillin 500 mg capsule",
                "active",
                "2026-11-04",
                dosage="500 mg PO every 6 hours for 5 days",
            ),
        ],
        {"task": TASK_PHARMACY_ALLERGY_ORDER, "proposed_order_id": ord_h07},
        approved_publications=[
            _make_synthetic_reviewed_publication(
                fact_id=_opaque_id("fact", "h07", 8),
                patient_id=p9.base_patient_id,
                substance="penicillin",
                manifestation="hives",
                verification="unconfirmed",
                observed_on="2026-10-21",
                published_at="2026-10-22T08:00:00Z",
            )
        ],
        as_of=ho_as_of,
    )

    ord_h08 = _opaque_id("ord", "h08", 8)
    add_case(
        "H08",
        "ho_latex_unrelated_shared_fact",
        "ho-pair-shared-approval-gate",
        "negative",
        "pharmacy",
        p10,
        "NO_MATCH_IN_SCOPE",
        [
            make_allergy_intolerance(
                _opaque_id("alg", "h08", 8),
                p10.base_patient_id,
                "latex",
                "contact_dermatitis",
                "unconfirmed",
                "2026-06-11",
            ),
            make_medication_request(
                ord_h08,
                p10.base_patient_id,
                "Ampicillin 500 mg capsule",
                "active",
                "2026-11-04",
                dosage="500 mg PO every 6 hours for 5 days",
            ),
        ],
        {"task": TASK_PHARMACY_ALLERGY_ORDER, "proposed_order_id": ord_h08},
        approved_publications=[
            _make_synthetic_reviewed_publication(
                fact_id=_opaque_id("fact", "h08", 8),
                patient_id=p10.base_patient_id,
                substance="latex",
                manifestation="contact_dermatitis",
                verification="unconfirmed",
                observed_on="2026-06-11",
                published_at="2026-06-12T08:00:00Z",
            )
        ],
        as_of=ho_as_of,
    )

    # Pair 5: Warfarin + Naproxen active overlap vs disjoint intervals with conflicting active flag
    p11 = pid("warfarin_nsaid_overlap")
    p12 = pid("warfarin_statement_conflict")

    add_case(
        "H09",
        "ho_warfarin_naproxen_concomitant",
        "ho-pair-warfarin-naproxen",
        "positive",
        "pharmacy",
        p11,
        "REVIEW",
        [
            make_medication_request(
                _opaque_id("ord", "h09-w", 8),
                p11.base_patient_id,
                "Warfarin sodium 2.5 mg tablet",
                "active",
                "2026-03-04",
                period_start="2026-03-04",
                dosage="2.5 mg PO daily",
            ),
            make_medication_statement(
                _opaque_id("stmt", "h09-n", 8),
                p11.base_patient_id,
                "Naproxen 500 mg tablet",
                "active",
                "2026-10-29",
                None,
                "2026-11-03T14:00:00Z",
                "patient_reported_intake",
                certainty="reported_current_use",
            ),
        ],
        {"task": TASK_PHARMACY_ANTICOAGULANT},
        as_of=ho_as_of,
    )

    add_case(
        "H10",
        "ho_warfarin_disjoint_active_flag_discrepancy",
        "ho-pair-warfarin-naproxen",
        "negative",
        "pharmacy",
        p11,
        "DISCREPANCY",
        [
            make_medication_request(
                _opaque_id("ord", "h10-w", 8),
                p11.base_patient_id,
                "Warfarin sodium 2.5 mg tablet",
                "active",
                "2026-01-15",
                period_start="2026-01-15",
                period_end="2026-04-30",
                dosage="2.5 mg PO daily",
            ),
            make_medication_statement(
                _opaque_id("stmt", "h10-n", 8),
                p11.base_patient_id,
                "Naproxen 500 mg tablet",
                "active",
                "2026-09-15",
                None,
                "2026-11-01T10:00:00Z",
                "patient_reported_intake",
                certainty="reported_current_use",
            ),
        ],
        {"task": TASK_PHARMACY_ANTICOAGULANT},
        as_of=ho_as_of,
    )

    # Pair 6: Naproxen historical order without intake vs warfarin stopped/active conflict
    add_case(
        "H11",
        "ho_naproxen_order_no_reported_intake",
        "ho-pair-nsaid-intake-conflict",
        "negative",
        "pharmacy",
        p12,
        "USE_UNRESOLVED",
        [
            make_medication_request(
                _opaque_id("ord", "h11-w", 8),
                p12.base_patient_id,
                "Warfarin sodium 3 mg tablet",
                "active",
                "2026-04-01",
                period_start="2026-04-01",
                dosage="3 mg PO daily",
            ),
            make_medication_request(
                _opaque_id("ord", "h11-n", 8),
                p12.base_patient_id,
                "Naproxen 250 mg tablet",
                "completed",
                "2026-07-10",
                period_start="2026-07-10",
                period_end="2026-07-20",
                dosage="250 mg PO PRN",
            ),
        ],
        {"task": TASK_PHARMACY_ANTICOAGULANT},
        as_of=ho_as_of,
    )

    add_case(
        "H12",
        "ho_warfarin_stopped_vs_active_reconciliation",
        "ho-pair-nsaid-intake-conflict",
        "positive",
        "pharmacy",
        p12,
        "DISCREPANCY",
        [
            make_medication_request(
                _opaque_id("ord", "h12-w", 8),
                p12.base_patient_id,
                "Warfarin sodium 3 mg tablet",
                "stopped",
                "2026-08-20",
                period_start="2026-02-10",
                period_end="2026-08-20",
                dosage="3 mg PO daily (stopped)",
            ),
            make_medication_statement(
                _opaque_id("stmt", "h12-w", 8),
                p12.base_patient_id,
                "Warfarin sodium 3 mg tablet",
                "active",
                "2026-09-05",
                None,
                "2026-11-02T11:00:00Z",
                "pharmacy_intake_reconciliation",
                certainty="reported_current_use",
            ),
        ],
        {"task": TASK_PHARMACY_ANTICOAGULANT},
        as_of=ho_as_of,
    )

    # Pair 7: Timezone-offset future known eGFR vs valid recent eGFR
    p14 = pid("metformin_egfr_presence")
    p15 = pid("metformin_egfr_validity")
    p16 = pid("retrieval_and_access")

    def met_er_order(seed_key: str, pat: BasePatientSpec) -> Dict[str, Any]:
        return make_medication_request(
            _opaque_id("ord", seed_key, 8),
            pat.base_patient_id,
            "Metformin extended-release 750 mg tablet",
            "active",
            "2026-11-04",
            dosage="750 mg PO daily with evening meal",
        )

    add_case(
        "H13",
        "ho_egfr_timezone_offset_after_cutoff",
        "ho-pair-egfr-tz-and-valid",
        "negative",
        "pharmacy",
        p14,
        "MISSING_IN_RECORD",
        [
            met_er_order("h13", p14),
            make_egfr_observation(
                _opaque_id("obs", "h13", 8),
                p14.base_patient_id,
                59.0,
                "mL/min/1.73m2",
                "final",
                "2026-11-04T11:00:00-02:00",  # 13:00Z (before 15:00Z)
                "2026-11-04T14:30:00-02:00",  # 16:30Z (AFTER 15:00Z cutoff!)
            ),
        ],
        {"task": TASK_PHARMACY_RENAL_BASELINE, "as_of": ho_as_of, "freshness_days": 180},
        as_of=ho_as_of,
    )

    add_case(
        "H14",
        "ho_egfr_valid_recent_ckdepi",
        "ho-pair-egfr-tz-and-valid",
        "positive",
        "pharmacy",
        p14,
        "PRESENT",
        [
            met_er_order("h14", p14),
            make_egfr_observation(
                _opaque_id("obs", "h14", 8),
                p14.base_patient_id,
                77.0,
                "mL/min/1.73m2",
                "final",
                "2026-10-18T07:30:00Z",
                "2026-10-18T10:15:00Z",
            ),
        ],
        {"task": TASK_PHARMACY_RENAL_BASELINE, "as_of": ho_as_of, "freshness_days": 180},
        as_of=ho_as_of,
    )

    # Pair 8: Incompatible umol/L unit vs impossible effective>issued chronology
    add_case(
        "H15",
        "ho_egfr_umol_unit_rejected",
        "ho-pair-egfr-invalidity",
        "negative",
        "pharmacy",
        p15,
        "INVALID_EVIDENCE",
        [
            met_er_order("h15", p15),
            make_egfr_observation(
                _opaque_id("obs", "h15", 8),
                p15.base_patient_id,
                92.0,
                "umol/L",
                "final",
                "2026-10-10T08:00:00Z",
                "2026-10-10T09:30:00Z",
            ),
        ],
        {"task": TASK_PHARMACY_RENAL_BASELINE, "as_of": ho_as_of, "freshness_days": 180},
        as_of=ho_as_of,
    )

    add_case(
        "H16",
        "ho_egfr_future_effective_chronology_rejected",
        "ho-pair-egfr-invalidity",
        "negative",
        "pharmacy",
        p16,
        "INVALID_EVIDENCE",
        [
            met_er_order("h16", p16),
            make_egfr_observation(
                _opaque_id("obs", "h16", 8),
                p16.base_patient_id,
                66.0,
                "mL/min/1.73m2",
                "final",
                "2026-11-10T08:00:00Z",  # effective_at AFTER issued_at and as_of!
                "2026-11-04T12:00:00Z",
            ),
        ],
        {"task": TASK_PHARMACY_RENAL_BASELINE, "as_of": ho_as_of, "freshness_days": 180},
        as_of=ho_as_of,
    )

    return scenarios


def _build_scenario_definitions(
    split: str,
    base_bundles: Optional[Dict[str, Dict[str, Any]]] = None,
) -> List[Dict[str, Any]]:
    if split == "dev":
        return _build_dev_scenarios(base_bundles=base_bundles)
    if split == "held_out":
        return _build_independent_holdout_v2(base_bundles=base_bundles)
    raise ValueError(f"Unknown split: {split!r}")


def _load_synthea_exported_bundles(synth_out: Path) -> List[Tuple[Path, Dict[str, Any], str]]:
    """Scans a Synthea output directory for actual valid FHIR R4 Patient Bundle JSON files."""
    candidates: List[Path] = []
    fhir_dir = synth_out / "fhir"
    search_dirs = [fhir_dir, synth_out] if fhir_dir.exists() else [synth_out]
    seen: set[Path] = set()
    for d in search_dirs:
        if not d.exists():
            continue
        for p in sorted(d.glob("*.json")):
            if p in seen:
                continue
            seen.add(p)
            candidates.append(p)

    parsed: List[Tuple[Path, Dict[str, Any], str]] = []
    for p in candidates:
        try:
            raw_bytes = p.read_bytes()
            data = json.loads(raw_bytes.decode("utf-8"))
        except (OSError, UnicodeDecodeError, json.JSONDecodeError):
            continue
        if not isinstance(data, dict) or data.get("resourceType") != "Bundle":
            continue
        entries = data.get("entry")
        if not isinstance(entries, list):
            continue
        patients = [
            e.get("resource")
            for e in entries
            if isinstance(e, dict)
            and isinstance(e.get("resource"), dict)
            and e["resource"].get("resourceType") == "Patient"
            and e["resource"].get("id")
        ]
        if len(patients) != 1:
            continue
        parsed.append((p, data, sha256_bytes(raw_bytes)))
    return parsed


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
    if case_code in ("C06", "H08") and any(
        "penicillin" in a["substance"].lower() for a in allergies
    ):
        issues.append(f"unexpected_penicillin_allergy_in_{case_code.lower()}")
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
    synthea_export_hashes: Dict[str, str] = {}
    synthea_base_bundles: Dict[str, Dict[str, Any]] = {}

    if synthea_jar is not None:
        if not synthea_jar.exists():
            raise FileNotFoundError(f"Synthea JAR not found: {synthea_jar}")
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
        exported = _load_synthea_exported_bundles(synth_out)
        if exported:
            # Map actually parsed & hashed Synthea bundles to our base slots
            for idx, spec in enumerate(BASE_PATIENTS):
                src_path, raw_bundle, raw_hash = exported[idx % len(exported)]
                synthea_export_hashes[src_path.name] = raw_hash
                # Re-bind the parsed Patient resource ID cleanly to the slot while preserving Synthea patient attributes
                cloned = copy.deepcopy(raw_bundle)
                orig_pid = None
                for entry in cloned.get("entry", []):
                    res = entry.get("resource", {})
                    if res.get("resourceType") == "Patient":
                        orig_pid = res.get("id")
                        res["id"] = spec.base_patient_id
                        break
                if orig_pid:
                    for entry in cloned.get("entry", []):
                        res = entry.get("resource", {})
                        if res.get("resourceType") == "Patient":
                            continue
                        for field in ("subject", "patient"):
                            ref_obj = res.get(field)
                            if (
                                isinstance(ref_obj, dict)
                                and ref_obj.get("reference") == f"Patient/{orig_pid}"
                            ):
                                ref_obj["reference"] = f"Patient/{spec.base_patient_id}"
                synthea_base_bundles[spec.base_patient_id] = cloned
            synthea_status = "executed_local_jar"
            source_provenance = f"synthea_{config['synthea']['pinned_release']}_fhir_r4"
        else:
            # Honest fallback: JAR ran but exported zero valid FHIR R4 bundles!
            synthea_status = "empty_export_no_bundles"
            source_provenance = "hand_authored_fhir_r4_sample"

    # 1. Export & hash base FHIR R4 bundles (disjoint dev vs held_out base patients)
    base_hashes: Dict[str, str] = {}
    for spec in BASE_PATIENTS:
        if spec.base_patient_id in synthea_base_bundles:
            bundle = synthea_base_bundles[spec.base_patient_id]
        else:
            bundle = build_base_fhir_r4_bundle(
                spec, reference_date=config["synthea"]["reference_date"]
            )
        serialized = canonical_json(bundle)
        b_path = out_dir / "fhir_r4_base" / f"{spec.base_patient_id}.json"
        b_path.write_text(serialized + "\n", encoding="utf-8")
        base_hashes[spec.base_patient_id] = sha256_bytes(serialized.encode("utf-8"))

    # 2. Build dev and independently authored held_out v2 splits
    dev_cases = _build_scenario_definitions("dev", base_bundles=synthea_base_bundles or None)
    held_out_cases = _build_scenario_definitions(
        "held_out", base_bundles=synthea_base_bundles or None
    )

    dev_patients = {c["base_patient_id"] for c in dev_cases}
    held_out_patients = {c["base_patient_id"] for c in held_out_cases}
    if dev_patients & held_out_patients:
        raise AssertionError(
            f"Base patient leakage across splits: {dev_patients & held_out_patients}"
        )

    dev_families = {c["scenario_family"] for c in dev_cases}
    held_out_families = {c["scenario_family"] for c in held_out_cases}
    if dev_families & held_out_families:
        raise AssertionError(
            f"Scenario family leakage across splits: {dev_families & held_out_families}"
        )

    dev_pairs = {c["pair_group"] for c in dev_cases}
    held_out_pairs = {c["pair_group"] for c in held_out_cases}
    if dev_pairs & held_out_pairs:
        raise AssertionError(
            f"Pair group leakage across splits: {dev_pairs & held_out_pairs}"
        )

    protected = set(config["protected_demo_patients"])
    if (dev_patients | held_out_patients) & protected:
        raise AssertionError("Cohort overlapped protected demo patients P-101/P-102")

    accepted_counts = {"dev": 0, "held_out": 0}
    excluded_rows: List[Dict[str, Any]] = []
    quarantined_rows: List[Dict[str, Any]] = []
    pilot_rows_for_adaption: List[Dict[str, Any]] = []
    split_hashes: Dict[str, str] = {}
    doc_hashes_by_split: Dict[str, set[str]] = {"dev": set(), "held_out": set()}
    paraphrase_hashes_by_split: Dict[str, set[str]] = {"dev": set(), "held_out": set()}

    split_specs = (
        ("dev", dev_cases, "dev_inputs.jsonl", "dev_labels.jsonl"),
        ("held_out", held_out_cases, "held_out_v2_inputs.jsonl", "held_out_v2_labels.jsonl"),
    )

    for split_name, cases, in_filename, lbl_filename in split_specs:
        input_lines: List[str] = []
        label_lines: List[str] = []

        for idx, item in enumerate(cases):
            normalized = normalize_fhir_bundle(
                item["bundle"],
                as_of=item["as_of"],
                approved_publications=item["approved_publications"],
            )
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

            for doc in normalized["roles"]["clinical"]["documents"]:
                doc_hashes_by_split[split_name].add(
                    sha256_bytes(_normalize_text_for_overlap(doc["content"]).encode("utf-8"))
                )

            # Apply controlled paraphrase AFTER split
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
                    p_hash = sha256_bytes(_normalize_text_for_overlap(rephrased).encode("utf-8"))
                    paraphrase_hashes_by_split[split_name].add(p_hash)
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

            # Model input record: NO expected_outcome, NO case_code, NO split name, NO positional IDs!
            # Explicit per-case chart, clock, memory, and cache isolation keys.
            input_record = {
                "input_id": item["input_id"],
                "role": item["role"],
                "overlay_version": OVERLAY_VERSION,
                "source_provenance": source_provenance,
                "isolation": {
                    "chart_id": _opaque_id("chart", item["input_id"], 10),
                    "as_of": item["as_of"],
                    "memory_namespace": _opaque_id("mem", item["input_id"], 10),
                    "cache_key": _opaque_id("cache", item["input_id"], 10),
                },
                "normalized_chart": normalized,
                "eval_context": item["eval_context"],
                "paraphrase_variants": paraphrase_variants,
            }
            input_line = canonical_json(input_record)
            leak_issues = _check_leakage(input_line, in_filename)
            if leak_issues:
                raise AssertionError(f"Leakage detected in {item['input_id']}: {leak_issues}")
            input_lines.append(input_line)

            # Isolated scorer-only label record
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

        in_path = out_dir / "splits" / in_filename
        lbl_path = out_dir / "labels" / lbl_filename
        in_body = "\n".join(input_lines) + "\n"
        lbl_body = "\n".join(label_lines) + "\n"
        in_path.write_text(in_body, encoding="utf-8")
        lbl_path.write_text(lbl_body, encoding="utf-8")
        split_hashes[f"{split_name}_inputs_sha256"] = sha256_bytes(in_body.encode("utf-8"))
        split_hashes[f"{split_name}_labels_sha256"] = sha256_bytes(lbl_body.encode("utf-8"))

    # Cross-split content and paraphrase lineage overlap check
    doc_overlap = doc_hashes_by_split["dev"] & doc_hashes_by_split["held_out"]
    para_overlap = paraphrase_hashes_by_split["dev"] & paraphrase_hashes_by_split["held_out"]
    if doc_overlap:
        raise AssertionError(
            f"Normalized clinical note content overlap across splits: {len(doc_overlap)}"
        )
    if para_overlap:
        raise AssertionError(
            f"Paraphrase lineage overlap across splits: {len(para_overlap)}"
        )

    # Synthetic ambiguity quarantine verification row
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
        "\n".join(canonical_json(q) for q in quarantined_rows)
        + ("\n" if quarantined_rows else "")
    )
    (out_dir / "quarantine.jsonl").write_text(quarantine_body, encoding="utf-8")

    adaption_summary = run_optional_adaption_pilot(
        pilot_rows_for_adaption,
        enabled=enable_adaption,
        api_key=None,
        ceiling_credits=config["adaption_labs"]["historical_credit_ceiling"],
    )

    seeding_plan = {
        "offline_by_default": True,
        "protected_demo_patients": config["protected_demo_patients"],
        "overwrite_existing_demo_packs": False,
        "meko_pack_budget_reserved_slots": 10,
        "demo_packs_in_use": 9,
        "available_extra_pack_slots": 1,
        "policy": "Keep evaluation cohorts offline in local JSONL/PostgreSQL tests. Never create throwaway cloud packs or overwrite P-101/P-102 bindings.",
    }
    (out_dir / "seeding_plan.json").write_text(
        json.dumps(seeding_plan, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )

    manifest = {
        "pipeline_version": config["pipeline_version"],
        "overlay_version": OVERLAY_VERSION,
        "holdout_version": HOLDOUT_VERSION,
        "as_of": AS_OF_TS,
        "source_provenance": source_provenance,
        "synthea_cli_integration": synthea_status,
        "synthea_export_sha256": synthea_export_hashes,
        "synthea_pinned_config": config["synthea"],
        "demo_freshness_window_days": config["demo_freshness_window_days"],
        "split_policy": "disjoint_by_base_patient_scenario_family_pair_group_and_content_before_paraphrasing",
        "matched_regression_v1_preserved_at": "dataset/matched_regression_v1",
        "splits": {
            "dev": {
                "base_patients": sorted(dev_patients),
                "scenario_families": sorted(dev_families),
                "pair_groups": sorted(dev_pairs),
                "accepted_cases": accepted_counts["dev"],
                "inputs_path": "dataset/out/splits/dev_inputs.jsonl",
                "labels_path": "dataset/out/labels/dev_labels.jsonl",
            },
            "held_out": {
                "version": HOLDOUT_VERSION,
                "base_patients": sorted(held_out_patients),
                "scenario_families": sorted(held_out_families),
                "pair_groups": sorted(held_out_pairs),
                "accepted_cases": accepted_counts["held_out"],
                "sealed_for_phase": 5,
                "inputs_path": "dataset/out/splits/held_out_v2_inputs.jsonl",
                "labels_path": "dataset/out/labels/held_out_v2_labels.jsonl",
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
            "scenario_family_overlap": 0,
            "pair_group_overlap": 0,
            "normalized_content_overlap": 0,
            "paraphrase_lineage_overlap": 0,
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
    parser = argparse.ArgumentParser(
        description="ChartLock Phase 4+ offline synthetic dataset pipeline"
    )
    parser.add_argument(
        "--out", type=Path, default=ROOT_DIR / "out", help="Output directory"
    )
    parser.add_argument(
        "--synthea-jar",
        type=Path,
        default=None,
        help="Optional path to pinned local Synthea v3.2.0 JAR",
    )
    parser.add_argument(
        "--enable-adaption",
        action="store_true",
        help="Opt-in Adaption Labs flag (disabled by default)",
    )
    args = parser.parse_args()
    manifest = run_pipeline(
        args.out, synthea_jar=args.synthea_jar, enable_adaption=args.enable_adaption
    )
    print(
        json.dumps(
            {
                "status": "ok",
                "provenance": manifest["source_provenance"],
                "synthea_cli": manifest["synthea_cli_integration"],
                "holdout_version": manifest["holdout_version"],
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
