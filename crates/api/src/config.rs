//! Server configuration loaded from a TOML file.
//!
//! The file never contains provider secrets: it names the environment variable
//! that holds each provider key. API keys for callers are stored only as
//! SHA-256 hashes.

use crate::auth;
use agentic_ad_core::TenantId;
use serde::Deserialize;
use std::{collections::HashSet, fmt, path::Path, time::Duration};

/// Configuration or startup failure. Messages never contain secret values.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// The file could not be read.
    #[error("cannot read config file {0}")]
    Read(String),
    /// The TOML is malformed or has unknown fields.
    #[error("invalid config: {0}")]
    Parse(String),
    /// A value is out of range or inconsistent.
    #[error("invalid config: {0}")]
    Invalid(String),
    /// A required environment variable is missing or empty.
    #[error("environment variable {0} is not set")]
    MissingEnv(String),
    /// A provider could not be constructed.
    #[error("provider setup failed: {0}")]
    Provider(String),
}

/// Top-level server configuration.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Socket address to listen on.
    #[serde(default = "default_bind")]
    pub bind: String,
    /// Request size, time and concurrency limits.
    #[serde(default)]
    pub limits: Limits,
    /// Per-key and failure rate limits.
    #[serde(default)]
    pub rate_limits: RateLimits,
    /// Browser origins allowed to call the API. Empty means none.
    #[serde(default)]
    pub cors: CorsConfig,
    /// Qdrant connection settings.
    #[serde(default)]
    pub qdrant: QdrantConfig,
    /// Optional web UI served by this binary.
    #[serde(default)]
    pub ui: UiConfig,
    /// Embedding provider.
    pub embedding: EmbeddingConfig,
    /// LLM provider.
    pub llm: LlmConfig,
    /// Static API keys, each bound to one tenant.
    pub api_keys: Vec<ApiKeyConfig>,
}

fn default_bind() -> String {
    "127.0.0.1:8080".into()
}

/// Request limits.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Limits {
    /// Maximum JSON request body in bytes.
    pub max_body_bytes: usize,
    /// Maximum document text in UTF-8 bytes (also enforced by the RAG store).
    pub max_document_bytes: usize,
    /// Whole-request timeout in seconds.
    pub request_timeout_secs: u64,
    /// Maximum requests handled at once; more are rejected with 503.
    pub max_concurrent_requests: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_body_bytes: 2 * 1024 * 1024,
            max_document_bytes: 1024 * 1024,
            request_timeout_secs: 60,
            max_concurrent_requests: 64,
        }
    }
}

impl Limits {
    /// The request timeout as a [`Duration`].
    pub fn request_timeout(&self) -> Duration {
        Duration::from_secs(self.request_timeout_secs)
    }
}

/// A token-bucket rate: sustained `per_minute` with a `burst` allowance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quota {
    /// Tokens refilled per minute.
    pub per_minute: u32,
    /// Bucket capacity.
    pub burst: u32,
}

/// All rate limits.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RateLimits {
    /// Per API key, all authenticated endpoints.
    pub general: Quota,
    /// Per API key, additionally for `POST /v1/brand-profile` (spends LLM money).
    pub brand_profile: Quota,
    /// One global bucket for failed authentication attempts. It is not per IP:
    /// the client address is never taken from forwarding headers.
    pub auth_failures: Quota,
}

impl Default for RateLimits {
    fn default() -> Self {
        Self {
            general: Quota {
                per_minute: 60,
                burst: 10,
            },
            brand_profile: Quota {
                per_minute: 10,
                burst: 3,
            },
            auth_failures: Quota {
                per_minute: 120,
                burst: 30,
            },
        }
    }
}

/// CORS settings.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CorsConfig {
    /// Exact origins such as `https://app.example.com`. No wildcard.
    pub allowed_origins: Vec<String>,
}

/// Qdrant settings.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct QdrantConfig {
    /// gRPC URL. Falls back to `QDRANT_URL`, then `http://localhost:6334`.
    pub url: Option<String>,
    /// Namespace for this server's collections (ASCII letters, digits and
    /// underscores, ending in `_`). Defaults to `agentic_ad_`. Use a random one
    /// for smoke tests so they never touch real knowledge.
    pub collection_prefix: Option<String>,
}

/// Web UI settings.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UiConfig {
    /// Directory containing the built UI (`index.html` and assets), for
    /// example `web/dist`. Unset (the default) serves only the API. The UI is
    /// served from the same origin, so no CORS is needed.
    pub static_dir: Option<String>,
}

/// Which embedding provider to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmbeddingKind {
    /// An OpenAI-compatible `/embeddings` endpoint.
    OpenaiCompatible,
    /// Deterministic, semantically meaningless vectors. Development only.
    Fake,
}

/// Embedding provider settings.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmbeddingConfig {
    /// Provider kind.
    pub kind: EmbeddingKind,
    /// API root, for example `https://api.example/v1`.
    pub base_url: Option<String>,
    /// Name of the environment variable holding the API key.
    pub api_key_env: Option<String>,
    /// Model name.
    pub model: Option<String>,
    /// Vector size returned by the model.
    pub dimensions: Option<usize>,
    /// Request timeout in seconds.
    #[serde(default = "default_embedding_timeout")]
    pub timeout_secs: u64,
    /// Permit loopback/private endpoints (for a local embedding server).
    #[serde(default)]
    pub allow_private_network: bool,
    /// Must be true to use `kind = "fake"`.
    #[serde(default)]
    pub dev_allow_fake: bool,
    /// Name of the environment variable holding an `http(s)` proxy URL for
    /// provider requests. Unset (the default) means no proxy.
    pub proxy_url_env: Option<String>,
}

fn default_embedding_timeout() -> u64 {
    30
}

/// Which LLM provider to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LlmKind {
    /// An OpenAI-compatible chat completions endpoint.
    OpenaiCompatible,
    /// A local Ollama server.
    Ollama,
}

/// LLM provider settings.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LlmConfig {
    /// Provider kind.
    pub kind: LlmKind,
    /// API root or Ollama base URL.
    pub base_url: String,
    /// Model name.
    pub model: String,
    /// Name of the environment variable holding the API key (not for Ollama).
    pub api_key_env: Option<String>,
    /// Request timeout in seconds.
    #[serde(default = "default_llm_timeout")]
    pub timeout_secs: u64,
    /// Permit loopback/private endpoints (required for local Ollama).
    #[serde(default)]
    pub allow_private_network: bool,
    /// Name of the environment variable holding an `http(s)` proxy URL for
    /// provider requests. Unset (the default) means no proxy.
    pub proxy_url_env: Option<String>,
}

fn default_llm_timeout() -> u64 {
    60
}

/// One caller key. Only the SHA-256 of the key is stored.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApiKeyConfig {
    /// Label used for rate limiting and logs; not secret.
    pub id: String,
    /// The tenant this key acts for.
    pub tenant_id: String,
    /// Lowercase hex SHA-256 of the key. Create with `api hash-key`.
    pub sha256: String,
}

impl fmt::Debug for ApiKeyConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ApiKeyConfig")
            .field("id", &self.id)
            .field("tenant_id", &self.tenant_id)
            .field("sha256", &"[REDACTED]")
            .finish()
    }
}

impl Config {
    /// Read and validate a config file.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let text = std::fs::read_to_string(path)
            .map_err(|_| ConfigError::Read(path.display().to_string()))?;
        Self::from_toml(&text)
    }

    /// Parse and validate TOML text.
    pub fn from_toml(text: &str) -> Result<Self, ConfigError> {
        let config: Self = toml::from_str(text).map_err(|error| {
            // Do not echo the offending source line: it could hold a secret.
            let location = error
                .span()
                .map(|span| {
                    let line = text[..span.start.min(text.len())].matches('\n').count() + 1;
                    format!(" (line {line})")
                })
                .unwrap_or_default();
            ConfigError::Parse(format!("{}{location}", error.message()))
        })?;
        config.validate()?;
        Ok(config)
    }

    /// Check ranges and cross-field rules.
    pub fn validate(&self) -> Result<(), ConfigError> {
        let invalid = |message: &str| Err(ConfigError::Invalid(message.into()));
        if self.bind.parse::<std::net::SocketAddr>().is_err() {
            return invalid("bind must be a socket address such as 127.0.0.1:8080");
        }
        let limits = &self.limits;
        if limits.max_body_bytes == 0
            || limits.max_document_bytes == 0
            || limits.request_timeout_secs == 0
            || limits.max_concurrent_requests == 0
        {
            return invalid("limits must be positive");
        }
        if limits.max_body_bytes < limits.max_document_bytes {
            return invalid("limits.max_body_bytes must be at least limits.max_document_bytes");
        }
        for quota in [
            self.rate_limits.general,
            self.rate_limits.brand_profile,
            self.rate_limits.auth_failures,
        ] {
            if quota.per_minute == 0 || quota.burst == 0 {
                return invalid("rate limit values must be positive");
            }
        }
        for origin in &self.cors.allowed_origins {
            let ok = origin != "*"
                && (origin.starts_with("http://") || origin.starts_with("https://"))
                && !origin.ends_with('/')
                && axum::http::HeaderValue::from_str(origin).is_ok();
            if !ok {
                return invalid("cors.allowed_origins entries must be exact http(s) origins");
            }
        }
        self.validate_embedding()?;
        if self.llm.timeout_secs == 0 || self.llm.model.trim().is_empty() {
            return invalid("llm.model and llm.timeout_secs must be set");
        }
        if self.llm.kind == LlmKind::OpenaiCompatible && self.llm.api_key_env.is_none() {
            return invalid("llm.api_key_env is required for openai_compatible");
        }
        self.validate_keys()
    }

    fn validate_embedding(&self) -> Result<(), ConfigError> {
        let embedding = &self.embedding;
        let invalid = |message: &str| Err(ConfigError::Invalid(message.into()));
        if embedding
            .dimensions
            .is_none_or(|dimensions| dimensions == 0)
        {
            return invalid("embedding.dimensions must be set and positive");
        }
        match embedding.kind {
            EmbeddingKind::Fake if !embedding.dev_allow_fake => {
                invalid("embedding.kind = \"fake\" requires embedding.dev_allow_fake = true")
            }
            EmbeddingKind::Fake => Ok(()),
            EmbeddingKind::OpenaiCompatible => {
                if embedding.base_url.is_none()
                    || embedding.api_key_env.is_none()
                    || embedding.model.is_none()
                    || embedding.timeout_secs == 0
                {
                    return invalid(
                        "embedding.base_url, api_key_env and model are required for openai_compatible",
                    );
                }
                Ok(())
            }
        }
    }

    fn validate_keys(&self) -> Result<(), ConfigError> {
        let invalid = |message: &str| Err(ConfigError::Invalid(message.into()));
        if self.api_keys.is_empty() {
            return invalid("at least one [[api_keys]] entry is required");
        }
        let mut ids = HashSet::new();
        let mut hashes = HashSet::new();
        for key in &self.api_keys {
            if key.id.is_empty() || key.id.len() > 64 || !ids.insert(key.id.as_str()) {
                return invalid("api_keys ids must be unique and 1..=64 characters");
            }
            if TenantId::new(key.tenant_id.as_str()).is_err() {
                return invalid("api_keys tenant_id is not a valid tenant id");
            }
            if auth::parse_hash(&key.sha256).is_none() || !hashes.insert(key.sha256.as_str()) {
                return invalid("api_keys sha256 must be unique 64-character lowercase hex");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "0000000000000000000000000000000000000000000000000000000000000001";

    fn base(extra: &str) -> String {
        format!(
            r#"
{extra}
[embedding]
kind = "fake"
dimensions = 8
dev_allow_fake = true
[llm]
kind = "ollama"
base_url = "http://localhost:11434"
model = "m"
allow_private_network = true
[[api_keys]]
id = "a"
tenant_id = "tenant_a"
sha256 = "{HASH}"
"#
        )
    }

    #[test]
    fn minimal_config_parses_with_defaults() {
        let config = Config::from_toml(&base("")).unwrap();
        assert_eq!(config.rate_limits.general.per_minute, 60);
        assert_eq!(config.rate_limits.general.burst, 10);
        assert_eq!(config.rate_limits.brand_profile.per_minute, 10);
        assert_eq!(config.rate_limits.brand_profile.burst, 3);
        assert!(config.cors.allowed_origins.is_empty());
    }

    #[test]
    fn rejects_secrets_in_file_and_unknown_fields() {
        let text = base("").replace("model = \"m\"", "model = \"m\"\napi_key = \"sk-leak\"");
        let error = Config::from_toml(&text).unwrap_err().to_string();
        assert!(!error.contains("sk-leak"), "{error}");
    }

    #[test]
    fn proxy_is_off_by_default_and_named_by_env_var() {
        let config = Config::from_toml(&base("")).unwrap();
        assert!(config.embedding.proxy_url_env.is_none());
        assert!(config.llm.proxy_url_env.is_none());
        let text = base("").replace(
            "model = \"m\"\nallow_private_network = true",
            "model = \"m\"\nallow_private_network = true\nproxy_url_env = \"PROVIDER_PROXY\"",
        );
        let config = Config::from_toml(&text).unwrap();
        assert_eq!(config.llm.proxy_url_env.as_deref(), Some("PROVIDER_PROXY"));
        // A proxy URL itself (it may carry credentials) is not accepted in the file.
        let text = base("").replace(
            "model = \"m\"\nallow_private_network = true",
            "model = \"m\"\nallow_private_network = true\nproxy_url = \"http://u:p@proxy:3128\"",
        );
        let error = Config::from_toml(&text).unwrap_err().to_string();
        assert!(!error.contains("u:p@"), "{error}");
    }

    #[test]
    fn fake_embeddings_need_explicit_flag() {
        let text = base("").replace("dev_allow_fake = true", "");
        assert!(Config::from_toml(&text).is_err());
    }

    #[test]
    fn rejects_bad_cors_origins_and_duplicate_keys() {
        for origin in ["*", "app.example.com", "https://app.example.com/"] {
            let text = base(&format!("[cors]\nallowed_origins = [\"{origin}\"]"));
            assert!(Config::from_toml(&text).is_err(), "{origin}");
        }
        let text = format!(
            "{}\n[[api_keys]]\nid = \"b\"\ntenant_id = \"tenant_b\"\nsha256 = \"{HASH}\"\n",
            base("")
        );
        assert!(Config::from_toml(&text).is_err());
    }

    #[test]
    fn debug_hides_key_hashes() {
        let config = Config::from_toml(&base("")).unwrap();
        assert!(!format!("{config:?}").contains(HASH));
    }
}
