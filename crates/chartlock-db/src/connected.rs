//! A connected demo has a dedicated database, never the fixture/test database.
use anyhow::{Result, ensure};
use chartlock_core::{AppConfig, RuntimeMode};
use sqlx::PgPool;
use std::collections::BTreeMap;
use uuid::Uuid;

pub type Bindings = BTreeMap<(String, String), String>;

pub fn connected_bindings(cfg: &AppConfig) -> Result<Bindings> {
    ensure!(cfg.mode != RuntimeMode::Fixture, "connected mode required");
    let mut bindings = BTreeMap::new();
    for (patient, packs) in [("P-101", &cfg.p101_packs), ("P-102", &cfg.p102_packs)] {
        if patient == "P-102" && packs.is_empty() {
            continue;
        }
        ensure!(packs.len() == 4, "{patient} requires four pack IDs");
        for domain in ["clinical", "pharmacy", "billing", "shared_care"] {
            let id = packs
                .get(domain)
                .and_then(|s| Uuid::parse_str(s).ok())
                .filter(|id| {
                    !id.is_nil() && !id.to_string().starts_with("00000000-0000-4000-8000-")
                })
                .ok_or_else(|| anyhow::anyhow!("invalid {patient} {domain} pack ID"))?
                .to_string();
            ensure!(!bindings.values().any(|v| v == &id), "duplicate pack ID");
            bindings.insert((patient.to_string(), domain.to_string()), id);
        }
    }
    Ok(bindings)
}

pub async fn check_connected_role(pool: &PgPool, mode: RuntimeMode, role: &str) -> Result<()> {
    ensure!(mode != RuntimeMode::Fixture, "connected mode required");
    crate::check_target(pool, mode).await?;
    let ok: bool = sqlx::query_scalar(
        "SELECT current_user = $1 AND session_user = current_user AND NOT rolsuper
         AND NOT rolbypassrls AND NOT rolcreaterole AND NOT rolcreatedb
         AND NOT pg_has_role(current_user, CASE WHEN current_user='chartlock_app'
           THEN 'chartlock_publisher' ELSE 'chartlock_app' END::name, 'MEMBER')
         AND NOT has_table_privilege(current_user, 'pack_bindings','INSERT,UPDATE,DELETE')
         FROM pg_roles WHERE rolname=current_user",
    )
    .bind(role)
    .fetch_one(pool)
    .await?;
    ensure!(ok, "wrong database principal or unsafe privileges");
    Ok(())
}

pub async fn verify_connected_bindings(pool: &PgPool, cfg: &AppConfig) -> Result<()> {
    let expected = connected_bindings(cfg)?;
    let rows: Vec<(String, String, String)> =
        sqlx::query_as("SELECT patient_id, domain, pack_uuid FROM pack_bindings WHERE mode=$1")
            .bind(cfg.mode.as_str())
            .fetch_all(pool)
            .await?;
    ensure!(
        rows.len() == expected.len()
            && rows
                .into_iter()
                .all(|(patient, domain, id)| expected.get(&(patient, domain)) == Some(&id)),
        "database pack mappings differ from configuration"
    );
    Ok(())
}
