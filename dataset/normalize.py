"""FHIR R4 bundle normalizer for ChartLock Phase 4.

Extracts and normalizes encounters, observations, medication orders, reported
medication statements, allergy records, and clinical notes while preserving:
- event time (`effective_at` / `observed_on`) separately from known time (`issued_at` / `known_at`)
- exact units and statuses (never silently converting incompatible units or trusting entered-in-error rows)
- negation, family history, exact/normalized duplicates, uncertainty, and future results
- role-partitioned views so whole-chart ingestion never enters Billing or Pharmacy
"""

from __future__ import annotations

import base64
import hashlib
import re
from typing import Any, Dict, List, Optional


def _sha256_text(text: str) -> str:
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def _normalize_whitespace(text: str) -> str:
    return re.sub(r"\s+", " ", text.strip()).lower()


def _detect_note_signals(text: str) -> Dict[str, bool]:
    lower = text.lower()
    negation = any(
        phrase in lower
        for phrase in (
            "no known drug allergies",
            "denies prior",
            "denies any",
            "no personal history",
            "never had a reaction",
            "explicitly denies",
        )
    )
    family_history = any(
        phrase in lower
        for phrase in (
            "family history",
            "mother had",
            "patient's mother",
            "father had",
            "sibling had",
            "maternal",
        )
    )
    uncertainty = any(
        phrase in lower
        for phrase in (
            "unconfirmed",
            "not formally evaluated",
            "uncertain",
            "unsure",
            "patient reports",
            "reportedly",
            "possible",
        )
    )
    return {
        "has_negation": negation,
        "has_family_history": family_history,
        "has_uncertainty": uncertainty,
    }


def normalize_fhir_bundle(bundle: Dict[str, Any], as_of: str) -> Dict[str, Any]:
    """Normalizes a FHIR R4 Bundle into role-partitioned ChartLock inputs."""
    if bundle.get("resourceType") != "Bundle":
        raise ValueError("Expected FHIR R4 Bundle resource")

    patient_meta: Optional[Dict[str, Any]] = None
    encounters: List[Dict[str, Any]] = []
    observations: List[Dict[str, Any]] = []
    medication_orders: List[Dict[str, Any]] = []
    medication_statements: List[Dict[str, Any]] = []
    allergies: List[Dict[str, Any]] = []
    clinical_documents: List[Dict[str, Any]] = []
    billing_claims: List[Dict[str, Any]] = []

    seen_doc_hashes: Dict[str, str] = {}

    for entry in bundle.get("entry", []):
        res = entry.get("resource", {})
        rtype = res.get("resourceType")

        if rtype == "Patient":
            mrn = next(
                (i.get("value") for i in res.get("identifier", []) if i.get("value")),
                f"MRN-{res.get('id', 'UNKNOWN')}",
            )
            full_name = (
                res.get("name", [{}])[0].get("text")
                or " ".join(res.get("name", [{}])[0].get("given", []))
                + " "
                + res.get("name", [{}])[0].get("family", "")
            ).strip()
            patient_meta = {
                "patient_id": res["id"],
                "full_name": full_name,
                "dob": res.get("birthDate", "1980-01-01"),
                "mrn": mrn,
            }

        elif rtype == "Encounter":
            encounters.append(
                {
                    "encounter_id": res["id"],
                    "status": res.get("status", "unknown"),
                    "class": res.get("class", {}).get("code", "AMB"),
                    "start": res.get("period", {}).get("start"),
                    "end": res.get("period", {}).get("end"),
                }
            )

        elif rtype == "Observation":
            vq = res.get("valueQuantity", {})
            effective_at = res.get("effectiveDateTime")
            issued_at = res.get("issued") or effective_at
            status = res.get("status", "unknown")
            unit = vq.get("unit") or vq.get("code") or ""
            known_after_as_of = bool(issued_at and issued_at > as_of)
            observations.append(
                {
                    "observation_id": res["id"],
                    "code": res.get("code", {}).get("coding", [{}])[0].get("code", ""),
                    "display": res.get("code", {}).get("text", "Observation"),
                    "status": status,
                    "value": vq.get("value"),
                    "unit": unit,
                    "unit_compatible_egfr": unit.lower() in {"ml/min/1.73m2", "ml/min/1.73 m2"},
                    "effective_at": effective_at,
                    "issued_at": issued_at,
                    "is_entered_in_error": status == "entered-in-error",
                    "known_after_as_of": known_after_as_of,
                }
            )

        elif rtype == "MedicationRequest":
            vp = res.get("dispenseRequest", {}).get("validityPeriod", {})
            medication_orders.append(
                {
                    "order_id": res["id"],
                    "drug_name": res.get("medicationCodeableConcept", {}).get("text", ""),
                    "status": res.get("status", "unknown"),
                    "authored_on": res.get("authoredOn"),
                    "start_date": vp.get("start"),
                    "end_date": vp.get("end"),
                    "dosage": (res.get("dosageInstruction") or [{}])[0].get("text", ""),
                }
            )

        elif rtype == "MedicationStatement":
            ep = res.get("effectivePeriod", {})
            note_text = (res.get("note") or [{}])[0].get("text", "")
            certainty = "reported"
            if "certainty=" in note_text:
                certainty = note_text.split("certainty=", 1)[1].split()[0]
            medication_statements.append(
                {
                    "statement_id": res["id"],
                    "drug_name": res.get("medicationCodeableConcept", {}).get("text", ""),
                    "status": res.get("status", "unknown"),
                    "effective_start": ep.get("start"),
                    "effective_end": ep.get("end"),
                    "asserted_at": res.get("dateAsserted"),
                    "source_label": res.get("informationSource", {}).get("display", "patient_report"),
                    "certainty": certainty,
                }
            )

        elif rtype == "AllergyIntolerance":
            allergies.append(
                {
                    "allergy_id": res["id"],
                    "substance": res.get("code", {}).get("text", ""),
                    "verification": res.get("verificationStatus", {})
                    .get("coding", [{}])[0]
                    .get("code", "unconfirmed"),
                    "manifestation": (
                        res.get("reaction", [{}])[0].get("manifestation", [{}])[0].get("text", "")
                    ),
                    "recorded_date": res.get("recordedDate"),
                }
            )

        elif rtype == "DocumentReference":
            att = res.get("content", [{}])[0].get("attachment", {})
            raw_b64 = att.get("data", "")
            content = base64.b64decode(raw_b64.encode("ascii")).decode("utf-8") if raw_b64 else ""
            content_sha = _sha256_text(content)
            norm_hash = _sha256_text(_normalize_whitespace(content))
            duplicate_of = seen_doc_hashes.get(norm_hash)
            if duplicate_of is None:
                seen_doc_hashes[norm_hash] = res["id"]

            observed_on = res.get("context", {}).get("period", {}).get("start", "")
            known_at = res.get("date", observed_on)
            signals = _detect_note_signals(content)
            doc_type = res.get("type", {}).get("coding", [{}])[0].get("code", "clinical_note")
            clinical_documents.append(
                {
                    "document_id": res["id"],
                    "doc_type": doc_type,
                    "title": res.get("description", "Clinical Note"),
                    "observed_on": observed_on,
                    "known_at": known_at,
                    "known_after_as_of": bool(known_at and known_at > as_of),
                    "content": content,
                    "content_sha256": content_sha,
                    "lineage_hash": norm_hash,
                    "duplicate_of": duplicate_of,
                    "signals": signals,
                }
            )

        elif rtype == "Claim":
            billing_claims.append(
                {
                    "claim_id": res["id"],
                    "claim_status": "PENDING_PAYER_REVIEW",
                    "encounter_date": res.get("created", as_of[:10]),
                    "administrative_only": True,
                }
            )

    if patient_meta is None:
        raise ValueError("FHIR R4 Bundle missing Patient resource")

    # Role-partitioned outputs: NEVER ingest raw clinical notes into Pharmacy or Billing!
    return {
        "patient": patient_meta,
        "as_of": as_of,
        "roles": {
            "clinical": {
                "encounters": encounters,
                "documents": clinical_documents,
                "allergies": allergies,
                "medication_orders": medication_orders,
                "medication_statements": medication_statements,
            },
            "pharmacy": {
                "medication_orders": medication_orders,
                "medication_statements": medication_statements,
                "observations": observations,
                "approved_shared_allergies": allergies,
            },
            "billing": {
                "claims": billing_claims,
            },
        },
    }
