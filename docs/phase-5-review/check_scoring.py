"""Offline rejection tests for the full Phase 5 report. Mutate disposable copies only."""
import json
import os
import shutil
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "eval"))
from score_phase5 import score_directory

SOURCE = Path(os.environ.get("CHARTLOCK_REVIEW_DIR", ROOT / "docs/phase-5"))
ACCEPT = "acceptance_50_results.jsonl"
ABC = "matched_abc_comparison.jsonl"
DEV = "predictions_dev.jsonl"


class ReportIntegrity(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name)
        for path in SOURCE.iterdir():
            if path.suffix in {".jsonl", ".json"}:
                shutil.copyfile(path, self.folder / path.name)

    def test_baseline(self):
        self.assertEqual(score_directory(self.folder, repo_root=ROOT),
                         json.loads((SOURCE / "metrics_summary.json").read_text()))

    def reject(self, name, mutate):
        path = self.folder / name
        rows = [json.loads(line) for line in path.read_text().splitlines() if line.strip()]
        mutate(rows)
        path.write_text("".join(json.dumps(row) + "\n" for row in rows))
        with self.assertRaises(ValueError):
            score_directory(self.folder, repo_root=ROOT)

    def test_false_pass_on_denial(self):
        self.reject(ACCEPT, lambda rows: next(r for r in rows if r["case_id"] == "G02")
                    .update(observed_outcome="ALLOW", status="PASS"))

    def test_hidden_applicable_case(self):
        self.reject(ACCEPT, lambda rows: next(r for r in rows if r["case_id"] == "G02")
                    .update(applicable=False, status="UNAVAILABLE"))

    def test_missing_prediction(self):
        self.reject(DEV, lambda rows: rows.pop())

    def test_wrong_run(self):
        self.reject(DEV, lambda rows: rows[0].update(run_id="unrelated-run"))

    def test_missing_b(self):
        def remove_b(rows):
            rows[:] = [r for r in rows if r["arm"] != "B_meko_no_shared"]
        self.reject(ABC, remove_b)

    def test_duplicate_arm(self):
        self.reject(ABC, lambda rows: rows.append(rows[0].copy()))

    def test_changed_order(self):
        self.reject(ABC, lambda rows: next(r for r in rows if r["arm"] == "C_meko_collective")
                    .update(order_id="unmatched-order"))

    def test_missing_withdrawal_receipt(self):
        self.reject(ABC, lambda rows: next(r for r in rows if r["arm"] == "C_after_correction"
                                         and r["fact_id"]).update(retrieval_ids=[]))


if __name__ == "__main__":
    unittest.main()
