//! Build providers from server config. Base URLs come only from config; keys
//! come only from the environment variables the config names.

use crate::config::{ConfigError, EmbeddingConfig, EmbeddingKind, LlmConfig, LlmKind};
use agentic_ad_embeddings::{
    EmbeddingProvider, FakeEmbedder, NetworkAccess, OpenAiCompatibleEmbedder,
    OpenAiCompatibleEmbedderConfig,
};
use agentic_ad_llm::{
    LlmProvider, OllamaConfig, OllamaProvider, OpenAiCompatibleConfig, OpenAiCompatibleProvider,
};
use secrecy::SecretString;
use std::{sync::Arc, time::Duration};

fn access(allow_private: bool) -> NetworkAccess {
    if allow_private {
        NetworkAccess::AllowPrivate
    } else {
        NetworkAccess::PublicOnly
    }
}

/// Read a secret from the named environment variable. The error names the
/// variable, never its value.
fn read_secret(name: &str) -> Result<SecretString, ConfigError> {
    match std::env::var(name) {
        Ok(value) if !value.is_empty() => Ok(SecretString::from(value)),
        _ => Err(ConfigError::MissingEnv(name.to_owned())),
    }
}

/// Read the optional proxy URL (a secret) from its named environment variable.
fn read_proxy(name: Option<&str>) -> Result<Option<SecretString>, ConfigError> {
    name.map(read_secret).transpose()
}

fn provider_error(error: impl std::fmt::Display) -> ConfigError {
    ConfigError::Provider(error.to_string())
}

/// Construct the configured embedding provider.
pub async fn build_embedder(
    config: &EmbeddingConfig,
) -> Result<Arc<dyn EmbeddingProvider>, ConfigError> {
    let missing = || ConfigError::Invalid("embedding settings are incomplete".into());
    let dimensions = config.dimensions.ok_or_else(missing)?;
    match config.kind {
        EmbeddingKind::Fake => {
            tracing::warn!("using fake embeddings: vectors are not semantically meaningful");
            Ok(Arc::new(FakeEmbedder::new(dimensions)))
        }
        EmbeddingKind::OpenaiCompatible => {
            let embedder = OpenAiCompatibleEmbedder::new(OpenAiCompatibleEmbedderConfig {
                base_url: config.base_url.clone().ok_or_else(missing)?,
                api_key: read_secret(config.api_key_env.as_deref().ok_or_else(missing)?)?,
                model: config.model.clone().ok_or_else(missing)?,
                dimensions,
                timeout: Duration::from_secs(config.timeout_secs),
                network_access: access(config.allow_private_network),
                proxy_url: read_proxy(config.proxy_url_env.as_deref())?,
            })
            .await
            .map_err(provider_error)?;
            Ok(Arc::new(embedder))
        }
    }
}

/// Construct the configured language-model provider.
pub async fn build_llm(config: &LlmConfig) -> Result<Arc<dyn LlmProvider>, ConfigError> {
    let timeout = Duration::from_secs(config.timeout_secs);
    let network_access = access(config.allow_private_network);
    match config.kind {
        LlmKind::Ollama => {
            let provider = OllamaProvider::new(OllamaConfig {
                base_url: config.base_url.clone(),
                model: config.model.clone(),
                timeout,
                network_access,
                proxy_url: read_proxy(config.proxy_url_env.as_deref())?,
            })
            .await
            .map_err(provider_error)?;
            Ok(Arc::new(provider))
        }
        LlmKind::OpenaiCompatible => {
            let name = config
                .api_key_env
                .as_deref()
                .ok_or_else(|| ConfigError::Invalid("llm.api_key_env is required".into()))?;
            let provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig {
                base_url: config.base_url.clone(),
                api_key: read_secret(name)?,
                model: config.model.clone(),
                timeout,
                network_access,
                proxy_url: read_proxy(config.proxy_url_env.as_deref())?,
            })
            .await
            .map_err(provider_error)?;
            Ok(Arc::new(provider))
        }
    }
}
