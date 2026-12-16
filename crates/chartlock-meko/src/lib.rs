pub mod fixture;
pub mod live;

pub use fixture::*;
pub use live::*;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum MekoError {
    #[error("Meko unavailable or timed out: {0}")]
    Unavailable(String),
    #[error("Meko budget exceeded ({used}/{budget})")]
    BudgetExceeded { used: usize, budget: usize },
    #[error("Meko protocol or API error: {0}")]
    Protocol(String),
    #[error("Meko verification mismatch: {0}")]
    VerificationMismatch(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatapackInfo {
    pub datapack_id: String,
    pub datapack_name: String,
    pub conversation_search_opt_out: Option<bool>,
    pub memory_count: i64,
    pub collective_memory_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryItem {
    pub memory_id: String,
    pub text: String,
    pub promoted: bool,
    pub datapack_id: String,
    pub metadata: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromoteResult {
    pub inserted: Vec<String>,
    pub updated: Vec<String>,
    pub skipped: Vec<String>,
    pub raw: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContextSearchResult {
    pub conversation_id: String,
    pub memories: Vec<MemoryItem>,
    pub kb_hits: Vec<serde_json::Value>,
    pub raw: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArtifactPutResult {
    pub content_hash: String,
    pub filename: String,
    pub raw: serde_json::Value,
}

#[async_trait]
pub trait MekoAdapter: Send + Sync {
    async fn list_datapacks(&self) -> Result<Vec<DatapackInfo>, MekoError>;

    async fn create_conversation(
        &self,
        datapack_id: &str,
        agent_id: &str,
        session_id: &str,
        title: &str,
    ) -> Result<String, MekoError>;

    async fn memory_add(
        &self,
        datapack_id: &str,
        conversation_id: &str,
        agent_id: &str,
        text: &str,
        metadata: serde_json::Value,
    ) -> Result<String, MekoError>;

    async fn memory_get_by_id(
        &self,
        datapack_id: &str,
        conversation_id: &str,
        memory_id: &str,
    ) -> Result<Option<MemoryItem>, MekoError>;

    /// Reads through ALL pages before returning (Design §5 & Meko-integration-notes.md).
    async fn memory_get_all_paginated(
        &self,
        datapack_id: &str,
        conversation_id: &str,
        promoted_only: bool,
    ) -> Result<Vec<MemoryItem>, MekoError>;

    async fn memory_promote(
        &self,
        datapack_id: &str,
        conversation_id: &str,
        memory_ids: Vec<String>,
    ) -> Result<PromoteResult, MekoError>;

    async fn context_search(
        &self,
        datapack_id: &str,
        conversation_id: &str,
        agent_id: &str,
        query: &str,
        limit: usize,
    ) -> Result<ContextSearchResult, MekoError>;

    async fn artifact_put(
        &self,
        datapack_id: &str,
        conversation_id: &str,
        filename: &str,
        content_type: &str,
        bytes: &[u8],
    ) -> Result<ArtifactPutResult, MekoError>;

    async fn artifact_get(
        &self,
        datapack_id: &str,
        conversation_id: &str,
        content_hash: &str,
    ) -> Result<Vec<u8>, MekoError>;

    fn call_count(&self) -> usize;
}
