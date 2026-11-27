//! Tenant isolation through the HTTP API against a real local Qdrant.
//!
//! Run with local Qdrant: `docker compose up -d`, then
//! `cargo test -p agentic-ad-api --test qdrant_integration -- --ignored`.
//! Uses a throwaway collection prefix and removes it afterwards.

mod common;

use agentic_ad_agents::KnowledgeRetriever;
use agentic_ad_api::KnowledgeStore;
use agentic_ad_core::{Result, TenantId, TenantScope};
use agentic_ad_embeddings::{EmbeddingProvider, FakeEmbedder};
use agentic_ad_rag::{test_support::TestRagStore, DocumentList, Hit, KnowledgeKind, RagConfig};
use async_trait::async_trait;
use axum::http::{Method, StatusCode};
use common::*;
use serde_json::json;
use std::sync::Arc;

fn listed_ids(reply: &Reply) -> Vec<String> {
    reply.body["documents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["doc_id"].as_str().unwrap().to_owned())
        .collect()
}

/// Lets the router own a store that the test must later clean up.
struct QdrantStore(Arc<TestRagStore>);

#[async_trait]
impl KnowledgeStore for QdrantStore {
    async fn ingest(
        &self,
        scope: &TenantScope,
        doc_id: &str,
        kind: KnowledgeKind,
        text: &str,
        embedder: &dyn EmbeddingProvider,
    ) -> Result<usize> {
        self.0
            .store()
            .ingest(scope, doc_id, kind, text, embedder)
            .await
    }

    async fn delete_document(&self, scope: &TenantScope, doc_id: &str) -> Result<()> {
        self.0.store().delete_document(scope, doc_id).await
    }

    async fn list_documents(&self, scope: &TenantScope) -> Result<DocumentList> {
        self.0.store().list_documents(scope).await
    }
}

#[async_trait]
impl KnowledgeRetriever for QdrantStore {
    async fn search(
        &self,
        scope: &TenantScope,
        query: &str,
        top_k: usize,
        embedder: &dyn EmbeddingProvider,
    ) -> Result<Vec<Hit>> {
        self.0.store().search(scope, query, top_k, embedder).await
    }
}

#[tokio::test]
#[ignore]
async fn tenant_a_key_cannot_read_or_delete_tenant_b_documents(
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let test_store = Arc::new(TestRagStore::new(RagConfig::default()).await?);
    let result = exercise(test_store.clone()).await;
    // The router (and its clone of the Arc) is dropped inside `exercise`.
    if let Ok(owned) = Arc::try_unwrap(test_store) {
        owned.cleanup().await?;
    }
    result
}

async fn exercise(
    test_store: Arc<TestRagStore>,
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    // The model "cites" both ids every time; the agent must drop the other
    // tenant's id. The last profile call (A after deleting) never reaches it.
    let responses = vec![profile(&["a-doc", "b-doc"]), profile(&["a-doc", "b-doc"])];
    let harness = app(
        Arc::new(QdrantStore(test_store.clone())),
        responses,
        Options::default(),
    );
    let router = &harness.router;
    let embedder = FakeEmbedder::new(8);

    // A uploads; the knowledge is real and stored under tenant_a.
    let reply = send(
        router,
        Method::POST,
        "/v1/documents",
        Some(KEY_A),
        Some(json!({"doc_id": "a-doc", "kind": "brand_voice", "text": "SECRET-A tea brand voice"})),
    )
    .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.body);
    let reply = send(
        router,
        Method::POST,
        "/v1/documents",
        Some(KEY_B),
        Some(json!({"doc_id": "b-doc", "kind": "brand_voice", "text": "SECRET-B coffee brand voice"})),
    )
    .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.body);

    // Each tenant lists only its own documents, as metadata without text.
    let list_a = send(router, Method::GET, "/v1/documents", Some(KEY_A), None).await;
    assert_eq!(list_a.status, StatusCode::OK, "{:?}", list_a.body);
    assert_eq!(listed_ids(&list_a), ["a-doc"]);
    assert_eq!(list_a.body["documents"][0]["kind"], "brand_voice");
    assert!(list_a.body["documents"][0]["chunks"].as_u64().unwrap() >= 1);
    let list_b = send(router, Method::GET, "/v1/documents", Some(KEY_B), None).await;
    assert_eq!(listed_ids(&list_b), ["b-doc"]);
    for body in [list_a.body.to_string(), list_b.body.to_string()] {
        assert!(!body.contains("SECRET-"), "listing exposed document text");
    }
    // Query-string tenant hints are ignored.
    let spoof = send(
        router,
        Method::GET,
        "/v1/documents?tenant_id=tenant_a",
        Some(KEY_B),
        None,
    )
    .await;
    assert_eq!(listed_ids(&spoof), ["b-doc"]);

    // B's profile sees only B's knowledge; the model never receives A's text
    // and A's document id is dropped from sources.
    let reply = brand_profile(router, KEY_B).await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.body);
    assert_eq!(reply.body["sources"], json!(["b-doc"]));
    let prompt = harness.llm.requests()?[0].user_content.clone();
    assert!(prompt.contains("SECRET-B") && !prompt.contains("SECRET-A"));

    // B tries to delete A's document through the API: success is reported
    // (existence is not revealed) but A's data must remain.
    let reply = send(
        router,
        Method::DELETE,
        "/v1/documents/a-doc",
        Some(KEY_B),
        None,
    )
    .await;
    assert_eq!(reply.status, StatusCode::NO_CONTENT);
    let scope_a = TenantScope::new(TenantId::new("tenant_a")?);
    let hits = test_store
        .store()
        .search(&scope_a, "tea brand", 10, &embedder)
        .await?;
    assert!(
        hits.iter().any(|hit| hit.doc_id == "a-doc"),
        "A's doc was deleted by B"
    );
    let reply = brand_profile(router, KEY_A).await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.body);
    assert_eq!(reply.body["sources"], json!(["a-doc"]));
    let list_a = send(router, Method::GET, "/v1/documents", Some(KEY_A), None).await;
    assert_eq!(
        listed_ids(&list_a),
        ["a-doc"],
        "B's delete changed A's listing"
    );

    // A deletes its own document; B's is untouched.
    let reply = send(
        router,
        Method::DELETE,
        "/v1/documents/a-doc",
        Some(KEY_A),
        None,
    )
    .await;
    assert_eq!(reply.status, StatusCode::NO_CONTENT);
    let hits = test_store
        .store()
        .search(&scope_a, "tea brand", 10, &embedder)
        .await?;
    assert!(hits.is_empty(), "A's own delete did not work");
    let scope_b = TenantScope::new(TenantId::new("tenant_b")?);
    let hits = test_store
        .store()
        .search(&scope_b, "coffee brand", 10, &embedder)
        .await?;
    assert!(
        hits.iter().any(|hit| hit.doc_id == "b-doc"),
        "B's doc was lost"
    );
    let reply = brand_profile(router, KEY_A).await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND, "{:?}", reply.body);
    let list_a = send(router, Method::GET, "/v1/documents", Some(KEY_A), None).await;
    assert!(listed_ids(&list_a).is_empty());
    let list_b = send(router, Method::GET, "/v1/documents", Some(KEY_B), None).await;
    assert_eq!(listed_ids(&list_b), ["b-doc"]);
    Ok(())
}
