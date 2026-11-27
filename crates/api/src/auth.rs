//! Authentication: turns request headers into a tenant scope.
//!
//! Handlers never read a tenant from the body, path or query. The only way to
//! obtain a [`TenantScope`] in a handler is through an [`Authenticator`].

use agentic_ad_core::{TenantId, TenantScope};
use async_trait::async_trait;
use axum::http::{header::AUTHORIZATION, HeaderMap};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

/// Longest bearer token considered; anything longer is rejected unhashed.
const MAX_TOKEN_BYTES: usize = 512;

/// The authenticated caller.
#[derive(Debug, Clone)]
pub struct Principal {
    /// Stable, non-secret label used for rate limiting and logs.
    pub rate_key: String,
    /// The tenant this caller acts for.
    pub scope: TenantScope,
}

/// Authentication failed. Deliberately carries no detail, so callers cannot
/// tell a missing credential from a malformed or wrong one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuthError;

/// Resolves request headers to a [`Principal`]. A JWT implementation can
/// replace [`StaticKeyAuthenticator`] without touching any handler.
#[async_trait]
pub trait Authenticator: Send + Sync {
    /// Authenticate a request, or fail with an opaque [`AuthError`].
    async fn authenticate(&self, headers: &HeaderMap) -> Result<Principal, AuthError>;
}

struct KeyEntry {
    id: String,
    hash: [u8; 32],
    scope: TenantScope,
}

/// Static API keys from server config, each mapped to exactly one tenant.
///
/// Only SHA-256 hashes are held. The presented key is hashed and compared to
/// every entry in constant time. There is no `Debug` output of any hash.
pub struct StaticKeyAuthenticator {
    entries: Vec<KeyEntry>,
}

impl std::fmt::Debug for StaticKeyAuthenticator {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("StaticKeyAuthenticator")
            .field("keys", &self.entries.len())
            .finish()
    }
}

impl StaticKeyAuthenticator {
    /// Build from `(id, sha256_hex, tenant_id)` triples. Returns `None` if a
    /// hash or tenant id is invalid.
    pub fn new<'a>(keys: impl IntoIterator<Item = (&'a str, &'a str, &'a str)>) -> Option<Self> {
        let mut entries = Vec::new();
        for (id, hash_hex, tenant) in keys {
            entries.push(KeyEntry {
                id: id.to_owned(),
                hash: parse_hash(hash_hex)?,
                scope: TenantScope::new(TenantId::new(tenant).ok()?),
            });
        }
        Some(Self { entries })
    }
}

#[async_trait]
impl Authenticator for StaticKeyAuthenticator {
    async fn authenticate(&self, headers: &HeaderMap) -> Result<Principal, AuthError> {
        let token = bearer_token(headers).ok_or(AuthError)?;
        let presented = hash_key(token);
        let mut matched: Option<&KeyEntry> = None;
        // Visit every entry so timing does not depend on which key matched.
        for entry in &self.entries {
            if bool::from(entry.hash.ct_eq(&presented)) {
                matched = Some(entry);
            }
        }
        matched
            .map(|entry| Principal {
                rate_key: entry.id.clone(),
                scope: entry.scope.clone(),
            })
            .ok_or(AuthError)
    }
}

fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    let mut values = headers.get_all(AUTHORIZATION).iter();
    let value = values.next()?;
    if values.next().is_some() {
        return None;
    }
    let value = value.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer")
        || token.is_empty()
        || token.len() > MAX_TOKEN_BYTES
        || token.contains(' ')
    {
        return None;
    }
    Some(token)
}

/// SHA-256 of an API key.
pub fn hash_key(key: &str) -> [u8; 32] {
    Sha256::digest(key.as_bytes()).into()
}

/// Lowercase hex encoding.
pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Parse a 64-character lowercase hex SHA-256.
pub fn parse_hash(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64
        || !hex
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return None;
    }
    let mut out = [0u8; 32];
    for (index, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn auth() -> StaticKeyAuthenticator {
        let hash_a = to_hex(&hash_key("key-a"));
        let hash_b = to_hex(&hash_key("key-b"));
        StaticKeyAuthenticator::new([
            ("a", hash_a.as_str(), "tenant_a"),
            ("b", hash_b.as_str(), "tenant_b"),
        ])
        .unwrap()
    }

    fn headers(value: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if let Some(value) = value {
            headers.insert(AUTHORIZATION, HeaderValue::from_str(value).unwrap());
        }
        headers
    }

    #[tokio::test]
    async fn maps_each_key_to_its_tenant() {
        let auth = auth();
        let a = auth
            .authenticate(&headers(Some("Bearer key-a")))
            .await
            .unwrap();
        let b = auth
            .authenticate(&headers(Some("bearer key-b")))
            .await
            .unwrap();
        assert_eq!(a.scope.tenant().as_str(), "tenant_a");
        assert_eq!(b.scope.tenant().as_str(), "tenant_b");
    }

    #[tokio::test]
    async fn rejects_missing_malformed_and_wrong_keys_identically() {
        let auth = auth();
        for value in [
            None,
            Some("key-a"),
            Some("Basic key-a"),
            Some("Bearer"),
            Some("Bearer "),
            Some("Bearer key-a extra"),
            Some("Bearer wrong"),
            Some("Bearer key-A"),
        ] {
            assert_eq!(
                auth.authenticate(&headers(value)).await.unwrap_err(),
                AuthError
            );
        }
        let long = format!("Bearer {}", "x".repeat(MAX_TOKEN_BYTES + 1));
        assert_eq!(
            auth.authenticate(&headers(Some(&long))).await.unwrap_err(),
            AuthError
        );
    }

    #[tokio::test]
    async fn duplicate_authorization_headers_are_rejected() {
        let mut map = headers(Some("Bearer key-a"));
        map.append(AUTHORIZATION, HeaderValue::from_static("Bearer key-b"));
        assert!(auth().authenticate(&map).await.is_err());
    }

    #[test]
    fn hash_round_trip_and_validation() {
        let hex = to_hex(&hash_key("x"));
        assert_eq!(parse_hash(&hex).unwrap(), hash_key("x"));
        assert!(parse_hash(&hex.to_uppercase()).is_none());
        assert!(parse_hash("abc").is_none());
    }

    #[test]
    fn debug_output_has_no_hashes() {
        let hex = to_hex(&hash_key("key-a"));
        assert!(!format!("{:?}", auth()).contains(&hex));
    }
}
