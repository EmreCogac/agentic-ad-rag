//! Static UI serving: it must add the UI without weakening the API.
//!
//! Guarantees tested here: `/v1/*` never reaches the static files, API
//! authentication is unchanged, UI responses carry security headers, and path
//! traversal cannot leave the UI directory.

mod common;

use agentic_ad_api::{state_from_config, Config};
use axum::{
    body::Body,
    http::{header, Method, Request, StatusCode},
};
use common::*;
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicU32, Ordering},
};
use tower::ServiceExt;

/// A throwaway directory tree under the OS temp dir, removed on drop.
struct Site {
    root: PathBuf,
    dist: PathBuf,
}

impl Site {
    fn new() -> Self {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "agentic-ad-ui-test-{}-{nanos}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let dist = root.join("dist");
        std::fs::create_dir_all(dist.join("assets")).unwrap();
        std::fs::create_dir_all(dist.join("v1")).unwrap();
        std::fs::write(
            dist.join("index.html"),
            "<!doctype html><title>UI-INDEX</title>",
        )
        .unwrap();
        std::fs::write(dist.join("assets/app.js"), "console.log('app');").unwrap();
        // Files that must never be reachable through the API namespace or by traversal.
        std::fs::write(dist.join("v1/shadow.txt"), "STATIC-SHADOW").unwrap();
        std::fs::write(root.join("outside-secret.txt"), "OUTSIDE-SECRET").unwrap();
        Self { root, dist }
    }
}

impl Drop for Site {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn app_with_ui(dist: &Path) -> Harness {
    let options = Options {
        ui_dir: Some(dist.to_path_buf()),
        ..Options::default()
    };
    memory_app_with(vec![], options).0
}

#[tokio::test]
async fn serves_index_and_assets_with_security_headers() {
    let site = Site::new();
    let h = app_with_ui(&site.dist);
    for uri in ["/", "/index.html"] {
        let reply = send(&h.router, Method::GET, uri, None, None).await;
        assert_eq!(reply.status, StatusCode::OK, "{uri}");
        assert!(reply.body.as_str().unwrap().contains("UI-INDEX"));
        let csp = reply.headers[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap();
        for directive in [
            "default-src 'self'",
            "script-src 'self'",
            "style-src 'self'",
            "connect-src 'self'",
            "object-src 'none'",
            "frame-ancestors 'none'",
            "base-uri 'none'",
        ] {
            assert!(csp.contains(directive), "CSP lacks {directive}: {csp}");
        }
        assert!(!csp.contains("unsafe-inline") && !csp.contains("unsafe-eval"));
        assert_eq!(reply.headers[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(reply.headers[header::X_FRAME_OPTIONS], "DENY");
        assert_eq!(reply.headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    }
    let reply = send(&h.router, Method::GET, "/assets/app.js", None, None).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(reply.headers[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .contains("javascript"));
    // No client-side routes: unknown paths are plain 404s, not index.html.
    let reply = send(&h.router, Method::GET, "/no/such/page", None, None).await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn api_authentication_is_unchanged_with_the_ui_enabled() {
    let site = Site::new();
    let h = app_with_ui(&site.dist);
    let cases = [
        (Method::GET, "/v1/documents"),
        (Method::POST, "/v1/documents"),
        (Method::DELETE, "/v1/documents/some-doc"),
        (Method::POST, "/v1/brand-profile"),
        (Method::GET, "/v1/settings"),
    ];
    for (method, uri) in cases {
        let body = (method == Method::POST).then(|| json!({"kind": "other", "text": "x"}));
        for key in [None, Some("wrong-key")] {
            let reply = send(&h.router, method.clone(), uri, key, body.clone()).await;
            assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "{method} {uri}");
            assert_eq!(error_code(&reply), "unauthorized");
            assert!(!reply.headers.contains_key(header::CONTENT_SECURITY_POLICY));
        }
    }
    let reply = send(&h.router, Method::GET, "/v1/settings", Some(KEY_A), None).await;
    assert_eq!(reply.status, StatusCode::OK);
    let reply = send(&h.router, Method::GET, "/healthz", None, None).await;
    assert_eq!(reply.body, json!({"status": "ok"}));
}

#[tokio::test]
async fn v1_paths_never_fall_through_to_static_files() {
    let site = Site::new();
    let h = app_with_ui(&site.dist);
    // dist/v1/shadow.txt exists on disk but must not be served under /v1.
    for key in [None, Some(KEY_A)] {
        for (method, uri) in [
            (Method::GET, "/v1/shadow.txt"),
            (Method::GET, "/v1"),
            (Method::GET, "/v1/"),
            (Method::GET, "/v1/nope"),
            (Method::POST, "/v1/nope"),
            (Method::GET, "/v1/documents/a/b"),
            (Method::GET, "/v1/%73hadow.txt"),
        ] {
            let reply = send(&h.router, method.clone(), uri, key, None).await;
            assert_eq!(reply.status, StatusCode::NOT_FOUND, "{method} {uri}");
            assert_eq!(error_code(&reply), "not_found", "{method} {uri}");
            assert!(!reply.body.to_string().contains("STATIC-SHADOW"));
        }
    }
    // Known API routes keep their JSON method errors instead of static 405s.
    let reply = send(&h.router, Method::PUT, "/v1/documents", Some(KEY_A), None).await;
    assert_eq!(error_code(&reply), "method_not_allowed");
}

#[tokio::test]
async fn api_responses_are_not_cached_and_carry_no_ui_policy() {
    let site = Site::new();
    let h = app_with_ui(&site.dist);
    let reply = send(&h.router, Method::GET, "/v1/documents", Some(KEY_A), None).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.headers[header::CACHE_CONTROL], "no-store");
    assert!(!reply.headers.contains_key(header::CONTENT_SECURITY_POLICY));
}

#[tokio::test]
async fn path_traversal_cannot_leave_the_ui_directory() {
    let site = Site::new();
    let h = app_with_ui(&site.dist);
    for uri in [
        "/../outside-secret.txt",
        "/%2e%2e/outside-secret.txt",
        "/..%2foutside-secret.txt",
        "/assets/../../outside-secret.txt",
        "/assets/%2e%2e/%2e%2e/outside-secret.txt",
        "/%252e%252e/outside-secret.txt",
    ] {
        let request = Request::builder()
            .method(Method::GET)
            .uri(uri)
            .body(Body::empty())
            .unwrap();
        let response = h.router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        assert!(
            !String::from_utf8_lossy(&bytes).contains("OUTSIDE-SECRET"),
            "{uri} leaked a file outside the UI directory"
        );
        assert_ne!(status, StatusCode::OK, "{uri}");
    }
}

#[tokio::test]
async fn ui_is_off_by_default() {
    let (h, _) = memory_app(vec![]);
    let reply = send(&h.router, Method::GET, "/", None, None).await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
    assert_eq!(error_code(&reply), "not_found");
    assert!(!reply.headers.contains_key(header::CONTENT_SECURITY_POLICY));
}

#[tokio::test]
async fn startup_requires_an_index_html() {
    let site = Site::new();
    let toml = |dir: &Path| {
        format!(
            r#"
[ui]
static_dir = "{}"
[embedding]
kind = "fake"
dimensions = 8
dev_allow_fake = true
[llm]
kind = "ollama"
base_url = "http://localhost:11434"
model = "m"
allow_private_network = true
[[api_keys]]
id = "a"
tenant_id = "tenant_a"
sha256 = "0000000000000000000000000000000000000000000000000000000000000001"
"#,
            dir.display().to_string().replace('\\', "/")
        )
    };
    let good = Config::from_toml(&toml(&site.dist)).unwrap();
    assert!(state_from_config(&good).await.is_ok());
    let bad = Config::from_toml(&toml(&site.root)).unwrap();
    assert!(state_from_config(&bad).await.is_err());
}
