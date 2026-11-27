//! Shared helpers for API tests: fake providers, an in-memory knowledge store
//! and request builders. No test here needs a network or a real API key.
#![allow(dead_code)] // each test binary uses a different subset of these helpers

use agentic_ad_agents::KnowledgeRetriever;
use agentic_ad_api::{
    auth::{hash_key, to_hex, StaticKeyAuthenticator},
    config::{Limits, RateLimits},
    AppParts, AppState, KnowledgeStore,
};
use agentic_ad_core::{Error, Result, TenantScope};
use agentic_ad_embeddings::{EmbeddingProvider, FakeEmbedder};
use agentic_ad_llm::{FakeLlm, LlmResponse};
use agentic_ad_rag::{DocumentList, DocumentSummary, Hit, KnowledgeKind};
use async_trait::async_trait;
use axum::{
    body::Body,
    http::{header, HeaderMap, Method, Request, StatusCode},
    Router,
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tower::ServiceExt;

pub const KEY_A: &str = "test-key-a";
pub const KEY_B: &str = "test-key-b";

/// In-memory stand-in for the RAG store, keyed by `(tenant, doc_id)`.
#[derive(Default)]
pub struct MemoryStore {
    docs: Mutex<BTreeMap<(String, String), (KnowledgeKind, String)>>,
    pub fail: Mutex<bool>,
}

impl MemoryStore {
    pub fn text(&self, tenant: &str, doc_id: &str) -> Option<String> {
        self.docs
            .lock()
            .unwrap()
            .get(&(tenant.to_owned(), doc_id.to_owned()))
            .map(|(_, text)| text.clone())
    }

    pub fn count(&self, tenant: &str) -> usize {
        self.docs
            .lock()
            .unwrap()
            .keys()
            .filter(|(t, _)| t == tenant)
            .count()
    }

    fn check_fail(&self) -> Result<()> {
        if *self.fail.lock().unwrap() {
            Err(Error::Storage("qdrant at 10.0.0.1:6334 is down".into()))
        } else {
            Ok(())
        }
    }
}

#[async_trait]
impl KnowledgeStore for MemoryStore {
    async fn ingest(
        &self,
        scope: &TenantScope,
        doc_id: &str,
        kind: KnowledgeKind,
        text: &str,
        embedder: &dyn EmbeddingProvider,
    ) -> Result<usize> {
        // Like the real store, embed first so provider failures and latency
        // reach the handler.
        embedder.embed(&[text.to_owned()]).await?;
        self.check_fail()?;
        self.docs.lock().unwrap().insert(
            (scope.tenant().as_str().to_owned(), doc_id.to_owned()),
            (kind, text.to_owned()),
        );
        Ok(1)
    }

    async fn delete_document(&self, scope: &TenantScope, doc_id: &str) -> Result<()> {
        self.check_fail()?;
        self.docs
            .lock()
            .unwrap()
            .remove(&(scope.tenant().as_str().to_owned(), doc_id.to_owned()));
        Ok(())
    }

    async fn list_documents(&self, scope: &TenantScope) -> Result<DocumentList> {
        self.check_fail()?;
        let documents = self
            .docs
            .lock()
            .unwrap()
            .iter()
            .filter(|((tenant, _), _)| tenant == scope.tenant().as_str())
            .map(|((_, doc_id), (kind, _))| DocumentSummary {
                doc_id: doc_id.clone(),
                kind: *kind,
                chunks: 1,
                embedding_model_ids: vec!["fake:test".into()],
            })
            .collect();
        Ok(DocumentList {
            documents,
            truncated: false,
        })
    }
}

#[async_trait]
impl KnowledgeRetriever for MemoryStore {
    async fn search(
        &self,
        scope: &TenantScope,
        _query: &str,
        _top_k: usize,
        _embedder: &dyn EmbeddingProvider,
    ) -> Result<Vec<Hit>> {
        self.check_fail()?;
        Ok(self
            .docs
            .lock()
            .unwrap()
            .iter()
            .filter(|((tenant, _), _)| tenant == scope.tenant().as_str())
            .map(|((_, doc_id), (_, text))| Hit {
                doc_id: doc_id.clone(),
                chunk_index: 0,
                text: text.clone(),
                embedding_model_id: "fake:test".into(),
                kind: KnowledgeKind::Other,
                score: 1.0,
            })
            .collect())
    }
}

/// Embedder that always fails with a message that must never reach clients.
pub struct FailingEmbedder;

#[async_trait]
impl EmbeddingProvider for FailingEmbedder {
    fn id(&self) -> &str {
        "fake:failing"
    }
    fn dimensions(&self) -> usize {
        8
    }
    async fn embed(&self, _texts: &[String]) -> Result<Vec<Vec<f32>>> {
        Err(Error::Embedding(
            "provider returned HTTP 401 for key sk-leaked at http://internal-host".into(),
        ))
    }
}

/// Embedder that is slow, used to exercise the timeout and concurrency guard.
pub struct SlowEmbedder(pub Duration);

#[async_trait]
impl EmbeddingProvider for SlowEmbedder {
    fn id(&self) -> &str {
        "fake:slow"
    }
    fn dimensions(&self) -> usize {
        8
    }
    async fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        tokio::time::sleep(self.0).await;
        FakeEmbedder::new(8).embed(texts).await
    }
}

/// Knobs for building a test application.
pub struct Options {
    pub limits: Limits,
    pub rate_limits: RateLimits,
    pub cors: Vec<String>,
    pub embedder: Arc<dyn EmbeddingProvider>,
    pub ui_dir: Option<std::path::PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        let mut rate_limits = RateLimits::default();
        // Generous by default so unrelated tests never trip a limit.
        for quota in [
            &mut rate_limits.general,
            &mut rate_limits.brand_profile,
            &mut rate_limits.auth_failures,
        ] {
            quota.burst = 1000;
            quota.per_minute = 60_000;
        }
        Self {
            limits: Limits::default(),
            rate_limits,
            cors: Vec::new(),
            embedder: Arc::new(FakeEmbedder::new(8)),
            ui_dir: None,
        }
    }
}

pub struct Harness {
    pub router: Router,
    pub llm: Arc<FakeLlm>,
}

pub fn app<S>(store: Arc<S>, llm_responses: Vec<Result<LlmResponse>>, options: Options) -> Harness
where
    S: KnowledgeStore + KnowledgeRetriever + 'static,
{
    let hash_a = to_hex(&hash_key(KEY_A));
    let hash_b = to_hex(&hash_key(KEY_B));
    let authenticator = StaticKeyAuthenticator::new([
        ("key-a", hash_a.as_str(), "tenant_a"),
        ("key-b", hash_b.as_str(), "tenant_b"),
    ])
    .unwrap();
    let llm = Arc::new(FakeLlm::new(llm_responses));
    let state = AppState::new(AppParts {
        authenticator: Arc::new(authenticator),
        store: store.clone(),
        retriever: store,
        embedder: options.embedder,
        llm: llm.clone(),
        limits: options.limits,
        rate_limits: options.rate_limits,
        cors_allowed_origins: options.cors,
        ui_dir: options.ui_dir,
    })
    .unwrap();
    Harness {
        router: agentic_ad_api::build_router(state),
        llm,
    }
}

pub fn memory_app(llm_responses: Vec<Result<LlmResponse>>) -> (Harness, Arc<MemoryStore>) {
    memory_app_with(llm_responses, Options::default())
}

pub fn memory_app_with(
    llm_responses: Vec<Result<LlmResponse>>,
    options: Options,
) -> (Harness, Arc<MemoryStore>) {
    let store = Arc::new(MemoryStore::default());
    (app(store.clone(), llm_responses, options), store)
}

pub fn profile(sources: &[&str]) -> Result<LlmResponse> {
    Ok(LlmResponse {
        content: json!({
            "voice": "warm and direct",
            "audience": "tea shoppers",
            "key_products": ["tea"],
            "do_not_say": [],
            "tone_words": ["warm"],
            "sources": sources
        })
        .to_string(),
        usage: None,
    })
}

pub struct Reply {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Value,
}

/// Send a raw request through the router.
pub async fn send_raw(
    router: &Router,
    method: Method,
    uri: &str,
    key: Option<&str>,
    content_type: Option<&str>,
    body: Vec<u8>,
) -> Reply {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(key) = key {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {key}"));
    }
    if let Some(content_type) = content_type {
        builder = builder.header(header::CONTENT_TYPE, content_type);
    }
    let response = router
        .clone()
        .oneshot(builder.body(Body::from(body)).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()))
    };
    Reply {
        status,
        headers,
        body,
    }
}

/// Send a JSON request (or no body when `body` is `None`).
pub async fn send(
    router: &Router,
    method: Method,
    uri: &str,
    key: Option<&str>,
    body: Option<Value>,
) -> Reply {
    match body {
        Some(body) => {
            send_raw(
                router,
                method,
                uri,
                key,
                Some("application/json"),
                body.to_string().into_bytes(),
            )
            .await
        }
        None => send_raw(router, method, uri, key, None, Vec::new()).await,
    }
}

pub async fn upload(router: &Router, key: &str, doc_id: &str, text: &str) -> Reply {
    send(
        router,
        Method::POST,
        "/v1/documents",
        Some(key),
        Some(json!({"doc_id": doc_id, "kind": "brand_voice", "text": text})),
    )
    .await
}

pub async fn brand_profile(router: &Router, key: &str) -> Reply {
    send(
        router,
        Method::POST,
        "/v1/brand-profile",
        Some(key),
        Some(json!({})),
    )
    .await
}

pub fn error_code(reply: &Reply) -> &str {
    reply.body["error"]["code"].as_str().unwrap_or("")
}
