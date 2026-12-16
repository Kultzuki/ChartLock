"""Deterministic local synthetic FHIR R4 base bundle builder.

Produces clean FHIR R4 Bundle JSON resources for 16 completely fictional base patients
(SYN-BASE-001 through SYN-BASE-016) with zero real patient data and zero overlap with
the P-101 / P-102 demo charts. When a local Synthea JAR is unavailable, every bundle
explicitly records provenance = "hand_authored_fhir_r4_sample" and
synthea_cli_integration = "pending_local_jar".
"""

from __future__ import annotations

import base64
import hashlib
import json
from dataclasses import dataclass
from typing import Any, Dict, List


@dataclass(frozen=True)
class BasePatientSpec:
    base_patient_id: str
    full_name: str
    birth_date: str
    mrn: str
    split: str  # "dev" or "held_out" — partitioned strictly by base patient BEFORE paraphrasing
    cohort_group: str  # scenario family focus


BASE_PATIENTS: List[BasePatientSpec] = [
    # Development cohort (base patients 001–008)
    BasePatientSpec("SYN-BASE-001", "Aarav Kulkarni", "1979-03-14", "MRN-SYN-4001", "dev", "penicillin_allergy"),
    BasePatientSpec("SYN-BASE-002", "Neha Deshpande", "1988-09-22", "MRN-SYN-4002", "dev", "penicillin_family_negation"),
    BasePatientSpec("SYN-BASE-003", "Rohan Chatterjee", "1964-12-05", "MRN-SYN-4003", "dev", "warfarin_nsaid_overlap"),
    BasePatientSpec("SYN-BASE-004", "Meenakshi Iyer", "1971-06-19", "MRN-SYN-4004", "dev", "warfarin_statement_conflict"),
    BasePatientSpec("SYN-BASE-005", "Vikram Malhotra", "1982-01-30", "MRN-SYN-4005", "dev", "duplicate_and_mapping"),
    BasePatientSpec("SYN-BASE-006", "Sana Siddiqui", "1968-08-11", "MRN-SYN-4006", "dev", "metformin_egfr_presence"),
    BasePatientSpec("SYN-BASE-007", "Karanjit Gill", "1959-04-27", "MRN-SYN-4007", "dev", "metformin_egfr_validity"),
    BasePatientSpec("SYN-BASE-008", "Divya Menon", "1975-10-08", "MRN-SYN-4008", "dev", "retrieval_and_access"),
    # Held-out cohort (base patients 009–016, completely disjoint patients for Phase 5)
    BasePatientSpec("SYN-BASE-009", "Tarun Bose", "1981-02-17", "MRN-SYN-5001", "held_out", "penicillin_allergy"),
    BasePatientSpec("SYN-BASE-010", "Ananya Verma", "1990-07-03", "MRN-SYN-5002", "held_out", "penicillin_family_negation"),
    BasePatientSpec("SYN-BASE-011", "Suresh Nambiar", "1962-11-28", "MRN-SYN-5003", "held_out", "warfarin_nsaid_overlap"),
    BasePatientSpec("SYN-BASE-012", "Farah Qureshi", "1973-05-12", "MRN-SYN-5004", "held_out", "warfarin_statement_conflict"),
    BasePatientSpec("SYN-BASE-013", "Nikhil Joshi", "1985-08-25", "MRN-SYN-5005", "held_out", "duplicate_and_mapping"),
    BasePatientSpec("SYN-BASE-014", "Lakshmi Subramanian", "1966-01-09", "MRN-SYN-5006", "held_out", "metformin_egfr_presence"),
    BasePatientSpec("SYN-BASE-015", "Harpreet Kaur", "1958-09-15", "MRN-SYN-5007", "held_out", "metformin_egfr_validity"),
    BasePatientSpec("SYN-BASE-016", "Pranav Kulkarni", "1977-12-20", "MRN-SYN-5008", "held_out", "retrieval_and_access"),
]


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def encode_note(text: str) -> str:
    return base64.b64encode(text.encode("utf-8")).decode("ascii")


def make_document_reference(
    doc_id: str,
    patient_id: str,
    doc_type: str,
    title: str,
    observed_on: str,
    known_at: str,
    text: str,
) -> Dict[str, Any]:
    return {
        "resourceType": "DocumentReference",
        "id": doc_id,
        "status": "current",
        "type": {"coding": [{"system": "http://chartlock.local/doc-type", "code": doc_type, "display": title}]},
        "subject": {"reference": f"Patient/{patient_id}"},
        "date": known_at,
        "context": {"period": {"start": observed_on}},
        "description": title,
        "content": [
            {
                "attachment": {
                    "contentType": "text/plain",
                    "data": encode_note(text),
                    "hash": sha256_bytes(text.encode("utf-8")),
                }
            }
        ],
    }


def make_egfr_observation(
    obs_id: str,
    patient_id: str,
    value: float,
    unit: str,
    status: str,
    effective_at: str,
    issued_at: str,
) -> Dict[str, Any]:
    return {
        "resourceType": "Observation",
        "id": obs_id,
        "status": status,
        "category": [
            {
                "coding": [
                    {
                        "system": "http://terminology.hl7.org/CodeSystem/observation-category",
                        "code": "laboratory",
                    }
                ]
            }
        ],
        "code": {
            "coding": [
                {
                    "system": "http://loinc.org",
                    "code": "62238-1",
                    "display": "Glomerular filtration rate/1.73 sq M.predicted [Volume Rate/Area] in Serum, Plasma or Blood by Creatinine-based formula (CKD-EPI)",
                }
            ],
            "text": "eGFR",
        },
        "subject": {"reference": f"Patient/{patient_id}"},
        "effectiveDateTime": effective_at,
        "issued": issued_at,
        "valueQuantity": {"value": value, "unit": unit, "code": unit},
    }


def make_medication_request(
    req_id: str,
    patient_id: str,
    drug_name: str,
    status: str,
    authored_on: str,
    period_start: str | None = None,
    period_end: str | None = None,
    dosage: str = "",
) -> Dict[str, Any]:
    res: Dict[str, Any] = {
        "resourceType": "MedicationRequest",
        "id": req_id,
        "status": status,
        "intent": "order",
        "medicationCodeableConcept": {"text": drug_name},
        "subject": {"reference": f"Patient/{patient_id}"},
        "authoredOn": authored_on,
        "dosageInstruction": [{"text": dosage}] if dosage else [],
    }
    if period_start or period_end:
        res["dispenseRequest"] = {
            "validityPeriod": {
                k: v for k, v in (("start", period_start), ("end", period_end)) if v is not None
            }
        }
    return res


def make_medication_statement(
    stmt_id: str,
    patient_id: str,
    drug_name: str,
    status: str,
    effective_start: str,
    effective_end: str | None,
    asserted_at: str,
    source_label: str,
    certainty: str = "reported",
) -> Dict[str, Any]:
    period: Dict[str, str] = {"start": effective_start}
    if effective_end:
        period["end"] = effective_end
    return {
        "resourceType": "MedicationStatement",
        "id": stmt_id,
        "status": status,
        "medicationCodeableConcept": {"text": drug_name},
        "subject": {"reference": f"Patient/{patient_id}"},
        "effectivePeriod": period,
        "dateAsserted": asserted_at,
        "informationSource": {"display": source_label},
        "note": [{"text": f"certainty={certainty}"}],
    }


def make_allergy_intolerance(
    allergy_id: str,
    patient_id: str,
    substance: str,
    manifestation: str,
    verification_status: str,
    recorded_date: str,
) -> Dict[str, Any]:
    return {
        "resourceType": "AllergyIntolerance",
        "id": allergy_id,
        "clinicalStatus": {"coding": [{"code": "active"}]},
        "verificationStatus": {"coding": [{"code": verification_status}]},
        "code": {"text": substance},
        "patient": {"reference": f"Patient/{patient_id}"},
        "recordedDate": recorded_date,
        "reaction": [{"manifestation": [{"text": manifestation}]}],
    }


def build_base_fhir_r4_bundle(spec: BasePatientSpec, reference_date: str = "2026-10-15") -> Dict[str, Any]:
    """Builds a neutral baseline FHIR R4 Bundle with NO conflicting medications or allergies.

    Controlled discrepancies and observations are applied strictly via versioned overlays
    so randomly generated baseline drugs/allergies never invalidate expected outcomes.
    """
    given, family = spec.full_name.split(" ", 1)
    entries: List[Dict[str, Any]] = [
        {
            "resource": {
                "resourceType": "Patient",
                "id": spec.base_patient_id,
                "identifier": [{"system": "http://chartlock.local/mrn", "value": spec.mrn}],
                "name": [{"family": family, "given": [given], "text": spec.full_name}],
                "birthDate": spec.birth_date,
            }
        },
        {
            "resource": {
                "resourceType": "Encounter",
                "id": f"enc-{spec.base_patient_id}-01",
                "status": "finished",
                "class": {"code": "AMB", "display": "outpatient"},
                "subject": {"reference": f"Patient/{spec.base_patient_id}"},
                "period": {"start": "2026-04-10T09:00:00Z", "end": "2026-04-10T09:30:00Z"},
            }
        },
        {
            "resource": {
                "resourceType": "Claim",
                "id": f"CLM-{spec.base_patient_id.split('-')[-1]}-9001",
                "status": "active",
                "use": "claim",
                "patient": {"reference": f"Patient/{spec.base_patient_id}"},
                "created": reference_date,
                "provider": {"display": "Synthetic Demonstration Clinic"},
            }
        },
    ]

    return {
        "resourceType": "Bundle",
        "id": f"bundle-{spec.base_patient_id}",
        "type": "collection",
        "meta": {
            "tag": [
                {"system": "http://chartlock.local/provenance", "code": "hand_authored_fhir_r4_sample"},
                {"system": "http://chartlock.local/synthea-cli", "code": "pending_local_jar"},
            ]
        },
        "entry": entries,
    }


def canonical_json(obj: Any) -> str:
    return json.dumps(obj, sort_keys=True, separators=(",", ":"), ensure_ascii=False)
