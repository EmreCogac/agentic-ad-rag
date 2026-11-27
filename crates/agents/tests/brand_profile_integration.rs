use agentic_ad_agents::{Agent, BrandProfileAgent, BrandProfileConfig, BrandProfileInput};
use agentic_ad_core::{Error, TenantId, TenantScope};
use agentic_ad_embeddings::FakeEmbedder;
use agentic_ad_llm::{FakeLlm, LlmResponse};
use agentic_ad_rag::{test_support::TestRagStore, KnowledgeKind, RagConfig, RagStore};

// Run with local Qdrant: docker compose up -d
// cargo test -p agentic-ad-agents --test brand_profile_integration -- --ignored
#[tokio::test]
#[ignore]
async fn brand_profile_uses_real_tenant_scoped_qdrant() -> Result<(), Box<dyn std::error::Error>> {
    let test_store = TestRagStore::new(RagConfig::default()).await?;
    let result = exercise(test_store.store()).await;
    test_store.cleanup().await?;
    result?;
    Ok(())
}

async fn exercise(store: &RagStore) -> agentic_ad_core::Result<()> {
    let tenant_a = TenantScope::new(TenantId::new("tenant_a")?);
    let tenant_b = TenantScope::new(TenantId::new("tenant_b")?);
    let embedder = FakeEmbedder::new(8);
    store
        .ingest(
            &tenant_a,
            "brand-a",
            KnowledgeKind::BrandVoice,
            "Warm and direct tea brand for Turkish and English shoppers",
            &embedder,
        )
        .await?;
    store
        .ingest(
            &tenant_b,
            "brand-b",
            KnowledgeKind::BrandVoice,
            "A confidential unrelated brand",
            &embedder,
        )
        .await?;
    let llm = FakeLlm::new(vec![Ok(LlmResponse {
        content: serde_json::json!({
            "voice": "warm and direct",
            "audience": "tea shoppers",
            "key_products": ["tea"],
            "do_not_say": [],
            "tone_words": ["warm"],
            "sources": ["brand-a", "brand-b", "invented"]
        })
        .to_string(),
        usage: None,
    })]);
    let agent = BrandProfileAgent::new(store, &embedder, &llm, BrandProfileConfig::default())?;
    let profile = agent.run(&tenant_a, BrandProfileInput::default()).await?;
    if profile.sources != ["brand-a"] {
        return Err(Error::Llm(
            "brand profile sources crossed tenant boundary".into(),
        ));
    }
    let requests = llm.requests()?;
    if requests.len() != 1
        || !requests[0].user_content.contains("brand-a")
        || requests[0].user_content.contains("brand-b")
    {
        return Err(Error::Llm(
            "brand profile prompt crossed tenant boundary".into(),
        ));
    }
    Ok(())
}
