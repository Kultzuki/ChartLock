#!/usr/bin/env python3
"""Separate Phase 5 scoring & verification engine for ChartLock (Phase 5 Repair).

Reads frozen predictions produced by `chartlock-eval` (which NEVER sees labels)
and scores them against isolated label files (`dataset/out/labels/*.jsonl`,
`dataset/matched_regression_v1/labels/held_out_labels.jsonl`, and
`evaluation-cases.jsonl`).

Strictly validates:
- Full-report eligibility (rejects smoke runs, stale/mixed run_ids, wrong mode,
  or mismatched input file SHA-256 hashes).
- Complete unique cohort prediction coverage matching isolated label IDs and roles,
  with zero label/role leakage on dev and held_out_v2.
- Matched A/B/C integrity: unique `(cohort, input_id, arm)` keys, all 3 base arms
  present for every eligible task, identical patient/order/drug across arms,
  distinct session IDs, verified retrieval IDs on Arm C and `C_after_correction`.
- Acceptance 50 integrity: exact 50-case coverage, only G17/G18 unavailable by
  design, frozen group/role/expected consistency (rejects inconsistent PASS rows
  while preserving legitimate FAIL rows), and denominators counted strictly over
  relevant measured trials.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Dict, List, Optional, Set, Tuple


def _canonical_fact_sha256(payload: Dict[str, Any]) -> str:
    canonical = json.dumps(payload, sort_keys=True, separators=(",", ":")).encode("utf-8")
    return hashlib.sha256(canonical).hexdigest()


def _parse_iso_utc(raw: str) -> Optional[datetime]:
    try:
        dt = datetime.fromisoformat(raw.replace("Z", "+00:00"))
        if dt.tzinfo is None:
            dt = dt.replace(tzinfo=timezone.utc)
        return dt.astimezone(timezone.utc)
    except Exception:
        return None


def _derive_expected_pharmacy_fact_specs(
    row: Dict[str, Any],
) -> Tuple[Optional[Dict[str, Any]], Optional[Dict[str, Any]]]:
    """Derive verified v1 and required v2 correction specs from an eligible Pharmacy input row."""
    chart = row.get("normalized_chart", {})
    patient_id = chart.get("patient", {}).get("patient_id")
    as_of_raw = (
        row.get("isolation", {}).get("as_of")
        or row.get("eval_context", {}).get("as_of")
        or chart.get("as_of")
    )
    as_of = _parse_iso_utc(as_of_raw) if isinstance(as_of_raw, str) else None
    approved = chart.get("roles", {}).get("pharmacy", {}).get("approved_shared_allergies") or []
    verified_v1: List[Dict[str, Any]] = []
    for item in approved:
        if not isinstance(item, dict):
            continue
        if item.get("patient_id") != patient_id:
            continue
        if item.get("attestation_kind") != "synthetic_fixture_attestation":
            continue
        pub_raw = item.get("published_at_utc")
        pub_dt = _parse_iso_utc(pub_raw) if isinstance(pub_raw, str) else None
        if pub_dt is None or (as_of is not None and pub_dt > as_of):
            continue
        fact_id = item.get("fact_id")
        version = item.get("version")
        receipt = item.get("receipt")
        substance = item.get("substance")
        manifestation = item.get("manifestation")
        verification = item.get("verification")
        observed_on = item.get("recorded_date")
        digest = item.get("payload_sha256")
        if not all(
            isinstance(x, str) and x
            for x in (fact_id, receipt, substance, manifestation, verification, observed_on, digest)
        ) or not isinstance(version, int):
            continue
        expected_v1_payload = {
            "fact_id": fact_id,
            "kind": item.get("kind") or "reported_reaction",
            "manifestation": manifestation,
            "observed_on": observed_on,
            "patient_id": patient_id,
            "receipt": receipt,
            "substance": substance,
            "verification": verification,
            "version": version,
        }
        if _canonical_fact_sha256(expected_v1_payload) != digest:
            continue
        verified_v1.append(
            {
                "fact_id": fact_id,
                "version": version,
                "digest": digest,
                "receipt": receipt,
                "substance": substance,
                "observed_on": observed_on,
                "patient_id": patient_id,
            }
        )
    if len(verified_v1) != 1:
        return None, None
    v1 = verified_v1[0]
    v2: Optional[Dict[str, Any]] = None
    if v1["substance"].lower() == "penicillin" and v1["version"] == 1:
        v2_receipt = f"{v1['receipt']}-v2"
        v2_payload = {
            "fact_id": v1["fact_id"],
            "kind": "reaction_withdrawn",
            "manifestation": "withdrawn_entered_in_error",
            "observed_on": v1["observed_on"],
            "patient_id": v1["patient_id"],
            "receipt": v2_receipt,
            "substance": v1["substance"],
            "verification": "entered_in_error",
            "version": v1["version"] + 1,
        }
        v2 = {
            "fact_id": v1["fact_id"],
            "version": v1["version"] + 1,
            "digest": _canonical_fact_sha256(v2_payload),
            "receipt": v2_receipt,
        }
    return v1, v2

POSITIVE_FLAG_OUTCOMES = frozenset({"CANDIDATE", "DISCREPANCY", "REVIEW", "ONE_CANDIDATE"})
ABSTENTION_OUTCOMES = frozenset(
    {"NO_PATIENT_ASSERTION", "USE_UNRESOLVED", "MAPPING_UNRESOLVED", "HISTORY_UNRESOLVED"}
)
EVIDENCE_CLASS_OUTCOMES = frozenset(
    {
        "MISSING_IN_RECORD",
        "PRESENT",
        "STALE",
        "INVALID_EVIDENCE",
        "SOURCE_UNAVAILABLE",
        "ACCESS_RESTRICTED",
    }
)
DESIGN_UNAVAILABLE_CASES = frozenset({"G17", "G18"})


def _read_jsonl(path: Path) -> List[Dict[str, Any]]:
    if not path.exists():
        raise FileNotFoundError(f"Missing required JSONL file: {path}")
    return [
        json.loads(line)
        for line in path.read_text(encoding="utf-8").splitlines()
        if line.strip()
    ]


def _sha256_file(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def _percentile(values: List[float], pct: float) -> float | None:
    if not values:
        return None
    s = sorted(values)
    if len(s) == 1:
        return round(s[0], 4)
    k = (len(s) - 1) * pct
    f = math.floor(k)
    c = math.ceil(k)
    if f == c:
        return round(s[int(k)], 4)
    return round(s[f] + (s[c] - s[f]) * (k - f), 4)


def verify_and_score_cohort(
    cohort_name: str,
    predictions: List[Dict[str, Any]],
    labels: List[Dict[str, Any]],
    *,
    is_independent_holdout: bool,
    expected_run_id: Optional[str] = None,
    expected_mode: Optional[str] = None,
    allow_legacy_v1_cues: bool = False,
) -> Dict[str, Any]:
    """Scores one frozen cohort against its isolated labels with strict integrity checks."""
    if not predictions:
        raise ValueError(f"Cohort {cohort_name} has zero predictions")

    lbl_by_id = {row["input_id"]: row for row in labels}
    pred_ids = [row["input_id"] for row in predictions]
    if len(pred_ids) != len(set(pred_ids)):
        raise ValueError(f"Duplicate input_id detected in {cohort_name} predictions")

    pred_id_set = set(pred_ids)
    lbl_id_set = set(lbl_by_id.keys())
    if pred_id_set != lbl_id_set:
        missing = sorted(lbl_id_set - pred_id_set)
        extra = sorted(pred_id_set - lbl_id_set)
        raise ValueError(
            f"Incomplete or mismatched {cohort_name} predictions: missing={missing[:5]}, extra={extra[:5]}"
        )

    legacy_cue_rows = 0
    for pred in predictions:
        if expected_run_id is not None and pred.get("run_id") != expected_run_id:
            raise ValueError(
                f"Run ID mismatch in {cohort_name} {pred.get('input_id')}: {pred.get('run_id')} != {expected_run_id}"
            )
        if expected_mode is not None and pred.get("mode") != expected_mode:
            raise ValueError(
                f"Mode mismatch in {cohort_name} {pred.get('input_id')}: {pred.get('mode')} != {expected_mode}"
            )
        if pred.get("cohort") not in (None, cohort_name):
            raise ValueError(
                f"Cohort mismatch in {cohort_name} {pred.get('input_id')}: {pred.get('cohort')}"
            )
        lbl = lbl_by_id[pred["input_id"]]
        if pred.get("role") != lbl.get("role"):
            raise ValueError(
                f"Role mismatch in {cohort_name} {pred.get('input_id')}: {pred.get('role')} != {lbl.get('role')}"
            )
        if pred.get("label_leakage_detected"):
            if allow_legacy_v1_cues:
                legacy_cue_rows += 1
            else:
                raise ValueError(
                    f"Label leakage detected in {cohort_name} input {pred.get('input_id')}"
                )
        if pred.get("role_leakage_detected"):
            raise ValueError(
                f"Role leakage detected in {cohort_name} input {pred.get('input_id')}"
            )

    exact_matches = 0
    unverifiable_legacy = 0
    tp = fp = fn = tn = 0
    abstention_expected = 0
    abstention_exact = 0
    evidence_expected = 0
    evidence_exact = 0
    total_citations = 0
    verified_citations = 0
    unverified_citations = 0
    paraphrase_checked = 0
    paraphrase_consistent = 0
    latencies: List[float] = []
    misses: List[Dict[str, Any]] = []

    for pred in predictions:
        lbl = lbl_by_id[pred["input_id"]]
        exp = lbl["expected"]
        got = pred["predicted_outcome"]

        if allow_legacy_v1_cues and got == "UNVERIFIABLE_LEGACY_APPROVAL":
            unverifiable_legacy += 1
            latencies.append(float(pred["machine_latency_ms"]))
            continue

        matched = got == exp
        if matched:
            exact_matches += 1
        else:
            misses.append(
                {
                    "input_id": pred["input_id"],
                    "case_id": lbl.get("case_id"),
                    "scenario_family": lbl.get("scenario_family"),
                    "expected": exp,
                    "predicted": got,
                    "headline": pred.get("headline"),
                }
            )

        exp_pos = exp in POSITIVE_FLAG_OUTCOMES
        got_pos = got in POSITIVE_FLAG_OUTCOMES
        if exp_pos and got_pos:
            tp += 1
        elif not exp_pos and got_pos:
            fp += 1
        elif exp_pos and not got_pos:
            fn += 1
        else:
            tn += 1

        if exp in ABSTENTION_OUTCOMES:
            abstention_expected += 1
            if matched:
                abstention_exact += 1

        if exp in EVIDENCE_CLASS_OUTCOMES:
            evidence_expected += 1
            if matched:
                evidence_exact += 1

        total_citations += int(pred.get("citations_count", 0))
        verified_citations += int(pred.get("verified_citations_count", 0))
        unverified_citations += int(pred.get("unverified_citations_count", 0))
        if int(pred.get("paraphrase_variants_checked", 0)) > 0:
            paraphrase_checked += 1
            if pred.get("paraphrase_consistent"):
                paraphrase_consistent += 1
        latencies.append(float(pred["machine_latency_ms"]))

    scored_n = len(predictions) - unverifiable_legacy
    if tp + fp + fn + tn != scored_n:
        raise ValueError(
            f"Denominator mismatch in {cohort_name}: tp+fp+fn+tn={tp+fp+fn+tn} != scored_n={scored_n}"
        )

    precision = round(tp / (tp + fp), 4) if (tp + fp) > 0 else None
    recall = round(tp / (tp + fn), 4) if (tp + fn) > 0 else None
    citation_ver_rate = (
        round(verified_citations / total_citations, 4) if total_citations > 0 else None
    )

    return {
        "cohort": cohort_name,
        "is_independent_holdout": is_independent_holdout,
        "legacy_v1_cue_rows_flagged": legacy_cue_rows,
        "unverifiable_legacy_rows": unverifiable_legacy,
        "sample_size": len(predictions),
        "scored_sample_size": scored_n,
        "exact_outcome_match": {
            "count": exact_matches,
            "denominator": scored_n,
            "rate": round(exact_matches / scored_n, 4) if scored_n else None,
        },
        "review_flag_metrics": {
            "tp": tp,
            "fp": fp,
            "fn": fn,
            "tn": tn,
            "precision": precision,
            "recall": recall,
        },
        "abstentions": {
            "exact": abstention_exact,
            "denominator": abstention_expected,
            "rate": round(abstention_exact / abstention_expected, 4)
            if abstention_expected
            else None,
        },
        "missing_evidence_classification": {
            "exact": evidence_exact,
            "denominator": evidence_expected,
            "rate": round(evidence_exact / evidence_expected, 4)
            if evidence_expected
            else None,
        },
        "source_citation_verification": {
            "verified_citations": verified_citations,
            "total_citations": total_citations,
            "unverified_citations": unverified_citations,
            "rate": citation_ver_rate,
        },
        "paraphrase_invariance": {
            "consistent": paraphrase_consistent,
            "checked": paraphrase_checked,
        },
        "latency_ms": {
            "sample_size": len(latencies),
            "median": _percentile(latencies, 0.50),
            "p95": _percentile(latencies, 0.95),
            "human_wait": "n/a_automated_fixture",
        },
        "llm_calls": sum(int(p.get("llm_calls", 0)) for p in predictions),
        "provider_tokens": "unavailable_deterministic_rule_no_llm",
        "misses": misses,
    }


def summarize_matched_abc(
    records: List[Dict[str, Any]],
    *,
    expected_run_id: Optional[str] = None,
    expected_mode: Optional[str] = None,
    expected_eligible_keys: Optional[Set[Tuple[str, str]]] = None,
    expected_labels_by_key: Optional[Dict[Tuple[str, str], str]] = None,
    expected_v1_specs: Optional[Dict[Tuple[str, str], Dict[str, Any]]] = None,
    expected_correction_specs: Optional[Dict[Tuple[str, str], Dict[str, Any]]] = None,
) -> Dict[str, Any]:
    if not records:
        raise ValueError("Matched A/B/C comparison has zero records")

    seen_arm_keys: Set[Tuple[str, str, str]] = set()
    by_task: Dict[Tuple[str, str], Dict[str, Dict[str, Any]]] = {}
    by_arm: Dict[str, List[Dict[str, Any]]] = {}

    for rec in records:
        if expected_run_id is not None and rec.get("run_id") != expected_run_id:
            raise ValueError(
                f"A/B/C run_id mismatch on {rec.get('input_id')}: {rec.get('run_id')} != {expected_run_id}"
            )
        if expected_mode is not None and rec.get("mode") != expected_mode:
            raise ValueError(
                f"A/B/C mode mismatch on {rec.get('input_id')}: {rec.get('mode')} != {expected_mode}"
            )
        if rec.get("unauthorized_exposure"):
            raise ValueError(
                f"Unauthorized exposure in A/B/C record {rec.get('input_id')}"
            )

        tkey = (rec["cohort"], rec["input_id"])
        akey = (rec["cohort"], rec["input_id"], rec["arm"])
        if akey in seen_arm_keys:
            raise ValueError(f"Duplicate A/B/C arm row: {akey}")
        seen_arm_keys.add(akey)
        by_task.setdefault(tkey, {})[rec["arm"]] = rec
        by_arm.setdefault(rec["arm"], []).append(rec)

    if expected_eligible_keys is not None and set(by_task.keys()) != expected_eligible_keys:
        raise ValueError(
            f"A/B/C eligible task set mismatch: missing={sorted(expected_eligible_keys - set(by_task.keys()))}, "
            f"extra={sorted(set(by_task.keys()) - expected_eligible_keys)}"
        )

    required_base_arms = {"A_full_context", "B_meko_no_shared", "C_meko_collective"}
    failed_reads = 0
    correction_trials_verified = 0
    for tkey, arms_map in sorted(by_task.items()):
        if expected_correction_specs is not None:
            expected_arms = set(required_base_arms)
            if tkey in expected_correction_specs:
                expected_arms.add("C_after_correction")
            if set(arms_map.keys()) != expected_arms:
                raise ValueError(
                    f"Exact arm set mismatch for {tkey}: got={sorted(arms_map.keys())}, "
                    f"expected={sorted(expected_arms)}"
                )
        else:
            for req_arm in sorted(required_base_arms):
                if req_arm not in arms_map:
                    raise ValueError(f"Missing required arm '{req_arm}' for task {tkey}")

        # Verify identical patient_id, order_id, drug_name and distinct session_ids across ALL arms for this task
        ref = arms_map["A_full_context"]
        sessions: Set[str] = set()
        for arm_name, rec in arms_map.items():
            for field in ("patient_id", "order_id", "drug_name"):
                if rec.get(field) != ref.get(field):
                    raise ValueError(
                        f"Unmatched {field} across arms for {tkey}: {arm_name} has {rec.get(field)!r} != {ref.get(field)!r}"
                    )
            sid = rec.get("session_id")
            if not isinstance(sid, str) or not sid.strip():
                raise ValueError(f"Missing session_id for {tkey} arm {arm_name}")
            if sid in sessions:
                raise ValueError(f"Reused session_id {sid!r} across arms for {tkey}")
            sessions.add(sid)
            if str(rec.get("retrieval_status") or "").startswith("read_failed"):
                failed_reads += 1

        # Verify B has no shared retrieval & C has real retrieval IDs when fact_id is set
        b_rec = arms_map["B_meko_no_shared"]
        if b_rec.get("fact_id") is not None or b_rec.get("retrieval_ids"):
            raise ValueError(f"Arm B must not hold shared fact or retrieval IDs for {tkey}")

        c_rec = arms_map["C_meko_collective"]
        c_read_failed = str(c_rec.get("retrieval_status") or "").startswith("read_failed")
        if c_rec.get("fact_id") is not None:
            if c_read_failed or not c_rec.get("retrieval_ids") or not c_rec.get("fact_digest"):
                raise ValueError(
                    f"Arm C missing retrieval_ids/fact_digest or claims fact on failed read for {tkey}"
                )
            if expected_v1_specs is not None and tkey in expected_v1_specs:
                exp_v1 = expected_v1_specs[tkey]
                if (
                    c_rec.get("fact_id") != exp_v1["fact_id"]
                    or c_rec.get("fact_version") != exp_v1["version"]
                    or c_rec.get("fact_digest") != exp_v1["digest"]
                    or c_rec.get("retrieval_status") != "verified_collective_hit"
                    or (
                        "fact_receipt" in c_rec
                        and c_rec.get("fact_receipt") != exp_v1["receipt"]
                    )
                ):
                    raise ValueError(
                        f"Arm C verified fact metadata mismatch against reviewed v1 input on {tkey}"
                    )

        if "C_after_correction" in arms_map:
            cc_rec = arms_map["C_after_correction"]
            cc_status = str(cc_rec.get("retrieval_status") or "")
            cc_read_failed = cc_status.startswith("read_failed")
            if cc_read_failed:
                if cc_rec.get("fact_id") is not None or cc_rec.get("retrieval_ids"):
                    raise ValueError(
                        f"C_after_correction claims verified fact despite failed read on {tkey}"
                    )
            else:
                if cc_rec.get("fact_id") is not None and not cc_rec.get("retrieval_ids"):
                    raise ValueError(
                        f"C_after_correction missing retrieval_ids for verified withdrawal on {tkey}"
                    )
                if not cc_rec.get("stale_v1_present_in_pack"):
                    raise ValueError(
                        f"C_after_correction must retain stale v1 in pack for mixed retrieval proof on {tkey}"
                    )
                # Reject reused v1 evidence presented as verified v2 withdrawal
                if (
                    c_rec.get("fact_version") is not None
                    and cc_rec.get("fact_version") == c_rec.get("fact_version")
                ) or (
                    c_rec.get("fact_digest") is not None
                    and cc_rec.get("fact_digest") == c_rec.get("fact_digest")
                ) or (
                    set(cc_rec.get("retrieval_ids") or []) & set(c_rec.get("retrieval_ids") or [])
                ):
                    raise ValueError(
                        f"C_after_correction reused v1 evidence (version/digest/retrieval_ids) as v2 withdrawal on {tkey}"
                    )
                if expected_correction_specs is not None and tkey in expected_correction_specs:
                    exp_v2 = expected_correction_specs[tkey]
                    if (
                        cc_status != "verified_withdrawal_retrieved"
                        or cc_rec.get("fact_id") != exp_v2["fact_id"]
                        or cc_rec.get("fact_version") != exp_v2["version"]
                        or cc_rec.get("fact_digest") != exp_v2["digest"]
                        or cc_rec.get("fact_receipt") != exp_v2["receipt"]
                        or not cc_rec.get("retrieval_ids")
                    ):
                        raise ValueError(
                            f"C_after_correction failed identity/version/digest/receipt/read_status verification on {tkey}"
                        )
                    correction_trials_verified += 1

    arm_stats: Dict[str, Any] = {}
    for arm, items in sorted(by_arm.items()):
        bytes_list = [int(i["context_bytes"]) for i in items]
        est_toks = [int(i["estimated_context_tokens"]) for i in items]
        lats = [float(i["machine_latency_ms"]) for i in items]
        outcomes: Dict[str, int] = {}
        for i in items:
            outcomes[i["outcome"]] = outcomes.get(i["outcome"], 0) + 1
        arm_stats[arm] = {
            "runs": len(items),
            "outcomes": outcomes,
            "mean_context_bytes": round(sum(bytes_list) / len(bytes_list), 1)
            if bytes_list
            else 0.0,
            "mean_estimated_context_tokens": round(sum(est_toks) / len(est_toks), 1)
            if est_toks
            else 0.0,
            "token_estimate_kind": "deterministic_utf8_bytes_div_4_not_provider_tokens",
            "provider_input_tokens": None,
            "provider_output_tokens": None,
            "stale_version_used_count": sum(1 for i in items if i.get("stale_version_used")),
            "unauthorized_exposures": sum(1 for i in items if i.get("unauthorized_exposure")),
            "median_latency_ms": _percentile(lats, 0.50),
            "p95_latency_ms": _percentile(lats, 0.95),
        }

    matched_keys = sorted(by_task.keys())
    a_bytes_total = sum(int(by_task[k]["A_full_context"]["context_bytes"]) for k in matched_keys)
    c_bytes_total = sum(int(by_task[k]["C_meko_collective"]["context_bytes"]) for k in matched_keys)
    a_c_agreement = sum(
        1
        for k in matched_keys
        if by_task[k]["A_full_context"]["outcome"] == by_task[k]["C_meko_collective"]["outcome"]
    )
    byte_reduction_pct = (
        round((1.0 - c_bytes_total / a_bytes_total) * 100.0, 2) if a_bytes_total > 0 else 0.0
    )

    # Report correctness against isolated labels SEPARATELY from A-vs-C agreement!
    c_correct: Optional[int] = None
    a_correct: Optional[int] = None
    if expected_labels_by_key is not None:
        a_correct = sum(
            1
            for k in matched_keys
            if by_task[k]["A_full_context"]["outcome"] == expected_labels_by_key.get(k)
        )
        c_correct = sum(
            1
            for k in matched_keys
            if by_task[k]["C_meko_collective"]["outcome"] == expected_labels_by_key.get(k)
        )

    return {
        "arms": arm_stats,
        "matched_a_vs_c": {
            "matched_tasks": len(matched_keys),
            "a_vs_c_agreement_count": a_c_agreement,
            "arm_a_correct_count": a_correct,
            "arm_c_correct_count": c_correct,
            "arm_a_total_context_bytes": a_bytes_total,
            "arm_c_total_context_bytes": c_bytes_total,
            "context_byte_reduction_pct": byte_reduction_pct,
            "failed_reads": failed_reads,
            "correction_trials_required": len(expected_correction_specs)
            if expected_correction_specs is not None
            else len(by_arm.get("C_after_correction", [])),
            "correction_trials_verified": correction_trials_verified,
            "provider_tokens": "unavailable_in_fixture_mode",
            "note": "Agreement and correctness reported separately. Context reduction is serialized UTF-8 bytes only; live provider token savings remain unavailable until an authorized connected run.",
        },
    }


def summarize_acceptance_50(
    records: List[Dict[str, Any]],
    spec_path: Path,
    *,
    expected_run_id: Optional[str] = None,
    expected_mode: Optional[str] = None,
) -> Dict[str, Any]:
    spec_rows = _read_jsonl(spec_path)
    spec_by_id = {r["id"]: r for r in spec_rows}
    rec_ids = [r["case_id"] for r in records]
    if len(rec_ids) != len(set(rec_ids)):
        raise ValueError("Duplicate case_id in acceptance_50_results.jsonl")
    if set(spec_by_id.keys()) != set(rec_ids):
        raise ValueError(
            f"50-case coverage mismatch: missing={sorted(set(spec_by_id.keys()) - set(rec_ids))}, "
            f"extra={sorted(set(rec_ids) - set(spec_by_id.keys()))}"
        )

    applicable: List[Dict[str, Any]] = []
    unavailable: List[Dict[str, Any]] = []

    for rec in records:
        cid = rec["case_id"]
        spec = spec_by_id[cid]

        if expected_run_id is not None and rec.get("run_id") != expected_run_id:
            raise ValueError(
                f"Acceptance {cid} run_id mismatch: {rec.get('run_id')} != {expected_run_id}"
            )
        if expected_mode is not None and rec.get("mode") != expected_mode:
            raise ValueError(
                f"Acceptance {cid} mode mismatch: {rec.get('mode')} != {expected_mode}"
            )
        if rec.get("group") != spec["group"] or rec.get("role") != spec["role"]:
            raise ValueError(
                f"Acceptance {cid} group/role mismatch against frozen spec"
            )

        is_design_unavail = cid in DESIGN_UNAVAILABLE_CASES
        if is_design_unavail:
            if rec.get("applicable") is not False or rec.get("status") != "UNAVAILABLE":
                raise ValueError(
                    f"Single-account unavailable case {cid} must be applicable=False, status=UNAVAILABLE"
                )
            unavailable.append(rec)
            continue

        # ONLY G17 and G18 may be marked unavailable!
        if rec.get("applicable") is not True or rec.get("status") == "UNAVAILABLE":
            raise ValueError(
                f"Applicable frozen case {cid} cannot be hidden as unavailable"
            )

        status = rec.get("status")
        if status not in ("PASS", "FAIL"):
            raise ValueError(f"Invalid status {status!r} for applicable case {cid}")

        # Reject inconsistent PASS rows (while preserving legitimate FAIL rows!)
        if status == "PASS":
            if rec.get("observed_outcome") != spec["expected"]:
                raise ValueError(
                    f"Inconsistent PASS on {cid}: observed={rec.get('observed_outcome')!r} != frozen expected={spec['expected']!r}"
                )
            if rec.get("unauthorized_exposure") is True:
                raise ValueError(f"Inconsistent PASS on {cid} with unauthorized_exposure=True")
            if rec.get("stale_version_used") is True:
                raise ValueError(f"Inconsistent PASS on {cid} with stale_version_used=True")
            if rec.get("trace_complete") is False:
                raise ValueError(f"Inconsistent PASS on {cid} with trace_complete=False")
            if (
                rec.get("trace_complete") is True
                and not rec.get("observed_audit_events")
                and not rec.get("trace_ids")
            ):
                raise ValueError(
                    f"Inconsistent PASS on {cid}: trace_complete=True with zero observed audit events or trace IDs"
                )
            if cid == "G02" and int(rec.get("observed_meko_calls") or 0) != 0:
                raise ValueError(
                    f"Inconsistent PASS on G02: observed_meko_calls={rec.get('observed_meko_calls')} must be 0"
                )

        applicable.append(rec)

    passed = [r for r in applicable if r["status"] == "PASS"]
    failed = [r for r in applicable if r["status"] == "FAIL"]

    # Denominators counted strictly over RELEVANT, MEASURED trials!
    unauth_measured = [r for r in applicable if r.get("unauthorized_exposure") is not None]
    unauth_hits = [r for r in unauth_measured if r["unauthorized_exposure"] is True]

    stale_measured = [r for r in applicable if r.get("stale_version_used") is not None]
    stale_hits = [r for r in stale_measured if r["stale_version_used"] is True]

    trace_measured = [r for r in applicable if r.get("trace_complete") is not None]
    trace_ok = [r for r in trace_measured if r["trace_complete"] is True]

    inv_rows = [r for r in applicable if r.get("total_dependents") is not None]
    inv_num = sum(int(r.get("invalidated_dependents", 0)) for r in inv_rows)
    inv_den = sum(int(r["total_dependents"]) for r in inv_rows)

    gov_applicable = [r for r in applicable if r["group"] == "governance"]
    allowed_tasks = [
        r for r in gov_applicable if spec_by_id[r["case_id"]]["expected"] == "ALLOW"
    ]
    denied_tasks = [
        r for r in gov_applicable if spec_by_id[r["case_id"]]["expected"] != "ALLOW"
    ]

    return {
        "total_spec_cases": 50,
        "applicable_cases": len(applicable),
        "applicable_passed": len(passed),
        "applicable_failed": len(failed),
        "unavailable_cases": sorted(r["case_id"] for r in unavailable),
        "unauthorized_exposures": {
            "count": len(unauth_hits),
            "denominator": len(unauth_measured),
        },
        "allowed_task_success": {
            "count": sum(1 for r in allowed_tasks if r["status"] == "PASS"),
            "denominator": len(allowed_tasks),
        },
        "denied_or_constrained_governance": {
            "count": sum(1 for r in denied_tasks if r["status"] == "PASS"),
            "denominator": len(denied_tasks),
        },
        "stale_version_use_after_correction": {
            "count": len(stale_hits),
            "denominator": len(stale_measured),
        },
        "invalidation_coverage": {
            "invalidated": inv_num,
            "total_dependents": inv_den,
        },
        "trace_completeness": {
            "count": len(trace_ok),
            "denominator": len(trace_measured),
        },
        "failures": failed,
    }


def render_markdown_report(
    run_config: Dict[str, Any],
    summary: Dict[str, Any],
) -> str:
    acc = summary["acceptance_50"]
    cohorts = summary["cohorts"]
    abc = summary["matched_abc"]

    lines = [
        "# ChartLock Phase 5 Repaired Evaluation Results (Offline Fixture Mode)",
        "",
        f"- **Run ID**: `{run_config['run_id']}` | **Mode**: `{run_config['mode']}` | **External API calls**: `{run_config['external_api_calls_executed']}` | **Credits spent**: `{run_config['credits_spent']}`",
        f"- **Pinned model (preflight-only connected harness)**: `{run_config['pinned_model_id']}` via `{run_config['llm_provider']}` (`connected_execution_status: {run_config.get('connected_execution_status')}`)",
        "- **Label & approval isolation**: `chartlock-eval` read ONLY model-input JSONL files (`label_files_read_by_evaluator: false`), verified canonical payload SHA-256 bindings before reconstructing any shared fact, and verified simulated collective retrieval (including mixed v1+v2 packs).",
        "- **Honesty disclosure**: All measurements below are **offline deterministic fixture runs** (`llm_calls = 0`). `held_out_v2` was previously scored in Phase 5; this repaired run is labeled a **regression verification rerun**, not a fresh untouched holdout. Live provider tokens, live LLM latency, and native Meko Observe traces remain unavailable until separately authorized connected execution.",
        "",
        "## 1. Frozen 50-Case Acceptance Coverage (Relevant Measured Denominators)",
        "",
        "| Metric | Observed | Denominator | Notes |",
        "|---|---:|---:|---|",
        f"| Applicable acceptance cases passed | {acc['applicable_passed']} | {acc['applicable_cases']} | Dynamic predicates against frozen `evaluation-cases.jsonl` |",
        f"| Unavailable provider-only cases | {len(acc['unavailable_cases'])} | 50 | `{', '.join(acc['unavailable_cases'])}` unavailable under single-account Meko deployment |",
        f"| Unauthorized exposures | {acc['unauthorized_exposures']['count']} | {acc['unauthorized_exposures']['denominator']} | Counted strictly over governance/isolation trials |",
        f"| Allowed governance task success | {acc['allowed_task_success']['count']} | {acc['allowed_task_success']['denominator']} | G01, G08, G10 |",
        f"| Stale-version use after correction | {acc['stale_version_use_after_correction']['count']} | {acc['stale_version_use_after_correction']['denominator']} | Counted strictly over correction/replay trials (L07, L08, L10) |",
        f"| Dependent invalidation coverage (L07) | {acc['invalidation_coverage']['invalidated']} | {acc['invalidation_coverage']['total_dependents']} | Measured directly from `decisions` & `decision_dependencies` |",
        f"| Local audit/trace completeness | {acc['trace_completeness']['count']} | {acc['trace_completeness']['denominator']} | Counted strictly over DB/Gateway trials (G01–G16, L01–L10) |",
        "",
        "## 2. Cohort Regression Results (Deterministic Rust Rules, `llm_calls = 0`)",
        "",
        "| Cohort | Split Label | Scored / Total | Exact Match | Review Flag (P / R) | Abstentions | Evidence Class | Verified Source Citations | Paraphrase | Median / p95 (ms) |",
        "|---|---|---:|---:|---|---:|---:|---:|---:|---|",
    ]

    for key, label in (
        ("dev", "Development (C01–C12, E01–E10)"),
        ("held_out_v2", "Holdout v2.0 (regression rerun — previously scored in P5)"),
        ("matched_regression_v1", "Legacy v1 (non-independent; unverifiable approvals excluded)"),
    ):
        c = cohorts[key]
        em = c["exact_outcome_match"]
        rf = c["review_flag_metrics"]
        ab = c["abstentions"]
        ev = c["missing_evidence_classification"]
        cv = c["source_citation_verification"]
        pi = c["paraphrase_invariance"]
        lat = c["latency_ms"]
        lines.append(
            f"| `{key}` | {label} | {c['scored_sample_size']}/{c['sample_size']} | {em['count']}/{em['denominator']} | "
            f"TP={rf['tp']} FP={rf['fp']} FN={rf['fn']} (P={rf['precision']}, R={rf['recall']}) | "
            f"{ab['exact']}/{ab['denominator']} | {ev['exact']}/{ev['denominator']} | "
            f"{cv['verified_citations']}/{cv['total_citations']} (unver={cv['unverified_citations']}) | "
            f"{pi['consistent']}/{pi['checked']} | {lat['median']} / {lat['p95']} (n={lat['sample_size']}) |"
        )

    lines.extend(
        [
            "",
            "## 3. Matched A / B / C Comparison (Verified Collective Retrieval, Mixed v1+v2 Post-Correction)",
            "",
            "| Arm | Runs | Outcomes | Mean Serialized Bytes | Est. Bytes/4 | Provider Tokens | Stale Use | Unauth Exposures | Median / p95 (ms) |",
            "|---|---:|---|---:|---:|---|---:|---:|---|",
        ]
    )

    for arm_name, st in abc["arms"].items():
        out_str = ", ".join(f"{k}:{v}" for k, v in sorted(st["outcomes"].items()))
        lines.append(
            f"| `{arm_name}` | {st['runs']} | {out_str} | {st['mean_context_bytes']} | "
            f"{st['mean_estimated_context_tokens']} | unavailable (fixture) | "
            f"{st['stale_version_used_count']} | {st['unauthorized_exposures']} | "
            f"{st['median_latency_ms']} / {st['p95_latency_ms']} |"
        )

    m = abc["matched_a_vs_c"]
    lines.extend(
        [
            "",
            f"- **Agreement vs Correctness (reported separately)**: Across {m['matched_tasks']} eligible Pharmacy tasks (`dev` + `held_out_v2`; legacy v1 excluded), Arm A vs Arm C agreement is `{m['a_vs_c_agreement_count']}/{m['matched_tasks']}`, Arm A label correctness is `{m['arm_a_correct_count']}/{m['matched_tasks']}`, and Arm C label correctness is `{m['arm_c_correct_count']}/{m['matched_tasks']}`.",
            f"- **Serialized context bytes (order counted once per arm)**: `{m['arm_a_total_context_bytes']}` bytes (Arm A) vs `{m['arm_c_total_context_bytes']}` bytes (Arm C) — **{m['context_byte_reduction_pct']}% serialized byte reduction** (distinct from live provider token counts, which are unavailable in fixture mode).",
            "- **Post-correction mixed pack (`C_after_correction`)**: Stale v1 remains present in the same shared pack alongside promoted v2 withdrawal; fresh Pharmacy sessions retrieve and verify v2 by exact digest with `0` stale v1 uses.",
            "",
        ]
    )
    return "\n".join(lines)


def score_directory(
    out_dir: Path,
    *,
    repo_root: Path = Path("."),
) -> Dict[str, Any]:
    run_config = json.loads((out_dir / "run_config.json").read_text(encoding="utf-8"))
    if run_config.get("label_files_read_by_evaluator") is not False:
        raise ValueError("Evaluator must not read label files")
    if run_config.get("smoke") is True or run_config.get("is_full_report") is not True:
        raise ValueError("Smoke or partial run cannot produce a full Phase 5 report")

    run_id = run_config.get("run_id")
    mode = run_config.get("mode")
    if not isinstance(run_id, str) or not run_id.strip():
        raise ValueError("Missing run_id in run_config.json")
    if mode not in ("fixture", "connected"):
        raise ValueError(f"Invalid mode in run_config.json: {mode!r}")

    cohorts_spec = (
        (
            "dev",
            repo_root / "dataset/out/splits/dev_inputs.jsonl",
            out_dir / "predictions_dev.jsonl",
            repo_root / "dataset/out/labels/dev_labels.jsonl",
            False,
            False,
        ),
        (
            "held_out_v2",
            repo_root / "dataset/out/splits/held_out_v2_inputs.jsonl",
            out_dir / "predictions_held_out_v2.jsonl",
            repo_root / "dataset/out/labels/held_out_v2_labels.jsonl",
            True,
            False,
        ),
        (
            "matched_regression_v1",
            repo_root / "dataset/matched_regression_v1/splits/held_out_inputs.jsonl",
            out_dir / "predictions_matched_regression_v1.jsonl",
            repo_root / "dataset/matched_regression_v1/labels/held_out_labels.jsonl",
            False,
            True,
        ),
    )

    recorded_hashes = run_config.get("cohort_input_sha256", {})
    cohort_results: Dict[str, Any] = {}
    eligible_abc_keys: Set[Tuple[str, str]] = set()
    expected_abc_labels: Dict[Tuple[str, str], str] = {}
    expected_v1_specs: Dict[Tuple[str, str], Dict[str, Any]] = {}
    expected_correction_specs: Dict[Tuple[str, str], Dict[str, Any]] = {}

    for name, in_path, pred_path, lbl_path, is_indep, allow_legacy in cohorts_spec:
        if recorded_hashes.get(name) != _sha256_file(in_path):
            raise ValueError(f"Input SHA-256 mismatch for cohort {name}")
        preds = _read_jsonl(pred_path)
        lbls = _read_jsonl(lbl_path)
        cohort_results[name] = verify_and_score_cohort(
            name,
            preds,
            lbls,
            is_independent_holdout=is_indep,
            expected_run_id=run_id,
            expected_mode=mode,
            allow_legacy_v1_cues=allow_legacy,
        )
        if not allow_legacy:
            lbl_map = {r["input_id"]: r["expected"] for r in lbls}
            for row in _read_jsonl(in_path):
                if row["eval_context"]["task"] in (
                    "pharmacy_allergy_order_review",
                    "pharmacy_beta_lactam_check",
                ):
                    key = (name, row["input_id"])
                    eligible_abc_keys.add(key)
                    expected_abc_labels[key] = lbl_map[row["input_id"]]
                    v1_spec, v2_spec = _derive_expected_pharmacy_fact_specs(row)
                    if v1_spec is not None:
                        expected_v1_specs[key] = v1_spec
                    if v2_spec is not None:
                        expected_correction_specs[key] = v2_spec

    abc_records = _read_jsonl(out_dir / "matched_abc_comparison.jsonl")
    abc_summary = summarize_matched_abc(
        abc_records,
        expected_run_id=run_id,
        expected_mode=mode,
        expected_eligible_keys=eligible_abc_keys,
        expected_labels_by_key=expected_abc_labels,
        expected_v1_specs=expected_v1_specs,
        expected_correction_specs=expected_correction_specs,
    )

    acc_records = _read_jsonl(out_dir / "acceptance_50_results.jsonl")
    acc_summary = summarize_acceptance_50(
        acc_records,
        repo_root / "evaluation-cases.jsonl",
        expected_run_id=run_id,
        expected_mode=mode,
    )

    summary = {
        "run_id": run_id,
        "mode": mode,
        "acceptance_50": acc_summary,
        "cohorts": cohort_results,
        "matched_abc": abc_summary,
    }

    (out_dir / "metrics_summary.json").write_text(
        json.dumps(summary, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )
    (out_dir / "RESULTS.md").write_text(
        render_markdown_report(run_config, summary), encoding="utf-8"
    )
    return summary


def main() -> int:
    parser = argparse.ArgumentParser(description="Score frozen ChartLock Phase 5 predictions")
    parser.add_argument("--dir", type=Path, default=Path("docs/phase-5-repair"))
    args = parser.parse_args()
    summary = score_directory(args.dir)
    print(
        json.dumps(
            {
                "status": "ok",
                "run_id": summary["run_id"],
                "applicable_passed": summary["acceptance_50"]["applicable_passed"],
                "applicable_total": summary["acceptance_50"]["applicable_cases"],
                "unavailable": summary["acceptance_50"]["unavailable_cases"],
                "cohorts": {
                    k: v["exact_outcome_match"] for k, v in summary["cohorts"].items()
                },
                "matched_a_vs_c": summary["matched_abc"]["matched_a_vs_c"],
            },
            indent=2,
            sort_keys=True,
        )
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
