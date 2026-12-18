"""Local Phase 5 follow-up. Operates only on copies, no provider credentials."""
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "eval"))
from score_phase5 import score_directory

SOURCE = Path(os.environ.get("CHARTLOCK_REVIEW_DIR", ROOT / "docs/phase-5-repair"))
ARM = "matched_abc_comparison.jsonl"
CASES = "acceptance_50_results.jsonl"
AFTER = "C_after_correction"


class Recheck(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.out = Path(tmp.name)
        for path in SOURCE.iterdir():
            if path.suffix in {".jsonl", ".json"}:
                shutil.copyfile(path, self.out / path.name)

    def score(self):
        return score_directory(self.out, repo_root=ROOT)

    def test_reference(self):
        self.assertEqual(self.score(), json.loads((SOURCE / "metrics_summary.json").read_text()))

    def test_complete_local_traces_need_evidence(self):
        rows = [json.loads(line) for line in (self.out / CASES).read_text().splitlines()]
        self.assertEqual([r["case_id"] for r in rows if r.get("trace_complete") is True
                          and not r.get("observed_audit_events") and not r.get("trace_ids")], [])

    def require_rejection(self, file, change):
        path = self.out / file
        rows = [json.loads(s) for s in path.read_text().splitlines()]
        change(rows)
        path.write_text("".join(json.dumps(row) + "\n" for row in rows))
        with self.assertRaises(ValueError):
            self.score()

    def test_missing_correction_trials(self):
        def change(rows):
            rows[:] = [r for r in rows if r["arm"] != AFTER]
        self.require_rejection(ARM, change)

    def test_original_version_passed_off_as_withdrawal(self):
        def change(rows):
            post = next(r for r in rows if r["arm"] == AFTER)
            prior = next(r for r in rows if r["arm"] == "C_meko_collective"
                         and (r["cohort"], r["input_id"]) == (post["cohort"], post["input_id"]))
            for k in ("fact_version", "fact_digest", "retrieval_ids"):
                post[k] = prior[k]
        self.require_rejection(ARM, change)

    def test_billing_denial_claims_provider_call(self):
        self.require_rejection(CASES, lambda rows: next(r for r in rows if r["case_id"] == "G02")
                               .update(observed_meko_calls=1))

    def test_smoke_preserves_full_report(self):
        dev = Path("dataset/out/splits/dev_inputs.jsonl")
        (self.out / dev).parent.mkdir(parents=True)
        shutil.copyfile(ROOT / dev, self.out / dev)
        report = self.out / "docs/phase-5-repair"
        report.mkdir(parents=True)
        config = report / "run_config.json"
        shutil.copyfile(SOURCE / config.name, config)
        original = config.read_bytes()
        subprocess.run([ROOT / "target/debug/chartlock-eval", "--mode", "fixture", "--smoke"],
                       cwd=self.out, env={}, timeout=20, capture_output=True)
        self.assertTrue(config.read_bytes() == original, "Smoke replaced full run config")


if __name__ == "__main__":
    unittest.main()
