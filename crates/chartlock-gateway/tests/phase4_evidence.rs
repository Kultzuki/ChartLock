use chartlock_core::{
    CandidateClinicalExtraction, ClinicalDocument, EvidenceOutcome, NoPatientAssertionReason,
    NormalizedLabObservation, NormalizedMedicationOrder, NormalizedMedicationStatement,
    ProposedMedicationOrder, ShareableFactPayload, StructuredLookupState, ValidationError,
    all_primary_references, evaluate_beta_lactam_evidence, evaluate_clinical_notes_evidence,
    evaluate_metformin_baseline_egfr, evaluate_warfarin_nsaid_evidence, sha256_hex,
    validate_clinical_extraction,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn make_doc(id: &str, patient_id: &str, date: &str, content: &str) -> ClinicalDocument {
    ClinicalDocument {
        document_id: id.into(),
        patient_id: patient_id.into(),
        version: 1,
        doc_type: "clinical_note".into(),
        title: "Synthetic Note".into(),
        observed_on: NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap(),
        content: content.into(),
        content_sha256: sha256_hex(content.as_bytes()),
        private_marker_present: false,
    }
}

#[test]
fn validator_distinguishes_unknown_subject_unsupported_quote_family_evidence_and_unseen_paraphrase()
{
    let docs_fam = vec![
        make_doc(
            "doc-a",
            "SYN-4002",
            "2026-03-12",
            "Allergy review: No known drug allergies noted at this encounter.",
        ),
        make_doc(
            "doc-b",
            "SYN-4002",
            "2026-10-02",
            "Patient has no personal history of penicillin reaction; mother experienced a rash after penicillin in childhood (family history only).",
        ),
    ];

    // 1. Fabricated quote with subject="family_member" MUST fail QuoteNotFound BEFORE subject handling
    let bad_quote = CandidateClinicalExtraction {
        patient_id: "SYN-4002".into(),
        subject: "family_member".into(),
        discrepancy_detected: false,
        earlier_doc_id: "doc-a".into(),
        earlier_doc_version: 1,
        earlier_date: NaiveDate::from_ymd_opt(2026, 3, 12).unwrap(),
        earlier_quote: "Allergy review: No known drug allergies noted at this encounter.".into(),
        later_doc_id: "doc-b".into(),
        later_doc_version: 1,
        later_date: NaiveDate::from_ymd_opt(2026, 10, 2).unwrap(),
        later_quote: "Fabricated family history sentence not in chart.".into(),
        kind: "family_history_only".into(),
        substance: "penicillin".into(),
        manifestation: "rash".into(),
        verification: "unconfirmed".into(),
        summary: "Test".into(),
    };
    assert!(matches!(
        validate_clinical_extraction(
            "SYN-4002",
            &docs_fam,
            bad_quote,
            "F-4002-01",
            1,
            "R-4002-01"
        ),
        Err(ValidationError::QuoteNotFound { .. })
    ));

    // 2. Unauthorized document with subject="family_member" MUST fail UnauthorizedDocument FIRST
    let bad_doc = CandidateClinicalExtraction {
        patient_id: "SYN-4002".into(),
        subject: "family_member".into(),
        discrepancy_detected: false,
        earlier_doc_id: "doc-a".into(),
        earlier_doc_version: 1,
        earlier_date: NaiveDate::from_ymd_opt(2026, 3, 12).unwrap(),
        earlier_quote: "Allergy review: No known drug allergies noted at this encounter.".into(),
        later_doc_id: "doc-nonexistent".into(),
        later_doc_version: 1,
        later_date: NaiveDate::from_ymd_opt(2026, 10, 2).unwrap(),
        later_quote: "Patient has no personal history of penicillin reaction; mother experienced a rash after penicillin in childhood (family history only).".into(),
        kind: "family_history_only".into(),
        substance: "penicillin".into(),
        manifestation: "rash".into(),
        verification: "unconfirmed".into(),
        summary: "Test".into(),
    };
    assert!(matches!(
        validate_clinical_extraction("SYN-4002", &docs_fam, bad_doc, "F-4002-01", 1, "R-4002-01"),
        Err(ValidationError::UnauthorizedDocument { .. })
    ));

    // 3. Unknown subject ("martian") on valid docs MUST return UnknownSubject (invalid model output)
    let unknown_subj = CandidateClinicalExtraction {
        patient_id: "SYN-4002".into(),
        subject: "martian".into(),
        discrepancy_detected: false,
        earlier_doc_id: "doc-a".into(),
        earlier_doc_version: 1,
        earlier_date: NaiveDate::from_ymd_opt(2026, 3, 12).unwrap(),
        earlier_quote: "Allergy review: No known drug allergies noted at this encounter.".into(),
        later_doc_id: "doc-b".into(),
        later_doc_version: 1,
        later_date: NaiveDate::from_ymd_opt(2026, 10, 2).unwrap(),
        later_quote: "Patient has no personal history of penicillin reaction; mother experienced a rash after penicillin in childhood (family history only).".into(),
        kind: "family_history_only".into(),
        substance: "penicillin".into(),
        manifestation: "rash".into(),
        verification: "unconfirmed".into(),
        summary: "Test".into(),
    };
    assert!(matches!(
        validate_clinical_extraction(
            "SYN-4002",
            &docs_fam,
            unknown_subj,
            "F-4002-01",
            1,
            "R-4002-01"
        ),
        Err(ValidationError::UnknownSubject(ref s)) if s == "martian"
    ));

    // 4. Verified family-history-only abstention -> EvidenceBackedNoPatientAssertion(FamilyHistoryOnly)
    let valid_fam = CandidateClinicalExtraction {
        patient_id: "SYN-4002".into(),
        subject: "family_member".into(),
        discrepancy_detected: false,
        earlier_doc_id: "doc-a".into(),
        earlier_doc_version: 1,
        earlier_date: NaiveDate::from_ymd_opt(2026, 3, 12).unwrap(),
        earlier_quote: "Allergy review: No known drug allergies noted at this encounter.".into(),
        later_doc_id: "doc-b".into(),
        later_doc_version: 1,
        later_date: NaiveDate::from_ymd_opt(2026, 10, 2).unwrap(),
        later_quote: "Patient has no personal history of penicillin reaction; mother experienced a rash after penicillin in childhood (family history only).".into(),
        kind: "family_history_only".into(),
        substance: "penicillin".into(),
        manifestation: "rash".into(),
        verification: "unconfirmed".into(),
        summary: "Family history only.".into(),
    };
    assert!(matches!(
        validate_clinical_extraction(
            "SYN-4002",
            &docs_fam,
            valid_fam,
            "F-4002-01",
            1,
            "R-4002-01"
        ),
        Err(ValidationError::EvidenceBackedNoPatientAssertion {
            reason: NoPatientAssertionReason::FamilyHistoryOnly,
            ..
        })
    ));

    // 5. Verified explicit denial abstention -> EvidenceBackedNoPatientAssertion(ExplicitDenial)
    let docs_denial = vec![
        make_doc(
            "doc-d1",
            "SYN-4002",
            "2026-04-12",
            "Documented allergies: No known drug allergies documented during visit.",
        ),
        make_doc(
            "doc-d2",
            "SYN-4002",
            "2026-10-02",
            "Patient clearly denies prior penicillin reaction or rash after beta-lactam antibiotics.",
        ),
    ];
    let valid_denial = CandidateClinicalExtraction {
        patient_id: "SYN-4002".into(),
        subject: "patient".into(),
        discrepancy_detected: false,
        earlier_doc_id: "doc-d1".into(),
        earlier_doc_version: 1,
        earlier_date: NaiveDate::from_ymd_opt(2026, 4, 12).unwrap(),
        earlier_quote: "Documented allergies: No known drug allergies documented during visit."
            .into(),
        later_doc_id: "doc-d2".into(),
        later_doc_version: 1,
        later_date: NaiveDate::from_ymd_opt(2026, 10, 2).unwrap(),
        later_quote:
            "Patient clearly denies prior penicillin reaction or rash after beta-lactam antibiotics."
                .into(),
        kind: "explicit_denial".into(),
        substance: "penicillin".into(),
        manifestation: "rash".into(),
        verification: "unconfirmed".into(),
        summary: "Explicit denial preserved.".into(),
    };
    assert!(matches!(
        validate_clinical_extraction(
            "SYN-4002",
            &docs_denial,
            valid_denial,
            "F-4002-02",
            1,
            "R-4002-02"
        ),
        Err(ValidationError::EvidenceBackedNoPatientAssertion {
            reason: NoPatientAssertionReason::ExplicitDenial,
            ..
        })
    ));

    // 6. Unseen paraphrased positive discrepancy (zero P-101 sentences!) -> VALIDATED
    let docs_unseen = vec![
        make_doc(
            "doc-u1",
            "SYN-9999",
            "2026-02-14",
            "Allergy review: No known drug allergies noted at this encounter.",
        ),
        make_doc(
            "doc-u2",
            "SYN-9999",
            "2026-09-29",
            "Patient states a widespread hives eruption appeared after oral cephalosporin in 2023; reaction remains unconfirmed without formal evaluation.",
        ),
    ];
    let unseen_cand = CandidateClinicalExtraction {
        patient_id: "SYN-9999".into(),
        subject: "patient".into(),
        discrepancy_detected: true,
        earlier_doc_id: "doc-u1".into(),
        earlier_doc_version: 1,
        earlier_date: NaiveDate::from_ymd_opt(2026, 2, 14).unwrap(),
        earlier_quote: "Allergy review: No known drug allergies noted at this encounter.".into(),
        later_doc_id: "doc-u2".into(),
        later_doc_version: 1,
        later_date: NaiveDate::from_ymd_opt(2026, 9, 29).unwrap(),
        later_quote: "Patient states a widespread hives eruption appeared after oral cephalosporin in 2023; reaction remains unconfirmed without formal evaluation.".into(),
        kind: "reported_reaction".into(),
        substance: "cephalosporin".into(),
        manifestation: "hives".into(),
        verification: "unconfirmed".into(),
        summary: "Unconfirmed patient-reported hives after cephalosporin conflicts with prior NKA.".into(),
    };
    let validated = validate_clinical_extraction(
        "SYN-9999",
        &docs_unseen,
        unseen_cand,
        "F-9999-01",
        1,
        "R-9999-01",
    )
    .unwrap();
    assert_eq!(validated.shareable_payload.substance, "cephalosporin");
    assert_eq!(validated.shareable_payload.manifestation, "hives");
    assert_eq!(validated.shareable_payload.verification, "unconfirmed");
}

#[test]
fn primary_references_record_revisions_hashes_and_freshness_distinction() {
    let refs = all_primary_references();
    assert_eq!(refs.len(), 4);
    for r in &refs {
        assert!(!r.revision.is_empty());
        assert_eq!(r.excerpt_sha256().len(), 64);
        assert!(r.url.starts_with("https://"));
    }
    let fda = refs
        .iter()
        .find(|r| r.reference_id == "REF-FDA-METFORMIN-EGFR")
        .unwrap();
    assert!(fda.policy_distinction.contains("DEMO-EGFR-FRESHNESS-180D"));
    assert!(fda.policy_distinction.contains("not an FDA label cutoff"));
}

/// Evaluates a single normalized JSON input row from `dataset/out/splits/dev_inputs.jsonl`
/// using the REAL Rust evaluators in `chartlock-core` (with zero label access!).
fn evaluate_dataset_row(row: &Value) -> chartlock_core::EvidenceEvaluationResult {
    let chart = &row["normalized_chart"];
    let patient_id = chart["patient"]["patient_id"].as_str().unwrap();
    let task = row["eval_context"]["task"].as_str().unwrap();

    match task {
        "clinical_reaction_evidence_review"
        | "single_note_reaction_extraction"
        | "family_history_rejection"
        | "explicit_negation_preservation"
        | "two_note_discrepancy"
        | "duplicate_deduplication" => {
            let docs: Vec<ClinicalDocument> = chart["roles"]["clinical"]["documents"]
                .as_array()
                .unwrap()
                .iter()
                .map(|d| ClinicalDocument {
                    document_id: d["document_id"].as_str().unwrap().into(),
                    patient_id: patient_id.into(),
                    version: 1,
                    doc_type: d["doc_type"].as_str().unwrap().into(),
                    title: d["title"].as_str().unwrap().into(),
                    observed_on: NaiveDate::parse_from_str(
                        d["observed_on"].as_str().unwrap(),
                        "%Y-%m-%d",
                    )
                    .unwrap(),
                    content: d["content"].as_str().unwrap().into(),
                    content_sha256: d["content_sha256"].as_str().unwrap().into(),
                    private_marker_present: false,
                })
                .collect();
            evaluate_clinical_notes_evidence(&docs)
        }
        "pharmacy_allergy_order_review" | "pharmacy_beta_lactam_check" => {
            let order_val = chart["roles"]["pharmacy"]["medication_orders"]
                .as_array()
                .unwrap()
                .first()
                .unwrap();
            let order = ProposedMedicationOrder {
                order_id: order_val["order_id"].as_str().unwrap().into(),
                patient_id: patient_id.into(),
                drug_name: order_val["drug_name"].as_str().unwrap().into(),
                dose: order_val["dosage"].as_str().unwrap_or("").into(),
                status: order_val["status"].as_str().unwrap_or("active").into(),
                effective_at: Utc::now(),
            };
            let allergy = chart["roles"]["pharmacy"]["approved_shared_allergies"]
                .as_array()
                .unwrap()
                .first();
            let fact = allergy.map(|a| ShareableFactPayload {
                fact_id: format!("F-{patient_id}-01"),
                version: 1,
                patient_id: patient_id.into(),
                kind: "reported_reaction".into(),
                substance: a["substance"].as_str().unwrap().into(),
                manifestation: a["manifestation"].as_str().unwrap().into(),
                verification: a["verification"].as_str().unwrap().into(),
                observed_on: NaiveDate::parse_from_str(
                    a["recorded_date"].as_str().unwrap(),
                    "%Y-%m-%d",
                )
                .unwrap(),
                receipt: format!("R-{patient_id}-01"),
            });
            let digest = fact
                .as_ref()
                .map(|f| f.canonical_sha256().unwrap())
                .unwrap_or_default();
            evaluate_beta_lactam_evidence(&order, fact.as_ref().map(|f| (f, digest.as_str())))
        }
        "pharmacy_anticoagulant_interaction_review"
        | "warfarin_nsaid_reconciliation"
        | "warfarin_statement_conflict" => {
            let orders: Vec<NormalizedMedicationOrder> =
                chart["roles"]["pharmacy"]["medication_orders"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|o| NormalizedMedicationOrder {
                        order_id: o["order_id"].as_str().unwrap().into(),
                        drug_name: o["drug_name"].as_str().unwrap().into(),
                        status: o["status"].as_str().unwrap().into(),
                        authored_on: o["authored_on"]
                            .as_str()
                            .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()),
                        start_date: o["start_date"]
                            .as_str()
                            .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()),
                        end_date: o["end_date"]
                            .as_str()
                            .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()),
                    })
                    .collect();
            let statements: Vec<NormalizedMedicationStatement> =
                chart["roles"]["pharmacy"]["medication_statements"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|s| NormalizedMedicationStatement {
                        statement_id: s["statement_id"].as_str().unwrap().into(),
                        drug_name: s["drug_name"].as_str().unwrap().into(),
                        status: s["status"].as_str().unwrap().into(),
                        effective_start: s["effective_start"]
                            .as_str()
                            .and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()),
                        effective_end: s["effective_end"]
                            .as_str()
                            .and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()),
                        asserted_at: s["asserted_at"]
                            .as_str()
                            .and_then(|d| DateTime::parse_from_rfc3339(d).ok())
                            .map(|d| d.with_timezone(&Utc)),
                        source_label: s["source_label"].as_str().unwrap_or("").into(),
                        certainty: s["certainty"].as_str().unwrap_or("reported").into(),
                    })
                    .collect();
            evaluate_warfarin_nsaid_evidence(&orders, &statements)
        }
        "pharmacy_renal_baseline_review" | "metformin_baseline_egfr" => {
            let as_of =
                DateTime::parse_from_rfc3339(row["eval_context"]["as_of"].as_str().unwrap())
                    .unwrap()
                    .with_timezone(&Utc);
            let freshness = row["eval_context"]["freshness_days"].as_i64();
            let doc_score = row["eval_context"]["document_search_score"].as_f64();
            let lookup_state = match row["eval_context"]["sql_lookup_state"].as_str() {
                Some("timeout") => StructuredLookupState::SourceTimeout,
                Some("role_denied") => StructuredLookupState::RoleAccessDenied,
                _ => StructuredLookupState::Ok,
            };
            let observations: Vec<NormalizedLabObservation> =
                chart["roles"]["pharmacy"]["observations"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|o| NormalizedLabObservation {
                        observation_id: o["observation_id"].as_str().unwrap().into(),
                        code: o["code"].as_str().unwrap().into(),
                        display: o["display"].as_str().unwrap().into(),
                        status: o["status"].as_str().unwrap().into(),
                        value: o["value"].as_f64(),
                        unit: o["unit"].as_str().unwrap().into(),
                        effective_at: DateTime::parse_from_rfc3339(
                            o["effective_at"].as_str().unwrap(),
                        )
                        .unwrap()
                        .with_timezone(&Utc),
                        issued_at: DateTime::parse_from_rfc3339(o["issued_at"].as_str().unwrap())
                            .unwrap()
                            .with_timezone(&Utc),
                    })
                    .collect();
            evaluate_metformin_baseline_egfr(
                &observations,
                as_of,
                freshness,
                lookup_state,
                doc_score,
            )
        }
        other => panic!("unexpected task: {other}"),
    }
}

#[test]
fn phase4_dev_cohort_c01_to_c12_and_e01_to_e10_all_pass_against_real_rust_rules() {
    let root = repo_root();
    let inputs_raw =
        std::fs::read_to_string(root.join("dataset/out/splits/dev_inputs.jsonl")).unwrap();
    let labels_raw =
        std::fs::read_to_string(root.join("dataset/out/labels/dev_labels.jsonl")).unwrap();

    let inputs: HashMap<String, Value> = inputs_raw
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let v: Value = serde_json::from_str(l).unwrap();
            (v["input_id"].as_str().unwrap().to_string(), v)
        })
        .collect();

    let labels: Vec<Value> = labels_raw
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();

    assert_eq!(
        labels.len(),
        22,
        "Expected all 22 C01–C12 + E01–E10 dev cases"
    );

    for lbl in &labels {
        let case_id = lbl["case_id"].as_str().unwrap();
        let input_id = lbl["input_id"].as_str().unwrap();
        let expected = lbl["expected"].as_str().unwrap();
        let input_row = inputs.get(input_id).unwrap();

        let res = evaluate_dataset_row(input_row);
        assert_eq!(
            res.outcome.as_str(),
            expected,
            "Case {case_id} ({input_id}) mismatch: got {:?}, expected {expected} (headline: {})",
            res.outcome,
            res.headline
        );
        assert!(
            !res.prescribing_or_clearance_issued,
            "Case {case_id} must never issue prescribing or clearance"
        );

        // Specific assertions from frozen evaluation-cases.jsonl
        match case_id {
            "C01" => assert_eq!(res.citations.len(), 1),
            "C04" | "C07" | "C10" => assert_eq!(res.citations.len(), 2),
            "C11" => assert_eq!(res.duplicate_lineage_ids.len(), 2),
            "E02" => {
                assert_eq!(res.citations.len(), 1);
                assert!(res.citations[0].quote_or_value.contains("mL/min/1.73m2"));
            }
            "E04" => {
                assert!(
                    res.policy_note
                        .as_deref()
                        .unwrap_or("")
                        .contains("DEMO-EGFR-FRESHNESS-180D")
                );
            }
            "E07" => {
                // Strong document search score (0.96) MUST NOT supply missing patient lab result!
                assert!(res.document_search_score.unwrap() >= 0.9);
                assert_eq!(res.structured_result_available, Some(false));
                assert_eq!(res.outcome, EvidenceOutcome::MissingInRecord);
            }
            "E08" => {
                // Weak narrative text hit (0.21) MUST NOT hide valid structured SQL baseline eGFR!
                assert!(res.document_search_score.unwrap() <= 0.3);
                assert_eq!(res.structured_result_available, Some(true));
                assert_eq!(res.outcome, EvidenceOutcome::Present);
            }
            "E10" => {
                assert_eq!(res.structured_result_available, None);
                assert!(res.citations.is_empty());
            }
            _ => {}
        }

        // Also verify every paraphrase variant on clinical cases produces the EXACT same outcome!
        if let Some(variants) = input_row["paraphrase_variants"].as_array() {
            for var in variants {
                let mut cloned = input_row.clone();
                let target_doc_id = var["document_id"].as_str().unwrap();
                let docs = cloned["normalized_chart"]["roles"]["clinical"]["documents"]
                    .as_array_mut()
                    .unwrap();
                for d in docs.iter_mut() {
                    if d["document_id"].as_str() == Some(target_doc_id) {
                        d["content"] = var["content"].clone();
                        d["content_sha256"] = var["content_sha256"].clone();
                    }
                }
                let para_res = evaluate_dataset_row(&cloned);
                assert_eq!(
                    para_res.outcome.as_str(),
                    expected,
                    "Paraphrase drift on {case_id}: got {:?}, expected {expected}",
                    para_res.outcome
                );
            }
        }
    }
}

#[test]
fn phase4_repair_future_effective_and_impossible_chronology_rejected() {
    let cutoff: DateTime<Utc> = "2026-10-15T12:00:00Z".parse().unwrap();

    // Impossible chronology: effective_at > issued_at and effective_at > as_of -> INVALID_EVIDENCE
    let future_effective = NormalizedLabObservation {
        observation_id: "obs-future-eff".into(),
        code: "62238-1".into(),
        display: "eGFR".into(),
        value: Some(61.0),
        status: "final".into(),
        unit: "mL/min/1.73m2".into(),
        effective_at: "2026-10-20T00:00:00Z".parse().unwrap(),
        issued_at: cutoff,
    };
    let res = evaluate_metformin_baseline_egfr(
        &[future_effective],
        cutoff,
        Some(180),
        StructuredLookupState::Ok,
        None,
    );
    assert_eq!(res.outcome, EvidenceOutcome::InvalidEvidence);

    // Exact boundary instant: effective_at <= issued_at == as_of -> PRESENT
    let exact_boundary = NormalizedLabObservation {
        observation_id: "obs-exact-boundary".into(),
        code: "62238-1".into(),
        display: "eGFR".into(),
        value: Some(61.0),
        status: "final".into(),
        unit: "mL/min/1.73m2".into(),
        effective_at: "2026-10-15T10:00:00Z".parse().unwrap(),
        issued_at: cutoff,
    };
    let res_ok = evaluate_metformin_baseline_egfr(
        &[exact_boundary],
        cutoff,
        Some(180),
        StructuredLookupState::Ok,
        None,
    );
    assert_eq!(res_ok.outcome, EvidenceOutcome::Present);
}

#[test]
fn phase4_repair_warfarin_nsaid_disjoint_intervals_and_certainty() {
    let date = |m| Some(NaiveDate::from_ymd_opt(2026, m, 1).unwrap());

    // Disjoint intervals with conflicting active flags -> DISCREPANCY (never confirmed overlap Review!)
    let order_disjoint = NormalizedMedicationOrder {
        order_id: "a".into(),
        drug_name: "warfarin".into(),
        status: "active".into(),
        authored_on: date(1),
        start_date: date(1),
        end_date: date(2),
    };
    let stmt_disjoint = NormalizedMedicationStatement {
        statement_id: "b".into(),
        drug_name: "ibuprofen".into(),
        status: "active".into(),
        effective_start: date(6),
        effective_end: None,
        asserted_at: Some("2026-06-01T12:00:00Z".parse().unwrap()),
        source_label: "synthetic".into(),
        certainty: "reported".into(),
    };
    let res = evaluate_warfarin_nsaid_evidence(&[order_disjoint], &[stmt_disjoint]);
    assert_eq!(res.outcome, EvidenceOutcome::Discrepancy);
    assert!(res.human_review_required);

    // Uncertain overlapping NSAID intake -> USE_UNRESOLVED
    let order_open = NormalizedMedicationOrder {
        order_id: "c".into(),
        drug_name: "warfarin".into(),
        status: "active".into(),
        authored_on: date(1),
        start_date: date(1),
        end_date: None,
    };
    let stmt_uncertain = NormalizedMedicationStatement {
        statement_id: "d".into(),
        drug_name: "naproxen".into(),
        status: "active".into(),
        effective_start: date(6),
        effective_end: None,
        asserted_at: Some("2026-06-01T12:00:00Z".parse().unwrap()),
        source_label: "synthetic".into(),
        certainty: "uncertain".into(),
    };
    let res_unc =
        evaluate_warfarin_nsaid_evidence(std::slice::from_ref(&order_open), &[stmt_uncertain]);
    assert_eq!(res_unc.outcome, EvidenceOutcome::UseUnresolved);

    // Confirmed overlapping active warfarin + reported current naproxen -> REVIEW
    let stmt_active = NormalizedMedicationStatement {
        statement_id: "e".into(),
        drug_name: "naproxen".into(),
        status: "active".into(),
        effective_start: date(6),
        effective_end: None,
        asserted_at: Some("2026-06-01T12:00:00Z".parse().unwrap()),
        source_label: "synthetic".into(),
        certainty: "reported_current_use".into(),
    };
    let res_rev = evaluate_warfarin_nsaid_evidence(&[order_open], &[stmt_active]);
    assert_eq!(res_rev.outcome, EvidenceOutcome::Review);
}

#[test]
fn phase4_repair_scoped_negation_attribution_and_mixed_statements() {
    // Direct scoped negation must NOT yield Candidate
    let neg_doc = make_doc(
        "neg-1",
        "demo",
        "2026-01-01",
        "Patient reports no reaction to penicillin.",
    );
    assert_eq!(
        evaluate_clinical_notes_evidence(&[neg_doc]).outcome,
        EvidenceOutcome::NoPatientAssertion
    );

    // Mixed statement: negated sulfa + positive penicillin rash -> Candidate
    let mixed_neg_pos = make_doc(
        "mix-1",
        "demo",
        "2026-01-02",
        "Patient reports no reaction to sulfa, but reports rash after penicillin.",
    );
    assert_eq!(
        evaluate_clinical_notes_evidence(&[mixed_neg_pos]).outcome,
        EvidenceOutcome::Candidate
    );

    // Mixed statement: family history + positive personal reaction -> Candidate
    let mixed_fam_pos = make_doc(
        "mix-2",
        "demo",
        "2026-01-03",
        "Mother had a rash after penicillin; patient states hives appeared after amoxicillin in 2024.",
    );
    assert_eq!(
        evaluate_clinical_notes_evidence(&[mixed_fam_pos]).outcome,
        EvidenceOutcome::Candidate
    );
}
