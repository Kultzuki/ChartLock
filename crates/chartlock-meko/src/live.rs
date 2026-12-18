use crate::{
    ArtifactPutResult, ContextSearchResult, DatapackInfo, MekoAdapter, MekoError, MemoryItem,
    PromoteResult,
};
use async_trait::async_trait;
use base64::Engine;
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderValue, USER_AGENT};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

/// Live Meko Cloud adapter using `reqwest` REST + MCP Streamable HTTP JSON-RPC
/// with `User-Agent: chartlock/0.1` and a strict per-process call budget guard.
pub struct LiveMekoAdapter {
    http: reqwest::Client,
    api_url: String,
    mcp_url: String,
    budget: usize,
    calls: AtomicUsize,
    usage: Option<chartlock_db::DbRepo>,
}

impl LiveMekoAdapter {
    pub fn new(
        api_key: String,
        api_url: String,
        mcp_url: String,
        budget: usize,
    ) -> Result<Self, MekoError> {
        let mut headers = HeaderMap::new();
        headers.insert(USER_AGENT, HeaderValue::from_static("chartlock/0.1"));
        let auth_val = HeaderValue::from_str(&format!("Bearer {api_key}"))
            .map_err(|e| MekoError::Protocol(format!("invalid auth header: {e}")))?;
        headers.insert(AUTHORIZATION, auth_val);

        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .default_headers(headers)
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| MekoError::Protocol(e.to_string()))?;

        Ok(Self {
            http,
            api_url: api_url.trim_end_matches('/').to_string(),
            mcp_url,
            budget,
            calls: AtomicUsize::new(0),
            usage: None,
        })
    }

    /// Bind one server credential to the configured synthetic patient packs.
    /// Never create packs, edit policy, or fall back to the account default.
    pub async fn connected(cfg: &chartlock_core::AppConfig) -> Result<Self, MekoError> {
        Self::metered(cfg, None).await
    }
    pub async fn metered(
        cfg: &chartlock_core::AppConfig,
        usage: Option<chartlock_db::DbRepo>,
    ) -> Result<Self, MekoError> {
        use chartlock_core::RuntimeMode;
        let local = cfg.mode == RuntimeMode::Integration
            && [
                cfg.meko_api_url.as_str(),
                cfg.meko_mcp_url.as_str(),
                cfg.nebius_api_url.as_str(),
            ]
            .iter()
            .all(|url| {
                url.starts_with("http://127.0.0.1:")
                    && reqwest::Url::parse(url).is_ok_and(|u| u.host_str() == Some("127.0.0.1"))
            });
        let cloud = cfg.mode != RuntimeMode::Fixture
            && cfg.meko_api_url.trim_end_matches('/') == "https://api.mekodata.ai/api/v1"
            && cfg.meko_mcp_url == "https://mcp.mekodata.ai/mcp"
            && cfg.nebius_api_url.trim_end_matches('/') == "https://api.tokenfactory.nebius.com/v1";
        if !(cloud || local) {
            return Err(MekoError::Protocol(
                "untrusted connected provider endpoints".into(),
            ));
        }
        let mut client = Self::new(
            cfg.meko_api_key
                .clone()
                .filter(|key| !key.is_empty())
                .ok_or_else(|| MekoError::Protocol("MEKO_API_KEY required".into()))?,
            cfg.meko_api_url.clone(),
            cfg.meko_mcp_url.clone(),
            cfg.meko_call_budget,
        )?;
        client.usage = usage;
        let mut problems = Vec::new();
        for (patient, packs) in [("p101", &cfg.p101_packs), ("p102", &cfg.p102_packs)] {
            if patient == "p102" && packs.is_empty() {
                continue;
            }
            for domain in ["clinical", "pharmacy", "billing", "shared_care"] {
                let id = packs.get(domain).ok_or_else(unknown)?;
                uuid::Uuid::parse_str(id).map_err(|_| unknown())?;
                client.attempt("verify_pack").await?;
                let response = client
                    .http
                    .get(format!("{}/datapacks/{id}", client.api_url))
                    .send()
                    .await
                    .map_err(|_| MekoError::Unavailable("Meko pack verification failed".into()))?;
                let name = format!("{patient}-{}", domain.replace('_', "-"));
                if !response.status().is_success() {
                    problems.push(format!(
                        "cannot access {name} (HTTP {})",
                        response.status().as_u16()
                    ));
                    continue;
                }
                let body: Value = response.json().await.map_err(|_| unknown())?;
                let pack = body.get("data").unwrap_or(&body);
                if pack.get("datapack_id").is_some_and(|v| v != id) || pack["datapack_name"] != name
                {
                    problems.push(format!("wrong or missing pack identity for {name}"));
                }
                if pack["grant"] != "owner" {
                    problems.push(format!("owner access unverified for {name}"));
                }
                if domain == "shared_care" && pack["conversation_search_opt_out"] != true {
                    problems.push(format!("conversation search opt-out unverified for {name}"));
                }
            }
        }
        if !problems.is_empty() {
            return Err(MekoError::Protocol(problems.join(", ")));
        }
        Ok(client)
    }

    async fn attempt(&self, operation: &str) -> Result<(), MekoError> {
        self.consume_budget()?;
        if let Some(db) = &self.usage {
            db.record_quota_usage("meko", operation, None, "attempt", 0, 0, 0)
                .await
                .map_err(|_| MekoError::Unavailable("Cannot record Meko attempt".into()))?;
        }
        Ok(())
    }
    fn consume_budget(&self) -> Result<(), MekoError> {
        let prev = self.calls.fetch_add(1, Ordering::SeqCst);
        chartlock_core::record_scoped_meko_call();
        if prev >= self.budget {
            self.calls.fetch_sub(1, Ordering::SeqCst);
            return Err(MekoError::BudgetExceeded {
                used: prev,
                budget: self.budget,
            });
        }
        Ok(())
    }

    async fn call_mcp_tool(
        &self,
        tool_name: &str,
        arguments: serde_json::Value,
    ) -> Result<serde_json::Value, MekoError> {
        self.attempt(tool_name).await?;
        let tool_params = rmcp::model::CallToolRequestParams::new(tool_name.to_string())
            .with_arguments(arguments.as_object().cloned().unwrap_or_default());
        let payload = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": tool_params
        });

        let resp = self
            .http
            .post(&self.mcp_url)
            .header(CONTENT_TYPE, "application/json")
            .header(ACCEPT, "application/json, text/event-stream")
            .json(&payload)
            .send()
            .await
            .map_err(|e| MekoError::Unavailable(e.to_string()))?;

        let status = resp.status();
        let body = resp
            .text()
            .await
            .map_err(|e| MekoError::Unavailable(e.to_string()))?;
        if !status.is_success() {
            return Err(MekoError::Protocol(format!(
                "MCP tool {tool_name} HTTP {status}"
            )));
        }

        // Parse Streamable HTTP SSE (`event: message\ndata: {...}`) or plain JSON
        let json_str = body
            .lines()
            .find_map(|l| l.strip_prefix("data:").map(|s| s.trim()))
            .unwrap_or(body.trim());

        let rpc: serde_json::Value = serde_json::from_str(json_str).map_err(|e| {
            MekoError::Protocol(format!("MCP JSON parse error for {tool_name}: {e}"))
        })?;

        if rpc.get("error").is_some() {
            return Err(MekoError::Protocol(format!("MCP error in {tool_name}")));
        }

        let result = rpc
            .get("result")
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        if result
            .get("isError")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            return Err(MekoError::Protocol(format!(
                "MCP tool {tool_name} returned isError=true"
            )));
        }

        // Extract structured JSON from MCP content[0].text when present
        if let Some(text) = result
            .get("content")
            .and_then(|c| c.as_array())
            .and_then(|a| a.first())
            .and_then(|item| item.get("text"))
            .and_then(|t| t.as_str())
        {
            if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(text) {
                return Ok(parsed);
            }
            return Ok(serde_json::json!({ "text": text }));
        }

        Ok(result)
    }
}
use serde_json::Value;
fn unknown() -> MekoError {
    MekoError::Protocol("Unrecognized or incomplete provider response".into())
}
fn parse_memory(item: &Value, pack: &str) -> Result<MemoryItem, MekoError> {
    let field = |a: &str, b: &str| {
        item.get(a)
            .or_else(|| item.get(b))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .ok_or_else(unknown)
    };
    let metadata = match &item["metadata"] {
        Value::String(s) => serde_json::from_str(s).map_err(|_| unknown())?,
        other => other.clone(),
    };
    let datapack_id = match item.get("datapack_id") {
        Some(v) => v.as_str().ok_or_else(unknown)?,
        None => pack,
    };
    if datapack_id != pack {
        return Err(unknown());
    }
    let text = item
        .get("memory")
        .or_else(|| item.get("text"))
        .or_else(|| item.get("data"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .ok_or_else(unknown)?;
    let promoted = item["promoted"].as_bool() == Some(true)
        || item
            .get("promoted_to_kb_at")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty());
    Ok(MemoryItem {
        memory_id: field("id", "memory_id")?,
        text,
        metadata,
        datapack_id: datapack_id.into(),
        promoted,
    })
}
fn parse_promotion(raw: Value) -> Result<PromoteResult, MekoError> {
    let data = raw.get("data").unwrap_or(&raw);
    let ids = |key: &str| -> Result<Vec<String>, MekoError> {
        let array = match (data.get(format!("{key}_ids")), data.get(key)) {
            (None, None) => return Ok(vec![]),
            (Some(v), None) | (None, Some(v)) => v.as_array().ok_or_else(unknown)?,
            (Some(v), Some(n)) if n.as_u64() == v.as_array().map(|a| a.len() as u64) => {
                v.as_array().ok_or_else(unknown)?
            }
            _ => return Err(unknown()),
        };
        array
            .iter()
            .map(|v| {
                v.as_str()
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .ok_or_else(unknown)
            })
            .collect()
    };
    let result = PromoteResult {
        inserted: ids("inserted")?,
        updated: ids("updated")?,
        skipped: ids("skipped")?,
        raw,
    };
    if result.inserted.is_empty() && result.updated.is_empty() && result.skipped.is_empty() {
        return Err(unknown());
    }
    Ok(result)
}
fn page_items(
    res: &Value,
    pack: &str,
    page: usize,
    size: usize,
) -> Result<(Vec<MemoryItem>, bool), MekoError> {
    let data = res.get("data").unwrap_or(res);
    let raw_items = data
        .get("promoted_memories")
        .or_else(|| data.get("memories"))
        .or_else(|| data.get("results"))
        .unwrap_or(data);
    let empty_vec = Vec::new();
    let items = if raw_items.is_null() {
        &empty_vec
    } else {
        raw_items.as_array().ok_or_else(unknown)?
    };
    let more = data
        .get("has_more")
        .or_else(|| res.get("has_more"))
        .map(|v| v.as_bool().ok_or_else(unknown))
        .transpose()?
        .unwrap_or_else(|| {
            data["total_pages"]
                .as_u64()
                .map_or(items.len() >= size, |n| n > page as u64)
        });
    if more && (page >= 20 || items.is_empty()) {
        return Err(unknown());
    }
    Ok((
        items
            .iter()
            .map(|item| parse_memory(item, pack))
            .collect::<Result<_, _>>()?,
        more,
    ))
}

#[async_trait]
impl MekoAdapter for LiveMekoAdapter {
    async fn list_datapacks(&self) -> Result<Vec<DatapackInfo>, MekoError> {
        self.consume_budget()?;
        let url = format!("{}/datapacks", self.api_url);
        let resp = self
            .http
            .get(&url)
            .send()
            .await
            .map_err(|e| MekoError::Unavailable(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(unknown());
        }
        let body: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| MekoError::Protocol(e.to_string()))?;
        let items = body
            .get("data")
            .and_then(|d| d.as_array())
            .cloned()
            .ok_or_else(unknown)?;
        Ok(items
            .into_iter()
            .map(|v| DatapackInfo {
                datapack_id: v
                    .get("datapack_id")
                    .and_then(|s| s.as_str())
                    .unwrap_or_default()
                    .to_string(),
                datapack_name: v
                    .get("datapack_name")
                    .and_then(|s| s.as_str())
                    .unwrap_or_default()
                    .to_string(),
                conversation_search_opt_out: v
                    .get("conversation_search_opt_out")
                    .and_then(|b| b.as_bool()),
                memory_count: v.get("memory_count").and_then(|n| n.as_i64()).unwrap_or(0),
                collective_memory_count: v
                    .get("collective_memory_count")
                    .and_then(|n| n.as_i64())
                    .unwrap_or(0),
            })
            .collect())
    }

    async fn create_conversation(
        &self,
        datapack_id: &str,
        agent_id: &str,
        session_id: &str,
        title: &str,
    ) -> Result<String, MekoError> {
        let res = self
            .call_mcp_tool(
                "conversation_create",
                serde_json::json!({
                    "datapack_id": datapack_id,
                    "agent_id": agent_id,
                    "session_id": session_id,
                    "title": title
                }),
            )
            .await?;
        res.get("conversation_id")
            .or_else(|| res.get("id"))
            .or_else(|| res.pointer("/data/conversation_id"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .ok_or_else(|| MekoError::Protocol("missing conversation_id".into()))
    }

    async fn memory_add(
        &self,
        datapack_id: &str,
        conversation_id: &str,
        agent_id: &str,
        text: &str,
        metadata: serde_json::Value,
    ) -> Result<String, MekoError> {
        let res = self
            .call_mcp_tool(
                "memory_add",
                serde_json::json!({
                    "datapack_id": datapack_id,
                    "conversation_id": conversation_id,
                    "agent_id": agent_id,
                    "text": text,
                    "metadata": metadata.to_string()
                }),
            )
            .await?;
        res.get("memory_id")
            .or_else(|| res.get("id"))
            .or_else(|| res.pointer("/results/0/id"))
            .or_else(|| res.pointer("/data/id"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .ok_or_else(|| MekoError::Protocol("missing memory_id".into()))
    }

    async fn memory_get_by_id(
        &self,
        datapack_id: &str,
        conversation_id: &str,
        memory_id: &str,
    ) -> Result<Option<MemoryItem>, MekoError> {
        let res = self
            .call_mcp_tool(
                "memory_get_by_id",
                serde_json::json!({
                    "datapack_id": datapack_id,
                    "conversation_id": conversation_id,
                    "memory_id": memory_id
                }),
            )
            .await?;
        if res.is_null() || res.get("data") == Some(&Value::Null) {
            return Ok(None);
        }
        let item = parse_memory(res.get("data").unwrap_or(&res), datapack_id)?;
        if item.memory_id != memory_id {
            return Err(unknown());
        }
        Ok(Some(item))
    }

    async fn memory_get_all_paginated(
        &self,
        datapack_id: &str,
        conversation_id: &str,
        promoted_only: bool,
    ) -> Result<Vec<MemoryItem>, MekoError> {
        let mut all = Vec::new();
        let mut page = 1usize;
        let page_size = 50usize;
        loop {
            let res = self
                .call_mcp_tool(
                    "memory_get_all",
                    serde_json::json!({
                        "datapack_id": datapack_id,
                        "conversation_id": conversation_id,
                        "promoted": promoted_only,
                        "page": page,
                        "page_size": page_size
                    }),
                )
                .await?;
            let (items, more) = page_items(&res, datapack_id, page, page_size)?;
            all.extend(items);
            if !more {
                break;
            }
            page += 1;
        }
        Ok(all)
    }

    async fn memory_promote(
        &self,
        datapack_id: &str,
        conversation_id: &str,
        memory_ids: Vec<String>,
    ) -> Result<PromoteResult, MekoError> {
        let res = self
            .call_mcp_tool(
                "memory_promote",
                serde_json::json!({
                    "datapack_id": datapack_id,
                    "conversation_id": conversation_id,
                    "memory_ids": memory_ids
                }),
            )
            .await?;
        parse_promotion(res)
    }

    async fn context_search(
        &self,
        datapack_id: &str,
        conversation_id: &str,
        agent_id: &str,
        query: &str,
        limit: usize,
    ) -> Result<ContextSearchResult, MekoError> {
        let res = self
            .call_mcp_tool(
                "context_search",
                serde_json::json!({
                    "datapack_id": datapack_id,
                    "conversation_id": conversation_id,
                    "agent_id": agent_id,
                    "query": query,
                    "limit": limit
                }),
            )
            .await?;
        let raw_mems = res
            .get("memories")
            .or_else(|| res.get("promoted_memories"))
            .or_else(|| res.pointer("/memory/results"))
            .or_else(|| res.pointer("/data/memories"));
        let empty_mems = Vec::new();
        let mem_slice = match raw_mems {
            None | Some(Value::Null) => &empty_mems,
            Some(v) => v.as_array().ok_or_else(unknown)?,
        };
        let mems = mem_slice
            .iter()
            .map(|m| parse_memory(m, datapack_id))
            .collect::<Result<Vec<_>, _>>()?;
        let kb_hits = res
            .get("knowledgebase")
            .or_else(|| res.pointer("/knowledge_base/results"))
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(ContextSearchResult {
            conversation_id: conversation_id.to_string(),
            memories: mems,
            kb_hits,
            raw: res,
        })
    }

    async fn artifact_put(
        &self,
        datapack_id: &str,
        conversation_id: &str,
        filename: &str,
        content_type: &str,
        bytes: &[u8],
    ) -> Result<ArtifactPutResult, MekoError> {
        let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
        let res = self
            .call_mcp_tool(
                "artifact_put",
                serde_json::json!({
                    "datapack_id": datapack_id,
                    "conversation_id": conversation_id,
                    "filename": filename,
                    "content_type": content_type,
                    "content_base64": b64
                }),
            )
            .await?;
        let content_hash = res
            .get("content_hash")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        Ok(ArtifactPutResult {
            content_hash,
            filename: filename.to_string(),
            raw: res,
        })
    }

    async fn artifact_get(
        &self,
        datapack_id: &str,
        conversation_id: &str,
        content_hash: &str,
    ) -> Result<Vec<u8>, MekoError> {
        let res = self
            .call_mcp_tool(
                "artifact_get",
                serde_json::json!({
                    "datapack_id": datapack_id,
                    "conversation_id": conversation_id,
                    "content_hash": content_hash
                }),
            )
            .await?;
        let b64 = res
            .get("content_base64")
            .and_then(|v| v.as_str())
            .ok_or_else(|| MekoError::Protocol("missing content_base64".into()))?;
        base64::engine::general_purpose::STANDARD
            .decode(b64)
            .map_err(|e| MekoError::Protocol(format!("base64 decode error: {e}")))
    }

    fn call_count(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn promotion_arrays_skips_and_malformed_success() {
        let ok = parse_promotion(
            json!({"inserted_ids":["m1"],"updated_ids":["m2"],"skipped_ids":["m3"]}),
        )
        .unwrap();
        assert_eq!(ok.inserted, ["m1"]);
        assert_eq!(ok.updated, ["m2"]);
        assert_eq!(ok.skipped, ["m3"]);
        assert_eq!(
            parse_promotion(json!({"data":{"skipped":["m4"]}}))
                .unwrap()
                .skipped,
            ["m4"]
        );
        for raw in [
            json!({"ok":true}),
            json!({"inserted_ids":[7]}),
            json!({"inserted":1}),
        ] {
            assert!(parse_promotion(raw).is_err());
        }
    }
    #[test]
    fn memory_identity_flags_and_pages() {
        let item = json!({"id":"m","memory":"safe","metadata":"{}"});
        assert!(!parse_memory(&item, "p").unwrap().promoted);
        assert!(
            parse_memory(
                &json!({"datapack_id":"wrong","id":"m","memory":"safe"}),
                "p"
            )
            .is_err()
        );
        let (_, more) =
            page_items(&json!({"memories":[item],"has_more":true}), "p", 1, 50).unwrap();
        assert!(more);
        let (last, more) = page_items(
            &json!({"results":[{"memory_id":"later","text":"safe","promoted":true}]}),
            "p",
            2,
            50,
        )
        .unwrap();
        assert!(last[0].promoted && !more);
        assert_eq!(last[0].memory_id, "later");
        assert!(page_items(&json!({}), "p", 1, 50).is_err());
        assert!(page_items(&json!({"memories":[item]}), "p", 20, 1).is_err());
    }
}

#[cfg(test)]
mod loopback {
    use super::*;
    use serde_json::json;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

    #[tokio::test]
    async fn http_200_sse_skips_unknown_search_flag_and_paginated_collective() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let adapter = LiveMekoAdapter::new("synthetic".into(), url.clone(), url, 6).unwrap();
        let server = tokio::spawn(async move {
            let hit = json!({"memory_id":"m","text":"safe","datapack_id":"pack"});
            for (name, value) in [
                (
                    "inventory",
                    json!({"data":[{"datapack_id":"pack","datapack_name":"p101-shared-care"}]}),
                ),
                (
                    "memory_promote",
                    json!({"inserted_ids":[],"updated_ids":[],"skipped_ids":["m"]}),
                ),
                ("context_search", json!({"memory":{"results":[hit]}})),
                (
                    "memory_get_all",
                    json!({"memories":[{"id":"stale","memory":"earlier","promoted":true}],"has_more":true}),
                ),
                (
                    "memory_get_all",
                    json!({"results":[{"id":"m","memory":"safe","promoted":true}],"has_more":false}),
                ),
                ("memory_promote", json!({"unexpected":"success"})),
            ] {
                let (socket, _) = listener.accept().await.unwrap();
                let mut stream = BufReader::new(socket);
                let mut headers = String::new();
                while !headers.ends_with("\r\n\r\n") {
                    assert!(stream.read_line(&mut headers).await.unwrap() > 0);
                }
                let headers = headers.to_ascii_lowercase();
                assert!(headers.contains("user-agent: chartlock/0.1"));
                let body = if name == "inventory" {
                    assert!(headers.starts_with("get /datapacks "));
                    value.to_string()
                } else {
                    let size: usize = headers
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length: "))
                        .unwrap()
                        .parse()
                        .unwrap();
                    let mut buf = vec![0; size];
                    stream.read_exact(&mut buf).await.unwrap();
                    let request: Value = serde_json::from_slice(&buf).unwrap();
                    assert_eq!(request["params"]["name"], name);
                    let args = &request["params"]["arguments"];
                    assert_eq!(args["datapack_id"], "pack");
                    if name == "memory_get_all" {
                        assert_eq!(args["page"], if value["has_more"] == true { 1 } else { 2 });
                    }
                    let rpc = json!({"jsonrpc":"2.0","id":1,"result":{"content":[{"type":"text","text":value.to_string()}]}});
                    format!("event: message\ndata: {rpc}\n\n")
                };
                stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).as_bytes()).await.unwrap();
            }
        });
        assert_eq!(
            adapter.list_datapacks().await.unwrap()[0].conversation_search_opt_out,
            None
        );
        assert_eq!(
            adapter
                .memory_promote("pack", "c", vec!["m".into()])
                .await
                .unwrap()
                .skipped,
            ["m"]
        );
        assert!(
            !adapter
                .context_search("pack", "c", "pharmacy", "q", 10)
                .await
                .unwrap()
                .memories[0]
                .promoted
        );
        let list = adapter
            .memory_get_all_paginated("pack", "c", true)
            .await
            .unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[1].memory_id, "m");
        assert!(
            adapter
                .memory_promote("pack", "c", vec!["m".into()])
                .await
                .is_err()
        );
        assert_eq!(adapter.call_count(), 6);
        server.await.unwrap();
    }
}
