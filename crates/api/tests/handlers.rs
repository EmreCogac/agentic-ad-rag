//! Handler tests with fake providers and an in-memory store.

mod common;

use agentic_ad_api::config::Quota;
use agentic_ad_core::Error;
use axum::{
    body::Body,
    http::{header, Method, Request, StatusCode},
};
use common::*;
use serde_json::json;
use std::{sync::Arc, time::Duration};
use tower::ServiceExt;

fn assert_error_shape(reply: &Reply, status: StatusCode, code: &str) {
    assert_eq!(reply.status, status, "{:?}", reply.body);
    assert_eq!(error_code(reply), code, "{:?}", reply.body);
    assert!(reply.body["error"]["message"].is_string());
    assert_eq!(reply.body.as_object().unwrap().len(), 1);
}

#[tokio::test]
async fn healthz_needs_no_auth() {
    let (h, _) = memory_app(vec![]);
    let reply = send(&h.router, Method::GET, "/healthz", None, None).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.body, json!({"status": "ok"}));
}

#[tokio::test]
async fn unauthorized_responses_are_identical() {
    let (h, store) = memory_app(vec![]);
    let body = json!({"kind": "other", "text": "hello"});
    let mut replies = Vec::new();
    for key in [None, Some("wrong-key"), Some("")] {
        replies.push(
            send(
                &h.router,
                Method::POST,
                "/v1/documents",
                key,
                Some(body.clone()),
            )
            .await,
        );
    }
    // Malformed scheme.
    let request = Request::builder()
        .method(Method::POST)
        .uri("/v1/documents")
        .header(header::AUTHORIZATION, format!("Basic {KEY_A}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = h.router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    for reply in &replies {
        assert_error_shape(reply, StatusCode::UNAUTHORIZED, "unauthorized");
        assert_eq!(reply.body, replies[0].body);
        assert_eq!(reply.headers[header::WWW_AUTHENTICATE], "Bearer");
    }
    assert_eq!(store.count("tenant_a") + store.count("tenant_b"), 0);
}

#[tokio::test]
async fn upload_generates_uuid_and_stores_under_callers_tenant() {
    let (h, store) = memory_app(vec![]);
    let reply = send(
        &h.router,
        Method::POST,
        "/v1/documents",
        Some(KEY_A),
        Some(json!({"kind": "product", "text": "Turkish tea, loose leaf"})),
    )
    .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.body);
    let doc_id = reply.body["doc_id"].as_str().unwrap();
    assert!(uuid::Uuid::parse_str(doc_id).is_ok());
    assert_eq!(reply.body["chunks"], 1);
    assert_eq!(
        store.text("tenant_a", doc_id).as_deref(),
        Some("Turkish tea, loose leaf")
    );
    assert_eq!(store.count("tenant_b"), 0);
}

#[tokio::test]
async fn tenant_in_body_is_rejected_and_in_query_is_ignored() {
    let (h, store) = memory_app(vec![]);
    let reply = send(
        &h.router,
        Method::POST,
        "/v1/documents",
        Some(KEY_A),
        Some(json!({"kind": "other", "text": "x", "tenant_id": "tenant_b"})),
    )
    .await;
    assert_error_shape(&reply, StatusCode::BAD_REQUEST, "bad_request");
    assert!(!reply.body.to_string().contains("tenant_id"));
    assert_eq!(store.count("tenant_b"), 0);

    let reply = send(
        &h.router,
        Method::POST,
        "/v1/documents?tenant_id=tenant_b&tenant=tenant_b",
        Some(KEY_A),
        Some(json!({"doc_id": "d1", "kind": "other", "text": "query attack"})),
    )
    .await;
    assert_eq!(reply.status, StatusCode::CREATED);
    assert_eq!(store.count("tenant_b"), 0);
    assert!(store.text("tenant_a", "d1").is_some());
}

#[tokio::test]
async fn invalid_requests_use_the_standard_error_shape() {
    let (h, _) = memory_app(vec![]);
    let cases = [
        json!({"kind": "nonsense", "text": "x"}),
        json!({"text": "x"}),
        json!({"kind": "other"}),
        json!({"kind": "other", "text": "   "}),
        json!({"kind": "other", "text": "x", "doc_id": "../etc/passwd"}),
        json!({"kind": "other", "text": "x", "doc_id": ""}),
        json!({"kind": "other", "text": "x", "doc_id": "a".repeat(129)}),
    ];
    for body in cases {
        let reply = send(
            &h.router,
            Method::POST,
            "/v1/documents",
            Some(KEY_A),
            Some(body),
        )
        .await;
        assert_error_shape(&reply, StatusCode::BAD_REQUEST, "bad_request");
    }
    let malformed = send_raw(
        &h.router,
        Method::POST,
        "/v1/documents",
        Some(KEY_A),
        Some("application/json"),
        b"{not json".to_vec(),
    )
    .await;
    assert_error_shape(&malformed, StatusCode::BAD_REQUEST, "bad_request");
    let no_type = send_raw(
        &h.router,
        Method::POST,
        "/v1/documents",
        Some(KEY_A),
        None,
        br#"{"kind":"other","text":"x"}"#.to_vec(),
    )
    .await;
    assert_error_shape(
        &no_type,
        StatusCode::UNSUPPORTED_MEDIA_TYPE,
        "unsupported_media_type",
    );
}

#[tokio::test]
async fn oversize_body_and_document_are_rejected_as_json() {
    let mut options = Options::default();
    options.limits.max_body_bytes = 2048;
    options.limits.max_document_bytes = 1024;
    let (h, store) = memory_app_with(vec![], options);

    let huge = "a".repeat(10_000);
    let reply = upload(&h.router, KEY_A, "big", &huge).await;
    assert_error_shape(&reply, StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large");

    let over_document = "a".repeat(1500);
    let reply = upload(&h.router, KEY_A, "big2", &over_document).await;
    assert_error_shape(&reply, StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large");
    assert_eq!(store.count("tenant_a"), 0);
}

#[tokio::test]
async fn tenant_a_data_is_invisible_and_undeletable_by_tenant_b() {
    let (h, store) = memory_app(vec![
        profile(&["doc-a", "doc-b"]),
        profile(&["doc-a"]),
        profile(&["doc-a"]),
    ]);
    assert_eq!(
        upload(&h.router, KEY_A, "doc-a", "SECRET-A tea brand")
            .await
            .status,
        StatusCode::CREATED
    );

    // B has no knowledge yet: not found, and the model is never called.
    let reply = brand_profile(&h.router, KEY_B).await;
    assert_error_shape(&reply, StatusCode::NOT_FOUND, "not_found");
    assert!(h.llm.requests().unwrap().is_empty());

    // B deleting A's doc id succeeds silently but removes nothing.
    let reply = send(
        &h.router,
        Method::DELETE,
        "/v1/documents/doc-a",
        Some(KEY_B),
        None,
    )
    .await;
    assert_eq!(reply.status, StatusCode::NO_CONTENT);
    assert!(store.text("tenant_a", "doc-a").is_some());

    // B uploading the same doc id does not overwrite A's.
    upload(&h.router, KEY_B, "doc-a", "SECRET-B coffee brand").await;
    assert_eq!(
        store.text("tenant_a", "doc-a").as_deref(),
        Some("SECRET-A tea brand")
    );

    // Each tenant's profile prompt contains only its own text, and sources are
    // limited to that tenant's documents.
    let a = brand_profile(&h.router, KEY_A).await;
    assert_eq!(a.status, StatusCode::OK, "{:?}", a.body);
    assert_eq!(a.body["sources"], json!(["doc-a"]));
    let b = brand_profile(&h.router, KEY_B).await;
    assert_eq!(b.status, StatusCode::OK, "{:?}", b.body);
    let requests = h.llm.requests().unwrap();
    assert!(requests[0].user_content.contains("SECRET-A"));
    assert!(!requests[0].user_content.contains("SECRET-B"));
    assert!(requests[1].user_content.contains("SECRET-B"));
    assert!(!requests[1].user_content.contains("SECRET-A"));

    // The owner can delete; afterwards nothing is left.
    let reply = send(
        &h.router,
        Method::DELETE,
        "/v1/documents/doc-a",
        Some(KEY_A),
        None,
    )
    .await;
    assert_eq!(reply.status, StatusCode::NO_CONTENT);
    assert_eq!(store.count("tenant_a"), 0);
    assert_eq!(store.count("tenant_b"), 1);
}

#[tokio::test]
async fn delete_rejects_invalid_ids_and_needs_auth() {
    let (h, _) = memory_app(vec![]);
    let reply = send(
        &h.router,
        Method::DELETE,
        "/v1/documents/bad.id",
        Some(KEY_A),
        None,
    )
    .await;
    assert_error_shape(&reply, StatusCode::BAD_REQUEST, "bad_request");
    let reply = send(&h.router, Method::DELETE, "/v1/documents/doc", None, None).await;
    assert_error_shape(&reply, StatusCode::UNAUTHORIZED, "unauthorized");
}

#[tokio::test]
async fn brand_profile_validates_input() {
    let (h, _) = memory_app(vec![]);
    let long = send(
        &h.router,
        Method::POST,
        "/v1/brand-profile",
        Some(KEY_A),
        Some(json!({"focus": "x".repeat(501)})),
    )
    .await;
    assert_error_shape(&long, StatusCode::BAD_REQUEST, "bad_request");
    let unknown = send(
        &h.router,
        Method::POST,
        "/v1/brand-profile",
        Some(KEY_A),
        Some(json!({"tenant_id": "tenant_b"})),
    )
    .await;
    assert_error_shape(&unknown, StatusCode::BAD_REQUEST, "bad_request");
}

#[tokio::test]
async fn provider_failures_do_not_leak_details() {
    // LLM failure.
    let (h, _) = memory_app(vec![Err(Error::Llm(
        "provider returned HTTP 401 sk-leaked".into(),
    ))]);
    upload(&h.router, KEY_A, "d", "some brand text").await;
    let reply = brand_profile(&h.router, KEY_A).await;
    assert_error_shape(&reply, StatusCode::BAD_GATEWAY, "upstream_error");
    let text = reply.body.to_string();
    assert!(
        !text.contains("sk-leaked") && !text.contains("401"),
        "{text}"
    );

    // Embedding failure.
    let options = Options {
        embedder: Arc::new(FailingEmbedder),
        ..Options::default()
    };
    let (h, _) = memory_app_with(vec![], options);
    let reply = upload(&h.router, KEY_A, "d", "text").await;
    assert_error_shape(&reply, StatusCode::BAD_GATEWAY, "upstream_error");
    let text = reply.body.to_string();
    assert!(
        !text.contains("sk-leaked") && !text.contains("internal-host") && !text.contains("401"),
        "{text}"
    );

    // Store failure.
    let (h, store) = memory_app(vec![]);
    *store.fail.lock().unwrap() = true;
    let reply = upload(&h.router, KEY_A, "d", "text").await;
    assert_error_shape(
        &reply,
        StatusCode::SERVICE_UNAVAILABLE,
        "storage_unavailable",
    );
    assert!(!reply.body.to_string().contains("10.0.0.1"));
}

#[tokio::test]
async fn per_key_rate_limit_returns_429_with_retry_after() {
    let mut options = Options::default();
    options.rate_limits.general = Quota {
        per_minute: 1,
        burst: 2,
    };
    let (h, _) = memory_app_with(vec![], options);
    for _ in 0..2 {
        let reply = upload(&h.router, KEY_A, "d", "text").await;
        assert_eq!(reply.status, StatusCode::CREATED);
    }
    let reply = upload(&h.router, KEY_A, "d", "text").await;
    assert_error_shape(&reply, StatusCode::TOO_MANY_REQUESTS, "rate_limited");
    assert!(reply.headers.contains_key(header::RETRY_AFTER));
    // Another key has its own bucket.
    let reply = upload(&h.router, KEY_B, "d", "text").await;
    assert_eq!(reply.status, StatusCode::CREATED);
}

#[tokio::test]
async fn brand_profile_has_a_stricter_separate_bucket() {
    let mut options = Options::default();
    options.rate_limits.brand_profile = Quota {
        per_minute: 1,
        burst: 1,
    };
    let (h, _) = memory_app_with(vec![profile(&["d"]), profile(&["d"])], options);
    upload(&h.router, KEY_A, "d", "brand text").await;
    assert_eq!(brand_profile(&h.router, KEY_A).await.status, StatusCode::OK);
    let reply = brand_profile(&h.router, KEY_A).await;
    assert_error_shape(&reply, StatusCode::TOO_MANY_REQUESTS, "rate_limited");
    assert_eq!(h.llm.requests().unwrap().len(), 1);
    // Other endpoints are unaffected by the brand-profile bucket.
    assert_eq!(
        upload(&h.router, KEY_A, "e", "more").await.status,
        StatusCode::CREATED
    );
}

#[tokio::test]
async fn failed_auth_flood_is_throttled_without_affecting_valid_keys() {
    let mut options = Options::default();
    options.rate_limits.auth_failures = Quota {
        per_minute: 1,
        burst: 2,
    };
    let (h, _) = memory_app_with(vec![], options);
    for _ in 0..2 {
        let reply = upload(&h.router, "bad", "d", "text").await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    }
    let reply = upload(&h.router, "bad", "d", "text").await;
    assert_error_shape(&reply, StatusCode::TOO_MANY_REQUESTS, "rate_limited");
    // A forged forwarding header changes nothing.
    let request = Request::builder()
        .method(Method::POST)
        .uri("/v1/documents")
        .header("x-forwarded-for", "203.0.113.9")
        .header(header::AUTHORIZATION, "Bearer bad")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"kind":"other","text":"x"}"#))
        .unwrap();
    let response = h.router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    // Valid keys still work.
    assert_eq!(
        upload(&h.router, KEY_A, "d", "text").await.status,
        StatusCode::CREATED
    );
}

#[tokio::test]
async fn unknown_routes_and_methods_use_the_standard_error_shape() {
    let (h, _) = memory_app(vec![]);
    let reply = send(&h.router, Method::GET, "/nope", None, None).await;
    assert_error_shape(&reply, StatusCode::NOT_FOUND, "not_found");
    let reply = send(&h.router, Method::PUT, "/v1/documents", Some(KEY_A), None).await;
    assert_error_shape(&reply, StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed");
}

#[tokio::test]
async fn slow_requests_time_out_with_json() {
    let mut options = Options::default();
    options.limits.request_timeout_secs = 1;
    options.embedder = Arc::new(SlowEmbedder(Duration::from_secs(5)));
    let (h, _) = memory_app_with(vec![], options);
    let reply = upload(&h.router, KEY_A, "d", "text").await;
    assert_error_shape(&reply, StatusCode::REQUEST_TIMEOUT, "request_timeout");
}

#[tokio::test]
async fn excess_concurrency_is_rejected_with_503() {
    let mut options = Options::default();
    options.limits.max_concurrent_requests = 1;
    options.embedder = Arc::new(SlowEmbedder(Duration::from_millis(500)));
    let (h, _) = memory_app_with(vec![], options);
    let router = h.router.clone();
    let slow = tokio::spawn(async move { upload(&router, KEY_A, "d", "text").await });
    tokio::time::sleep(Duration::from_millis(150)).await;
    let reply = send(&h.router, Method::GET, "/healthz", None, None).await;
    assert_error_shape(&reply, StatusCode::SERVICE_UNAVAILABLE, "overloaded");
    assert_eq!(slow.await.unwrap().status, StatusCode::CREATED);
}

async fn preflight(router: &axum::Router, origin: &str) -> axum::http::Response<Body> {
    let request = Request::builder()
        .method(Method::OPTIONS)
        .uri("/v1/documents")
        .header(header::ORIGIN, origin)
        .header(header::ACCESS_CONTROL_REQUEST_METHOD, "POST")
        .header(
            header::ACCESS_CONTROL_REQUEST_HEADERS,
            "authorization,content-type",
        )
        .body(Body::empty())
        .unwrap();
    router.clone().oneshot(request).await.unwrap()
}

#[tokio::test]
async fn cors_defaults_to_no_origins_and_honors_config() {
    let (h, _) = memory_app(vec![]);
    let response = preflight(&h.router, "https://app.example.com").await;
    assert!(!response
        .headers()
        .contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN));

    let options = Options {
        cors: vec!["https://app.example.com".into()],
        ..Options::default()
    };
    let (h, _) = memory_app_with(vec![], options);
    let allowed = preflight(&h.router, "https://app.example.com").await;
    assert_eq!(
        allowed.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN],
        "https://app.example.com"
    );
    let denied = preflight(&h.router, "https://evil.example.com").await;
    assert!(!denied
        .headers()
        .contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN));
}

fn listed_ids(reply: &Reply) -> Vec<String> {
    reply.body["documents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["doc_id"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn list_documents_returns_sorted_metadata_only() {
    let (h, _) = memory_app(vec![]);
    upload(&h.router, KEY_A, "doc-2", "SECRET-A second").await;
    send(
        &h.router,
        Method::POST,
        "/v1/documents",
        Some(KEY_A),
        Some(json!({"doc_id": "doc-1", "kind": "product", "text": "SECRET-A first"})),
    )
    .await;
    let reply = send(&h.router, Method::GET, "/v1/documents", Some(KEY_A), None).await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.body);
    assert_eq!(listed_ids(&reply), ["doc-1", "doc-2"]);
    assert_eq!(reply.body["truncated"], false);
    let first = reply.body["documents"][0].as_object().unwrap();
    let mut fields: Vec<&str> = first.keys().map(String::as_str).collect();
    fields.sort_unstable();
    assert_eq!(fields, ["chunks", "doc_id", "embedding_model_ids", "kind"]);
    assert_eq!(first["kind"], "product");
    assert_eq!(reply.body["documents"][1]["kind"], "brand_voice");
    assert!(!reply.body.to_string().contains("SECRET-A"));
    assert_eq!(reply.headers[header::CACHE_CONTROL], "no-store");
}

#[tokio::test]
async fn list_documents_requires_auth_and_handles_errors() {
    let (h, store) = memory_app(vec![]);
    let reply = send(&h.router, Method::GET, "/v1/documents", None, None).await;
    assert_error_shape(&reply, StatusCode::UNAUTHORIZED, "unauthorized");
    let reply = send(&h.router, Method::GET, "/v1/documents", Some("wrong"), None).await;
    assert_error_shape(&reply, StatusCode::UNAUTHORIZED, "unauthorized");
    let reply = send(&h.router, Method::PUT, "/v1/documents", Some(KEY_A), None).await;
    assert_error_shape(&reply, StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed");
    *store.fail.lock().unwrap() = true;
    let reply = send(&h.router, Method::GET, "/v1/documents", Some(KEY_A), None).await;
    assert_error_shape(
        &reply,
        StatusCode::SERVICE_UNAVAILABLE,
        "storage_unavailable",
    );
    assert!(!reply.body.to_string().contains("10.0.0.1"));
}

#[tokio::test]
async fn tenant_b_cannot_list_tenant_a_documents() {
    let (h, _) = memory_app(vec![]);
    upload(&h.router, KEY_A, "a-only", "A text").await;
    upload(&h.router, KEY_A, "shared-id", "A shared").await;

    // B sees nothing of A's, whatever it puts in the query string.
    for uri in [
        "/v1/documents",
        "/v1/documents?tenant_id=tenant_a",
        "/v1/documents?tenant=tenant_a&doc_id=a-only",
    ] {
        let reply = send(&h.router, Method::GET, uri, Some(KEY_B), None).await;
        assert_eq!(reply.status, StatusCode::OK, "{uri}");
        assert!(
            listed_ids(&reply).is_empty(),
            "B saw A's documents via {uri}"
        );
    }

    // The same doc id under B is a separate document.
    upload(&h.router, KEY_B, "shared-id", "B shared").await;
    let a = send(&h.router, Method::GET, "/v1/documents", Some(KEY_A), None).await;
    let b = send(&h.router, Method::GET, "/v1/documents", Some(KEY_B), None).await;
    assert_eq!(listed_ids(&a), ["a-only", "shared-id"]);
    assert_eq!(listed_ids(&b), ["shared-id"]);

    // B deleting the shared id leaves A's listing untouched, and vice versa.
    send(
        &h.router,
        Method::DELETE,
        "/v1/documents/a-only",
        Some(KEY_B),
        None,
    )
    .await;
    send(
        &h.router,
        Method::DELETE,
        "/v1/documents/shared-id",
        Some(KEY_B),
        None,
    )
    .await;
    let a = send(&h.router, Method::GET, "/v1/documents", Some(KEY_A), None).await;
    let b = send(&h.router, Method::GET, "/v1/documents", Some(KEY_B), None).await;
    assert_eq!(listed_ids(&a), ["a-only", "shared-id"]);
    assert!(listed_ids(&b).is_empty());
}

#[tokio::test]
async fn settings_reports_provider_names_without_secrets() {
    let mut options = Options::default();
    options.limits.max_document_bytes = 4096;
    let (h, _) = memory_app_with(vec![], options);
    let reply = send(&h.router, Method::GET, "/v1/settings", Some(KEY_A), None).await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.body);
    assert_eq!(reply.body["embedding"]["id"], "fake:test");
    assert_eq!(reply.body["embedding"]["dimensions"], 8);
    assert_eq!(reply.body["llm"]["id"], "fake:llm");
    assert_eq!(reply.body["limits"]["max_document_bytes"], 4096);
    let text = reply.body.to_string().to_lowercase();
    for forbidden in ["http", "key", "secret", "env", "tenant"] {
        assert!(
            !text.contains(forbidden),
            "settings mention {forbidden}: {text}"
        );
    }
    assert_eq!(reply.headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(reply.headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    let reply = send(&h.router, Method::GET, "/v1/settings", None, None).await;
    assert_error_shape(&reply, StatusCode::UNAUTHORIZED, "unauthorized");
}

#[tokio::test]
async fn unknown_v1_paths_are_json_404_for_every_method() {
    let (h, _) = memory_app(vec![]);
    for (method, uri) in [
        (Method::GET, "/v1"),
        (Method::GET, "/v1/"),
        (Method::GET, "/v1/nope"),
        (Method::POST, "/v1/nope/deeper"),
        (Method::GET, "/v1/documents/a/b"),
        (Method::DELETE, "/v1/documents/"),
    ] {
        let reply = send(&h.router, method.clone(), uri, Some(KEY_A), None).await;
        assert_error_shape(&reply, StatusCode::NOT_FOUND, "not_found");
    }
}
