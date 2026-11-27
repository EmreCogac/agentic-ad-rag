//! Feature-gated Qdrant collection ownership for integration tests.

use crate::{RagConfig, RagStore};
use agentic_ad_core::{Error, Result};
use std::hash::{BuildHasher, Hasher};

/// A RAG store with a fresh, owned test collection namespace.
pub struct TestRagStore {
    store: RagStore,
    prefix: String,
}

impl TestRagStore {
    /// Create a store with a random prefix absent from the current Qdrant collections.
    pub async fn new(mut config: RagConfig) -> Result<Self> {
        let probe = RagStore::new(config.clone())?;
        let existing = probe
            .client
            .list_collections()
            .await
            .map_err(|_| Error::Storage("test collection listing failed".into()))?;
        let prefix = loop {
            let random = std::collections::hash_map::RandomState::new();
            let candidate = format!("agentic_ad_test_{:016x}_", random.build_hasher().finish());
            if !existing
                .collections
                .iter()
                .any(|collection| collection.name.starts_with(&candidate))
            {
                break candidate;
            }
        };
        config.collection_prefix = prefix.clone();
        Ok(Self {
            store: RagStore::new(config)?,
            prefix,
        })
    }

    /// Access the tenant-scoped RAG store.
    pub fn store(&self) -> &RagStore {
        &self.store
    }

    /// Delete only collections created under this store's fresh test prefix.
    pub async fn cleanup(self) -> Result<()> {
        let collections = self
            .store
            .client
            .list_collections()
            .await
            .map_err(|_| Error::Storage("test collection listing failed".into()))?;
        for collection in collections.collections {
            if collection.name.starts_with(&self.prefix)
                && self.store.is_managed_collection(&collection.name)
            {
                self.store
                    .client
                    .delete_collection(collection.name)
                    .await
                    .map_err(|_| Error::Storage("test collection cleanup failed".into()))?;
            }
        }
        Ok(())
    }
}
