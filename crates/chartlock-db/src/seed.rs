use chartlock_core::{AppConfig, sha256_hex};
use chrono::{Duration, NaiveDate, Utc};
use sqlx::PgPool;
use std::path::Path;
use uuid::Uuid;

/// Idempotently seeds P-101 synthetic principals, assignments, pack bindings,
/// clinical notes, proposed medication order, and billing claim.
/// Must be called with the migration/owner pool so initial fixture rows can be seeded.
pub async fn seed_p101_fixture(
    migration_pool: &PgPool,
    fixtures_root: &Path,
    cfg: &AppConfig,
) -> Result<(), anyhow::Error> {
    anyhow::ensure!(cfg.mode == chartlock_core::RuntimeMode::Fixture);
    crate::check_target(migration_pool, cfg.mode).await?;
    let pcp_content = std::fs::read_to_string(fixtures_root.join("p101/note-v1-pcp.txt"))?;
    let er_content = std::fs::read_to_string(fixtures_root.join("p101/note-v2-er.txt"))?;
    let pcp_sha = sha256_hex(pcp_content.as_bytes());
    let er_sha = sha256_hex(er_content.as_bytes());

    let mut tx = migration_pool.begin().await?;

    // 1. Demo principals
    for (id, username, name, role, can_approve) in [
        (
            "clinician_1",
            "clinician_1",
            "Dr. Meera Nair, MD",
            "clinical",
            true,
        ),
        (
            "pharmacist_1",
            "pharmacist_1",
            "Arjun Patel, PharmD",
            "pharmacy",
            false,
        ),
        (
            "billing_1",
            "billing_1",
            "Kavita Rao, CPC",
            "billing",
            false,
        ),
    ] {
        sqlx::query(
            "INSERT INTO principals (principal_id, username, display_name, role, can_approve_disclosure)
             VALUES ($1,$2,$3,$4,$5)
             ON CONFLICT (principal_id) DO NOTHING",
        )
        .bind(id)
        .bind(username)
        .bind(name)
        .bind(role)
        .bind(can_approve)
        .execute(&mut *tx)
        .await?;
    }

    // 2. Active assignments for P-101
    let valid_until = Utc::now() + Duration::days(30);
    for (aid, pid, role, purpose) in [
        (
            Uuid::parse_str("11111111-1111-4111-8111-111111111101")?,
            "clinician_1",
            "clinical",
            "medication_reconciliation_review",
        ),
        (
            Uuid::parse_str("11111111-1111-4111-8111-111111111102")?,
            "pharmacist_1",
            "pharmacy",
            "order_verification",
        ),
        (
            Uuid::parse_str("11111111-1111-4111-8111-111111111103")?,
            "billing_1",
            "billing",
            "claim_status_check",
        ),
    ] {
        sqlx::query(
            "INSERT INTO assignments (assignment_id, principal_id, role, patient_id, purpose, valid_until)
             VALUES ($1,$2,$3,'P-101',$4,$5)
             ON CONFLICT (assignment_id) DO NOTHING",
        )
        .bind(aid)
        .bind(pid)
        .bind(role)
        .bind(purpose)
        .bind(valid_until)
        .execute(&mut *tx)
        .await?;
    }

    // 3. Fixed datapack bindings (fixture mode deterministic UUIDs + live/integration from env)
    for (domain, fixture_uuid) in [
        ("clinical", "00000000-0000-4000-8000-000000000101"),
        ("pharmacy", "00000000-0000-4000-8000-000000000102"),
        ("billing", "00000000-0000-4000-8000-000000000103"),
        ("shared_care", "00000000-0000-4000-8000-000000000104"),
    ] {
        sqlx::query(
            "INSERT INTO pack_bindings (patient_id, domain, pack_uuid, mode, conversation_search_opt_out)
             VALUES ('P-101', $1, $2, 'fixture', $3)
             ON CONFLICT (patient_id, domain, mode) DO NOTHING",
        )
        .bind(domain)
        .bind(fixture_uuid)
        .bind(domain == "shared_care")
        .execute(&mut *tx)
        .await?;
    }

    // 4. Clinical documents (requires clinical RLS context because FORCE RLS is enabled)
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
    .bind(&pcp_content)
    .bind(&pcp_sha)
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
    .bind(&er_content)
    .bind(&er_sha)
    .execute(&mut *tx)
    .await?;

    for (id, hash) in [("doc-p101-pcp-01", pcp_sha), ("doc-p101-er-01", er_sha)] {
        let existing:String=sqlx::query_scalar("SELECT content FROM clinical_documents WHERE document_id=$1 AND version=1 AND patient_id='P-101'").bind(id).fetch_one(&mut *tx).await?;
        anyhow::ensure!(
            sha256_hex(existing.as_bytes()) == hash,
            "changed fixture requires a new document version"
        );
    }
    // 5. Proposed medication order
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

    // 6. Billing claim (requires billing RLS context)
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

    tx.commit().await?;
    Ok(())
}

/// Resets ONLY local fixture workflow state (never touches Meko Cloud).
pub async fn reset_p101_fixture_state(migration_pool: &PgPool) -> Result<(), anyhow::Error> {
    crate::check_target(migration_pool, chartlock_core::RuntimeMode::Fixture).await?;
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
    for statement in "
        CREATE TEMP TABLE reset_runs ON COMMIT DROP AS
            SELECT run_id FROM workflow_runs WHERE patient_id='P-101' AND mode='fixture' AND fixture_scope='p101_demo'
              AND workflow_kind IN ('clinical_discrepancy_extraction','clinical_correction_withdrawal','clinical_handoff','pharmacy_reconciliation','billing_claim_lookup');
        CREATE TEMP TABLE reset_facts ON COMMIT DROP AS
            SELECT fact_id, version FROM fact_versions WHERE patient_id='P-101' AND created_by_run_id IN (SELECT run_id FROM reset_runs);
        CREATE TEMP TABLE reset_decisions ON COMMIT DROP AS
            SELECT decision_id FROM decisions WHERE patient_id='P-101' AND run_id IN (SELECT run_id FROM reset_runs);
        UPDATE decisions SET superseded_by_decision_id = NULL WHERE superseded_by_decision_id IN (SELECT decision_id FROM reset_decisions);
        DELETE FROM decision_dependencies WHERE decision_id IN (SELECT decision_id FROM reset_decisions) OR depends_on_decision_id IN (SELECT decision_id FROM reset_decisions);
        DELETE FROM decisions WHERE decision_id IN (SELECT decision_id FROM reset_decisions);
        DELETE FROM publication_outbox WHERE patient_id='P-101' AND (fact_id,fact_version) IN (SELECT * FROM reset_facts);
        DELETE FROM approvals WHERE patient_id='P-101' AND (fact_id,fact_version) IN (SELECT * FROM reset_facts);
        DELETE FROM fact_versions WHERE (fact_id,version) IN (SELECT * FROM reset_facts);
        DELETE FROM audit_events WHERE patient_id='P-101' AND run_id IN (SELECT run_id FROM reset_runs);
        DELETE FROM workflow_runs WHERE run_id IN (SELECT run_id FROM reset_runs);
    ".split(';').map(str::trim).filter(|q| !q.is_empty()){sqlx::query(statement).execute(&mut *tx).await?;}
    sqlx::query("SELECT set_config('app.current_patient_id', 'P-101', true)")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SELECT set_config('app.current_role', 'clinical', true)")
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM clinical_documents WHERE patient_id='P-101' AND document_id='doc-p101-er-addendum-01'")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}
