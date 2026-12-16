//! Fixture processes never take connection URLs or paths from the developer environment.
use anyhow::{Result, ensure};
use chartlock_core::{AppConfig, RuntimeMode};
use sqlx::PgPool;
use std::path::{Path, PathBuf};
use uuid::Uuid;

pub fn local_config(root: &Path, require_test: bool) -> Result<(AppConfig, PathBuf)> {
    let mut cfg = AppConfig::from_env();
    ensure!(
        cfg.mode == RuntimeMode::Fixture
            && std::env::var("CHARTLOCK_MODE").unwrap_or("fixture".into()) == "fixture",
        "fixture mode required"
    );
    let (name, port, password) = match std::env::var("CHARTLOCK_TEST_ID") {
        Ok(id) => {
            let id = Uuid::parse_str(&id)?.simple();
            let port = std::env::var("CHARTLOCK_TEST_PORT")?.parse::<u16>()?;
            ensure!(port >= 10240 && port != 55433, "invalid test port");
            (format!("chartlock_test_{id}"), port, id.to_string())
        }
        Err(_) => {
            ensure!(
                !require_test && std::env::var_os("CHARTLOCK_TEST_PORT").is_none(),
                "use scripts/test-local.sh"
            );
            (
                "chartlock_fixture".into(),
                55433,
                "chartlock_local_dev_pw".into(),
            )
        }
    };
    let target = format!("127.0.0.1:{port}/{name}");
    cfg.migration_database_url = format!("postgres://chartlock_admin:{password}@{target}");
    cfg.database_url = format!("postgres://chartlock_app:chartlock_app_local_pw@{target}");
    cfg.publisher_database_url =
        format!("postgres://chartlock_publisher:chartlock_pub_local_pw@{target}");
    ensure!(
        cfg.api_bind_addr
            .parse::<std::net::SocketAddr>()?
            .ip()
            .is_loopback(),
        "local fixture only"
    );
    let dir = root.join(".local-state").join(name);
    ensure!(
        !root.join(".local-state").is_symlink()
            && !dir.is_symlink()
            && !dir.join("meko.json").is_symlink(),
        "unsafe fixture directory"
    );
    Ok((cfg, dir.join("meko.json")))
}

pub async fn check_target(pool: &PgPool, mode: RuntimeMode) -> Result<()> {
    let opts = pool.connect_options();
    let name = opts.get_database().unwrap_or_default();
    let expected = match mode {
        RuntimeMode::Fixture => {
            let test = name
                .strip_prefix("chartlock_test_")
                .is_some_and(|s| s.len() == 32 && Uuid::parse_str(s).is_ok());
            (test && opts.get_port() >= 10240 && opts.get_port() != 55433)
                || (name == "chartlock_fixture" && opts.get_port() == 55433)
        }
        RuntimeMode::Integration => name == "chartlock_integration",
        RuntimeMode::Live => name == "chartlock_live",
    };
    ensure!(
        expected && opts.get_host() == "127.0.0.1" && opts.get_socket().is_none(),
        "unsafe database target"
    );
    let actual: String = sqlx::query_scalar("SELECT current_database()")
        .fetch_one(pool)
        .await?;
    ensure!(actual == name, "database mismatch");
    Ok(())
}

/// Each test owns a new database inside the disposable test container.
/// Serialize migrations across databases because roles are cluster-wide.
pub async fn test_database(root: &Path) -> Result<(AppConfig, PgPool)> {
    let (mut cfg, _) = local_config(root, true)?;
    let control = PgPool::connect(&cfg.migration_database_url).await?;
    check_target(&control, RuntimeMode::Fixture).await?;
    let mut guard = control.acquire().await?;
    sqlx::query("SELECT pg_advisory_lock(8821)")
        .execute(&mut *guard)
        .await?;
    let db = format!("chartlock_test_{}", Uuid::new_v4().simple());
    sqlx::query(&format!("CREATE DATABASE {db}"))
        .execute(&mut *guard)
        .await?;
    for url in [
        &mut cfg.migration_database_url,
        &mut cfg.database_url,
        &mut cfg.publisher_database_url,
    ] {
        url.truncate(url.rfind('/').unwrap() + 1);
        url.push_str(&db);
    }
    let pool = PgPool::connect(&cfg.migration_database_url).await?;
    crate::DbRepo::run_migrations(&pool).await?;
    crate::seed_p101_fixture(&pool, &root.join("fixtures"), &cfg).await?;
    drop(guard);
    control.close().await;
    Ok((cfg, pool))
}
