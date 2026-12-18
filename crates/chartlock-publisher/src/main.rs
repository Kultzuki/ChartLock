use chartlock_core::{AppConfig, RuntimeMode};
use chartlock_db::DbRepo;
use chartlock_gateway::PublisherGateway;
use chartlock_meko::{FixtureMekoAdapter, LiveMekoAdapter, MekoAdapter};
use sqlx::postgres::PgPoolOptions;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive("info".parse()?))
        .init();

    let run_once = std::env::args().any(|a| a == "--once");

    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .unwrap()
        .to_path_buf();
    let (cfg, store) = if AppConfig::from_env().mode == RuntimeMode::Fixture {
        chartlock_db::local_config(&workspace_root)?
    } else {
        anyhow::ensure!(run_once, "Connected publisher requires --once");
        (AppConfig::from_env(), PathBuf::new())
    };
    let pub_pool = PgPoolOptions::new()
        .max_connections(5)
        .connect(&cfg.publisher_database_url)
        .await?;
    let db = DbRepo::new(pub_pool);

    chartlock_db::check_target(&db.pool, cfg.mode).await?;
    let meko: Arc<dyn MekoAdapter> = match cfg.mode {
        RuntimeMode::Fixture => {
            let fixture = FixtureMekoAdapter::with_backing_file(store);
            if std::env::var_os("CHARTLOCK_TEST_ID").is_some()
                && std::env::var_os("CHARTLOCK_TEST_MISSING_READ").is_some()
            {
                fixture
                    .missing_read
                    .store(true, std::sync::atomic::Ordering::SeqCst);
            }
            Arc::new(fixture)
        }
        RuntimeMode::Integration | RuntimeMode::Live => {
            chartlock_db::check_connected_role(&db.pool, cfg.mode, "chartlock_publisher").await?;
            chartlock_db::verify_connected_bindings(&db.pool, &cfg).await?;
            Arc::new(LiveMekoAdapter::metered(&cfg, Some(db.clone())).await?)
        }
    };

    let publisher = PublisherGateway::new(db, meko, cfg.mode);
    tracing::info!(
        "chartlock-publisher started (mode={}, once={})",
        cfg.mode.as_str(),
        run_once
    );

    if std::env::args().any(|a| a == "--verify-existing") {
        anyhow::ensure!(
            run_once && cfg.mode != RuntimeMode::Fixture,
            "connected verification only"
        );
        anyhow::ensure!(
            publisher.verify_existing().await?.is_some(),
            "No eligible failed delivery with a saved memory ID"
        );
        tracing::info!("Existing collective record verified without provider writes");
        return Ok(());
    }
    loop {
        match publisher.process_next_outbox_job().await {
            Ok(Some(job)) => {
                tracing::info!(
                    publication_id = %job.publication_id,
                    fact_id = %job.fact_id,
                    version = job.fact_version,
                    "published and verified outbox job"
                );
                if run_once {
                    break;
                }
            }
            Ok(None) => {
                if run_once {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            Err(e) => {
                tracing::error!(error = %e, "publisher outbox processing error");
                if run_once {
                    return Err(anyhow::anyhow!(e));
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    }

    Ok(())
}
