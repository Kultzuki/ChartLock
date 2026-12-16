use crate::{
    ArtifactPutResult, ContextSearchResult, DatapackInfo, MekoAdapter, MekoError, MemoryItem,
    PromoteResult,
};
use async_trait::async_trait;
use chartlock_core::sha256_hex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use uuid::Uuid;

#[derive(Default, Serialize, Deserialize)]
struct FixtureStore {
    memories: Vec<MemoryItem>,
    artifacts: HashMap<String, Vec<u8>>,
    calls_by_pack: HashMap<String, usize>,
}

/// Deterministic local Meko adapter for `fixture` mode and fault-injection tests
/// (L04 timeout after memory_add, L05 skipped promote, E09 unavailable source,
/// multi-page collective listing beyond page 1).
pub struct FixtureMekoAdapter {
    store: RwLock<FixtureStore>,
    backing_file: Option<PathBuf>,
    total_calls: AtomicUsize,
    pub inject_timeout_after_add: AtomicBool,
    pub inject_skipped_promote: AtomicBool,
    pub adds: AtomicUsize,
    pub promotes: AtomicUsize,
    pub lists: AtomicUsize,
    pub missing_read: AtomicBool,
    pub wrong_id: AtomicBool,
    pub fail_list: AtomicBool,
    pub skip_without_visibility: AtomicBool,
    pub inject_unavailable: AtomicBool,
}

impl Default for FixtureMekoAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl FixtureMekoAdapter {
    pub fn new() -> Self {
        Self {
            store: RwLock::new(FixtureStore::default()),
            backing_file: None,
            total_calls: AtomicUsize::new(0),
            inject_timeout_after_add: AtomicBool::new(false),
            inject_skipped_promote: AtomicBool::new(false),
            adds: AtomicUsize::default(),
            promotes: AtomicUsize::default(),
            lists: AtomicUsize::default(),
            missing_read: AtomicBool::default(),
            wrong_id: AtomicBool::default(),
            fail_list: AtomicBool::default(),
            skip_without_visibility: AtomicBool::default(),
            inject_unavailable: AtomicBool::new(false),
        }
    }

    /// Creates a fixture adapter backed by a local JSON file so two separate processes
    /// (`chartlock-api` and `chartlock-publisher`) share fixture Meko state cleanly.
    pub fn with_backing_file(path: PathBuf) -> Self {
        Self {
            backing_file: Some(path),
            ..Self::new()
        }
    }

    fn reload_from_disk(&self) -> Result<(), MekoError> {
        if let Some(path) = &self.backing_file {
            let store = match std::fs::read(path) {
                Ok(bytes) => serde_json::from_slice(&bytes)
                    .map_err(|_| MekoError::Unavailable("Invalid fixture store".into()))?,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => FixtureStore::default(),
                Err(_) => return Err(MekoError::Unavailable("Fixture store read failed".into())),
            };
            *self.store.write().unwrap() = store;
        }
        Ok(())
    }

    fn flush_to_disk(&self) -> Result<(), MekoError> {
        if let Some(path) = &self.backing_file {
            let unavailable = || MekoError::Unavailable("Fixture store write failed".into());
            std::fs::create_dir_all(path.parent().ok_or_else(unavailable)?)
                .map_err(|_| unavailable())?;
            let tmp = path.with_extension(Uuid::new_v4().to_string());
            let json =
                serde_json::to_vec(&*self.store.read().unwrap()).map_err(|_| unavailable())?;
            std::fs::write(&tmp, json)
                .and_then(|_| std::fs::rename(tmp, path))
                .map_err(|_| unavailable())?;
        }
        Ok(())
    }

    pub fn clear(&self) {
        assert!(
            self.backing_file.is_none(),
            "only in-memory test stores may be cleared"
        );
        *self.store.write().unwrap() = FixtureStore::default();
    }

    pub fn calls_for_pack(&self, datapack_id: &str) -> usize {
        self.store
            .read()
            .unwrap()
            .calls_by_pack
            .get(datapack_id)
            .copied()
            .unwrap_or(0)
    }

    pub fn seed_distractor_promoted_memories(&self, datapack_id: &str, count: usize) {
        let mut s = self.store.write().unwrap();
        for i in 0..count {
            s.memories.push(MemoryItem {
                memory_id: format!("fixture-distractor-{i}"),
                text: format!("{{\"fact_id\":\"DIST-{i}\",\"version\":1}}"),
                promoted: true,
                datapack_id: datapack_id.to_string(),
                metadata: serde_json::json!({"distractor": true}),
            });
        }
    }

    fn record_call(&self, datapack_id: &str) {
        self.total_calls.fetch_add(1, Ordering::SeqCst);
        chartlock_core::record_scoped_meko_call();
        let mut s = self.store.write().unwrap();
        *s.calls_by_pack.entry(datapack_id.to_string()).or_insert(0) += 1;
    }
}

#[async_trait]
impl MekoAdapter for FixtureMekoAdapter {
    async fn list_datapacks(&self) -> Result<Vec<DatapackInfo>, MekoError> {
        if self.inject_unavailable.load(Ordering::SeqCst) {
            return Err(MekoError::Unavailable("injected fixture outage".into()));
        }
        Ok(vec![
            DatapackInfo {
                datapack_id: "00000000-0000-4000-8000-000000000101".into(),
                datapack_name: "p101-clinical".into(),
                conversation_search_opt_out: Some(false),
                memory_count: 0,
                collective_memory_count: 0,
            },
            DatapackInfo {
                datapack_id: "00000000-0000-4000-8000-000000000102".into(),
                datapack_name: "p101-pharmacy".into(),
                conversation_search_opt_out: Some(false),
                memory_count: 0,
                collective_memory_count: 0,
            },
            DatapackInfo {
                datapack_id: "00000000-0000-4000-8000-000000000103".into(),
                datapack_name: "p101-billing".into(),
                conversation_search_opt_out: Some(false),
                memory_count: 0,
                collective_memory_count: 0,
            },
            DatapackInfo {
                datapack_id: "00000000-0000-4000-8000-000000000104".into(),
                datapack_name: "p101-shared-care".into(),
                conversation_search_opt_out: Some(true),
                memory_count: 0,
                collective_memory_count: 0,
            },
            DatapackInfo {
                datapack_id: "00000000-0000-4000-8000-000000000201".into(),
                datapack_name: "p102-clinical".into(),
                conversation_search_opt_out: Some(false),
                memory_count: 0,
                collective_memory_count: 0,
            },
            DatapackInfo {
                datapack_id: "00000000-0000-4000-8000-000000000202".into(),
                datapack_name: "p102-pharmacy".into(),
                conversation_search_opt_out: Some(false),
                memory_count: 0,
                collective_memory_count: 0,
            },
            DatapackInfo {
                datapack_id: "00000000-0000-4000-8000-000000000203".into(),
                datapack_name: "p102-billing".into(),
                conversation_search_opt_out: Some(false),
                memory_count: 0,
                collective_memory_count: 0,
            },
            DatapackInfo {
                datapack_id: "00000000-0000-4000-8000-000000000204".into(),
                datapack_name: "p102-shared-care".into(),
                conversation_search_opt_out: Some(true),
                memory_count: 0,
                collective_memory_count: 0,
            },
        ])
    }

    async fn create_conversation(
        &self,
        datapack_id: &str,
        _agent_id: &str,
        _session_id: &str,
        _title: &str,
    ) -> Result<String, MekoError> {
        self.record_call(datapack_id);
        if self.inject_unavailable.load(Ordering::SeqCst) {
            return Err(MekoError::Unavailable("injected fixture outage".into()));
        }
        Ok(format!("fixture-conv-{}", Uuid::new_v4()))
    }

    async fn memory_add(
        &self,
        datapack_id: &str,
        _conversation_id: &str,
        _agent_id: &str,
        text: &str,
        metadata: serde_json::Value,
    ) -> Result<String, MekoError> {
        self.record_call(datapack_id);
        self.adds.fetch_add(1, Ordering::SeqCst);
        self.reload_from_disk()?;
        if self.inject_unavailable.load(Ordering::SeqCst) {
            return Err(MekoError::Unavailable("injected fixture outage".into()));
        }
        let mem_id = format!("fixture-mem-{}", Uuid::new_v4());
        {
            let mut s = self.store.write().unwrap();
            s.memories.push(MemoryItem {
                memory_id: mem_id.clone(),
                text: text.to_string(),
                promoted: false,
                datapack_id: datapack_id.to_string(),
                metadata,
            });
        }
        self.flush_to_disk()?;
        // L04 fault injection: remote write succeeded, then connection dropped!
        if self.inject_timeout_after_add.swap(false, Ordering::SeqCst) {
            return Err(MekoError::Unavailable(
                "simulated connection drop after memory_add succeeded".into(),
            ));
        }
        Ok(mem_id)
    }

    async fn memory_get_by_id(
        &self,
        datapack_id: &str,
        _conversation_id: &str,
        memory_id: &str,
    ) -> Result<Option<MemoryItem>, MekoError> {
        self.reload_from_disk()?;
        self.record_call(datapack_id);
        if self.missing_read.load(Ordering::SeqCst) {
            return Ok(None);
        }
        let s = self.store.read().unwrap();
        Ok(s.memories
            .iter()
            .find(|m| m.datapack_id == datapack_id && m.memory_id == memory_id)
            .cloned()
            .map(|mut m| {
                if self.wrong_id.load(Ordering::SeqCst) {
                    m.memory_id = "wrong".into();
                }
                m
            }))
    }

    async fn memory_get_all_paginated(
        &self,
        datapack_id: &str,
        _conversation_id: &str,
        promoted_only: bool,
    ) -> Result<Vec<MemoryItem>, MekoError> {
        self.reload_from_disk()?;
        self.record_call(datapack_id);
        self.lists.fetch_add(1, Ordering::SeqCst);
        if self.fail_list.load(Ordering::SeqCst) {
            return Err(MekoError::Unavailable("listing".into()));
        }
        if self.inject_unavailable.load(Ordering::SeqCst) {
            return Err(MekoError::Unavailable("injected fixture outage".into()));
        }
        let s = self.store.read().unwrap();
        Ok(s.memories
            .iter()
            .filter(|m| m.datapack_id == datapack_id && (!promoted_only || m.promoted))
            .cloned()
            .collect())
    }

    async fn memory_promote(
        &self,
        datapack_id: &str,
        _conversation_id: &str,
        memory_ids: Vec<String>,
    ) -> Result<PromoteResult, MekoError> {
        self.record_call(datapack_id);
        self.promotes.fetch_add(1, Ordering::SeqCst);
        if self.inject_unavailable.load(Ordering::SeqCst) {
            return Err(MekoError::Unavailable("injected fixture outage".into()));
        }
        self.reload_from_disk()?;
        let mut inserted = Vec::new();
        let mut skipped = Vec::new();
        {
            let mut s = self.store.write().unwrap();
            // L05 fault injection: HTTP 200 with skipped ID
            if self.skip_without_visibility.load(Ordering::SeqCst) {
                skipped = memory_ids;
            } else if self.inject_skipped_promote.swap(false, Ordering::SeqCst) {
                for id in &memory_ids {
                    if let Some(m) = s
                        .memories
                        .iter_mut()
                        .find(|m| m.datapack_id == datapack_id && &m.memory_id == id)
                    {
                        m.promoted = true;
                    }
                    skipped.push(id.clone());
                }
            } else {
                for id in memory_ids {
                    if let Some(m) = s
                        .memories
                        .iter_mut()
                        .find(|m| m.datapack_id == datapack_id && m.memory_id == id)
                    {
                        if m.promoted {
                            skipped.push(id);
                        } else {
                            m.promoted = true;
                            inserted.push(id);
                        }
                    } else {
                        skipped.push(id);
                    }
                }
            }
        }
        self.flush_to_disk()?;
        Ok(PromoteResult {
            inserted: inserted.clone(),
            updated: Vec::new(),
            skipped: skipped.clone(),
            raw: serde_json::json!({"status":"ok","inserted":inserted,"updated":[],"skipped":skipped}),
        })
    }

    async fn context_search(
        &self,
        datapack_id: &str,
        conversation_id: &str,
        _agent_id: &str,
        _query: &str,
        limit: usize,
    ) -> Result<ContextSearchResult, MekoError> {
        self.reload_from_disk()?;
        self.record_call(datapack_id);
        if self.inject_unavailable.load(Ordering::SeqCst) {
            return Err(MekoError::Unavailable("injected fixture outage".into()));
        }
        let s = self.store.read().unwrap();
        let memories: Vec<MemoryItem> = s
            .memories
            .iter()
            .filter(|m| m.datapack_id == datapack_id && m.promoted)
            .take(limit)
            .cloned()
            .collect();
        Ok(ContextSearchResult {
            conversation_id: conversation_id.to_string(),
            memories,
            kb_hits: Vec::new(),
            raw: serde_json::json!({"mode":"fixture"}),
        })
    }

    async fn artifact_put(
        &self,
        datapack_id: &str,
        _conversation_id: &str,
        filename: &str,
        _content_type: &str,
        bytes: &[u8],
    ) -> Result<ArtifactPutResult, MekoError> {
        self.record_call(datapack_id);
        self.reload_from_disk()?;
        let hash = sha256_hex(bytes);
        self.store
            .write()
            .unwrap()
            .artifacts
            .insert(hash.clone(), bytes.to_vec());
        self.flush_to_disk()?;
        Ok(ArtifactPutResult {
            content_hash: hash.clone(),
            filename: filename.to_string(),
            raw: serde_json::json!({"content_hash": hash, "filename": filename}),
        })
    }

    async fn artifact_get(
        &self,
        datapack_id: &str,
        _conversation_id: &str,
        content_hash: &str,
    ) -> Result<Vec<u8>, MekoError> {
        self.record_call(datapack_id);
        self.store
            .read()
            .unwrap()
            .artifacts
            .get(content_hash)
            .cloned()
            .ok_or_else(|| MekoError::Protocol(format!("artifact {content_hash} not found")))
    }

    fn call_count(&self) -> usize {
        self.total_calls.load(Ordering::SeqCst)
    }
}
