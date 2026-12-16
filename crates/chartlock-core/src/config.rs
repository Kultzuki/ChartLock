use crate::domain::RuntimeMode;
use std::collections::HashMap;
use std::path::Path;
use thiserror::Error;

pub const DEFAULT_NEBIUS_MODEL: &str = "deepseek-ai/DeepSeek-V4.1-Flash-1017";
pub const DEFAULT_GEMINI_MODEL: &str = "gemini-3.8-flash";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LlmProvider {
    Nebius,
    Gemini,
}

impl LlmProvider {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Nebius => "nebius",
            Self::Gemini => "gemini",
        }
    }

    pub fn parse_strict(raw: &str) -> Result<Self, LlmConfigError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "nebius" => Ok(Self::Nebius),
            "gemini" => Ok(Self::Gemini),
            other => Err(LlmConfigError::UnknownProvider(other.to_string())),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedLlmConfig {
    pub provider: LlmProvider,
    pub model: String,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum LlmConfigError {
    #[error("unknown LLM provider '{0}': expected 'nebius' or 'gemini'")]
    UnknownProvider(String),
    #[error("conflicting model settings for provider '{provider}': {reason}")]
    ConflictingModel { provider: String, reason: String },
}

fn clean_opt(val: Option<&str>) -> Option<&str> {
    val.map(str::trim).filter(|s| !s.is_empty())
}

/// Single authoritative provider & model resolver shared between `AppConfig`
/// and `chartlock-diagnostic`.
/// - Defaults to Nebius Token Factory (`deepseek-ai/DeepSeek-V4.1-Flash-1017`).
/// - Rejects unknown providers explicitly instead of falling through to Gemini.
/// - Prefers `NEBIUS_MODEL` for Nebius and rejects conflicting `LLM_MODEL` values.
pub fn resolve_llm_config(
    provider_raw: Option<&str>,
    nebius_model_raw: Option<&str>,
    llm_model_raw: Option<&str>,
) -> Result<ResolvedLlmConfig, LlmConfigError> {
    let provider = match clean_opt(provider_raw) {
        None => LlmProvider::Nebius,
        Some(raw) => LlmProvider::parse_strict(raw)?,
    };
    let nebius_model = clean_opt(nebius_model_raw);
    let llm_model = clean_opt(llm_model_raw);

    match provider {
        LlmProvider::Nebius => {
            if let (Some(nm), Some(lm)) = (nebius_model, llm_model)
                && nm != lm
            {
                return Err(LlmConfigError::ConflictingModel {
                    provider: "nebius".into(),
                    reason: format!(
                        "NEBIUS_MODEL ('{nm}') conflicts with LLM_MODEL ('{lm}'); unset LLM_MODEL or align both"
                    ),
                });
            }
            if let Some(nm) = nebius_model {
                if nm.to_ascii_lowercase().starts_with("gemini-") {
                    return Err(LlmConfigError::ConflictingModel {
                        provider: "nebius".into(),
                        reason: format!("NEBIUS_MODEL '{nm}' appears to be a Gemini model"),
                    });
                }
                return Ok(ResolvedLlmConfig {
                    provider,
                    model: nm.to_string(),
                });
            }
            if let Some(lm) = llm_model {
                if lm.to_ascii_lowercase().starts_with("gemini-") {
                    return Err(LlmConfigError::ConflictingModel {
                        provider: "nebius".into(),
                        reason: format!(
                            "LLM_MODEL '{lm}' targets Gemini while LLM_PROVIDER is 'nebius'; set NEBIUS_MODEL or switch LLM_PROVIDER=gemini"
                        ),
                    });
                }
                return Ok(ResolvedLlmConfig {
                    provider,
                    model: lm.to_string(),
                });
            }
            Ok(ResolvedLlmConfig {
                provider,
                model: DEFAULT_NEBIUS_MODEL.to_string(),
            })
        }
        LlmProvider::Gemini => {
            if let Some(lm) = llm_model {
                if lm.contains('/') || lm.to_ascii_lowercase().contains("deepseek") {
                    return Err(LlmConfigError::ConflictingModel {
                        provider: "gemini".into(),
                        reason: format!(
                            "LLM_MODEL '{lm}' appears to be a Nebius model while LLM_PROVIDER is 'gemini'"
                        ),
                    });
                }
                return Ok(ResolvedLlmConfig {
                    provider,
                    model: lm.to_string(),
                });
            }
            Ok(ResolvedLlmConfig {
                provider,
                model: DEFAULT_GEMINI_MODEL.to_string(),
            })
        }
    }
}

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
    pub llm_provider_raw: Option<String>,
    pub nebius_model_env: Option<String>,
    pub llm_model_env: Option<String>,
    pub llm_config_error: Option<String>,
    pub nebius_api_key: Option<String>,
    pub nebius_api_url: String,
    pub gemini_api_key: Option<String>,
    pub meko_api_key: Option<String>,
    pub meko_api_url: String,
    pub meko_mcp_url: String,
    pub meko_call_budget: usize,
    pub p101_packs: HashMap<String, String>,
    pub p102_packs: HashMap<String, String>,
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

        let mut p102_packs = HashMap::new();
        for (env_key, domain) in [
            ("P102_CLINICAL_DATAPACK_ID", "clinical"),
            ("P102_PHARMACY_DATAPACK_ID", "pharmacy"),
            ("P102_BILLING_DATAPACK_ID", "billing"),
            ("P102_SHARED_CARE_DATAPACK_ID", "shared_care"),
        ] {
            if let Some(id) = env_non_empty(env_key) {
                p102_packs.insert(domain.to_string(), id);
            }
        }

        let llm_provider_raw = env_non_empty("LLM_PROVIDER");
        let nebius_model_env = env_non_empty("NEBIUS_MODEL");
        let llm_model_env = env_non_empty("LLM_MODEL");

        let (llm_provider, llm_model, llm_config_error) = match resolve_llm_config(
            llm_provider_raw.as_deref(),
            nebius_model_env.as_deref(),
            llm_model_env.as_deref(),
        ) {
            Ok(resolved) => (resolved.provider.as_str().to_string(), resolved.model, None),
            Err(err) => (
                llm_provider_raw
                    .clone()
                    .unwrap_or_else(|| "nebius".to_string()),
                String::new(),
                Some(err.to_string()),
            ),
        };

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
            llm_provider,
            llm_model,
            llm_provider_raw,
            nebius_model_env,
            llm_model_env,
            llm_config_error,
            nebius_api_key: env_non_empty("NEBIUS_API_KEY"),
            nebius_api_url: env_non_empty("NEBIUS_API_URL")
                .unwrap_or_else(|| "https://api.tokenfactory.nebius.com/v1".to_string()),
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
            p102_packs,
        }
    }

    /// Re-runs the shared strict LLM resolver against this configuration.
    pub fn resolve_llm(&self) -> Result<ResolvedLlmConfig, LlmConfigError> {
        resolve_llm_config(
            self.llm_provider_raw.as_deref(),
            self.nebius_model_env.as_deref(),
            self.llm_model_env.as_deref(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_nebius_with_pinned_model() {
        let resolved = resolve_llm_config(None, None, None).unwrap();
        assert_eq!(resolved.provider, LlmProvider::Nebius);
        assert_eq!(resolved.model, DEFAULT_NEBIUS_MODEL);
    }

    #[test]
    fn nebius_prefers_nebius_model_and_rejects_conflicting_llm_model() {
        let ok = resolve_llm_config(
            Some("nebius"),
            Some("deepseek-ai/DeepSeek-V4.1-Flash-1017"),
            None,
        )
        .unwrap();
        assert_eq!(ok.provider, LlmProvider::Nebius);
        assert_eq!(ok.model, "deepseek-ai/DeepSeek-V4.1-Flash-1017");

        let matching = resolve_llm_config(
            Some("nebius"),
            Some("deepseek-ai/DeepSeek-V4.1-Flash-1017"),
            Some("deepseek-ai/DeepSeek-V4.1-Flash-1017"),
        )
        .unwrap();
        assert_eq!(matching.model, "deepseek-ai/DeepSeek-V4.1-Flash-1017");

        let conflict = resolve_llm_config(
            Some("nebius"),
            Some("deepseek-ai/DeepSeek-V4.1-Flash-1017"),
            Some("gemini-3.8-flash"),
        );
        assert!(matches!(
            conflict,
            Err(LlmConfigError::ConflictingModel { .. })
        ));

        let stale_gemini_llm_model =
            resolve_llm_config(Some("nebius"), None, Some("gemini-3.8-flash"));
        assert!(matches!(
            stale_gemini_llm_model,
            Err(LlmConfigError::ConflictingModel { .. })
        ));
    }

    #[test]
    fn rejects_unknown_provider_instead_of_falling_through_to_gemini() {
        for bad in ["openai", "anthropic", "bedrock", "unknown"] {
            let err = resolve_llm_config(Some(bad), None, None).unwrap_err();
            assert!(
                matches!(err, LlmConfigError::UnknownProvider(ref p) if p == bad),
                "expected UnknownProvider for {bad}, got {err:?}"
            );
        }
    }

    #[test]
    fn explicit_gemini_ignores_unrelated_nebius_model_and_rejects_nebius_slug_in_llm_model() {
        let ok = resolve_llm_config(
            Some("gemini"),
            Some("deepseek-ai/DeepSeek-V4.1-Flash-1017"),
            None,
        )
        .unwrap();
        assert_eq!(ok.provider, LlmProvider::Gemini);
        assert_eq!(ok.model, DEFAULT_GEMINI_MODEL);

        let conflict = resolve_llm_config(
            Some("gemini"),
            None,
            Some("deepseek-ai/DeepSeek-V4.1-Flash-1017"),
        );
        assert!(matches!(
            conflict,
            Err(LlmConfigError::ConflictingModel { .. })
        ));
    }
}
