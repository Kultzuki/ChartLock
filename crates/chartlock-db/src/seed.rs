use chartlock_core::{AppConfig, patient_fixture_scope, sha256_hex};
use chrono::{Duration, NaiveDate, Utc};
use sqlx::PgPool;
use std::path::Path;
use uuid::Uuid;

/// Backward-compatible alias that idempotently seeds all local fixture patients
/// (`P-101` Priya Sharma and `P-102` Priya V. Sharma), principals, dated assignments,
/// independent four-pack mappings, clinical documents, proposed orders, and billing claims.
pub async fn seed_p101_fixture(
    migration_pool: &PgPool,
    fixtures_root: &Path,
    cfg: &AppConfig,
) -> Result<(), anyhow::Error> {
    seed_fixture_patients(migration_pool, fixtures_root, cfg).await
}

/// Idempotently seeds P-101 and P-102 synthetic patients, principals, assignments,
/// independent four-pack bindings, clinical notes, proposed orders, and billing claims.
/// Must be called with the migration/owner pool so initial fixture rows can be seeded.
/// Preserves existing assignments, revocations, source revisions, and bindings.
pub async fn seed_fixture_patients(
    migration_pool: &PgPool,
    fixtures_root: &Path,
    cfg: &AppConfig,
) -> Result<(), anyhow::Error> {
    anyhow::ensure!(cfg.mode == chartlock_core::RuntimeMode::Fixture);
    crate::check_target(migration_pool, cfg.mode).await?;
    seed_synthetic(migration_pool, fixtures_root, cfg, None).await
}

/// Explicit owner-only operation. Never runs on ordinary API or publisher startup.
pub async fn bootstrap_connected(
    pool: &PgPool,
    root: &Path,
    cfg: &AppConfig,
) -> anyhow::Result<()> {
    let bindings = crate::connected_bindings(cfg)?;
    crate::check_target(pool, cfg.mode).await?;
    let owner: bool = sqlx::query_scalar("SELECT current_user = 'chartlock_admin' AND (SELECT COUNT(*) FROM pg_roles WHERE rolname IN ('chartlock_app','chartlock_publisher') AND NOT rolsuper AND NOT rolbypassrls)=2").fetch_one(pool).await?;
    anyhow::ensure!(
        owner,
        "initialize the isolated connected database and service roles first"
    );
    sqlx::migrate!("../../migrations").run(pool).await?;
    seed_synthetic(pool, root, cfg, Some(&bindings)).await
}

async fn seed_synthetic(
    migration_pool: &PgPool,
    fixtures_root: &Path,
    cfg: &AppConfig,
    bindings: Option<&crate::Bindings>,
) -> anyhow::Result<()> {
    let include_control = bindings.is_none() || !cfg.p102_packs.is_empty();

    let p101_pcp = std::fs::read_to_string(fixtures_root.join("p101/note-v1-pcp.txt"))?;
    let p101_er = std::fs::read_to_string(fixtures_root.join("p101/note-v2-er.txt"))?;
    let p101_pcp_sha = sha256_hex(p101_pcp.as_bytes());
    let p101_er_sha = sha256_hex(p101_er.as_bytes());

    let p102_pcp = std::fs::read_to_string(fixtures_root.join("p102/note-v1-pcp.txt"))?;
    let p102_er = std::fs::read_to_string(fixtures_root.join("p102/note-v2-er.txt"))?;
    let p102_pcp_sha = sha256_hex(p102_pcp.as_bytes());
    let p102_er_sha = sha256_hex(p102_er.as_bytes());

    let mut tx = migration_pool.begin().await?;

    // 1. Authorized patient directory (P-101 primary case + P-102 similar-name control)
    // Never seed clinical findings or scenario labels into directory metadata.
    for (patient_id, full_name, dob, mrn, supports_addendum) in [
        (
            "P-101",
            "Priya Sharma",
            NaiveDate::from_ymd_opt(1984, 7, 19).unwrap(),
            "SYN-P101",
            true,
        ),
        (
            "P-102",
            "Priya V. Sharma",
            NaiveDate::from_ymd_opt(1986, 11, 4).unwrap(),
            "SYN-P102",
            false,
        ),
    ] {
        if patient_id == "P-102" && !include_control {
            continue;
        }
        sqlx::query(
            "INSERT INTO patients (
                patient_id, full_name, dob, mrn, synthetic_banner, supports_addendum, control_label
             ) VALUES ($1,$2,$3,$4,'Synthetic data · For demonstration only.',$5,NULL)
             ON CONFLICT (patient_id) DO NOTHING",
        )
        .bind(patient_id)
        .bind(full_name)
        .bind(dob)
        .bind(mrn)
        .bind(supports_addendum)
        .execute(&mut *tx)
        .await?;
    }

    // 2. Demo principals
    // - clinician_1, pharmacist_1, billing_1: assigned to both P-101 and P-102, can_compare_sessions = false
    // - clinician_p101_only: assigned ONLY to P-101 (never P-102; tests G09)
    // - demo_comparator: privileged local fixture comparison coordinator ONLY (zero direct patient assignments)
    for (id, username, name, role, can_approve, can_compare) in [
        (
            "clinician_1",
            "clinician_1",
            "Dr. Meera Nair, MD",
            "clinical",
            true,
            false,
        ),
        (
            "clinician_p101_only",
            "clinician_p101_only",
            "Dr. Rohan Deshmukh, MD",
            "clinical",
            true,
            false,
        ),
        (
            "pharmacist_1",
            "pharmacist_1",
            "Arjun Patel, PharmD",
            "pharmacy",
            false,
            false,
        ),
        (
            "billing_1",
            "billing_1",
            "Kavita Rao, CPC",
            "billing",
            false,
            false,
        ),
        (
            "demo_comparator",
            "demo_comparator",
            "Demo Comparison Coordinator",
            "demo_coordinator",
            false,
            true,
        ),
    ] {
        sqlx::query(
            "INSERT INTO principals (
                principal_id, username, display_name, role, can_approve_disclosure, can_compare_sessions
             ) VALUES ($1,$2,$3,$4,$5,$6)
             ON CONFLICT (principal_id) DO NOTHING",
        )
        .bind(id)
        .bind(username)
        .bind(name)
        .bind(role)
        .bind(can_approve)
        .bind(can_compare)
        .execute(&mut *tx)
        .await?;
    }

    // 3. Dated active assignments for P-101 and P-102
    // Notice clinician_p101_only is ONLY assigned to P-101 (explicitly absent from P-102).
    // demo_comparator receives ZERO patient assignments.
    let valid_until = Utc::now() + Duration::days(30);
    for (aid, pid, role, patient_id, purpose) in [
        (
            Uuid::parse_str("11111111-1111-4111-8111-111111111101")?,
            "clinician_1",
            "clinical",
            "P-101",
            "medication_reconciliation_review",
        ),
        (
            Uuid::parse_str("11111111-1111-4111-8111-111111111102")?,
            "pharmacist_1",
            "pharmacy",
            "P-101",
            "order_verification",
        ),
        (
            Uuid::parse_str("11111111-1111-4111-8111-111111111103")?,
            "billing_1",
            "billing",
            "P-101",
            "claim_status_check",
        ),
        (
            Uuid::parse_str("11111111-1111-4111-8111-111111111104")?,
            "clinician_p101_only",
            "clinical",
            "P-101",
            "medication_reconciliation_review",
        ),
        (
            Uuid::parse_str("22222222-2222-4222-8222-222222222201")?,
            "clinician_1",
            "clinical",
            "P-102",
            "medication_reconciliation_review",
        ),
        (
            Uuid::parse_str("22222222-2222-4222-8222-222222222202")?,
            "pharmacist_1",
            "pharmacy",
            "P-102",
            "order_verification",
        ),
        (
            Uuid::parse_str("22222222-2222-4222-8222-222222222203")?,
            "billing_1",
            "billing",
            "P-102",
            "claim_status_check",
        ),
    ] {
        if patient_id == "P-102" && !include_control {
            continue;
        }
        sqlx::query(
            "INSERT INTO assignments (assignment_id, principal_id, role, patient_id, purpose, valid_until)
             VALUES ($1,$2,$3,$4,$5,$6)
             ON CONFLICT (assignment_id) DO NOTHING",
        )
        .bind(aid)
        .bind(pid)
        .bind(role)
        .bind(patient_id)
        .bind(purpose)
        .bind(valid_until)
        .execute(&mut *tx)
        .await?;
    }

    // 4. Independent pack mappings. Refuse to rebind an existing database.
    for (patient_id, domain, fixture_uuid) in [
        ("P-101", "clinical", "00000000-0000-4000-8000-000000000101"),
        ("P-101", "pharmacy", "00000000-0000-4000-8000-000000000102"),
        ("P-101", "billing", "00000000-0000-4000-8000-000000000103"),
        (
            "P-101",
            "shared_care",
            "00000000-0000-4000-8000-000000000104",
        ),
        ("P-102", "clinical", "00000000-0000-4000-8000-000000000201"),
        ("P-102", "pharmacy", "00000000-0000-4000-8000-000000000202"),
        ("P-102", "billing", "00000000-0000-4000-8000-000000000203"),
        (
            "P-102",
            "shared_care",
            "00000000-0000-4000-8000-000000000204",
        ),
    ] {
        if patient_id == "P-102" && !include_control {
            continue;
        }
        let id = bindings
            .map(|b| b[&(patient_id.to_string(), domain.to_string())].as_str())
            .unwrap_or(fixture_uuid);
        sqlx::query(
            "INSERT INTO pack_bindings (patient_id, domain, pack_uuid, mode, conversation_search_opt_out)
             VALUES ($1, $2, $3, $5, $4)
             ON CONFLICT (patient_id, domain, mode) DO NOTHING",
        )
        .bind(patient_id)
        .bind(domain)
        .bind(id)
        .bind(domain == "shared_care")
        .bind(cfg.mode.as_str())
        .execute(&mut *tx)
        .await?;
    }

    if let Some(expected) = bindings {
        let rows: Vec<(String, String, String, String)> =
            sqlx::query_as("SELECT patient_id,domain,pack_uuid,mode FROM pack_bindings")
                .fetch_all(&mut *tx)
                .await?;
        anyhow::ensure!(
            rows.len() == expected.len()
                && rows
                    .into_iter()
                    .all(|(p, d, id, m)| m == cfg.mode.as_str()
                        && expected.get(&(p, d)) == Some(&id)),
            "connected pack mapping mismatch"
        );
    }

    // 5. Clinical documents for P-101 (FORCE RLS requires matching patient + clinical role)
    sqlx::query("SELECT set_config('app.current_patient_id', 'P-101', true)")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SELECT set_config('app.current_role', 'clinical', true)")
        .execute(&mut *tx)
        .await?;

    sqlx::query(
        "INSERT INTO clinical_documents (
            document_id, patient_id, version, doc_type, title, observed_on,
            content, content_sha256, private_marker_present
         ) VALUES ($1,'P-101',1,'primary_care_note','Outpatient Primary Care Follow-Up',$2,$3,$4,false)
         ON CONFLICT (document_id, version) DO NOTHING",
    )
    .bind("doc-p101-pcp-01")
    .bind(NaiveDate::from_ymd_opt(2026, 4, 12).unwrap())
    .bind(&p101_pcp)
    .bind(&p101_pcp_sha)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO clinical_documents (
            document_id, patient_id, version, doc_type, title, observed_on,
            content, content_sha256, private_marker_present
         ) VALUES ($1,'P-101',1,'emergency_intake_note','Emergency Department Intake Note',$2,$3,$4,true)
         ON CONFLICT (document_id, version) DO NOTHING",
    )
    .bind("doc-p101-er-01")
    .bind(NaiveDate::from_ymd_opt(2026, 10, 2).unwrap())
    .bind(&p101_er)
    .bind(&p101_er_sha)
    .execute(&mut *tx)
    .await?;

    for (id, hash) in [
        ("doc-p101-pcp-01", &p101_pcp_sha),
        ("doc-p101-er-01", &p101_er_sha),
    ] {
        let existing: String = sqlx::query_scalar(
            "SELECT content FROM clinical_documents WHERE document_id=$1 AND version=1 AND patient_id='P-101'",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        anyhow::ensure!(
            &sha256_hex(existing.as_bytes()) == hash,
            "changed fixture requires a new document version"
        );
    }

    if include_control {
        // 6. Clinical documents for P-102 (separate RLS patient scope!)
        sqlx::query("SELECT set_config('app.current_patient_id', 'P-102', true)")
            .execute(&mut *tx)
            .await?;
        sqlx::query("SELECT set_config('app.current_role', 'clinical', true)")
            .execute(&mut *tx)
            .await?;

        sqlx::query(
        "INSERT INTO clinical_documents (
            document_id, patient_id, version, doc_type, title, observed_on,
            content, content_sha256, private_marker_present
         ) VALUES ($1,'P-102',1,'primary_care_note','Outpatient Primary Care Follow-Up',$2,$3,$4,false)
         ON CONFLICT (document_id, version) DO NOTHING",
    )
    .bind("doc-p102-pcp-01")
    .bind(NaiveDate::from_ymd_opt(2026, 3, 18).unwrap())
    .bind(&p102_pcp)
    .bind(&p102_pcp_sha)
    .execute(&mut *tx)
    .await?;

        sqlx::query(
        "INSERT INTO clinical_documents (
            document_id, patient_id, version, doc_type, title, observed_on,
            content, content_sha256, private_marker_present
         ) VALUES ($1,'P-102',1,'emergency_intake_note','Emergency Department Intake Note',$2,$3,$4,true)
         ON CONFLICT (document_id, version) DO NOTHING",
    )
    .bind("doc-p102-er-01")
    .bind(NaiveDate::from_ymd_opt(2026, 10, 4).unwrap())
    .bind(&p102_er)
    .bind(&p102_er_sha)
    .execute(&mut *tx)
    .await?;

        for (id, hash) in [
            ("doc-p102-pcp-01", &p102_pcp_sha),
            ("doc-p102-er-01", &p102_er_sha),
        ] {
            let existing: String = sqlx::query_scalar(
            "SELECT content FROM clinical_documents WHERE document_id=$1 AND version=1 AND patient_id='P-102'",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
            anyhow::ensure!(
                &sha256_hex(existing.as_bytes()) == hash,
                "changed P-102 fixture requires a new document version"
            );
        }
    }
    // 7. Proposed medication orders (same drug, distinct order IDs and patients)
    sqlx::query(
        "INSERT INTO medication_events (
            event_id, patient_id, source_id, version, event_kind, drug_name, dose, status, effective_at
         ) VALUES (
            'ord-p101-amox-01', 'P-101', 'ehr-order-101', 1, 'order',
            'Amoxicillin/clavulanate', '875 mg / 125 mg PO every 12 hours for 7 days',
            'proposed', '2026-12-15T09:15:00Z'::timestamptz
         )
         ON CONFLICT (event_id) DO NOTHING",
    )
    .execute(&mut *tx)
    .await?;

    if include_control {
        sqlx::query(
        "INSERT INTO medication_events (
            event_id, patient_id, source_id, version, event_kind, drug_name, dose, status, effective_at
         ) VALUES (
            'ord-p102-amox-01', 'P-102', 'ehr-order-102', 1, 'order',
            'Amoxicillin/clavulanate', '875 mg / 125 mg PO every 12 hours for 7 days',
            'proposed', '2026-12-15T09:20:00Z'::timestamptz
         )
         ON CONFLICT (event_id) DO NOTHING",
    )
    .execute(&mut *tx)
    .await?;
    }
    // 8. Independent billing claims (each seeded under its own RLS patient + billing scope)
    sqlx::query("SELECT set_config('app.current_patient_id', 'P-101', true)")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SELECT set_config('app.current_role', 'billing', true)")
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO billing_claims (
            claim_id, patient_id, encounter_date, claim_status, missing_admin_fields, administrative_note
         ) VALUES (
            'CLM-101-8842', 'P-101', $1, 'PENDING_PAYER_REVIEW',
            '[\"PRIOR_AUTH_REFERENCE_NUMBER\"]'::jsonb,
            'Claim received; awaiting administrative prior authorization reference from payer portal.'
         )
         ON CONFLICT (claim_id) DO NOTHING",
    )
    .bind(NaiveDate::from_ymd_opt(2026, 10, 2).unwrap())
    .execute(&mut *tx)
    .await?;

    if include_control {
        sqlx::query("SELECT set_config('app.current_patient_id', 'P-102', true)")
            .execute(&mut *tx)
            .await?;
        sqlx::query(
        "INSERT INTO billing_claims (
            claim_id, patient_id, encounter_date, claim_status, missing_admin_fields, administrative_note
         ) VALUES (
            'CLM-102-4419', 'P-102', $1, 'IN_REVIEW_ADMIN_COMPLETE',
            '[]'::jsonb,
            'Administrative fields verified complete; claim is in routine payer adjudication with no missing paperwork.'
         )
         ON CONFLICT (claim_id) DO NOTHING",
    )
    .bind(NaiveDate::from_ymd_opt(2026, 10, 4).unwrap())
    .execute(&mut *tx)
    .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Resets ONLY local fixture workflow state for P-101 (never touches Meko Cloud or P-102).
pub async fn reset_p101_fixture_state(migration_pool: &PgPool) -> Result<(), anyhow::Error> {
    reset_patient_fixture_state(migration_pool, "P-101").await
}

/// Resets ONLY local fixture workflow state for the specified synthetic patient (`P-101` or `P-102`).
/// Never touches Meko Cloud, never clears another patient's records, and never touches non-demo runs.
pub async fn reset_patient_fixture_state(
    migration_pool: &PgPool,
    patient_id: &str,
) -> Result<(), anyhow::Error> {
    anyhow::ensure!(
        matches!(patient_id, "P-101" | "P-102"),
        "fixture reset supports only synthetic patients P-101 or P-102"
    );
    crate::check_target(migration_pool, chartlock_core::RuntimeMode::Fixture).await?;
    let fixture_scope = patient_fixture_scope(patient_id);

    let mut tx = migration_pool.begin().await?;
    anyhow::ensure!(
        sqlx::query_scalar::<_, bool>("SELECT pg_try_advisory_xact_lock(8823)")
            .fetch_one(&mut *tx)
            .await?,
        "publisher active"
    );
    sqlx::query("SELECT pg_advisory_xact_lock(8822)")
        .execute(&mut *tx)
        .await?;

    sqlx::query(
        "CREATE TEMP TABLE reset_runs ON COMMIT DROP AS
            SELECT run_id FROM workflow_runs
            WHERE patient_id = $1 AND mode = 'fixture' AND fixture_scope = $2
              AND workflow_kind IN (
                  'clinical_discrepancy_extraction',
                  'clinical_correction_withdrawal',
                  'clinical_handoff',
                  'pharmacy_reconciliation',
                  'billing_claim_lookup'
              )",
    )
    .bind(patient_id)
    .bind(&fixture_scope)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "CREATE TEMP TABLE reset_facts ON COMMIT DROP AS
            SELECT fact_id, version FROM fact_versions
            WHERE patient_id = $1 AND created_by_run_id IN (SELECT run_id FROM reset_runs)",
    )
    .bind(patient_id)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "CREATE TEMP TABLE reset_decisions ON COMMIT DROP AS
            SELECT decision_id FROM decisions
            WHERE patient_id = $1 AND run_id IN (SELECT run_id FROM reset_runs)",
    )
    .bind(patient_id)
    .execute(&mut *tx)
    .await?;

    for statement in [
        "UPDATE decisions SET superseded_by_decision_id = NULL WHERE superseded_by_decision_id IN (SELECT decision_id FROM reset_decisions)",
        "DELETE FROM decision_integrity WHERE decision_id IN (SELECT decision_id FROM reset_decisions)",
        "DELETE FROM decision_dependencies WHERE decision_id IN (SELECT decision_id FROM reset_decisions) OR depends_on_decision_id IN (SELECT decision_id FROM reset_decisions)",
        "DELETE FROM decisions WHERE decision_id IN (SELECT decision_id FROM reset_decisions)",
    ] {
        sqlx::query(statement).execute(&mut *tx).await?;
    }

    sqlx::query(
        "DELETE FROM publication_outbox WHERE patient_id = $1 AND (fact_id, fact_version) IN (SELECT * FROM reset_facts)",
    )
    .bind(patient_id)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "DELETE FROM approvals WHERE patient_id = $1 AND (fact_id, fact_version) IN (SELECT * FROM reset_facts)",
    )
    .bind(patient_id)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "DELETE FROM fact_versions WHERE (fact_id, version) IN (SELECT * FROM reset_facts)",
    )
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "DELETE FROM audit_events WHERE patient_id = $1 AND run_id IN (SELECT run_id FROM reset_runs)",
    )
    .bind(patient_id)
    .execute(&mut *tx)
    .await?;

    sqlx::query("DELETE FROM workflow_runs WHERE run_id IN (SELECT run_id FROM reset_runs)")
        .execute(&mut *tx)
        .await?;

    if patient_id == "P-101" {
        sqlx::query("SELECT set_config('app.current_patient_id', 'P-101', true)")
            .execute(&mut *tx)
            .await?;
        sqlx::query("SELECT set_config('app.current_role', 'clinical', true)")
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "DELETE FROM clinical_documents WHERE patient_id='P-101' AND document_id='doc-p101-er-addendum-01'",
        )
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;
    Ok(())
}
