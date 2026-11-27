//! HTTP API: tenant-authenticated document upload and brand-profile generation.
//!
//! The tenant always comes from [`auth::Authenticator`], never from the
//! request. See `docs/api.md`.

pub mod auth;
pub mod config;
pub mod error;
pub mod extract;
pub mod providers;
pub mod ratelimit;
pub mod routes;
pub mod state;

pub use config::{Config, ConfigError};
pub use routes::build_router;
pub use state::{AppParts, AppState, KnowledgeStore};

use agentic_ad_rag::{RagConfig, RagStore};
use std::sync::Arc;

/// Build application state (providers, Qdrant store, authenticator) from config.
pub async fn state_from_config(config: &Config) -> Result<Arc<AppState>, ConfigError> {
    let defaults = RagConfig::default();
    let rag_config = RagConfig {
        qdrant_url: config.qdrant.url.clone().unwrap_or(defaults.qdrant_url),
        max_input_bytes: config.limits.max_document_bytes,
        collection_prefix: config
            .qdrant
            .collection_prefix
            .clone()
            .unwrap_or(defaults.collection_prefix),
        ..RagConfig::default()
    };
    let store = Arc::new(
        RagStore::new(rag_config).map_err(|error| ConfigError::Provider(error.to_string()))?,
    );
    let ui_dir = match &config.ui.static_dir {
        Some(dir) => {
            let dir = std::path::PathBuf::from(dir);
            if !dir.join("index.html").is_file() {
                return Err(ConfigError::Invalid(
                    "ui.static_dir must be a directory containing index.html".into(),
                ));
            }
            Some(dir)
        }
        None => None,
    };
    let authenticator = auth::StaticKeyAuthenticator::new(
        config
            .api_keys
            .iter()
            .map(|key| (key.id.as_str(), key.sha256.as_str(), key.tenant_id.as_str())),
    )
    .ok_or_else(|| ConfigError::Invalid("invalid api_keys entry".into()))?;
    AppState::new(AppParts {
        authenticator: Arc::new(authenticator),
        store: store.clone(),
        retriever: store,
        embedder: providers::build_embedder(&config.embedding).await?,
        llm: providers::build_llm(&config.llm).await?,
        limits: config.limits,
        rate_limits: config.rate_limits,
        cors_allowed_origins: config.cors.allowed_origins.clone(),
        ui_dir,
    })
}
