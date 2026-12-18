"""Exercise the built fixture evaluator in an empty temp workspace with one dev row."""
import json
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BINARY = ROOT / "target/debug/chartlock-eval"


class FixtureBinding(unittest.TestCase):
    def evaluate(self, damaged):
        with (ROOT / "dataset/out/splits/dev_inputs.jsonl").open() as source:
            row = next(r for r in map(json.loads, source)
                       if r["eval_context"]["task"] in
                       ("pharmacy_allergy_order_review", "pharmacy_beta_lactam_check")
                       and r["normalized_chart"]["roles"]["pharmacy"]["approved_shared_allergies"])
        if damaged:
            approved = row["normalized_chart"]["roles"]["pharmacy"]["approved_shared_allergies"]
            approved[0]["payload_sha256"] = "0" * 64
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            # Older smoke builds expect all three paths. Only the dev copy is used here.
            for name in ("out/splits/dev_inputs", "out/splits/held_out_v2_inputs",
                         "matched_regression_v1/splits/held_out_inputs"):
                path = root / "dataset" / (name + ".jsonl")
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(json.dumps(row) + "\n")
            out = root / "probe"
            result = subprocess.run([BINARY, "--mode", "fixture", "--smoke", "--out", out],
                                    cwd=root, env={}, capture_output=True, timeout=20)
            if result.returncode:
                return None
            records = (out / "matched_abc_comparison.jsonl").read_text().splitlines()
            return [r["outcome"] for r in map(json.loads, records)
                    if r["cohort"] == "dev" and r["arm"] == "C_meko_collective"]

    def test_reject_corrupt_digest(self):
        self.assertEqual(self.evaluate(False), ["REVIEW"])
        self.assertNotIn("REVIEW", self.evaluate(True) or [])


if __name__ == "__main__":
    unittest.main()
