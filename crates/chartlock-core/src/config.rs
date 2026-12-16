use crate::domain::RuntimeMode;
use std::collections::HashMap;
use std::path::Path;

#[derive(Clone)]
pub struct AppConfig {
    pub mode: RuntimeMode,
    pub database_url: String,
    pub migration_database_url: String,
    pub publisher_database_url: String,
    pub session_secret: String,
    pub api_bind_addr: String,
    pub web_origin: String,
    pub llm_provider: String,
    pub llm_model: String,
    pub gemini_api_key: Option<String>,
    pub meko_api_key: Option<String>,
    pub meko_api_url: String,
    pub meko_mcp_url: String,
    pub meko_call_budget: usize,
    pub p101_packs: HashMap<String, String>,
}

/// Loads `.env` first and `.env.local` second without ever printing values.
/// Existing process environment variables take highest precedence (so per-process
/// `CHARTLOCK_MODE=integration` or `CHARTLOCK_MODE=live` overrides work cleanly).
pub fn load_env_files(root: &Path) {
    let mut file_vars: HashMap<String, String> = HashMap::new();
    for name in [".env", ".env.local"] {
        let path = root.join(name);
        if let Ok(content) = std::fs::read_to_string(&path) {
            for raw_line in content.lines() {
                let line = raw_line.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                if let Some((k, v)) = line.split_once('=') {
                    let key = k.trim().to_string();
                    let val = v.trim().trim_matches('"').trim_matches('\'').to_string();
                    if !val.is_empty() {
                        file_vars.insert(key, val);
                    }
                }
            }
        }
    }
    for (k, v) in file_vars {
        let existing_non_empty = std::env::var(&k).ok().is_some_and(|s| !s.trim().is_empty());
        if !existing_non_empty {
            // SAFETY: called once during single-threaded process startup before spawning tasks.
            unsafe {
                std::env::set_var(&k, &v);
            }
        }
    }
}

fn env_non_empty(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

impl AppConfig {
    pub fn from_env() -> Self {
        let mode = match env_non_empty("CHARTLOCK_MODE")
            .unwrap_or_else(|| "fixture".to_string())
            .to_lowercase()
            .as_str()
        {
            "integration" => RuntimeMode::Integration,
            "live" => RuntimeMode::Live,
            _ => RuntimeMode::Fixture,
        };

        let mut p101_packs = HashMap::new();
        for (env_key, domain) in [
            ("P101_CLINICAL_DATAPACK_ID", "clinical"),
            ("P101_PHARMACY_DATAPACK_ID", "pharmacy"),
            ("P101_BILLING_DATAPACK_ID", "billing"),
            ("P101_SHARED_CARE_DATAPACK_ID", "shared_care"),
        ] {
            if let Some(id) = env_non_empty(env_key) {
                p101_packs.insert(domain.to_string(), id);
            }
        }

        Self {
            mode,
            database_url: env_non_empty("DATABASE_URL").unwrap_or_else(|| {
                "postgres://chartlock_app:chartlock_app_local_pw@127.0.0.1:5433/chartlock"
                    .to_string()
            }),
            migration_database_url: env_non_empty("MIGRATION_DATABASE_URL").unwrap_or_else(|| {
                "postgres://chartlock_admin:chartlock_local_dev_pw@127.0.0.1:5433/chartlock"
                    .to_string()
            }),
            publisher_database_url: env_non_empty("PUBLISHER_DATABASE_URL").unwrap_or_else(|| {
                "postgres://chartlock_publisher:chartlock_pub_local_pw@127.0.0.1:5433/chartlock"
                    .to_string()
            }),
            session_secret: env_non_empty("SESSION_SECRET")
                .unwrap_or_else(|| "dev-ephemeral-session-secret-change-in-env-local".to_string()),
            api_bind_addr: env_non_empty("API_BIND_ADDR")
                .unwrap_or_else(|| "127.0.0.1:8080".to_string()),
            web_origin: env_non_empty("WEB_ORIGIN")
                .unwrap_or_else(|| "http://localhost:3000".to_string()),
            llm_provider: env_non_empty("LLM_PROVIDER").unwrap_or_else(|| "gemini".to_string()),
            llm_model: env_non_empty("LLM_MODEL").unwrap_or_else(|| "gemini-3.8-flash".to_string()),
            gemini_api_key: env_non_empty("GEMINI_API_KEY"),
            meko_api_key: env_non_empty("MEKO_API_KEY"),
            meko_api_url: env_non_empty("MEKO_API_URL")
                .unwrap_or_else(|| "https://api.mekodata.ai/api/v1".to_string()),
            meko_mcp_url: env_non_empty("MEKO_MCP_URL")
                .unwrap_or_else(|| "https://mcp.mekodata.ai/mcp".to_string()),
            meko_call_budget: env_non_empty("MEKO_CALL_BUDGET")
                .and_then(|s| s.parse().ok())
                .unwrap_or(35),
            p101_packs,
        }
    }
}
