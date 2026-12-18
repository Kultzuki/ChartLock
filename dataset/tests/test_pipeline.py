"""Offline tests for the ChartLock synthetic FHIR R4 dataset pipeline and Phase 4 repairs."""

from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

DATASET_DIR = Path(__file__).resolve().parents[1]
if str(DATASET_DIR) not in sys.path:
    sys.path.insert(0, str(DATASET_DIR))

import pipeline  # noqa: E402
from adaption import (  # noqa: E402
    build_create_and_adapt_payload,
    build_invent_payload,
    estimate_adaption_credits,
    run_optional_adaption_pilot,
    verify_paraphrase_invariants,
)
from fhir_r4_base import (  # noqa: E402
    make_allergy_intolerance,
    make_document_reference,
    make_egfr_observation,
    make_medication_request,
    make_medication_statement,
)
from normalize import normalize_fhir_bundle  # noqa: E402
from pipeline import (  # noqa: E402
    FORBIDDEN_LEAK_TOKENS,
    _make_synthetic_reviewed_publication,
    run_pipeline,
)

EXPECTED_DEV_CASE_IDS = {f"C{i:02d}" for i in range(1, 13)} | {f"E{i:02d}" for i in range(1, 11)}
CUTOFF = "2026-10-15T12:00:00Z"


def _make_bundle(patient_id: str, *resources, full_url: str | None = None):
    patient_entry = {
        "resource": {"resourceType": "Patient", "id": patient_id},
    }
    if full_url:
        patient_entry["fullUrl"] = full_url
    return {
        "resourceType": "Bundle",
        "type": "collection",
        "entry": [patient_entry, *({"resource": r} for r in resources)],
    }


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
            self.assertEqual(m1["holdout_version"], "holdout-v2.0")
            self.assertEqual(m1["adaption_labs"]["credits_spent"], 0)

    def test_split_isolation_disjoint_families_neutral_tasks_and_no_leakage(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            manifest = run_pipeline(out)

            self.assertEqual(manifest["counts"]["accepted_dev"], 22)
            self.assertEqual(manifest["counts"]["accepted_held_out"], 16)
            self.assertEqual(manifest["counts"]["excluded"], 0)
            self.assertGreaterEqual(manifest["counts"]["quarantined"], 1)

            dev_patients = set(manifest["splits"]["dev"]["base_patients"])
            ho_patients = set(manifest["splits"]["held_out"]["base_patients"])
            self.assertEqual(dev_patients & ho_patients, set())
            self.assertEqual((dev_patients | ho_patients) & {"P-101", "P-102"}, set())

            dev_families = set(manifest["splits"]["dev"]["scenario_families"])
            ho_families = set(manifest["splits"]["held_out"]["scenario_families"])
            self.assertEqual(dev_families & ho_families, set())

            dev_pairs = set(manifest["splits"]["dev"]["pair_groups"])
            ho_pairs = set(manifest["splits"]["held_out"]["pair_groups"])
            self.assertEqual(dev_pairs & ho_pairs, set())

            allowed_neutral_tasks = {
                "clinical_reaction_evidence_review",
                "pharmacy_allergy_order_review",
                "pharmacy_anticoagulant_interaction_review",
                "pharmacy_renal_baseline_review",
            }

            split_files = (
                ("dev", "dev_inputs.jsonl", "dev_labels.jsonl", 22),
                ("held_out", "held_out_v2_inputs.jsonl", "held_out_v2_labels.jsonl", 16),
            )
            for split_name, in_fn, lbl_fn, expected_n in split_files:
                inputs = [
                    json.loads(line)
                    for line in (out / "splits" / in_fn).read_text(encoding="utf-8").splitlines()
                    if line.strip()
                ]
                labels = [
                    json.loads(line)
                    for line in (out / "labels" / lbl_fn).read_text(encoding="utf-8").splitlines()
                    if line.strip()
                ]
                self.assertEqual(len(inputs), expected_n)
                self.assertEqual(len(labels), expected_n)
                if split_name == "dev":
                    self.assertEqual({l["case_id"] for l in labels}, EXPECTED_DEV_CASE_IDS)
                self.assertEqual([i["input_id"] for i in inputs], [l["input_id"] for l in labels])

                seen_isolation_keys = set()
                for row in inputs:
                    raw = json.dumps(row).upper()
                    for tok in FORBIDDEN_LEAK_TOKENS:
                        self.assertNotIn(tok, raw, f"Found leakage token {tok} in {row['input_id']}")
                    self.assertNotIn("expected", row)
                    self.assertNotIn("case_code", row)
                    self.assertNotIn("split", row)
                    self.assertTrue(row["input_id"].startswith("case-"))
                    self.assertIn(row["eval_context"]["task"], allowed_neutral_tasks)
                    self.assertNotIn("documents", row["normalized_chart"]["roles"]["billing"])
                    self.assertNotIn("documents", row["normalized_chart"]["roles"]["pharmacy"])
                    iso = row["isolation"]
                    self.assertNotIn(iso["memory_namespace"], seen_isolation_keys)
                    seen_isolation_keys.add(iso["memory_namespace"])

    def test_patient_ownership_enforced_across_all_resource_types(self) -> None:
        # Positive control: every imported resource type with Patient/syn-a and bundle-local urn:uuid
        urn = "urn:uuid:11111111-2222-3333-4444-555555555555"
        ok_resources = [
            {
                "resourceType": "Encounter",
                "id": "enc-1",
                "status": "finished",
                "subject": {"reference": urn},
                "period": {"start": "2026-10-01T09:00:00Z", "end": "2026-10-01T09:30:00Z"},
            },
            make_egfr_observation(
                "obs-1", "syn-a", 65.0, "mL/min/1.73m2", "final",
                "2026-10-14T10:00:00Z", "2026-10-14T11:00:00Z",
            ),
            make_medication_request("ord-1", "syn-a", "Metformin 500 mg", "active", "2026-10-14"),
            make_medication_statement(
                "stmt-1", "syn-a", "Ibuprofen 400 mg", "active",
                "2026-10-10", None, "2026-10-14T10:00:00Z", "patient_report",
            ),
            make_allergy_intolerance("alg-1", "syn-a", "penicillin", "rash", "unconfirmed", "2026-10-10"),
            make_document_reference(
                "doc-1", "syn-a", "clinical_note", "Note", "2026-10-10", "2026-10-10T12:00:00Z", "NKDA",
            ),
            {
                "resourceType": "Claim",
                "id": "clm-1",
                "patient": {"reference": "#syn-a"},
                "created": "2026-10-14",
            },
        ]
        proj = normalize_fhir_bundle(_make_bundle("syn-a", *ok_resources, full_url=urn), CUTOFF)
        self.assertEqual(len(proj["roles"]["pharmacy"]["observations"]), 1)
        self.assertEqual(len(proj["roles"]["clinical"]["encounters"]), 1)
        self.assertEqual(len(proj["roles"]["billing"]["claims"]), 1)

        # Negative controls: mismatched patient on EVERY resource type must raise ValueError
        mismatched = [
            {"resourceType": "Encounter", "id": "e", "subject": {"reference": "Patient/syn-b"}},
            make_egfr_observation("o", "syn-b", 60.0, "mL/min/1.73m2", "final", "2026-10-14T10:00:00Z", "2026-10-14T11:00:00Z"),
            make_medication_request("mr", "syn-b", "Warfarin", "active", "2026-10-14"),
            make_medication_statement("ms", "syn-b", "Ibuprofen", "active", "2026-10-10", None, "2026-10-14T10:00:00Z", "pt"),
            make_allergy_intolerance("al", "syn-b", "penicillin", "rash", "unconfirmed", "2026-10-10"),
            make_document_reference("dr", "syn-b", "note", "Note", "2026-10-10", "2026-10-10T12:00:00Z", "NKDA"),
            {"resourceType": "Claim", "id": "c", "patient": {"reference": "Patient/syn-b"}, "created": "2026-10-14"},
        ]
        for bad in mismatched:
            with self.subTest(resource=bad["resourceType"]):
                with self.assertRaises(ValueError):
                    normalize_fhir_bundle(_make_bundle("syn-a", bad), CUTOFF)

        # Missing reference, ambiguous reference, and mixed multiple Patient entries must raise ValueError
        with self.assertRaises(ValueError):
            normalize_fhir_bundle(_make_bundle("syn-a", {"resourceType": "Observation", "id": "no-ref", "effectiveDateTime": "2026-10-14T10:00:00Z", "issued": CUTOFF}), CUTOFF)
        with self.assertRaises(ValueError):
            normalize_fhir_bundle(_make_bundle("syn-a", {"resourceType": "Observation", "id": "ambig", "subject": {"reference": "Patient?identifier=1"}, "effectiveDateTime": "2026-10-14T10:00:00Z", "issued": CUTOFF}), CUTOFF)
        mixed_bundle = {
            "resourceType": "Bundle",
            "type": "collection",
            "entry": [
                {"resource": {"resourceType": "Patient", "id": "syn-a"}},
                {"resource": {"resourceType": "Patient", "id": "syn-b"}},
            ],
        }
        with self.assertRaises(ValueError):
            normalize_fhir_bundle(mixed_bundle, CUTOFF)

    def test_approval_boundary_for_shared_allergies(self) -> None:
        allergy = make_allergy_intolerance("alg-1", "syn-a", "penicillin", "rash", "unconfirmed", "2026-10-14")
        bundle = _make_bundle("syn-a", allergy)

        # Unapproved raw AllergyIntolerance stays clinical-only
        proj_raw = normalize_fhir_bundle(bundle, CUTOFF)
        self.assertEqual(len(proj_raw["roles"]["clinical"]["allergies"]), 1)
        self.assertEqual(proj_raw["roles"]["pharmacy"]["approved_shared_allergies"], [])

        # Rejected, withdrawn, wrong-patient, wrong-audience, and tampered-digest publications stay excluded
        rejected = _make_synthetic_reviewed_publication(
            fact_id="f1", patient_id="syn-a", substance="penicillin", manifestation="rash",
            verification="unconfirmed", observed_on="2026-10-14", published_at="2026-10-14T12:00:00Z",
            state="rejected",
        )
        withdrawn = _make_synthetic_reviewed_publication(
            fact_id="f2", patient_id="syn-a", substance="penicillin", manifestation="rash",
            verification="unconfirmed", observed_on="2026-10-14", published_at="2026-10-14T12:00:00Z",
            state="withdrawn", active=False,
        )
        wrong_patient = _make_synthetic_reviewed_publication(
            fact_id="f3", patient_id="syn-b", substance="penicillin", manifestation="rash",
            verification="unconfirmed", observed_on="2026-10-14", published_at="2026-10-14T12:00:00Z",
        )
        tampered = _make_synthetic_reviewed_publication(
            fact_id="f4", patient_id="syn-a", substance="penicillin", manifestation="rash",
            verification="unconfirmed", observed_on="2026-10-14", published_at="2026-10-14T12:00:00Z",
        )
        tampered["payload_sha256"] = "0" * 64
        verified = _make_synthetic_reviewed_publication(
            fact_id="f5", patient_id="syn-a", substance="penicillin", manifestation="rash",
            verification="unconfirmed", observed_on="2026-10-14", published_at="2026-10-14T12:00:00Z",
        )

        proj_pub = normalize_fhir_bundle(
            bundle,
            CUTOFF,
            approved_publications=[rejected, withdrawn, wrong_patient, tampered, verified],
        )
        approved = proj_pub["roles"]["pharmacy"]["approved_shared_allergies"]
        self.assertEqual(len(approved), 1)
        self.assertEqual(approved[0]["fact_id"], "f5")
        self.assertEqual(approved[0]["attestation_kind"], "synthetic_fixture_attestation")

    def test_timezone_normalization_boundaries_missing_and_impossible_chronology(self) -> None:
        # 11:30-02:00 == 13:30Z > 12:00Z cutoff
        obs_offset_after = make_egfr_observation(
            "obs-tz", "syn-a", 61.0, "mL/min/1.73m2", "final",
            "2026-10-14T11:00:00Z", "2026-10-15T11:30:00-02:00",
        )
        res = normalize_fhir_bundle(_make_bundle("syn-a", obs_offset_after), CUTOFF)
        self.assertTrue(res["roles"]["pharmacy"]["observations"][0]["known_after_as_of"])
        self.assertTrue(res["roles"]["pharmacy"]["observations"][0]["as_of_excluded"])

        # Identical instant in different offset: 14:00+02:00 == 12:00Z == CUTOFF (NOT after)
        obs_exact = make_egfr_observation(
            "obs-eq", "syn-a", 61.0, "mL/min/1.73m2", "final",
            "2026-10-15T10:00:00Z", "2026-10-15T14:00:00+02:00",
        )
        res_eq = normalize_fhir_bundle(_make_bundle("syn-a", obs_exact), CUTOFF)
        self.assertFalse(res_eq["roles"]["pharmacy"]["observations"][0]["known_after_as_of"])
        self.assertFalse(res_eq["roles"]["pharmacy"]["observations"][0]["as_of_excluded"])

        # Impossible chronology: effective_at > issued_at
        obs_impossible = make_egfr_observation(
            "obs-imp", "syn-a", 61.0, "mL/min/1.73m2", "final",
            "2026-10-20T00:00:00Z", CUTOFF,
        )
        res_imp = normalize_fhir_bundle(_make_bundle("syn-a", obs_impossible), CUTOFF)
        self.assertTrue(res_imp["roles"]["pharmacy"]["observations"][0]["impossible_chronology"])
        self.assertTrue(res_imp["roles"]["pharmacy"]["observations"][0]["as_of_excluded"])

        # Missing issued timestamp or naive timestamp must raise ValueError (never silently invented)
        missing_issued = {
            "resourceType": "Observation",
            "id": "obs-missing",
            "status": "final",
            "subject": {"reference": "Patient/syn-a"},
            "effectiveDateTime": "2026-10-14T10:00:00Z",
            "valueQuantity": {"value": 61.0, "unit": "mL/min/1.73m2"},
        }
        with self.assertRaises(ValueError):
            normalize_fhir_bundle(_make_bundle("syn-a", missing_issued), CUTOFF)

        naive_obs = make_egfr_observation(
            "obs-naive", "syn-a", 61.0, "mL/min/1.73m2", "final",
            "2026-10-14T10:00:00", "2026-10-14T11:00:00Z",
        )
        with self.assertRaises(ValueError):
            normalize_fhir_bundle(_make_bundle("syn-a", naive_obs), CUTOFF)

    def test_synthea_provenance_empty_vs_valid_export(self) -> None:
        # 1. Empty export: JAR runs, writes nothing -> MUST NOT claim synthea_* provenance
        with tempfile.TemporaryDirectory() as tmp, patch.object(pipeline.subprocess, "run") as mock_run:
            base = Path(tmp)
            jar = base / "fake.jar"
            jar.touch()
            manifest = run_pipeline(base / "out_empty", synthea_jar=jar)
            mock_run.assert_called_once()
            self.assertEqual(manifest["source_provenance"], "hand_authored_fhir_r4_sample")
            self.assertEqual(manifest["synthea_cli_integration"], "empty_export_no_bundles")
            self.assertEqual(manifest["synthea_export_sha256"], {})

        # 2. Distinctive valid synthetic export: JAR writes a real FHIR R4 Bundle -> parsed, hashed & used
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            jar = base / "fake.jar"
            jar.touch()
            out_valid = base / "out_valid"

            def fake_synthea(cmd, check=True):
                fhir_dir = out_valid / "synthea_raw" / "fhir"
                fhir_dir.mkdir(parents=True, exist_ok=True)
                bundle = {
                    "resourceType": "Bundle",
                    "type": "collection",
                    "entry": [
                        {
                            "resource": {
                                "resourceType": "Patient",
                                "id": "synthea-distinct-999",
                                "name": [{"text": "Synthea Distinct Patient"}],
                                "birthDate": "1984-05-05",
                            }
                        },
                        {
                            "resource": {
                                "resourceType": "Claim",
                                "id": "clm-synthea-999",
                                "patient": {"reference": "Patient/synthea-distinct-999"},
                                "created": "2026-10-15",
                            }
                        },
                    ],
                }
                (fhir_dir / "synthea_distinct.json").write_text(
                    json.dumps(bundle), encoding="utf-8"
                )

            with patch.object(pipeline.subprocess, "run", side_effect=fake_synthea) as mock_run:
                manifest = run_pipeline(out_valid, synthea_jar=jar)
                mock_run.assert_called_once()
                self.assertEqual(manifest["source_provenance"], "synthea_v3.2.0_fhir_r4")
                self.assertEqual(manifest["synthea_cli_integration"], "executed_local_jar")
                self.assertIn("synthea_distinct.json", manifest["synthea_export_sha256"])
                base_sample = json.loads(
                    (out_valid / "fhir_r4_base" / "SYN-BASE-001.json").read_text(encoding="utf-8")
                )
                self.assertEqual(
                    base_sample["entry"][0]["resource"]["name"][0]["text"],
                    "Synthea Distinct Patient",
                )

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

            e03_obs = dev_inputs[dev_labels["E03"]]["normalized_chart"]["roles"]["pharmacy"]["observations"][0]
            self.assertLess(e03_obs["effective_at"], "2026-10-15T12:00:00Z")
            self.assertGreater(e03_obs["issued_at"], "2026-10-15T12:00:00Z")
            self.assertTrue(e03_obs["known_after_as_of"])

            e05_obs = dev_inputs[dev_labels["E05"]]["normalized_chart"]["roles"]["pharmacy"]["observations"][0]
            self.assertEqual(e05_obs["unit"], "mg/dL")
            self.assertFalse(e05_obs["unit_compatible_egfr"])

            e06_obs = dev_inputs[dev_labels["E06"]]["normalized_chart"]["roles"]["pharmacy"]["observations"][0]
            self.assertTrue(e06_obs["is_entered_in_error"])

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

        with self.assertRaises(RuntimeError):
            run_optional_adaption_pilot([], enabled=True, api_key=None)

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
