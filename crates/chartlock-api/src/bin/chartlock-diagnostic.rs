//! Independent diagnostics. No DB, worker, conversations or publisher operations.
use chartlock_core::{
    ClinicalDocument, DEFAULT_GEMINI_MODEL, resolve_llm_config, sha256_hex,
    validate_clinical_extraction,
};
use chartlock_llm::{GeminiClient, LlmClient, LlmError, NebiusClient};
use chartlock_meko::{LiveMekoAdapter, MekoAdapter};
use std::process::ExitCode;

fn setting(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            [".env.local", ".env"].iter().find_map(|path| {
                std::fs::read_to_string(path)
                    .ok()?
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once('=')?;
                        let value = value.trim().trim_matches(['\'', '"']);
                        (name.trim() == key && !value.is_empty()).then(|| value.to_string())
                    })
            })
        })
}

fn notes() -> Vec<ClinicalDocument> {
    [
        (
            "doc-p101-pcp-01",
            "2026-04-12",
            include_str!("../../../../fixtures/p101/note-v1-pcp.txt"),
            false,
        ),
        (
            "doc-p101-er-01",
            "2026-10-02",
            include_str!("../../../../fixtures/p101/note-v2-er.txt"),
            true,
        ),
    ]
    .into_iter()
    .map(|(id, date, text, private)| ClinicalDocument {
        document_id: id.into(),
        patient_id: "P-101".into(),
        version: 1,
        doc_type: "synthetic".into(),
        title: id.into(),
        observed_on: date.parse().unwrap(),
        content: text.into(),
        content_sha256: sha256_hex(text.as_bytes()),
        private_marker_present: private,
    })
    .collect()
}

async fn gemini() -> Result<(), &'static str> {
    let key = setting("GEMINI_API_KEY").ok_or("Gemini key missing")?;
    let nebius_model = setting("NEBIUS_MODEL");
    let llm_model = setting("LLM_MODEL");
    let resolved = resolve_llm_config(
        Some("gemini"),
        nebius_model.as_deref(),
        llm_model.as_deref(),
    )
    .map_err(|_| "Conflicting or invalid Gemini model setting")?;
    if resolved.model != DEFAULT_GEMINI_MODEL {
        return Err("Check pinned model before use");
    }
    let client =
        GeminiClient::new(key, resolved.model).map_err(|_| "Gemini configuration failed")?;
    let docs = notes();
    println!("Gemini synthetic extraction, one attempt, no Meko");
    let result = client
        .extract_clinical_discrepancy("P-101", &docs)
        .await
        .map_err(|e| match e {
            LlmError::Http(e) if e.is_timeout() => "Timeout, outcome unknown",
            LlmError::ProviderStatus { status, .. } => {
                println!("HTTP {status}");
                "Request rejected"
            }
            LlmError::InvalidOutput(_) => "Invalid structured response",
            _ => "Transport failure",
        })?;
    println!(
        "Latency {} ms, input tokens {}, candidate tokens {} (zero if unreported)",
        result.latency_ms, result.input_tokens, result.output_tokens
    );
    validate_clinical_extraction(
        "P-101",
        &docs,
        result.candidate,
        "diagnostic",
        1,
        "diagnostic",
    )
    .map_err(|_| "Evidence validation failed")?;
    println!("Schema and P-101 evidence validated. No approval or publication.");
    Ok(())
}

async fn meko() -> Result<(), &'static str> {
    let key = setting("MEKO_API_KEY").ok_or("Meko key missing")?;
    let client = LiveMekoAdapter::new(
        key,
        "https://api.mekodata.ai/api/v1".into(),
        "https://mcp.mekodata.ai/mcp".into(),
        1,
    )
    .map_err(|_| "Meko configuration failed")?;
    println!("Meko inventory GET, one attempt, no Gemini");
    let packs = client
        .list_datapacks()
        .await
        .map_err(|_| "Inventory unavailable")?;
    println!(
        "Visible inventory entries {}. Creation quota unknown.",
        packs.len()
    );
    let mut verified = true;
    for name in ["clinical", "pharmacy", "billing", "shared-care"] {
        let key = format!("P101_{}_DATAPACK_ID", name.to_uppercase().replace('-', "_"));
        let mapped = setting(&key);
        let matches: Vec<_> = packs
            .iter()
            .filter(|p| {
                p.datapack_name == format!("p101-{name}") && Some(&p.datapack_id) == mapped.as_ref()
            })
            .collect();
        let [pack] = matches.as_slice() else {
            println!("{name} binding unverified");
            verified = false;
            continue;
        };
        println!("{name} binding matched");
        if name == "shared-care" {
            println!(
                "Shared conversation search opt-out {}",
                match pack.conversation_search_opt_out {
                    Some(true) => "enabled",
                    Some(false) => "disabled",
                    None => "unknown",
                }
            );
            verified &= pack.conversation_search_opt_out == Some(true);
        }
    }
    if !verified {
        return Err("Bindings or opt-out pending");
    }
    Ok(())
}

async fn nebius() -> Result<(), &'static str> {
    let key = setting("NEBIUS_API_KEY").ok_or("Nebius key missing")?;
    let api_url = setting("NEBIUS_API_URL")
        .unwrap_or_else(|| "https://api.tokenfactory.nebius.com/v1".into());
    let nebius_model = setting("NEBIUS_MODEL");
    let llm_model = setting("LLM_MODEL");
    let resolved = resolve_llm_config(
        Some("nebius"),
        nebius_model.as_deref(),
        llm_model.as_deref(),
    )
    .map_err(|_| "Conflicting or invalid Nebius model setting")?;
    let model = resolved.model;
    let client = NebiusClient::new(key, api_url, model.clone())
        .map_err(|_| "Nebius configuration failed")?;
    let docs = notes();
    println!("Nebius Token Factory synthetic extraction ({model}), one attempt, no Meko");
    let result = client
        .extract_clinical_discrepancy("P-101", &docs)
        .await
        .map_err(|e| match e {
            LlmError::Http(e) if e.is_timeout() => "Timeout, outcome unknown",
            LlmError::ProviderStatus { status, .. } => {
                println!("HTTP {status}");
                "Request rejected"
            }
            LlmError::InvalidOutput(msg) => {
                println!("Invalid structured response: {msg}");
                "Invalid structured response"
            }
            _ => "Transport failure",
        })?;
    println!(
        "Latency {} ms, input tokens {}, output tokens {} (zero if unreported)",
        result.latency_ms, result.input_tokens, result.output_tokens
    );
    let c = &result.candidate;
    let quote = c.later_quote.to_lowercase();
    let checks = [
        ("category", c.kind.eq_ignore_ascii_case("reported_reaction")),
        (
            "dates",
            c.earlier_date == docs[0].observed_on && c.later_date == docs[1].observed_on,
        ),
        ("classification", c.discrepancy_detected),
        (
            "baseline",
            chartlock_core::detect_nka_baseline(&c.earlier_quote),
        ),
        (
            "attribution",
            chartlock_core::detect_reported_patient_reaction(&c.later_quote),
        ),
        (
            "substance",
            !c.substance.is_empty() && quote.contains(&c.substance.to_lowercase()),
        ),
        (
            "manifestation",
            !c.manifestation.is_empty() && quote.contains(&c.manifestation.to_lowercase()),
        ),
    ];
    validate_clinical_extraction(
        "P-101",
        &docs,
        result.candidate,
        "diagnostic",
        1,
        "diagnostic",
    )
    .map_err(|e| {
        println!("Validation class: {:?}", std::mem::discriminant(&e));
        for (name, ok) in checks {
            if !ok {
                println!("Failed field check: {name}");
            }
        }
        "Evidence validation failed"
    })?;
    println!("Schema and P-101 evidence validated. No approval or publication.");
    Ok(())
}

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let result = if args == ["nebius", "--authorized-free-tier"] {
        nebius().await
    } else if args == ["gemini", "--authorized-free-tier"] {
        gemini().await
    } else if args == ["meko", "--authorized-free-tier"] {
        meko().await
    } else {
        Err("Offline. Select exactly one authorized diagnostic.")
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("{msg}");
            ExitCode::FAILURE
        }
    }
}
