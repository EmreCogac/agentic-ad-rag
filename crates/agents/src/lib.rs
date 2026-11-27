//! Typed agents built from tenant-scoped retrieval and model providers.

mod brand_profile;
mod common;

pub use brand_profile::{BrandProfile, BrandProfileAgent, BrandProfileConfig, BrandProfileInput};
pub use common::{RejectCode, Rejection, Usage};

use agentic_ad_core::{Result, TenantScope};
use agentic_ad_embeddings::EmbeddingProvider;
use agentic_ad_rag::{Hit, RagStore};
use async_trait::async_trait;
use serde::{de::DeserializeOwned, Serialize};

/// An agent with serializable input and output; the trusted tenant scope is separate.
#[async_trait]
pub trait Agent: Send + Sync {
    /// Serializable task input.
    type Input: Serialize + DeserializeOwned + Send;
    /// Serializable task output.
    type Output: Serialize + DeserializeOwned + Send;

    /// Execute the agent within an authenticated tenant scope.
    async fn run(&self, scope: &TenantScope, input: Self::Input) -> Result<Self::Output>;
}

/// Narrow retrieval interface used by agents and deterministic tests.
#[async_trait]
pub trait KnowledgeRetriever: Send + Sync {
    /// Search only the supplied tenant's knowledge.
    async fn search(
        &self,
        scope: &TenantScope,
        query: &str,
        top_k: usize,
        embedder: &dyn EmbeddingProvider,
    ) -> Result<Vec<Hit>>;
}

#[async_trait]
impl KnowledgeRetriever for RagStore {
    async fn search(
        &self,
        scope: &TenantScope,
        query: &str,
        top_k: usize,
        embedder: &dyn EmbeddingProvider,
    ) -> Result<Vec<Hit>> {
        RagStore::search(self, scope, query, top_k, embedder).await
    }
}
