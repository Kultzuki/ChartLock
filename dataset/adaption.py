"""Optional Adaption Labs integration and deterministic offline rephrasing fallback.

Design §7 & Phase 4 §4:
- Behind explicit opt-in flag (`enabled=False` by default; zero live calls in offline runs).
- Uses Invent for open-ended note/admin templates and Create + Adapt with
  `recipe_specification.recipes.prompt_rephrase=true` and `deduplicate=false`
  so intentional positive/negative minimal pairs are preserved.
- Estimates credits BEFORE any remote action against the historical 1,000-credit ceiling.
- Verifies subject, dates, drugs, negation, and uncertainty invariants on every rephrased
  sample; ambiguous or drifted outputs are quarantined rather than silently admitted.
- Never generates truth labels or clinical prescribing rules from AI output.
"""

from __future__ import annotations

import re
from dataclasses import dataclass
from typing import Any, Dict, List, Optional, Tuple


DATE_RE = re.compile(r"\b\d{4}-\d{2}-\d{2}\b|\b20\d{2}\b")
DRUG_TERMS = ("penicillin", "amoxicillin", "warfarin", "ibuprofen", "metformin", "pollen")
FAMILY_TERMS = ("mother", "family history", "maternal", "father", "sibling")
NEGATION_TERMS = (
    "no known drug allergies",
    "denies",
    "no personal history",
    "never had",
    "not a personal reaction",
    "stopped",
    "discontinued",
)
UNCERTAINTY_TERMS = (
    "unconfirmed",
    "not formally evaluated",
    "uncertain",
    "unsure",
    "patient reports",
    "reported",
    "without formal confirmation",
)


@dataclass(frozen=True)
class AdaptionEstimate:
    pilot_rows: int
    estimated_credits: int
    ceiling_credits: int
    within_ceiling: bool
    live_calls_executed: int
    mode: str


def estimate_adaption_credits(
    row_count: int,
    pilot_max_rows: int = 24,
    ceiling_credits: int = 1000,
    credits_per_row: int = 4,
) -> AdaptionEstimate:
    bounded_rows = min(row_count, pilot_max_rows)
    estimated = bounded_rows * credits_per_row
    return AdaptionEstimate(
        pilot_rows=bounded_rows,
        estimated_credits=estimated,
        ceiling_credits=ceiling_credits,
        within_ceiling=estimated <= ceiling_credits,
        live_calls_executed=0,
        mode="dry_run_estimate_only",
    )


def build_invent_payload(template_count: int, seed: int) -> Dict[str, Any]:
    """Payload specification for Adaption Invent (free-form note/admin templates)."""
    return {
        "endpoint": "adaption.datasets.invent",
        "dataset_role": "free_form_templates_pilot",
        "row_count": template_count,
        "seed": seed,
        "schema": {
            "template_id": "string",
            "note_section": "string",
            "synthetic_administrative_prompt": "string",
        },
        "constraints": [
            "100% synthetic data only; zero real patient identifiers",
            "Do not emit truth labels or clinical prescribing rules",
        ],
    }


def build_create_and_adapt_payload(
    pilot_rows: List[Dict[str, Any]],
    dataset_name: str,
) -> Dict[str, Any]:
    """Payload specification for Adaption Create + Adapt controlled prompt rephrasing."""
    return {
        "create": {
            "endpoint": "adaption.datasets.create",
            "name": dataset_name,
            "rows": [
                {
                    "source_id": row["source_id"],
                    "pair_group": row["pair_group"],
                    "prompt": row["prompt"],
                }
                for row in pilot_rows
            ],
        },
        "adapt": {
            "endpoint": "adaption.datasets.adapt",
            "dataset_name": dataset_name,
            "preserve_columns": ["source_id", "pair_group"],
            "deduplicate": False,
            "recipe_specification": {
                "recipes": {
                    "prompt_rephrase": True,
                }
            },
        },
    }


def _extract_invariants(text: str) -> Dict[str, Any]:
    lower = text.lower()
    return {
        "dates": sorted(set(DATE_RE.findall(text))),
        "drugs": sorted(d for d in DRUG_TERMS if d in lower),
        "has_family_subject": any(t in lower for t in FAMILY_TERMS),
        "has_negation": any(t in lower for t in NEGATION_TERMS),
        "has_uncertainty": any(t in lower for t in UNCERTAINTY_TERMS),
    }


def verify_paraphrase_invariants(original: str, candidate: str) -> Tuple[bool, List[str]]:
    """Checks subject, dates, drugs, negation, and uncertainty against the original input.

    Returns `(ok, reasons)`. Any mismatch sends the sample to quarantine for human review.
    """
    orig = _extract_invariants(original)
    cand = _extract_invariants(candidate)
    reasons: List[str] = []

    if orig["dates"] != cand["dates"]:
        reasons.append(f"date_drift:{orig['dates']}!={cand['dates']}")
    if orig["drugs"] != cand["drugs"]:
        reasons.append(f"drug_drift:{orig['drugs']}!={cand['drugs']}")
    if orig["has_family_subject"] != cand["has_family_subject"]:
        reasons.append(
            f"subject_drift:family={orig['has_family_subject']}->{cand['has_family_subject']}"
        )
    if orig["has_negation"] != cand["has_negation"]:
        reasons.append(f"negation_drift:{orig['has_negation']}->{cand['has_negation']}")
    if orig["has_uncertainty"] != cand["has_uncertainty"]:
        reasons.append(
            f"uncertainty_drift:{orig['has_uncertainty']}->{cand['has_uncertainty']}"
        )
    if "safe to prescribe" in candidate.lower() or "confirmed allergy" in candidate.lower():
        reasons.append("prohibited_clinical_claim_introduced")

    return (len(reasons) == 0, reasons)


def offline_rephrase_note(text: str, variant_index: int) -> str:
    """Deterministic offline paraphrase preserving subject, dates, drugs, negation, uncertainty."""
    replacements: List[Tuple[str, str]] = (
        [
            ("Allergies reviewed:", "Allergy review:"),
            ("Patient reports developing a diffuse maculopapular rash", "Patient states a widespread rash appeared"),
            ("reaction was not formally evaluated or confirmed", "reaction remains unconfirmed without formal evaluation"),
            ("No known drug allergies reported at today's visit.", "No known drug allergies noted at this encounter."),
            ("explicitly denies", "clearly denies"),
            ("patient's mother had a rash", "mother experienced a rash"),
        ]
        if variant_index % 2 == 0
        else [
            ("Allergies reviewed:", "Documented allergies:"),
            ("Patient reports developing a diffuse maculopapular rash", "Patient recounts a diffuse rash"),
            ("reaction was not formally evaluated or confirmed", "unconfirmed event without formal allergy testing"),
            ("No known drug allergies reported at today's visit.", "No known drug allergies documented during visit."),
            ("explicitly denies", "firmly denies"),
            ("patient's mother had a rash", "patient's mother developed a rash"),
        ]
    )
    out = text
    for old, new in replacements:
        if old in out:
            out = out.replace(old, new, 1)
    return out


def run_optional_adaption_pilot(
    pilot_rows: List[Dict[str, Any]],
    *,
    enabled: bool = False,
    api_key: Optional[str] = None,
    ceiling_credits: int = 1000,
) -> Dict[str, Any]:
    """Runs dry-run credit estimation and either offline fallback or guarded remote request."""
    estimate = estimate_adaption_credits(
        len(pilot_rows), pilot_max_rows=24, ceiling_credits=ceiling_credits
    )
    if enabled:
        if not api_key:
            raise RuntimeError(
                "Adaption Labs flag enabled but ADAPTION_API_KEY is not configured; refusing live call."
            )
        if not estimate.within_ceiling:
            raise RuntimeError(
                f"Estimated Adaption Labs credits ({estimate.estimated_credits}) exceed ceiling ({ceiling_credits})."
            )
        raise RuntimeError(
            "Live Adaption Labs network execution is disabled in Phase 4 offline mode; use offline fallback."
        )

    invent_spec = build_invent_payload(template_count=4, seed=20261215)
    adapt_spec = build_create_and_adapt_payload(
        pilot_rows[: estimate.pilot_rows], dataset_name="chartlock-phase4-pilot"
    )
    return {
        "enabled": False,
        "mode": "offline_deterministic_fallback",
        "credits_spent": 0,
        "estimate": estimate.__dict__,
        "invent_recipe_preview": invent_spec,
        "create_and_adapt_recipe_preview": {
            "dataset_name": adapt_spec["create"]["name"],
            "pilot_row_count": len(adapt_spec["create"]["rows"]),
            "deduplicate": adapt_spec["adapt"]["deduplicate"],
            "prompt_rephrase": adapt_spec["adapt"]["recipe_specification"]["recipes"]["prompt_rephrase"],
        },
    }
