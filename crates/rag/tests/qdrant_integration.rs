use agentic_ad_core::{Error, TenantId, TenantScope};
use agentic_ad_embeddings::{EmbeddingProvider, FakeEmbedder};
use agentic_ad_rag::{KnowledgeKind, RagConfig, RagStore};
use qdrant_client::Qdrant;
use std::hash::{BuildHasher, Hasher};

/// The ignored tests share one local Qdrant; running them in parallel can trip
/// its client timeout, so each takes this lock for its whole duration.
static QDRANT_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct FailingEmbedder;

impl EmbeddingProvider for FailingEmbedder {
    fn id(&self) -> &str {
        "fake:test"
    }

    fn dimensions(&self) -> usize {
        8
    }

    fn embed<'life0, 'life1, 'async_trait>(
        &'life0 self,
        _texts: &'life1 [String],
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = agentic_ad_core::Result<Vec<Vec<f32>>>>
                + Send
                + 'async_trait,
        >,
    >
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async { Err(Error::Embedding("intentional test failure".into())) })
    }
}

fn random_prefix() -> String {
    let random = std::collections::hash_map::RandomState::new();
    let value = random.build_hasher().finish();
    format!("agentic_ad_test_{value:016x}_")
}

// Run with a local Qdrant gRPC service:
// docker compose up -d
// cargo test -p agentic-ad-rag --test qdrant_integration -- --ignored
#[tokio::test]
#[ignore]
async fn tenant_search_and_delete_are_isolated() -> Result<(), Box<dyn std::error::Error>> {
    let _guard = QDRANT_LOCK.lock().await;
    let base_config = RagConfig::default();
    let client = Qdrant::from_url(&base_config.qdrant_url).build()?;
    let existing: Vec<String> = client
        .list_collections()
        .await?
        .collections
        .into_iter()
        .map(|collection| collection.name)
        .collect();
    let prefix = fresh_prefix(&existing);
    let mut reserved = existing;
    reserved.push(prefix.clone());
    let other_prefix = fresh_prefix(&reserved);
    let config = RagConfig {
        collection_prefix: prefix.clone(),
        ..base_config.clone()
    };
    let other_config = RagConfig {
        collection_prefix: other_prefix.clone(),
        ..base_config
    };
    let result = exercise(config, other_config).await;

    // Only collections created by this test's two random prefixes are removed.
    let collections = client.list_collections().await?;
    for collection in collections.collections {
        if collection.name.starts_with(&prefix) || collection.name.starts_with(&other_prefix) {
            client.delete_collection(collection.name).await?;
        }
    }
    result
}

fn fresh_prefix(existing: &[String]) -> String {
    loop {
        let prefix = random_prefix();
        if !existing.iter().any(|name| name.starts_with(&prefix)) {
            return prefix;
        }
    }
}

async fn exercise(
    config: RagConfig,
    other_config: RagConfig,
) -> Result<(), Box<dyn std::error::Error>> {
    let store = RagStore::new(config)?;
    let other_store = RagStore::new(other_config)?;
    let tenant_a = TenantScope::new(TenantId::new("tenant_a")?);
    let tenant_b = TenantScope::new(TenantId::new("tenant_b")?);
    let embedder = FakeEmbedder::new(8);

    store
        .ingest(
            &tenant_a,
            "shared_doc",
            KnowledgeKind::Product,
            "şekerli ürün",
            &embedder,
        )
        .await?;
    store
        .ingest(
            &tenant_b,
            "shared_doc",
            KnowledgeKind::BrandVoice,
            "güvenilir marka",
            &embedder,
        )
        .await?;
    other_store
        .ingest(
            &tenant_a,
            "shared_doc",
            KnowledgeKind::Other,
            "separate namespace",
            &embedder,
        )
        .await?;

    let a_hits = store.search(&tenant_a, "şekerli", 10, &embedder).await?;
    let b_hits = store.search(&tenant_b, "güvenilir", 10, &embedder).await?;
    check(a_hits.len() == 1 && a_hits[0].text == "şekerli ürün")?;
    check(b_hits.len() == 1 && b_hits[0].text == "güvenilir marka")?;

    store.delete_document(&tenant_a, "shared_doc").await?;
    check(
        store
            .search(&tenant_a, "şekerli", 10, &embedder)
            .await?
            .is_empty(),
    )?;
    check(
        store
            .search(&tenant_b, "güvenilir", 10, &embedder)
            .await?
            .len()
            == 1,
    )?;
    check(
        other_store
            .search(&tenant_a, "separate", 10, &embedder)
            .await?
            .len()
            == 1,
    )?;

    store
        .ingest(
            &tenant_b,
            "shared_doc",
            KnowledgeKind::Campaign,
            "yeni kampanya",
            &embedder,
        )
        .await?;
    let b_hits = store.search(&tenant_b, "kampanya", 10, &embedder).await?;
    check(b_hits.len() == 1 && b_hits[0].text == "yeni kampanya")?;
    Ok(())
}

#[tokio::test]
#[ignore]
async fn embedding_failure_keeps_previous_document() -> Result<(), Box<dyn std::error::Error>> {
    let _guard = QDRANT_LOCK.lock().await;
    with_random_store(|store| async move {
        let tenant = TenantScope::new(TenantId::new("tenant_a")?);
        let embedder = FakeEmbedder::new(8);
        store
            .ingest(
                &tenant,
                "doc",
                KnowledgeKind::Product,
                "old version",
                &embedder,
            )
            .await?;
        check(
            store
                .ingest(
                    &tenant,
                    "doc",
                    KnowledgeKind::Product,
                    "replacement fails",
                    &FailingEmbedder,
                )
                .await
                .is_err(),
        )?;
        let hits = store.search(&tenant, "old version", 10, &embedder).await?;
        check(hits.len() == 1 && hits[0].text == "old version")
    })
    .await
}

#[tokio::test]
#[ignore]
async fn shorter_reingest_removes_stale_chunks() -> Result<(), Box<dyn std::error::Error>> {
    let _guard = QDRANT_LOCK.lock().await;
    with_random_store(|store| async move {
        let tenant_a = TenantScope::new(TenantId::new("tenant_a")?);
        let tenant_b = TenantScope::new(TenantId::new("tenant_b")?);
        let embedder = FakeEmbedder::new(8);
        let long_text = "x".repeat(1700);
        check(
            store
                .ingest(
                    &tenant_a,
                    "doc",
                    KnowledgeKind::Other,
                    &long_text,
                    &embedder,
                )
                .await?
                == 3,
        )?;
        store
            .ingest(
                &tenant_b,
                "doc",
                KnowledgeKind::Other,
                &long_text,
                &embedder,
            )
            .await?;
        store
            .ingest(&tenant_a, "doc", KnowledgeKind::Other, "short", &embedder)
            .await?;
        let short_hits = store.search(&tenant_a, "short", 10, &embedder).await?;
        check(
            short_hits.len() == 1
                && short_hits[0].doc_id == "doc"
                && short_hits[0].chunk_index == 0
                && short_hits[0].text == "short",
        )?;
        check(store.search(&tenant_b, "x", 10, &embedder).await?.len() == 3)
    })
    .await
}

#[tokio::test]
#[ignore]
async fn list_documents_is_tenant_scoped_and_metadata_only(
) -> Result<(), Box<dyn std::error::Error>> {
    let _guard = QDRANT_LOCK.lock().await;
    with_random_store(|store| async move {
        let tenant_a = TenantScope::new(TenantId::new("tenant_a")?);
        let tenant_b = TenantScope::new(TenantId::new("tenant_b")?);
        let tenant_c = TenantScope::new(TenantId::new("tenant_c")?);
        let embedder = FakeEmbedder::new(8);
        let long_text = "x".repeat(1700);
        store
            .ingest(
                &tenant_a,
                "doc-a",
                KnowledgeKind::Product,
                &long_text,
                &embedder,
            )
            .await?;
        store
            .ingest(
                &tenant_a,
                "doc-z",
                KnowledgeKind::BrandVoice,
                "short",
                &embedder,
            )
            .await?;
        store
            .ingest(
                &tenant_b,
                "doc-a",
                KnowledgeKind::Campaign,
                "B text",
                &embedder,
            )
            .await?;
        store
            .ingest(
                &tenant_b,
                "doc-b",
                KnowledgeKind::Other,
                "B only",
                &embedder,
            )
            .await?;

        let a = store.list_documents(&tenant_a).await?;
        check(!a.truncated)?;
        let a_view: Vec<(&str, KnowledgeKind, usize)> = a
            .documents
            .iter()
            .map(|d| (d.doc_id.as_str(), d.kind, d.chunks))
            .collect();
        check(
            a_view
                == [
                    ("doc-a", KnowledgeKind::Product, 3),
                    ("doc-z", KnowledgeKind::BrandVoice, 1),
                ],
        )?;
        check(a.documents[0].embedding_model_ids == ["fake:test"])?;

        // Tenant B sees only its own documents, even for the shared doc id.
        let b = store.list_documents(&tenant_b).await?;
        let b_view: Vec<(&str, KnowledgeKind, usize)> = b
            .documents
            .iter()
            .map(|d| (d.doc_id.as_str(), d.kind, d.chunks))
            .collect();
        check(
            b_view
                == [
                    ("doc-a", KnowledgeKind::Campaign, 1),
                    ("doc-b", KnowledgeKind::Other, 1),
                ],
        )?;
        check(store.list_documents(&tenant_c).await?.documents.is_empty())?;

        // Deleting A's document changes only A's listing.
        store.delete_document(&tenant_a, "doc-a").await?;
        let a = store.list_documents(&tenant_a).await?;
        check(a.documents.len() == 1 && a.documents[0].doc_id == "doc-z")?;
        check(store.list_documents(&tenant_b).await? == b)
    })
    .await
}

async fn with_random_store<F, Fut>(run: F) -> Result<(), Box<dyn std::error::Error>>
where
    F: FnOnce(RagStore) -> Fut,
    Fut: std::future::Future<Output = Result<(), Box<dyn std::error::Error>>>,
{
    let base_config = RagConfig::default();
    let client = Qdrant::from_url(&base_config.qdrant_url).build()?;
    let existing: Vec<String> = client
        .list_collections()
        .await?
        .collections
        .into_iter()
        .map(|collection| collection.name)
        .collect();
    let prefix = fresh_prefix(&existing);
    let store = RagStore::new(RagConfig {
        collection_prefix: prefix.clone(),
        ..base_config
    })?;
    let result = run(store).await;
    let collections = client.list_collections().await?;
    for collection in collections.collections {
        if collection.name.starts_with(&prefix) {
            client.delete_collection(collection.name).await?;
        }
    }
    result
}

fn check(condition: bool) -> Result<(), Box<dyn std::error::Error>> {
    if condition {
        Ok(())
    } else {
        Err("tenant isolation or replacement check failed".into())
    }
}
