//! Embeddings from an OpenAI-compatible `/embeddings` endpoint.

use crate::EmbeddingProvider;
use agentic_ad_core::{Error, Result};
use agentic_ad_net::{Endpoint, NetError, NetworkAccess};
use async_trait::async_trait;
use secrecy::{ExposeSecret, SecretString};
use serde_json::{json, Value};
use std::{fmt, time::Duration};

/// Embedding responses can be large (batch x dimensions floats as text).
const MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;

/// Server-owned settings for an OpenAI-compatible embeddings endpoint.
pub struct OpenAiCompatibleEmbedderConfig {
    /// Base URL ending at the API root, such as `https://api.example/v1`.
    pub base_url: String,
    /// Secret bearer token. Never place it in a URL.
    pub api_key: SecretString,
    /// Model name sent to the endpoint.
    pub model: String,
    /// Vector size the model returns. Fixed per Qdrant collection.
    pub dimensions: usize,
    /// Whole-request timeout.
    pub timeout: Duration,
    /// Permit private endpoints only when explicitly configured.
    pub network_access: NetworkAccess,
    /// Optional `http`/`https` proxy URL (a secret: it may hold credentials).
    /// `None` means a direct connection. The target is still SSRF-checked.
    pub proxy_url: Option<SecretString>,
}

impl fmt::Debug for OpenAiCompatibleEmbedderConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OpenAiCompatibleEmbedderConfig")
            .field("base_url", &"[REDACTED]")
            .field("api_key", &"[REDACTED]")
            .field("model", &self.model)
            .field("dimensions", &self.dimensions)
            .field("timeout", &self.timeout)
            .field("network_access", &self.network_access)
            .field("proxy_url", &self.proxy_url.as_ref().map(|_| "[REDACTED]"))
            .finish()
    }
}

/// Embedding provider backed by an OpenAI-compatible HTTP API.
pub struct OpenAiCompatibleEmbedder {
    endpoint: Endpoint,
    api_key: SecretString,
    model: String,
    dimensions: usize,
    id: String,
}

impl fmt::Debug for OpenAiCompatibleEmbedder {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OpenAiCompatibleEmbedder")
            .field("id", &self.id)
            .field("dimensions", &self.dimensions)
            .field("api_key", &"[REDACTED]")
            .finish_non_exhaustive()
    }
}

impl OpenAiCompatibleEmbedder {
    /// Construct from trusted server or administrator settings.
    pub async fn new(config: OpenAiCompatibleEmbedderConfig) -> Result<Self> {
        if config.model.trim().is_empty()
            || config.api_key.expose_secret().is_empty()
            || config.dimensions == 0
        {
            return Err(Error::Embedding(
                "embedding model, API key and dimensions must not be empty".into(),
            ));
        }
        let endpoint = match config.proxy_url.as_ref() {
            Some(proxy_url) => {
                Endpoint::new_via_proxy(
                    &config.base_url,
                    "embeddings",
                    config.network_access,
                    config.timeout,
                    proxy_url,
                )
                .await
            }
            None => {
                Endpoint::new(
                    &config.base_url,
                    "embeddings",
                    config.network_access,
                    config.timeout,
                )
                .await
            }
        }
        .map_err(net_error)?
        .with_max_response_bytes(MAX_RESPONSE_BYTES);
        Ok(Self {
            id: format!("api:openai-compatible:{}", config.model),
            model: config.model,
            dimensions: config.dimensions,
            api_key: config.api_key,
            endpoint,
        })
    }

    fn parse(&self, response: &Value, expected: usize) -> Result<Vec<Vec<f32>>> {
        let invalid = || Error::Embedding("provider returned invalid embeddings".into());
        let data = response
            .get("data")
            .and_then(Value::as_array)
            .ok_or_else(invalid)?;
        if data.len() != expected {
            return Err(invalid());
        }
        let mut slots: Vec<Option<Vec<f32>>> = vec![None; expected];
        for item in data {
            let index = item
                .get("index")
                .and_then(Value::as_u64)
                .and_then(|index| usize::try_from(index).ok())
                .ok_or_else(invalid)?;
            let values = item
                .get("embedding")
                .and_then(Value::as_array)
                .ok_or_else(invalid)?;
            if values.len() != self.dimensions {
                return Err(invalid());
            }
            let vector = values
                .iter()
                .map(|value| {
                    value
                        .as_f64()
                        .filter(|number| number.is_finite())
                        .map(|number| number as f32)
                })
                .collect::<Option<Vec<f32>>>()
                .ok_or_else(invalid)?;
            let slot = slots.get_mut(index).ok_or_else(invalid)?;
            if slot.replace(vector).is_some() {
                return Err(invalid());
            }
        }
        slots
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .ok_or_else(invalid)
    }
}

fn net_error(error: NetError) -> Error {
    // `NetError` messages never include provider bodies, URLs or credentials.
    Error::Embedding(error.to_string())
}

#[async_trait]
impl EmbeddingProvider for OpenAiCompatibleEmbedder {
    fn id(&self) -> &str {
        &self.id
    }

    fn dimensions(&self) -> usize {
        self.dimensions
    }

    async fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let body = json!({
            "model": self.model,
            "input": texts,
            "encoding_format": "float"
        });
        let response = self
            .endpoint
            .post_json(&body, Some(&self.api_key))
            .await
            .map_err(net_error)?;
        self.parse(&response, texts.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    async fn serve_once(body: String) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buffer = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                let read = socket.read(&mut chunk).await.unwrap();
                buffer.extend_from_slice(&chunk[..read]);
                let text = String::from_utf8_lossy(&buffer).to_string();
                if let Some(end) = text.find("\r\n\r\n") {
                    let length = text[..end]
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .and_then(|value| value.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if buffer.len() >= end + 4 + length {
                        break;
                    }
                }
                if read == 0 {
                    break;
                }
            }
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            socket.write_all(response.as_bytes()).await.unwrap();
        });
        port
    }

    async fn embedder(port: u16, dimensions: usize) -> OpenAiCompatibleEmbedder {
        OpenAiCompatibleEmbedder::new(OpenAiCompatibleEmbedderConfig {
            base_url: format!("http://127.0.0.1:{port}/v1"),
            api_key: SecretString::from("test-key".to_owned()),
            model: "m".into(),
            dimensions,
            timeout: Duration::from_secs(5),
            network_access: NetworkAccess::AllowPrivate,
            proxy_url: None,
        })
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn orders_vectors_by_index() {
        let body = json!({"data": [
            {"index": 1, "embedding": [3.0, 4.0]},
            {"index": 0, "embedding": [1.0, 2.0]}
        ]})
        .to_string();
        let port = serve_once(body).await;
        let vectors = embedder(port, 2)
            .await
            .embed(&["a".into(), "b".into()])
            .await
            .unwrap();
        assert_eq!(vectors, vec![vec![1.0, 2.0], vec![3.0, 4.0]]);
    }

    #[tokio::test]
    async fn rejects_wrong_dimensions() {
        let body = json!({"data": [{"index": 0, "embedding": [1.0, 2.0, 3.0]}]}).to_string();
        let port = serve_once(body).await;
        let result = embedder(port, 2).await.embed(&["a".into()]).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn rejects_duplicate_or_missing_indexes() {
        let body = json!({"data": [
            {"index": 0, "embedding": [1.0, 2.0]},
            {"index": 0, "embedding": [1.0, 2.0]}
        ]})
        .to_string();
        let port = serve_once(body).await;
        let result = embedder(port, 2)
            .await
            .embed(&["a".into(), "b".into()])
            .await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn rejects_non_public_url_without_opt_in() {
        let result = OpenAiCompatibleEmbedder::new(OpenAiCompatibleEmbedderConfig {
            base_url: "http://127.0.0.1:1/v1".into(),
            api_key: SecretString::from("k".to_owned()),
            model: "m".into(),
            dimensions: 2,
            timeout: Duration::from_secs(1),
            network_access: NetworkAccess::PublicOnly,
            proxy_url: None,
        })
        .await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn secrets_are_redacted_from_debug() {
        let secret = "super-secret-embedding-key";
        let config = OpenAiCompatibleEmbedderConfig {
            base_url: "https://8.8.8.8/v1".into(),
            api_key: SecretString::from(secret.to_owned()),
            model: "m".into(),
            dimensions: 2,
            timeout: Duration::from_secs(1),
            network_access: NetworkAccess::PublicOnly,
            proxy_url: None,
        };
        assert!(!format!("{config:?}").contains(secret));
        let embedder = OpenAiCompatibleEmbedder::new(config).await.unwrap();
        assert!(!format!("{embedder:?}").contains(secret));
    }
}
