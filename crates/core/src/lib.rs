//! Domain types shared by every crate. No I/O here.

use serde::{Deserialize, Serialize};

/// Errors shared across the workspace.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid tenant id: {0}")]
    InvalidTenant(String),
    #[error("embedding error: {0}")]
    Embedding(String),
    #[error("LLM error: {0}")]
    Llm(String),
    #[error("storage error: {0}")]
    Storage(String),
    /// The tenant has no stored knowledge to work from yet.
    #[error("no knowledge found for this tenant")]
    NoKnowledge,
    /// Generated content failed a deterministic check (length, banned phrase,
    /// unsupported claim...) even after one retry. Carries a stable reason
    /// code, never the generated text.
    #[error("generated content rejected: {0}")]
    ContentRejected(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Identifier of a company (tenant). Only constructible through [`TenantId::new`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TenantId(String);

impl TenantId {
    /// Accepts 1..=64 chars of `[a-zA-Z0-9_-]`.
    pub fn new(id: impl Into<String>) -> Result<Self> {
        let id = id.into();
        let ok = !id.is_empty()
            && id.len() <= 64
            && id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        if ok {
            Ok(Self(id))
        } else {
            Err(Error::InvalidTenant(id))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Proof that the caller is acting for one specific tenant.
///
/// Every vector read/write in the `rag` crate takes a `TenantScope`, so a
/// query without a tenant filter cannot be written by accident. Build it from
/// the authenticated session on the server, never from request input.
#[derive(Debug, Clone)]
pub struct TenantScope {
    tenant: TenantId,
}

impl TenantScope {
    pub fn new(tenant: TenantId) -> Self {
        Self { tenant }
    }

    pub fn tenant(&self) -> &TenantId {
        &self.tenant
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tenant_id_validation() {
        assert!(TenantId::new("acme-1").is_ok());
        assert!(TenantId::new("").is_err());
        assert!(TenantId::new("a b").is_err());
        assert!(TenantId::new("x".repeat(65)).is_err());
    }

    #[test]
    fn scope_exposes_tenant() {
        let scope = TenantScope::new(TenantId::new("acme").unwrap());
        assert_eq!(scope.tenant().as_str(), "acme");
    }
}
