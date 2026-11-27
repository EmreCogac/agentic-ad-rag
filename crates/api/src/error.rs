//! One JSON error shape for every failure.
//!
//! Responses carry a fixed code and message only. Internal error text,
//! provider response bodies, keys and document content never reach clients;
//! they may be logged server-side (without document text).

use agentic_ad_core::Error as CoreError;
use axum::{
    http::{header, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use std::time::Duration;

/// An error returned to the client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiError {
    /// Missing, malformed or wrong credentials (all identical).
    Unauthorized,
    /// The request is invalid; the message is a fixed string.
    BadRequest(&'static str),
    /// Nothing to act on.
    NotFound(&'static str),
    /// The HTTP method is not allowed on this route.
    MethodNotAllowed,
    /// The body exceeds the configured limit.
    PayloadTooLarge,
    /// The body is not JSON.
    UnsupportedMediaType,
    /// The request took too long.
    Timeout,
    /// A rate limit was hit.
    RateLimited(Duration),
    /// Too many requests are in flight.
    Overloaded,
    /// An embedding or language-model provider failed.
    Upstream(&'static str),
    /// The vector store failed.
    StorageUnavailable,
    /// Anything else.
    Internal,
}

impl ApiError {
    fn parts(&self) -> (StatusCode, &'static str, &'static str) {
        match self {
            Self::Unauthorized => (
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                "authentication required",
            ),
            Self::BadRequest(message) => (StatusCode::BAD_REQUEST, "bad_request", message),
            Self::NotFound(message) => (StatusCode::NOT_FOUND, "not_found", message),
            Self::MethodNotAllowed => (
                StatusCode::METHOD_NOT_ALLOWED,
                "method_not_allowed",
                "method not allowed",
            ),
            Self::PayloadTooLarge => (
                StatusCode::PAYLOAD_TOO_LARGE,
                "payload_too_large",
                "request body is too large",
            ),
            Self::UnsupportedMediaType => (
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "unsupported_media_type",
                "content type must be application/json",
            ),
            Self::Timeout => (
                StatusCode::REQUEST_TIMEOUT,
                "request_timeout",
                "request timed out",
            ),
            Self::RateLimited(_) => (
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limited",
                "too many requests",
            ),
            Self::Overloaded => (
                StatusCode::SERVICE_UNAVAILABLE,
                "overloaded",
                "server is busy, retry later",
            ),
            Self::Upstream(message) => (StatusCode::BAD_GATEWAY, "upstream_error", message),
            Self::StorageUnavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                "storage_unavailable",
                "knowledge store is unavailable",
            ),
            Self::Internal => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                "internal error",
            ),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, code, message) = self.parts();
        let mut response = (
            status,
            Json(json!({"error": {"code": code, "message": message}})),
        )
            .into_response();
        match &self {
            Self::RateLimited(wait) => {
                let seconds = wait.as_secs_f64().ceil().max(1.0) as u64;
                if let Ok(value) = HeaderValue::from_str(&seconds.to_string()) {
                    response.headers_mut().insert(header::RETRY_AFTER, value);
                }
            }
            Self::Unauthorized => {
                response
                    .headers_mut()
                    .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
            }
            _ => {}
        }
        response
    }
}

impl From<CoreError> for ApiError {
    fn from(error: CoreError) -> Self {
        // Log the sanitized core message server-side only; never return it.
        tracing::warn!(error = %error, "request failed");
        match error {
            CoreError::NoKnowledge => Self::NotFound("no knowledge found for this tenant"),
            CoreError::Llm(_) => Self::Upstream("language model request failed"),
            CoreError::Embedding(_) => Self::Upstream("embedding request failed"),
            CoreError::Storage(_) => Self::StorageUnavailable,
            CoreError::InvalidTenant(_) => Self::Internal,
            // No endpoint produces this yet; the campaign endpoints will map it to 422.
            CoreError::ContentRejected(_) => Self::Internal,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;

    async fn body(error: ApiError) -> (StatusCode, serde_json::Value) {
        let response = error.into_response();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 4096).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[tokio::test]
    async fn core_errors_do_not_leak_details() {
        for error in [
            CoreError::Llm("provider returned HTTP 401 sk-secret".into()),
            CoreError::Embedding("http://internal:6334 boom".into()),
            CoreError::Storage("qdrant at 10.0.0.1 failed".into()),
            CoreError::InvalidTenant("tenant-x".into()),
        ] {
            let (_, json) = body(error.into()).await;
            let text = json.to_string();
            for leaked in ["sk-secret", "internal:6334", "10.0.0.1", "tenant-x", "401"] {
                assert!(!text.contains(leaked), "{text}");
            }
            assert!(json["error"]["code"].is_string());
        }
    }

    #[tokio::test]
    async fn no_knowledge_maps_to_not_found() {
        let (status, json) = body(CoreError::NoKnowledge.into()).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(json["error"]["code"], "not_found");
    }

    #[tokio::test]
    async fn rate_limit_sets_retry_after() {
        let response = ApiError::RateLimited(Duration::from_millis(300)).into_response();
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(response.headers()[header::RETRY_AFTER], "1");
    }
}
