"""Synthetic Phase 4 publication binding checks. No datasets or credentials required."""
import sys
import unittest
from datetime import datetime, timezone
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "dataset"))
from pipeline import _make_synthetic_reviewed_publication
from normalize import _verify_approved_publication


class ReviewBinding(unittest.TestCase):
    def setUp(self):
        self.when = datetime(2026, 12, 1, tzinfo=timezone.utc)
        self.pub = _make_synthetic_reviewed_publication(
            patient_id="SYN-1", fact_id="demo", substance="penicillin",
            manifestation="rash", verification="unconfirmed",
            observed_on="2026-01-01", published_at="2026-01-02T00:00:00Z",
        )

    def verify(self, **changes):
        return _verify_approved_publication({**self.pub, **changes}, "SYN-1", self.when)

    def test_valid(self):
        self.assertIsNotNone(self.verify())

    def test_mismatched_version(self):
        self.assertIsNone(self.verify(version=2))

    def test_mismatched_receipt(self):
        self.assertIsNone(self.verify(receipt="different"))

    def test_mismatched_fact_id(self):
        self.assertIsNone(self.verify(fact_id="another"))


if __name__ == "__main__":
    unittest.main()
