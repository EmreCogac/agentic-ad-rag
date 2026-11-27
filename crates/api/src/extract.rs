//! Request extractors: the authenticated caller and a JSON body whose
//! rejections use the standard error shape.

use crate::{error::ApiError, state::AppState};
use agentic_ad_core::TenantScope;
use axum::{
    extract::{FromRequest, FromRequestParts, Request},
    http::{request::Parts, StatusCode},
    Json,
};
use serde::de::DeserializeOwned;
use std::sync::Arc;

/// The authenticated, rate-limited caller.
///
/// Taking this as a handler argument is the only way to get a
/// [`TenantScope`]; it always comes from [`crate::auth::Authenticator`].
#[derive(Debug, Clone)]
pub struct Caller {
    /// The tenant this request acts for.
    pub scope: TenantScope,
    /// Non-secret label of the credential, for rate limiting.
    pub rate_key: String,
}

impl FromRequestParts<Arc<AppState>> for Caller {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        match state.authenticator.authenticate(&parts.headers).await {
            Ok(principal) => {
                state
                    .general_limiter
                    .check(&principal.rate_key)
                    .map_err(ApiError::RateLimited)?;
                tracing::Span::current().record("tenant_id", principal.scope.tenant().as_str());
                Ok(Self {
                    scope: principal.scope,
                    rate_key: principal.rate_key,
                })
            }
            Err(_) => {
                // One global bucket: brute-force attempts are throttled without
                // trusting any client-supplied address header, and valid keys
                // are unaffected by an unauthenticated flood.
                state
                    .auth_failure_limiter
                    .check("global")
                    .map_err(ApiError::RateLimited)?;
                Err(ApiError::Unauthorized)
            }
        }
    }
}

/// `axum::Json` with rejections mapped to [`ApiError`].
///
/// Serde messages (including `deny_unknown_fields` errors) are not echoed.
pub struct ApiJson<T>(pub T);

impl<S, T> FromRequest<S> for ApiJson<T>
where
    S: Send + Sync,
    T: DeserializeOwned,
{
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        match Json::<T>::from_request(request, state).await {
            Ok(Json(value)) => Ok(Self(value)),
            Err(rejection) => Err(match rejection.status() {
                StatusCode::PAYLOAD_TOO_LARGE => ApiError::PayloadTooLarge,
                StatusCode::UNSUPPORTED_MEDIA_TYPE => ApiError::UnsupportedMediaType,
                _ => ApiError::BadRequest("request body is not valid for this endpoint"),
            }),
        }
    }
}
