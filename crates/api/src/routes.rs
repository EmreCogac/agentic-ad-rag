//! Router, middleware and handlers.

use crate::{
    error::ApiError,
    extract::{ApiJson, Caller},
    state::AppState,
};
use agentic_ad_agents::{
    Agent, BrandProfile, BrandProfileAgent, BrandProfileConfig, BrandProfileInput,
};
use agentic_ad_rag::KnowledgeKind;
use axum::{
    body::Body,
    extract::{DefaultBodyLimit, MatchedPath, Path, Request, State},
    http::{header, HeaderValue, Method, StatusCode},
    middleware::{self, Next},
    response::Response,
    routing::{any, delete, get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{path::Path as FsPath, sync::Arc, time::Duration};
use tower_http::{
    cors::{AllowOrigin, CorsLayer},
    services::ServeDir,
    set_header::SetResponseHeaderLayer,
    trace::{DefaultOnResponse, TraceLayer},
};
use tracing::Level;
use uuid::Uuid;

const MAX_DOC_ID_BYTES: usize = 128;
const MAX_FOCUS_CHARS: usize = 500;

/// Content Security Policy for the bundled UI: only same-origin scripts,
/// styles and API calls; no inline code, plugins, framing or `<base>`.
const UI_CONTENT_SECURITY_POLICY: &str =
    "default-src 'self'; script-src 'self'; style-src 'self'; \
img-src 'self' data:; connect-src 'self'; object-src 'none'; base-uri 'none'; \
frame-ancestors 'none'; form-action 'self'";

/// Build the HTTP application.
///
/// Layer order, outermost first: request tracing, CORS (only if origins are
/// configured), concurrency and timeout guard, then body limit and routing.
///
/// Every `/v1/*` path is an explicit route or hits the `/v1/{*rest}` JSON 404,
/// so the optional static UI (the router fallback) can never answer an API
/// path, and API handlers authenticate exactly as without a UI. The UI has no
/// client-side routes, so there is no "serve index.html for unknown paths".
pub fn build_router(state: Arc<AppState>) -> Router {
    let api = Router::new()
        .route("/healthz", get(healthz))
        .route("/v1/documents", get(list_documents).post(create_document))
        .route("/v1/documents/{doc_id}", delete(delete_document))
        .route("/v1/brand-profile", post(brand_profile))
        .route("/v1/settings", get(settings))
        .route("/v1", any(not_found))
        .route("/v1/", any(not_found))
        .route("/v1/{*rest}", any(not_found))
        .method_not_allowed_fallback(method_not_allowed)
        // Tenant data must not be cached by browsers or proxies.
        .layer(SetResponseHeaderLayer::if_not_present(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store"),
        ));
    let api = match &state.ui_dir {
        Some(dir) => api.fallback_service(ui_service(dir)),
        None => api.fallback(not_found),
    };
    let mut router = api
        .layer(SetResponseHeaderLayer::if_not_present(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(DefaultBodyLimit::max(state.limits.max_body_bytes))
        .layer(middleware::from_fn_with_state(state.clone(), guard));
    if !state.cors_origins.is_empty() {
        router = router.layer(
            CorsLayer::new()
                .allow_origin(AllowOrigin::list(state.cors_origins.clone()))
                .allow_methods([Method::GET, Method::POST, Method::DELETE])
                .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE])
                .max_age(Duration::from_secs(600)),
        );
    }
    router
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(|request: &Request<Body>| {
                    // Route template only: never the raw URI, query or body.
                    let route = request
                        .extensions()
                        .get::<MatchedPath>()
                        .map_or("unmatched", MatchedPath::as_str);
                    tracing::info_span!(
                        "http_request",
                        method = %request.method(),
                        route,
                        tenant_id = tracing::field::Empty,
                    )
                })
                .on_response(DefaultOnResponse::new().level(Level::INFO)),
        )
        .with_state(state)
}

/// Static files for the built UI, with browser security headers.
fn ui_service(dir: &FsPath) -> Router {
    Router::new()
        .fallback_service(ServeDir::new(dir))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(UI_CONTENT_SECURITY_POLICY),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::REFERRER_POLICY,
            HeaderValue::from_static("no-referrer"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::X_FRAME_OPTIONS,
            HeaderValue::from_static("DENY"),
        ))
}

/// Reject when too many requests are in flight and bound request time.
///
/// If the timeout fires, the handler future is dropped. Ingest is idempotent
/// per `doc_id`, so a client can safely retry.
async fn guard(State(state): State<Arc<AppState>>, request: Request, next: Next) -> Response {
    use axum::response::IntoResponse;
    let Ok(_permit) = state.in_flight.try_acquire() else {
        return ApiError::Overloaded.into_response();
    };
    match tokio::time::timeout(state.limits.request_timeout(), next.run(request)).await {
        Ok(response) => response,
        Err(_) => ApiError::Timeout.into_response(),
    }
}

async fn healthz() -> Json<Value> {
    Json(json!({"status": "ok"}))
}

async fn not_found() -> ApiError {
    ApiError::NotFound("route not found")
}

async fn method_not_allowed() -> ApiError {
    ApiError::MethodNotAllowed
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum DocumentKind {
    Product,
    BrandVoice,
    Campaign,
    Other,
}

impl From<DocumentKind> for KnowledgeKind {
    fn from(kind: DocumentKind) -> Self {
        match kind {
            DocumentKind::Product => Self::Product,
            DocumentKind::BrandVoice => Self::BrandVoice,
            DocumentKind::Campaign => Self::Campaign,
            DocumentKind::Other => Self::Other,
        }
    }
}

/// The tenant is deliberately not a field: it comes from authentication only.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateDocument {
    doc_id: Option<String>,
    kind: DocumentKind,
    text: String,
}

fn valid_doc_id(doc_id: &str) -> bool {
    !doc_id.is_empty()
        && doc_id.len() <= MAX_DOC_ID_BYTES
        && doc_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

async fn create_document(
    caller: Caller,
    State(state): State<Arc<AppState>>,
    ApiJson(body): ApiJson<CreateDocument>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let doc_id = match body.doc_id {
        Some(doc_id) if valid_doc_id(&doc_id) => doc_id,
        Some(_) => {
            return Err(ApiError::BadRequest(
                "doc_id must be 1-128 characters of A-Z a-z 0-9 _ -",
            ))
        }
        None => Uuid::new_v4().to_string(),
    };
    if body.text.trim().is_empty() {
        return Err(ApiError::BadRequest("text must not be empty"));
    }
    if body.text.len() > state.limits.max_document_bytes {
        return Err(ApiError::PayloadTooLarge);
    }
    let chunks = state
        .store
        .ingest(
            &caller.scope,
            &doc_id,
            body.kind.into(),
            &body.text,
            &*state.embedder,
        )
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"doc_id": doc_id, "chunks": chunks})),
    ))
}

/// Metadata only: never document text.
async fn list_documents(
    caller: Caller,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Value>, ApiError> {
    let list = state.store.list_documents(&caller.scope).await?;
    let documents: Vec<Value> = list
        .documents
        .iter()
        .map(|document| {
            json!({
                "doc_id": document.doc_id,
                "kind": document.kind.as_str(),
                "chunks": document.chunks,
                "embedding_model_ids": document.embedding_model_ids,
            })
        })
        .collect();
    Ok(Json(
        json!({"documents": documents, "truncated": list.truncated}),
    ))
}

/// Non-secret provider names and limits. No URLs, keys or env var names.
async fn settings(_caller: Caller, State(state): State<Arc<AppState>>) -> Json<Value> {
    Json(json!({
        "embedding": {
            "id": state.embedder.id(),
            "dimensions": state.embedder.dimensions(),
        },
        "llm": {"id": state.llm.id()},
        "limits": {
            "max_document_bytes": state.limits.max_document_bytes,
            "max_body_bytes": state.limits.max_body_bytes,
        },
    }))
}

async fn delete_document(
    caller: Caller,
    State(state): State<Arc<AppState>>,
    Path(doc_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    if !valid_doc_id(&doc_id) {
        return Err(ApiError::BadRequest(
            "doc_id must be 1-128 characters of A-Z a-z 0-9 _ -",
        ));
    }
    // Deleting a document that does not exist (or belongs to another tenant)
    // is indistinguishable from success, so existence is never revealed.
    state.store.delete_document(&caller.scope, &doc_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BrandProfileRequest {
    focus: Option<String>,
}

async fn brand_profile(
    caller: Caller,
    State(state): State<Arc<AppState>>,
    ApiJson(body): ApiJson<BrandProfileRequest>,
) -> Result<Json<BrandProfile>, ApiError> {
    if body
        .focus
        .as_ref()
        .is_some_and(|focus| focus.chars().count() > MAX_FOCUS_CHARS)
    {
        return Err(ApiError::BadRequest("focus is too long"));
    }
    // This endpoint spends LLM money, so it has its own stricter bucket.
    state
        .brand_profile_limiter
        .check(&caller.rate_key)
        .map_err(ApiError::RateLimited)?;
    let agent = BrandProfileAgent::new(
        &*state.retriever,
        &*state.embedder,
        &*state.llm,
        BrandProfileConfig::default(),
    )?;
    let profile = agent
        .run(&caller.scope, BrandProfileInput { focus: body.focus })
        .await?;
    Ok(Json(profile))
}
