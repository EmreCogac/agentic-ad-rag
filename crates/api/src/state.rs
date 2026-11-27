//! Shared application state and the storage seam used by handlers.

use crate::{
    auth::Authenticator,
    config::{ConfigError, Limits, RateLimits},
    ratelimit::RateLimiter,
};
use agentic_ad_agents::KnowledgeRetriever;
use agentic_ad_core::{Result, TenantScope};
use agentic_ad_embeddings::EmbeddingProvider;
use agentic_ad_llm::LlmProvider;
use agentic_ad_rag::{DocumentList, KnowledgeKind, RagStore};
use async_trait::async_trait;
use axum::http::HeaderValue;
use std::{path::PathBuf, sync::Arc};
use tokio::sync::Semaphore;

/// Tenant-scoped writes. Reads go through [`KnowledgeRetriever`].
///
/// Handlers use this trait instead of `RagStore` so tests can substitute an
/// in-memory store. Every method takes a [`TenantScope`].
#[async_trait]
pub trait KnowledgeStore: Send + Sync {
    /// Store a document for the tenant; returns the number of chunks.
    async fn ingest(
        &self,
        scope: &TenantScope,
        doc_id: &str,
        kind: KnowledgeKind,
        text: &str,
        embedder: &dyn EmbeddingProvider,
    ) -> Result<usize>;

    /// Delete a document of this tenant only.
    async fn delete_document(&self, scope: &TenantScope, doc_id: &str) -> Result<()>;

    /// List this tenant's documents (metadata only, never text).
    async fn list_documents(&self, scope: &TenantScope) -> Result<DocumentList>;
}

#[async_trait]
impl KnowledgeStore for RagStore {
    async fn ingest(
        &self,
        scope: &TenantScope,
        doc_id: &str,
        kind: KnowledgeKind,
        text: &str,
        embedder: &dyn EmbeddingProvider,
    ) -> Result<usize> {
        RagStore::ingest(self, scope, doc_id, kind, text, embedder).await
    }

    async fn delete_document(&self, scope: &TenantScope, doc_id: &str) -> Result<()> {
        RagStore::delete_document(self, scope, doc_id).await
    }

    async fn list_documents(&self, scope: &TenantScope) -> Result<DocumentList> {
        RagStore::list_documents(self, scope).await
    }
}

/// Everything a handler needs. Built once at startup.
pub struct AppState {
    pub(crate) authenticator: Arc<dyn Authenticator>,
    pub(crate) store: Arc<dyn KnowledgeStore>,
    pub(crate) retriever: Arc<dyn KnowledgeRetriever>,
    pub(crate) embedder: Arc<dyn EmbeddingProvider>,
    pub(crate) llm: Arc<dyn LlmProvider>,
    pub(crate) limits: Limits,
    pub(crate) cors_origins: Vec<HeaderValue>,
    pub(crate) ui_dir: Option<PathBuf>,
    pub(crate) general_limiter: RateLimiter,
    pub(crate) brand_profile_limiter: RateLimiter,
    pub(crate) auth_failure_limiter: RateLimiter,
    pub(crate) in_flight: Semaphore,
}

/// Providers and policy used to build [`AppState`].
pub struct AppParts {
    /// Credential check.
    pub authenticator: Arc<dyn Authenticator>,
    /// Knowledge writes.
    pub store: Arc<dyn KnowledgeStore>,
    /// Knowledge reads.
    pub retriever: Arc<dyn KnowledgeRetriever>,
    /// Embedding provider.
    pub embedder: Arc<dyn EmbeddingProvider>,
    /// Language model provider.
    pub llm: Arc<dyn LlmProvider>,
    /// Request limits.
    pub limits: Limits,
    /// Rate limits.
    pub rate_limits: RateLimits,
    /// Allowed CORS origins (exact). Empty means none.
    pub cors_allowed_origins: Vec<String>,
    /// Directory with the built web UI to serve, or `None` to serve only the API.
    pub ui_dir: Option<PathBuf>,
}

impl AppState {
    /// Build shared state. Fails if a CORS origin is not a valid header value.
    pub fn new(parts: AppParts) -> std::result::Result<Arc<Self>, ConfigError> {
        let cors_origins = parts
            .cors_allowed_origins
            .iter()
            .map(|origin| {
                HeaderValue::from_str(origin)
                    .map_err(|_| ConfigError::Invalid("invalid CORS origin".into()))
            })
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(Arc::new(Self {
            authenticator: parts.authenticator,
            store: parts.store,
            retriever: parts.retriever,
            embedder: parts.embedder,
            llm: parts.llm,
            in_flight: Semaphore::new(parts.limits.max_concurrent_requests),
            limits: parts.limits,
            cors_origins,
            ui_dir: parts.ui_dir,
            general_limiter: RateLimiter::new(parts.rate_limits.general),
            brand_profile_limiter: RateLimiter::new(parts.rate_limits.brand_profile),
            auth_failure_limiter: RateLimiter::new(parts.rate_limits.auth_failures),
        }))
    }
}
