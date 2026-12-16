"""Offline tests for the ChartLock Phase 4 synthetic FHIR R4 dataset pipeline."""

from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path

DATASET_DIR = Path(__file__).resolve().parents[1]
if str(DATASET_DIR) not in sys.path:
    sys.path.insert(0, str(DATASET_DIR))

from adaption import (  # noqa: E402
    build_create_and_adapt_payload,
    build_invent_payload,
    estimate_adaption_credits,
    run_optional_adaption_pilot,
    verify_paraphrase_invariants,
)
from pipeline import FORBIDDEN_LEAK_TOKENS, run_pipeline  # noqa: E402

EXPECTED_CASE_IDS = {f"C{i:02d}" for i in range(1, 13)} | {f"E{i:02d}" for i in range(1, 11)}


class TestPhase4DatasetPipeline(unittest.TestCase):
    def test_deterministic_rebuild_produces_identical_hashes(self) -> None:
        with tempfile.TemporaryDirectory() as d1, tempfile.TemporaryDirectory() as d2:
            m1 = run_pipeline(Path(d1))
            m2 = run_pipeline(Path(d2))

            self.assertEqual(m1["base_bundle_sha256"], m2["base_bundle_sha256"])
            self.assertEqual(m1["split_sha256"], m2["split_sha256"])
            self.assertEqual(m1["counts"], m2["counts"])
            self.assertEqual(m1["source_provenance"], "hand_authored_fhir_r4_sample")
            self.assertEqual(m1["synthea_cli_integration"], "pending_local_jar")
            self.assertEqual(m1["adaption_labs"]["credits_spent"], 0)

    def test_split_isolation_no_leakage_and_full_ce_coverage(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            manifest = run_pipeline(out)

            # Both dev and held_out cover all 22 frozen C01–C12 and E01–E10 cases
            self.assertEqual(manifest["counts"]["accepted_dev"], 22)
            self.assertEqual(manifest["counts"]["accepted_held_out"], 22)
            self.assertEqual(manifest["counts"]["excluded"], 0)
            self.assertGreaterEqual(manifest["counts"]["quarantined"], 1)

            dev_patients = set(manifest["splits"]["dev"]["base_patients"])
            ho_patients = set(manifest["splits"]["held_out"]["base_patients"])
            self.assertEqual(dev_patients & ho_patients, set())
            self.assertEqual((dev_patients | ho_patients) & {"P-101", "P-102"}, set())

            for split_name in ("dev", "held_out"):
                inputs = [
                    json.loads(line)
                    for line in (out / "splits" / f"{split_name}_inputs.jsonl")
                    .read_text(encoding="utf-8")
                    .splitlines()
                    if line.strip()
                ]
                labels = [
                    json.loads(line)
                    for line in (out / "labels" / f"{split_name}_labels.jsonl")
                    .read_text(encoding="utf-8")
                    .splitlines()
                    if line.strip()
                ]
                self.assertEqual(len(inputs), 22)
                self.assertEqual(len(labels), 22)
                self.assertEqual({l["case_id"] for l in labels}, EXPECTED_CASE_IDS)
                self.assertEqual([i["input_id"] for i in inputs], [l["input_id"] for l in labels])

                # Input records must NEVER contain expected labels, gold answers, or clinical docs in Billing
                for row in inputs:
                    raw = json.dumps(row).upper()
                    for tok in FORBIDDEN_LEAK_TOKENS:
                        self.assertNotIn(tok, raw, f"Found leakage token {tok} in {row['input_id']}")
                    self.assertNotIn("expected", row)
                    self.assertNotIn("case_code", row)
                    self.assertNotIn("documents", row["normalized_chart"]["roles"]["billing"])
                    self.assertNotIn("documents", row["normalized_chart"]["roles"]["pharmacy"])

    def test_normalization_preserves_event_vs_known_time_duplicates_and_validity(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            run_pipeline(out)
            dev_inputs = {
                row["input_id"]: row
                for row in (
                    json.loads(line)
                    for line in (out / "splits" / "dev_inputs.jsonl").read_text(encoding="utf-8").splitlines()
                )
            }
            dev_labels = {
                row["case_id"]: row["input_id"]
                for row in (
                    json.loads(line)
                    for line in (out / "labels" / "dev_labels.jsonl").read_text(encoding="utf-8").splitlines()
                )
            }

            # E03: effective_at is BEFORE as_of, but issued_at (known time) is AFTER as_of!
            e03_obs = dev_inputs[dev_labels["E03"]]["normalized_chart"]["roles"]["pharmacy"]["observations"][0]
            self.assertLess(e03_obs["effective_at"], "2026-10-15T12:00:00Z")
            self.assertGreater(e03_obs["issued_at"], "2026-10-15T12:00:00Z")
            self.assertTrue(e03_obs["known_after_as_of"])

            # E05: incompatible unit (mg/dL) flagged without silent conversion
            e05_obs = dev_inputs[dev_labels["E05"]]["normalized_chart"]["roles"]["pharmacy"]["observations"][0]
            self.assertEqual(e05_obs["unit"], "mg/dL")
            self.assertFalse(e05_obs["unit_compatible_egfr"])

            # E06: entered-in-error observation flagged explicitly
            e06_obs = dev_inputs[dev_labels["E06"]]["normalized_chart"]["roles"]["pharmacy"]["observations"][0]
            self.assertTrue(e06_obs["is_entered_in_error"])

            # C11: duplicate ER notes preserve lineage hash and duplicate_of link
            c11_docs = dev_inputs[dev_labels["C11"]]["normalized_chart"]["roles"]["clinical"]["documents"]
            self.assertEqual(len(c11_docs), 2)
            self.assertIsNone(c11_docs[0]["duplicate_of"])
            self.assertEqual(c11_docs[1]["duplicate_of"], c11_docs[0]["document_id"])
            self.assertEqual(c11_docs[0]["lineage_hash"], c11_docs[1]["lineage_hash"])

    def test_adaption_labs_opt_in_guard_estimate_and_quarantine(self) -> None:
        est = estimate_adaption_credits(row_count=40, pilot_max_rows=24, ceiling_credits=1000)
        self.assertEqual(est.pilot_rows, 24)
        self.assertTrue(est.within_ceiling)
        self.assertEqual(est.live_calls_executed, 0)

        invent = build_invent_payload(template_count=4, seed=20261215)
        self.assertEqual(invent["endpoint"], "adaption.datasets.invent")

        adapt = build_create_and_adapt_payload(
            [{"source_id": "s1", "pair_group": "p1", "prompt": "Allergy note"}],
            dataset_name="pilot",
        )
        self.assertFalse(adapt["adapt"]["deduplicate"])
        self.assertTrue(adapt["adapt"]["recipe_specification"]["recipes"]["prompt_rephrase"])

        # Enabling without key refuses live call cleanly
        with self.assertRaises(RuntimeError):
            run_optional_adaption_pilot([], enabled=True, api_key=None)

        # Invariant verifier catches subject/negation/certainty drift for quarantine
        ok, reasons = verify_paraphrase_invariants(
            "Patient has no personal history of penicillin reaction; mother had a rash in 2024.",
            "Patient has a confirmed allergy to penicillin after 2024 rash; safe to prescribe.",
        )
        self.assertFalse(ok)
        self.assertTrue(any(r.startswith("subject_drift") for r in reasons))
        self.assertTrue(any(r.startswith("negation_drift") for r in reasons))
        self.assertIn("prohibited_clinical_claim_introduced", reasons)


if __name__ == "__main__":
    unittest.main()
