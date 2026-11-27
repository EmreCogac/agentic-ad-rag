//! Embedding providers. Users pick an API or a local model in the UI; both
//! implement [`EmbeddingProvider`].

mod openai;

pub use agentic_ad_net::NetworkAccess;
pub use openai::{OpenAiCompatibleEmbedder, OpenAiCompatibleEmbedderConfig};

use agentic_ad_core::Result;
use async_trait::async_trait;

#[async_trait]
pub trait EmbeddingProvider: Send + Sync {
    /// Stable id such as `api:openai:text-embedding-3-small` or
    /// `local:fastembed:multilingual-e5-small`. Stored with every document.
    fn id(&self) -> &str;

    /// Vector size. Fixed per Qdrant collection.
    fn dimensions(&self) -> usize;

    /// Embed a batch of texts. Output order matches input order.
    async fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>>;
}

/// Deterministic provider for tests. Not semantically meaningful.
pub struct FakeEmbedder {
    dims: usize,
}

impl FakeEmbedder {
    pub fn new(dims: usize) -> Self {
        Self { dims }
    }
}

#[async_trait]
impl EmbeddingProvider for FakeEmbedder {
    fn id(&self) -> &str {
        "fake:test"
    }

    fn dimensions(&self) -> usize {
        self.dims
    }

    async fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        Ok(texts
            .iter()
            .map(|t| {
                let mut v = vec![0.0f32; self.dims];
                for (i, b) in t.bytes().enumerate() {
                    v[i % self.dims] += b as f32;
                }
                v
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn fake_embedder_shape_and_determinism() {
        let e = FakeEmbedder::new(8);
        let a = e.embed(&["merhaba".into(), "hello".into()]).await.unwrap();
        let b = e.embed(&["merhaba".into(), "hello".into()]).await.unwrap();
        assert_eq!(a.len(), 2);
        assert_eq!(a[0].len(), e.dimensions());
        assert_eq!(a, b);
    }
}
