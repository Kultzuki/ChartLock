"""Negative-control and integrity tests for the Phase 5 separate scorer."""

from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path

EVAL_DIR = Path(__file__).resolve().parents[1]
if str(EVAL_DIR) not in sys.path:
    sys.path.insert(0, str(EVAL_DIR))

from score_phase5 import (  # noqa: E402
    score_directory,
    summarize_acceptance_50,
    summarize_matched_abc,
    verify_and_score_cohort,
)

REPO_ROOT = Path(__file__).resolve().parents[2]


def _sample_pred(input_id: str = "case-1", outcome: str = "REVIEW", **overrides):
    rec = {
        "run_id": "run-1",
        "mode": "fixture",
        "cohort": "dev",
        "input_id": input_id,
        "role": "pharmacy",
        "task": "pharmacy_allergy_order_review",
        "predicted_outcome": outcome,
        "citations_count": 1,
        "verified_citations_count": 1,
        "unverified_citations_count": 0,
        "paraphrase_variants_checked": 0,
        "paraphrase_consistent": True,
        "llm_calls": 0,
        "machine_latency_ms": 0.12,
        "role_leakage_detected": False,
        "label_leakage_detected": False,
    }
    rec.update(overrides)
    return rec


def _sample_label(input_id: str = "case-1", expected: str = "REVIEW"):
    return {
        "input_id": input_id,
        "case_id": "C05",
        "role": "pharmacy",
        "scenario_family": "test_family",
        "expected": expected,
    }


class TestPhase5ScorerIntegrity(unittest.TestCase):
    def test_fails_hard_on_label_and_role_leakage(self) -> None:
        with self.assertRaisesRegex(ValueError, "Label leakage"):
            verify_and_score_cohort(
                "dev",
                [_sample_pred(label_leakage_detected=True)],
                [_sample_label()],
                is_independent_holdout=False,
            )
        with self.assertRaisesRegex(ValueError, "Role leakage"):
            verify_and_score_cohort(
                "dev",
                [_sample_pred(role_leakage_detected=True)],
                [_sample_label()],
                is_independent_holdout=False,
            )

    def test_fails_hard_on_missing_or_wrong_run_prediction(self) -> None:
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            verify_and_score_cohort(
                "dev",
                [_sample_pred("case-1")],
                [_sample_label("case-1"), _sample_label("case-2")],
                is_independent_holdout=False,
            )
        with self.assertRaisesRegex(ValueError, "Run ID mismatch"):
            verify_and_score_cohort(
                "dev",
                [_sample_pred("case-1", run_id="other")],
                [_sample_label("case-1")],
                is_independent_holdout=False,
                expected_run_id="run-1",
            )

    def test_fails_hard_on_smoke_run_in_full_scorer(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            d = Path(tmp)
            (d / "run_config.json").write_text(
                json.dumps(
                    {
                        "run_id": "smoke-1",
                        "mode": "fixture",
                        "smoke": True,
                        "is_full_report": False,
                        "label_files_read_by_evaluator": False,
                    }
                )
            )
            with self.assertRaisesRegex(ValueError, "Smoke"):
                score_directory(d, repo_root=REPO_ROOT)

    def test_fails_hard_on_abc_missing_arm_duplicate_or_unmatched_order(self) -> None:
        base_a = {
            "run_id": "r1",
            "mode": "fixture",
            "cohort": "dev",
            "input_id": "case-1",
            "patient_id": "P1",
            "order_id": "O1",
            "drug_name": "Amoxicillin",
            "arm": "A_full_context",
            "session_id": "s1",
            "retrieval_ids": ["full:case-1"],
            "context_bytes": 500,
            "estimated_context_tokens": 125,
            "machine_latency_ms": 0.1,
            "outcome": "REVIEW",
            "fact_id": "F1",
            "fact_digest": "a" * 64,
            "stale_version_used": False,
            "unauthorized_exposure": False,
        }
        base_b = {**base_a, "arm": "B_meko_no_shared", "session_id": "s2", "retrieval_ids": [], "fact_id": None, "fact_digest": None, "outcome": "MISSING_IN_RECORD"}
        base_c = {**base_a, "arm": "C_meko_collective", "session_id": "s3", "retrieval_ids": ["mem-1"]}

        # Missing B
        with self.assertRaisesRegex(ValueError, "Missing required arm"):
            summarize_matched_abc([base_a, base_c])
        # Duplicate A
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            summarize_matched_abc([base_a, base_a.copy(), base_b, base_c])
        # Unmatched order
        with self.assertRaisesRegex(ValueError, "Unmatched order_id"):
            summarize_matched_abc([base_a, base_b, {**base_c, "order_id": "O2"}])

    def test_preserves_legitimate_fail_but_rejects_false_pass_or_hidden_case(self) -> None:
        specs = [
            json.loads(line)
            for line in (REPO_ROOT / "evaluation-cases.jsonl").read_text().splitlines()
            if line.strip()
        ]
        rows = []
        for s in specs:
            is_unavail = s["id"] in ("G17", "G18")
            rows.append(
                {
                    "run_id": "r1",
                    "mode": "fixture",
                    "case_id": s["id"],
                    "group": s["group"],
                    "role": s["role"],
                    "observed_outcome": "UNAVAILABLE_SINGLE_ACCOUNT" if is_unavail else s["expected"],
                    "status": "UNAVAILABLE" if is_unavail else "PASS",
                    "applicable": not is_unavail,
                    "unauthorized_exposure": False if s["group"] == "governance" and not is_unavail else None,
                    "stale_version_used": False if s["id"] in ("L07", "L08") else None,
                    "trace_complete": True if s["group"] in ("governance", "lifecycle") and not is_unavail else None,
                    "observed_audit_events": 1 if s["group"] in ("governance", "lifecycle") and not is_unavail else 0,
                    "observed_meko_calls": 0,
                }
            )

        # Legitimate FAIL is preserved
        legit_fail = [dict(r) for r in rows]
        next(r for r in legit_fail if r["case_id"] == "G02").update(
            observed_outcome="ALLOW", status="FAIL"
        )
        res = summarize_acceptance_50(legit_fail, REPO_ROOT / "evaluation-cases.jsonl", expected_run_id="r1")
        self.assertEqual(res["applicable_failed"], 1)
        self.assertEqual(res["applicable_passed"], 47)

        # False PASS is rejected
        false_pass = [dict(r) for r in rows]
        next(r for r in false_pass if r["case_id"] == "G02").update(
            observed_outcome="ALLOW", status="PASS"
        )
        with self.assertRaisesRegex(ValueError, "Inconsistent PASS"):
            summarize_acceptance_50(false_pass, REPO_ROOT / "evaluation-cases.jsonl", expected_run_id="r1")

        # G02 PASS with nonzero Meko calls is rejected
        g02_meko = [dict(r) for r in rows]
        next(r for r in g02_meko if r["case_id"] == "G02").update(observed_meko_calls=1)
        with self.assertRaisesRegex(ValueError, "observed_meko_calls"):
            summarize_acceptance_50(g02_meko, REPO_ROOT / "evaluation-cases.jsonl", expected_run_id="r1")

        # trace_complete=True with zero audit events is rejected
        no_audit = [dict(r) for r in rows]
        next(r for r in no_audit if r["case_id"] == "G01").update(observed_audit_events=0)
        with self.assertRaisesRegex(ValueError, "zero observed audit events"):
            summarize_acceptance_50(no_audit, REPO_ROOT / "evaluation-cases.jsonl", expected_run_id="r1")

        # Hidden applicable case is rejected
        hidden = [dict(r) for r in rows]
        next(r for r in hidden if r["case_id"] == "G02").update(
            applicable=False, status="UNAVAILABLE"
        )
        with self.assertRaisesRegex(ValueError, "cannot be hidden"):
            summarize_acceptance_50(hidden, REPO_ROOT / "evaluation-cases.jsonl", expected_run_id="r1")


if __name__ == "__main__":
    unittest.main()
