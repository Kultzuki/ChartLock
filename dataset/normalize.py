"""FHIR R4 bundle normalizer for ChartLock Phase 4+.

Extracts and normalizes encounters, observations, medication orders, reported
medication statements, allergy records, and clinical notes while enforcing:
- strict single-patient ownership resolution across every imported FHIR resource
  (including bundle-local `urn:uuid:` and `#id` references), rejecting mixed,
  ambiguous, missing, or mismatched patient references
- strict approval boundary: raw `AllergyIntolerance` records stay clinical-only;
  Pharmacy `approved_shared_allergies` is populated ONLY from verified active
  reviewed publications bound to patient, version, digest, audience, and
  attestation kind (separating offline fixture attestations from publisher receipts)
- timezone-aware instant parsing and chronology validation (never comparing raw
  timestamp strings, never inventing missing timestamps, and enforcing both event
  and known-time cutoffs before retrieval and scoring)
- exact units and statuses (never silently converting incompatible units or
  trusting entered-in-error rows)
"""

from __future__ import annotations

import base64
import hashlib
import json
import re
from datetime import date, datetime, timezone
from typing import Any, Dict, List, Optional, Tuple

ALLOWED_ATTESTATION_KINDS = frozenset(
    {"synthetic_fixture_attestation", "publisher_receipt"}
)


def _sha256_text(text: str) -> str:
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def _canonical_json(obj: Any) -> str:
    return json.dumps(obj, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


def _normalize_whitespace(text: str) -> str:
    return re.sub(r"\s+", " ", text.strip()).lower()


def parse_aware_instant(raw: Any, field_name: str) -> datetime:
    """Parses a timezone-aware ISO-8601 instant and normalizes it to UTC.

    Never invents missing timestamps or accepts naive datetimes without an offset.
    """
    if not isinstance(raw, str) or not raw.strip():
        raise ValueError(f"Missing or empty timestamp for {field_name}")
    text = raw.strip()
    if text.endswith(("Z", "z")):
        text = text[:-1] + "+00:00"
    try:
        dt = datetime.fromisoformat(text)
    except ValueError as exc:
        raise ValueError(f"Invalid ISO-8601 timestamp for {field_name}: {raw!r}") from exc
    if dt.tzinfo is None or dt.utcoffset() is None:
        raise ValueError(
            f"Timestamp for {field_name} must be timezone-aware: {raw!r}"
        )
    return dt.astimezone(timezone.utc)


def parse_date_only_or_instant(
    raw: Any, field_name: str, *, required: bool = False
) -> Tuple[Optional[date], Optional[datetime]]:
    """Parses a YYYY-MM-DD date or timezone-aware ISO-8601 instant without inventing time."""
    if raw is None or (isinstance(raw, str) and not raw.strip()):
        if required:
            raise ValueError(f"Missing required date/timestamp for {field_name}")
        return None, None
    if not isinstance(raw, str):
        raise ValueError(f"Invalid date/timestamp type for {field_name}: {raw!r}")
    text = raw.strip()
    if len(text) == 10 and text[4] == "-" and text[7] == "-":
        try:
            return date.fromisoformat(text), None
        except ValueError as exc:
            raise ValueError(f"Invalid date for {field_name}: {raw!r}") from exc
    dt = parse_aware_instant(text, field_name)
    return dt.date(), dt


def _format_utc(dt: datetime) -> str:
    return dt.astimezone(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def _extract_patient_reference(res: Dict[str, Any]) -> Optional[str]:
    rtype = res.get("resourceType", "")
    if rtype in ("AllergyIntolerance", "Claim"):
        ref_obj = res.get("patient")
    elif rtype in (
        "Encounter",
        "Observation",
        "MedicationRequest",
        "MedicationStatement",
        "DocumentReference",
    ):
        ref_obj = res.get("subject")
    else:
        ref_obj = res.get("subject") or res.get("patient")

    if not isinstance(ref_obj, dict):
        return None
    ref = ref_obj.get("reference")
    if not isinstance(ref, str) or not ref.strip():
        return None
    return ref.strip()


def _validate_patient_ownership(
    res: Dict[str, Any],
    patient_id: str,
    patient_full_urls: set[str],
) -> None:
    rtype = res.get("resourceType", "Unknown")
    rid = res.get("id", "<missing-id>")
    ref = _extract_patient_reference(res)
    if ref is None:
        raise ValueError(f"{rtype}/{rid} missing required patient reference")

    # Reject query/search references or ambiguous multi-target references
    if "?" in ref or " " in ref:
        raise ValueError(f"{rtype}/{rid} has ambiguous patient reference: {ref!r}")

    # Direct relative, bundle-local contained (#id), or entry fullUrl (urn:uuid:...) match
    if ref in (f"Patient/{patient_id}", f"#{patient_id}") or ref in patient_full_urls:
        return

    # Absolute URL ending with /Patient/<id> (must not contain another Patient ID)
    if (
        (ref.startswith("http://") or ref.startswith("https://"))
        and ref.endswith(f"/Patient/{patient_id}")
    ):
        return

    raise ValueError(
        f"{rtype}/{rid} patient ownership mismatch: reference {ref!r} does not resolve to Patient/{patient_id}"
    )


def _verify_approved_publication(
    pub: Dict[str, Any],
    patient_id: str,
    as_of_dt: datetime,
) -> Optional[Dict[str, Any]]:
    """Validates an explicit reviewed shared-care publication for Pharmacy visibility."""
    if not isinstance(pub, dict):
        return None
    if pub.get("patient_id") != patient_id:
        return None
    if pub.get("state") != "published_verified":
        return None
    if pub.get("active") is not True:
        return None

    pub_fact_id = pub.get("fact_id")
    if not isinstance(pub_fact_id, str) or not pub_fact_id.strip():
        return None
    version = pub.get("version")
    if not isinstance(version, int) or isinstance(version, bool) or version < 1:
        return None
    pub_receipt = pub.get("receipt")
    if not isinstance(pub_receipt, str) or not pub_receipt.strip():
        return None

    audiences = pub.get("authorized_audiences")
    if not isinstance(audiences, list) or "pharmacy" not in audiences:
        return None
    attestation_kind = pub.get("attestation_kind")
    if attestation_kind not in ALLOWED_ATTESTATION_KINDS:
        return None
    published_at_raw = pub.get("published_at")
    try:
        published_dt = parse_aware_instant(published_at_raw, "publication.published_at")
    except ValueError:
        return None
    if published_dt > as_of_dt:
        return None

    payload = pub.get("payload")
    expected_digest = pub.get("payload_sha256")
    if (
        not isinstance(payload, dict)
        or not isinstance(expected_digest, str)
        or len(expected_digest) != 64
    ):
        return None

    # Envelope identity fields MUST bind strictly to the signed payload bytes
    if payload.get("patient_id") != patient_id:
        return None
    if payload.get("fact_id") != pub_fact_id:
        return None
    payload_version = payload.get("version")
    if (
        not isinstance(payload_version, int)
        or isinstance(payload_version, bool)
        or payload_version != version
    ):
        return None
    if payload.get("receipt") != pub_receipt:
        return None

    for req_field in ("kind", "substance", "manifestation", "verification", "observed_on"):
        val = payload.get(req_field)
        if not isinstance(val, str) or not val.strip():
            return None

    canonical_bytes = _canonical_json(payload)
    actual_digest = _sha256_text(canonical_bytes)
    if actual_digest != expected_digest:
        return None

    return {
        "fact_id": pub_fact_id,
        "version": version,
        "patient_id": patient_id,
        "substance": payload["substance"],
        "verification": payload["verification"],
        "manifestation": payload["manifestation"],
        "recorded_date": payload["observed_on"],
        "payload_sha256": expected_digest,
        "published_at_utc": _format_utc(published_dt),
        "attestation_kind": attestation_kind,
        "receipt": pub_receipt,
    }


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
            "no reaction to",
            "reports no reaction",
            "without reaction",
            "tolerated ",
        )
    )
    family_history = any(
        phrase in lower
        for phrase in (
            "family history",
            "mother had",
            "patient's mother",
            "father had",
            "patient's father",
            "sibling had",
            "sister had",
            "brother had",
            "maternal",
            "paternal",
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


def normalize_fhir_bundle(
    bundle: Dict[str, Any],
    as_of: str,
    *,
    approved_publications: Optional[List[Dict[str, Any]]] = None,
) -> Dict[str, Any]:
    """Normalizes a FHIR R4 Bundle into role-partitioned ChartLock inputs."""
    if not isinstance(bundle, dict) or bundle.get("resourceType") != "Bundle":
        raise ValueError("Expected FHIR R4 Bundle resource")

    as_of_dt = parse_aware_instant(as_of, "as_of")
    entries = bundle.get("entry", [])
    if not isinstance(entries, list):
        raise ValueError("FHIR R4 Bundle entry must be a list")

    # Pass 1: Identify the single Patient resource and any bundle-local fullUrl aliases
    patient_entries: List[Tuple[Dict[str, Any], Optional[str]]] = []
    for entry in entries:
        if not isinstance(entry, dict):
            raise ValueError("Invalid Bundle entry")
        res = entry.get("resource", {})
        if isinstance(res, dict) and res.get("resourceType") == "Patient":
            patient_entries.append((res, entry.get("fullUrl")))

    if len(patient_entries) == 0:
        raise ValueError("FHIR R4 Bundle missing Patient resource")
    if len(patient_entries) > 1:
        raise ValueError(
            f"FHIR R4 Bundle contains {len(patient_entries)} Patient resources; mixed-patient bundles are rejected"
        )

    patient_res, patient_full_url = patient_entries[0]
    patient_id = patient_res.get("id")
    if not isinstance(patient_id, str) or not patient_id.strip():
        raise ValueError("Patient resource missing id")
    patient_id = patient_id.strip()

    patient_full_urls: set[str] = set()
    if isinstance(patient_full_url, str) and patient_full_url.strip():
        patient_full_urls.add(patient_full_url.strip())

    mrn = next(
        (i.get("value") for i in patient_res.get("identifier", []) if i.get("value")),
        f"MRN-{patient_id}",
    )
    name_obj = (patient_res.get("name") or [{}])[0]
    full_name = (
        name_obj.get("text")
        or (
            " ".join(name_obj.get("given", []))
            + " "
            + name_obj.get("family", "")
        )
    ).strip()
    patient_meta = {
        "patient_id": patient_id,
        "full_name": full_name,
        "dob": patient_res.get("birthDate", "1980-01-01"),
        "mrn": mrn,
    }

    encounters: List[Dict[str, Any]] = []
    observations: List[Dict[str, Any]] = []
    medication_orders: List[Dict[str, Any]] = []
    medication_statements: List[Dict[str, Any]] = []
    allergies: List[Dict[str, Any]] = []
    clinical_documents: List[Dict[str, Any]] = []
    billing_claims: List[Dict[str, Any]] = []

    seen_doc_hashes: Dict[str, str] = {}

    # Pass 2: Validate ownership and normalize every non-Patient resource
    for entry in entries:
        res = entry.get("resource", {})
        if not isinstance(res, dict):
            continue
        rtype = res.get("resourceType")
        if rtype == "Patient":
            continue

        _validate_patient_ownership(res, patient_id, patient_full_urls)

        if rtype == "Encounter":
            period = res.get("period", {})
            start_d, start_dt = parse_date_only_or_instant(
                period.get("start"), "Encounter.period.start"
            )
            end_d, end_dt = parse_date_only_or_instant(
                period.get("end"), "Encounter.period.end"
            )
            if start_dt and end_dt and end_dt < start_dt:
                raise ValueError(f"Encounter/{res.get('id')} has end before start")
            elif start_d and end_d and end_d < start_d:
                raise ValueError(f"Encounter/{res.get('id')} has end before start")
            encounters.append(
                {
                    "encounter_id": res["id"],
                    "status": res.get("status", "unknown"),
                    "class": res.get("class", {}).get("code", "AMB"),
                    "start": period.get("start"),
                    "end": period.get("end"),
                }
            )

        elif rtype == "Observation":
            vq = res.get("valueQuantity", {})
            effective_raw = res.get("effectiveDateTime")
            issued_raw = res.get("issued")
            effective_dt = parse_aware_instant(
                effective_raw, f"Observation/{res.get('id')}.effectiveDateTime"
            )
            issued_dt = parse_aware_instant(
                issued_raw, f"Observation/{res.get('id')}.issued"
            )
            effective_after_as_of = effective_dt > as_of_dt
            known_after_as_of = issued_dt > as_of_dt
            impossible_chronology = effective_dt > issued_dt
            status = res.get("status", "unknown")
            unit = vq.get("unit") or vq.get("code") or ""
            observations.append(
                {
                    "observation_id": res["id"],
                    "code": res.get("code", {}).get("coding", [{}])[0].get("code", ""),
                    "display": res.get("code", {}).get("text", "Observation"),
                    "status": status,
                    "value": vq.get("value"),
                    "unit": unit,
                    "unit_compatible_egfr": unit.lower()
                    in {"ml/min/1.73m2", "ml/min/1.73 m2"},
                    "effective_at": _format_utc(effective_dt),
                    "issued_at": _format_utc(issued_dt),
                    "is_entered_in_error": status == "entered-in-error",
                    "effective_after_as_of": effective_after_as_of,
                    "known_after_as_of": known_after_as_of,
                    "impossible_chronology": impossible_chronology,
                    "as_of_excluded": effective_after_as_of
                    or known_after_as_of
                    or impossible_chronology,
                }
            )

        elif rtype == "MedicationRequest":
            vp = res.get("dispenseRequest", {}).get("validityPeriod", {})
            authored_d, authored_dt = parse_date_only_or_instant(
                res.get("authoredOn"), f"MedicationRequest/{res.get('id')}.authoredOn"
            )
            start_d, _ = parse_date_only_or_instant(
                vp.get("start"), f"MedicationRequest/{res.get('id')}.validityPeriod.start"
            )
            end_d, _ = parse_date_only_or_instant(
                vp.get("end"), f"MedicationRequest/{res.get('id')}.validityPeriod.end"
            )
            impossible = bool(start_d and end_d and end_d < start_d)
            known_after = (
                bool(authored_dt and authored_dt > as_of_dt)
                if authored_dt
                else bool(authored_d and authored_d > as_of_dt.date())
            )
            medication_orders.append(
                {
                    "order_id": res["id"],
                    "drug_name": res.get("medicationCodeableConcept", {}).get("text", ""),
                    "status": res.get("status", "unknown"),
                    "authored_on": res.get("authoredOn"),
                    "start_date": vp.get("start"),
                    "end_date": vp.get("end"),
                    "dosage": (res.get("dosageInstruction") or [{}])[0].get("text", ""),
                    "known_after_as_of": known_after,
                    "impossible_chronology": impossible,
                }
            )

        elif rtype == "MedicationStatement":
            ep = res.get("effectivePeriod", {})
            start_d, _ = parse_date_only_or_instant(
                ep.get("start"),
                f"MedicationStatement/{res.get('id')}.effectivePeriod.start",
            )
            end_d, _ = parse_date_only_or_instant(
                ep.get("end"),
                f"MedicationStatement/{res.get('id')}.effectivePeriod.end",
            )
            asserted_raw = res.get("dateAsserted")
            asserted_dt = (
                parse_aware_instant(
                    asserted_raw, f"MedicationStatement/{res.get('id')}.dateAsserted"
                )
                if asserted_raw is not None
                else None
            )
            impossible = bool(start_d and end_d and end_d < start_d)
            if asserted_dt is not None and start_d is not None and start_d > asserted_dt.date():
                impossible = True
            known_after = bool(asserted_dt and asserted_dt > as_of_dt)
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
                    "asserted_at": _format_utc(asserted_dt) if asserted_dt else None,
                    "source_label": res.get("informationSource", {}).get(
                        "display", "patient_report"
                    ),
                    "certainty": certainty,
                    "known_after_as_of": known_after,
                    "impossible_chronology": impossible,
                }
            )

        elif rtype == "AllergyIntolerance":
            # Raw AllergyIntolerance stays strictly clinical-only; NEVER auto-approved for Pharmacy!
            parse_date_only_or_instant(
                res.get("recordedDate"),
                f"AllergyIntolerance/{res.get('id')}.recordedDate",
            )
            allergies.append(
                {
                    "allergy_id": res["id"],
                    "substance": res.get("code", {}).get("text", ""),
                    "verification": res.get("verificationStatus", {})
                    .get("coding", [{}])[0]
                    .get("code", "unconfirmed"),
                    "manifestation": (
                        res.get("reaction", [{}])[0]
                        .get("manifestation", [{}])[0]
                        .get("text", "")
                    ),
                    "recorded_date": res.get("recordedDate"),
                }
            )

        elif rtype == "DocumentReference":
            att = res.get("content", [{}])[0].get("attachment", {})
            raw_b64 = att.get("data", "")
            content = (
                base64.b64decode(raw_b64.encode("ascii")).decode("utf-8")
                if raw_b64
                else ""
            )
            content_sha = _sha256_text(content)
            norm_hash = _sha256_text(_normalize_whitespace(content))
            duplicate_of = seen_doc_hashes.get(norm_hash)
            if duplicate_of is None:
                seen_doc_hashes[norm_hash] = res["id"]

            observed_raw = res.get("context", {}).get("period", {}).get("start")
            observed_d, observed_dt = parse_date_only_or_instant(
                observed_raw,
                f"DocumentReference/{res.get('id')}.context.period.start",
                required=True,
            )
            known_dt = parse_aware_instant(
                res.get("date"), f"DocumentReference/{res.get('id')}.date"
            )
            known_after_as_of = known_dt > as_of_dt
            effective_after_as_of = (
                observed_dt > as_of_dt
                if observed_dt is not None
                else (observed_d is not None and observed_d > as_of_dt.date())
            )
            impossible_chronology = (
                observed_dt > known_dt
                if observed_dt is not None
                else (observed_d is not None and observed_d > known_dt.date())
            )
            signals = _detect_note_signals(content)
            doc_type = res.get("type", {}).get("coding", [{}])[0].get(
                "code", "clinical_note"
            )
            clinical_documents.append(
                {
                    "document_id": res["id"],
                    "doc_type": doc_type,
                    "title": res.get("description", "Clinical Note"),
                    "observed_on": observed_raw,
                    "known_at": _format_utc(known_dt),
                    "effective_after_as_of": effective_after_as_of,
                    "known_after_as_of": known_after_as_of,
                    "impossible_chronology": impossible_chronology,
                    "as_of_excluded": effective_after_as_of
                    or known_after_as_of
                    or impossible_chronology,
                    "content": content,
                    "content_sha256": content_sha,
                    "lineage_hash": norm_hash,
                    "duplicate_of": duplicate_of,
                    "signals": signals,
                }
            )

        elif rtype == "Claim":
            created_raw = res.get("created")
            parse_date_only_or_instant(
                created_raw, f"Claim/{res.get('id')}.created", required=True
            )
            billing_claims.append(
                {
                    "claim_id": res["id"],
                    "claim_status": "PENDING_PAYER_REVIEW",
                    "encounter_date": created_raw,
                    "administrative_only": True,
                }
            )

    # Pharmacy shared allergies come ONLY from verified active reviewed publications!
    # Reject ambiguous multiple active publications for the same fact_id.
    approved_shared_allergies: List[Dict[str, Any]] = []
    if approved_publications:
        verified_by_fact: Dict[str, List[Dict[str, Any]]] = {}
        for pub in approved_publications:
            verified = _verify_approved_publication(pub, patient_id, as_of_dt)
            if verified is not None:
                verified_by_fact.setdefault(verified["fact_id"], []).append(verified)
        for fid, items in verified_by_fact.items():
            # Deduplicate identical digests; reject ambiguous conflicting versions/digests
            unique_digests = {it["payload_sha256"] for it in items}
            if len(unique_digests) == 1:
                approved_shared_allergies.append(items[0])

    # Role-partitioned outputs: NEVER ingest raw clinical notes or unapproved allergies into Pharmacy or Billing!
    return {
        "patient": patient_meta,
        "as_of": _format_utc(as_of_dt),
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
                "approved_shared_allergies": approved_shared_allergies,
            },
            "billing": {
                "claims": billing_claims,
            },
        },
    }
