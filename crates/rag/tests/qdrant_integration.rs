use agentic_ad_core::{TenantId, TenantScope};
use agentic_ad_embeddings::FakeEmbedder;
use agentic_ad_rag::{KnowledgeKind, RagConfig, RagStore};
use qdrant_client::Qdrant;
use std::hash::{BuildHasher, Hasher};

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

fn check(condition: bool) -> Result<(), Box<dyn std::error::Error>> {
    if condition {
        Ok(())
    } else {
        Err("tenant isolation or replacement check failed".into())
    }
}
