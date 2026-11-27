//! Captures every tracing event and span for real requests and asserts that
//! credentials, query strings and request bodies never reach the logs.

mod common;

use agentic_ad_api::auth::{hash_key, to_hex};
use axum::http::Method;
use common::*;
use serde_json::json;
use std::sync::{Arc, Mutex};
use tracing_subscriber::fmt::{format::FmtSpan, MakeWriter};

#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Capture {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for Capture {
    type Writer = Capture;

    fn make_writer(&'a self) -> Capture {
        self.clone()
    }
}

impl Capture {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }
}

#[tokio::test]
async fn logs_never_contain_credentials_queries_or_bodies() {
    let capture = Capture::default();
    // Everything, including span fields and span open/close events. The
    // default current-thread test runtime keeps all work on this thread, so a
    // thread-local subscriber sees every event.
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_span_events(FmtSpan::FULL)
        .with_writer(capture.clone())
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);

    let (h, _) = memory_app(vec![profile(&["doc-1"])]);
    let secret_query = "?token=QUERY-SECRET-1&api_key=QUERY-SECRET-2";

    // Authenticated upload with a query string and a document body.
    let reply = send_raw(
        &h.router,
        Method::POST,
        &format!("/v1/documents{secret_query}"),
        Some(KEY_A),
        Some("application/json"),
        json!({"doc_id": "doc-1", "kind": "brand_voice", "text": "BODY-SECRET-1 confidential brand text"})
            .to_string()
            .into_bytes(),
    )
    .await;
    assert_eq!(reply.status, 201, "{:?}", reply.body);

    // Failed authentication with a bad key, a query string and a body.
    let reply = send_raw(
        &h.router,
        Method::POST,
        &format!("/v1/documents{secret_query}"),
        Some("WRONG-KEY-SECRET"),
        Some("application/json"),
        json!({"kind": "other", "text": "BODY-SECRET-2"})
            .to_string()
            .into_bytes(),
    )
    .await;
    assert_eq!(reply.status, 401);

    // Brand profile with a focus phrase in the body.
    let reply = send_raw(
        &h.router,
        Method::POST,
        &format!("/v1/brand-profile{secret_query}"),
        Some(KEY_A),
        Some("application/json"),
        json!({"focus": "FOCUS-SECRET-1"}).to_string().into_bytes(),
    )
    .await;
    assert_eq!(reply.status, 200, "{:?}", reply.body);

    // Malformed JSON is rejected without logging the payload.
    let reply = send_raw(
        &h.router,
        Method::POST,
        &format!("/v1/documents{secret_query}"),
        Some(KEY_A),
        Some("application/json"),
        b"{\"text\": \"BODY-SECRET-3\", broken".to_vec(),
    )
    .await;
    assert_eq!(reply.status, 400);

    let logs = capture.text();
    // The capture must actually be working, or the absence checks mean nothing.
    assert!(
        logs.contains("http_request"),
        "no request span captured:\n{logs}"
    );
    assert!(logs.contains("/v1/documents"), "{logs}");
    assert!(
        logs.contains("status=201") && logs.contains("status=401"),
        "{logs}"
    );
    assert!(logs.contains("tenant_a"), "{logs}");

    let lowered = logs.to_lowercase();
    let key_hash = to_hex(&hash_key(KEY_A));
    for forbidden in [
        KEY_A,
        "WRONG-KEY-SECRET",
        key_hash.as_str(),
        "QUERY-SECRET",
        "token=",
        "api_key",
        "BODY-SECRET",
        "FOCUS-SECRET",
        "confidential brand text",
    ] {
        assert!(
            !logs.contains(forbidden),
            "logs leaked {forbidden:?}:\n{logs}"
        );
    }
    for forbidden in ["authorization", "bearer"] {
        assert!(
            !lowered.contains(forbidden),
            "logs mention {forbidden}:\n{logs}"
        );
    }
}
