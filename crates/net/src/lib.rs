//! The one place that builds outbound HTTP clients.
//!
//! Every provider that calls a configured URL (LLM, embeddings) goes through
//! [`Endpoint`], so the SSRF rules live here and nowhere else:
//!
//! - only `http`/`https` URLs without credentials, query or fragment;
//! - the hostname is resolved and **every** resolved address must be public
//!   unless [`NetworkAccess::AllowPrivate`] was chosen by the server operator;
//! - the validated addresses are pinned in the client, so a later DNS change
//!   cannot redirect it to a private host;
//! - redirects are never followed; environment proxy settings are ignored, and
//!   a proxy is used only when the operator passes one explicitly (the target
//!   URL is still validated and resolved locally as above, but a proxy
//!   resolves the name itself, so address pinning is then the proxy's job);
//! - request time and response size are bounded;
//! - provider error bodies are never surfaced.
//!
//! No other crate in the workspace depends on `reqwest`.

use reqwest::{redirect::Policy, Client, Url};
use secrecy::{ExposeSecret, SecretString};
use serde_json::Value;
use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    time::Duration,
};

/// Default cap on a provider response body.
pub const DEFAULT_MAX_RESPONSE_BYTES: usize = 2_097_152;

/// Network policy selected by server or administrator configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkAccess {
    /// Reject private, loopback, link-local, and other non-public addresses.
    PublicOnly,
    /// Explicitly permit local or private endpoints, such as Ollama.
    AllowPrivate,
}

/// Failure of a guarded outbound request. Messages never contain provider
/// response bodies, URLs or credentials.
#[derive(Debug, thiserror::Error)]
pub enum NetError {
    /// The configured URL or timeout is not acceptable.
    #[error("invalid provider URL or timeout")]
    InvalidUrl,
    /// The URL (or an address it resolves to) is not public.
    #[error("provider URL resolves to a non-public address")]
    NonPublicAddress,
    /// DNS resolution failed.
    #[error("provider DNS lookup failed")]
    Dns,
    /// The proxy URL is not an acceptable `http`/`https` URL.
    #[error("invalid proxy URL")]
    InvalidProxy,
    /// The HTTP client could not be built.
    #[error("provider HTTP setup failed")]
    Setup,
    /// The request could not be sent or timed out.
    #[error("provider request failed")]
    Request,
    /// The provider answered with a non-success status.
    #[error("provider returned HTTP {0}")]
    Status(u16),
    /// The response was larger than the limit.
    #[error("provider response exceeds size limit")]
    TooLarge,
    /// The response body could not be read.
    #[error("provider response read failed")]
    Read,
    /// The response body was not JSON.
    #[error("provider returned invalid JSON")]
    InvalidJson,
}

/// A validated POST target with a hardened HTTP client.
pub struct Endpoint {
    client: Client,
    url: Url,
    max_response_bytes: usize,
}

impl Endpoint {
    /// Validate `base_url`, resolve and check its addresses, and join `path`.
    pub async fn new(
        base_url: &str,
        path: &str,
        access: NetworkAccess,
        timeout: Duration,
    ) -> Result<Self, NetError> {
        Self::build(base_url, path, access, timeout, None).await
    }

    /// Like [`Endpoint::new`], but sends requests through an `http`/`https`
    /// proxy. The proxy URL may contain credentials, so it is a secret. The
    /// target URL still goes through every check in [`Endpoint::new`].
    pub async fn new_via_proxy(
        base_url: &str,
        path: &str,
        access: NetworkAccess,
        timeout: Duration,
        proxy_url: &SecretString,
    ) -> Result<Self, NetError> {
        Self::build(base_url, path, access, timeout, Some(proxy_url)).await
    }

    async fn build(
        base_url: &str,
        path: &str,
        access: NetworkAccess,
        timeout: Duration,
        proxy_url: Option<&SecretString>,
    ) -> Result<Self, NetError> {
        if timeout.is_zero() {
            return Err(NetError::InvalidUrl);
        }
        let normalized = format!("{}/", base_url.trim_end_matches('/'));
        let base = Url::parse(&normalized).map_err(|_| NetError::InvalidUrl)?;
        if !matches!(base.scheme(), "http" | "https")
            || !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
        {
            return Err(NetError::InvalidUrl);
        }
        let host = base.host_str().ok_or(NetError::InvalidUrl)?;
        let host = host.trim_start_matches('[').trim_end_matches(']');
        let port = base.port_or_known_default().ok_or(NetError::InvalidUrl)?;
        let mut builder = Client::builder()
            .timeout(timeout)
            .connect_timeout(timeout.min(Duration::from_secs(10)))
            .redirect(Policy::none())
            .no_proxy();
        if let Ok(ip) = host.parse::<IpAddr>() {
            if access == NetworkAccess::PublicOnly && !is_public_ip(ip) {
                return Err(NetError::NonPublicAddress);
            }
        } else {
            let addresses: Vec<SocketAddr> = tokio::net::lookup_host((host, port))
                .await
                .map_err(|_| NetError::Dns)?
                .collect();
            if addresses.is_empty() {
                return Err(NetError::Dns);
            }
            if access == NetworkAccess::PublicOnly
                && addresses.iter().any(|address| !is_public_ip(address.ip()))
            {
                return Err(NetError::NonPublicAddress);
            }
            // Pin validated addresses so DNS changes cannot redirect this client to a private host.
            builder = builder.resolve_to_addrs(host, &addresses);
        }
        if let Some(proxy_url) = proxy_url {
            let proxy_url =
                Url::parse(proxy_url.expose_secret()).map_err(|_| NetError::InvalidProxy)?;
            if !matches!(proxy_url.scheme(), "http" | "https") || proxy_url.host_str().is_none() {
                return Err(NetError::InvalidProxy);
            }
            let proxy = reqwest::Proxy::all(proxy_url).map_err(|_| NetError::InvalidProxy)?;
            builder = builder.proxy(proxy);
        }
        let url = base.join(path).map_err(|_| NetError::InvalidUrl)?;
        let client = builder.build().map_err(|_| NetError::Setup)?;
        Ok(Self {
            client,
            url,
            max_response_bytes: DEFAULT_MAX_RESPONSE_BYTES,
        })
    }

    /// Replace the response size cap (for example for large embedding batches).
    #[must_use]
    pub fn with_max_response_bytes(mut self, max_response_bytes: usize) -> Self {
        self.max_response_bytes = max_response_bytes;
        self
    }

    /// POST a JSON body, optionally with a bearer token, and parse a JSON reply.
    pub async fn post_json(
        &self,
        body: &Value,
        bearer: Option<&SecretString>,
    ) -> Result<Value, NetError> {
        let mut request = self.client.post(self.url.clone()).json(body);
        if let Some(token) = bearer {
            request = request.bearer_auth(token.expose_secret());
        }
        let mut response = request.send().await.map_err(|_| NetError::Request)?;
        if !response.status().is_success() {
            // Provider error bodies can echo prompts or secrets, so omit them entirely.
            return Err(NetError::Status(response.status().as_u16()));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| NetError::Read)? {
            if bytes.len().saturating_add(chunk.len()) > self.max_response_bytes {
                return Err(NetError::TooLarge);
            }
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes).map_err(|_| NetError::InvalidJson)
    }
}

/// Whether an address is routable on the public internet.
pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(address) => is_public_v4(address),
        IpAddr::V6(address) => is_public_v6(address),
    }
}

fn is_public_v4(address: Ipv4Addr) -> bool {
    let [first, second, _, _] = address.octets();
    !(address.is_private()
        || address.is_loopback()
        || address.is_link_local()
        || address.is_unspecified()
        || address.is_multicast()
        || address.is_broadcast()
        || first == 0
        || first >= 224
        || (first == 100 && (64..=127).contains(&second))
        || (first == 192 && second == 0)
        || (first == 198 && (second == 18 || second == 19)))
}

fn is_public_v6(address: Ipv6Addr) -> bool {
    if let Some(mapped) = address.to_ipv4_mapped() {
        return is_public_v4(mapped);
    }
    let segments = address.segments();
    // 64:ff9b::/96 (NAT64) embeds an IPv4 address in the last 32 bits.
    if segments[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        let [a, b] = segments[6].to_be_bytes();
        let [c, d] = segments[7].to_be_bytes();
        return is_public_v4(Ipv4Addr::new(a, b, c, d));
    }
    !(address.is_loopback()
        || address.is_unspecified()
        || address.is_multicast()
        || address.is_unique_local()
        || address.is_unicast_link_local()
        // 2001:db8::/32 documentation range.
        || (segments[0] == 0x2001 && segments[1] == 0x0db8))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    /// Read one full HTTP request (headers and body) from the socket.
    async fn read_request(socket: &mut tokio::net::TcpStream) -> String {
        let mut buffer = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            let read = socket.read(&mut chunk).await.unwrap();
            buffer.extend_from_slice(&chunk[..read]);
            let text = String::from_utf8_lossy(&buffer).to_string();
            if let Some(end) = text.find("\r\n\r\n") {
                let length = text[..end]
                    .lines()
                    .find_map(|line| {
                        line.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .and_then(|value| value.trim().parse::<usize>().ok())
                    })
                    .unwrap_or(0);
                if buffer.len() >= end + 4 + length {
                    return text;
                }
            }
            if read == 0 {
                return text;
            }
        }
    }

    /// Accept one connection and answer with `response`. The receiver yields
    /// the request text the server saw.
    async fn serve_capture(response: Vec<u8>) -> (u16, tokio::sync::oneshot::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (sender, receiver) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let request = read_request(&mut socket).await;
            socket.write_all(&response).await.unwrap();
            let _ = sender.send(request);
        });
        (port, receiver)
    }

    async fn serve_once(response: Vec<u8>) -> u16 {
        serve_capture(response).await.0
    }

    fn http(status: &str, extra: &str, body: &str) -> Vec<u8> {
        format!(
            "HTTP/1.1 {status}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .into_bytes()
    }

    async fn local(port: u16) -> Endpoint {
        Endpoint::new(
            &format!("http://127.0.0.1:{port}"),
            "echo",
            NetworkAccess::AllowPrivate,
            Duration::from_secs(5),
        )
        .await
        .unwrap()
    }

    #[test]
    fn classifies_addresses() {
        for private in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "::1",
            "fe80::1",
            "fd00::1",
            "::ffff:127.0.0.1",
            "64:ff9b::7f00:1",
            "2001:db8::1",
        ] {
            assert!(!is_public_ip(private.parse().unwrap()), "{private}");
        }
        for public in ["8.8.8.8", "1.1.1.1", "2606:4700:4700::1111"] {
            assert!(is_public_ip(public.parse().unwrap()), "{public}");
        }
    }

    #[tokio::test]
    async fn rejects_unsafe_urls() {
        for url in [
            "file:///tmp/x",
            "ftp://example.com",
            "http://user:pass@8.8.8.8",
            "http://8.8.8.8/?q=1",
            "http://127.0.0.1:11434",
            "http://[::1]:11434",
            "http://10.0.0.5",
            "http://169.254.169.254",
            "http://localhost:8080",
        ] {
            let result =
                Endpoint::new(url, "x", NetworkAccess::PublicOnly, Duration::from_secs(1)).await;
            assert!(result.is_err(), "{url} should be rejected");
        }
    }

    #[tokio::test]
    async fn rejects_zero_timeout() {
        let result = Endpoint::new(
            "https://8.8.8.8",
            "x",
            NetworkAccess::PublicOnly,
            Duration::ZERO,
        )
        .await;
        assert!(matches!(result, Err(NetError::InvalidUrl)));
    }

    #[tokio::test]
    async fn posts_json_and_parses_reply() {
        let port = serve_once(http(
            "200 OK",
            "Content-Type: application/json\r\n",
            "{\"ok\":1}",
        ))
        .await;
        let reply = local(port)
            .await
            .post_json(&json!({"a": 1}), None)
            .await
            .unwrap();
        assert_eq!(reply, json!({"ok": 1}));
    }

    #[tokio::test]
    async fn never_follows_redirects() {
        let port = serve_once(http(
            "302 Found",
            "Location: http://127.0.0.1:1/elsewhere\r\n",
            "",
        ))
        .await;
        let error = local(port)
            .await
            .post_json(&json!({}), None)
            .await
            .unwrap_err();
        assert!(matches!(error, NetError::Status(302)), "{error}");
    }

    #[tokio::test]
    async fn error_bodies_are_not_surfaced() {
        let port = serve_once(http("500 Internal Server Error", "", "secret-sk-123")).await;
        let error = local(port)
            .await
            .post_json(&json!({}), None)
            .await
            .unwrap_err();
        assert!(!error.to_string().contains("secret-sk-123"));
        assert!(matches!(error, NetError::Status(500)));
    }

    #[tokio::test]
    async fn enforces_response_size_limit() {
        let port = serve_once(http("200 OK", "", &format!("\"{}\"", "x".repeat(2_000)))).await;
        let error = local(port)
            .await
            .with_max_response_bytes(100)
            .post_json(&json!({}), None)
            .await
            .unwrap_err();
        assert!(matches!(error, NetError::TooLarge));
    }

    fn secret(value: &str) -> SecretString {
        SecretString::from(value.to_owned())
    }

    #[tokio::test]
    async fn routes_requests_through_the_proxy() {
        let (proxy_port, request) = serve_capture(http(
            "200 OK",
            "Content-Type: application/json\r\n",
            "{\"via\":\"proxy\"}",
        ))
        .await;
        // The target is a public literal address; nothing connects to it.
        let endpoint = Endpoint::new_via_proxy(
            "http://8.8.8.8",
            "echo",
            NetworkAccess::PublicOnly,
            Duration::from_secs(5),
            &secret(&format!("http://127.0.0.1:{proxy_port}")),
        )
        .await
        .unwrap();
        let reply = endpoint.post_json(&json!({}), None).await.unwrap();
        assert_eq!(reply, json!({"via": "proxy"}));
        let request = request.await.unwrap();
        assert!(
            request.starts_with("POST http://8.8.8.8/echo "),
            "{request}"
        );
    }

    #[tokio::test]
    async fn proxy_does_not_bypass_target_checks() {
        for target in [
            "http://127.0.0.1:9",
            "http://10.0.0.5",
            "http://169.254.169.254",
            "http://localhost:9",
        ] {
            let result = Endpoint::new_via_proxy(
                target,
                "x",
                NetworkAccess::PublicOnly,
                Duration::from_secs(1),
                &secret("http://127.0.0.1:3128"),
            )
            .await;
            assert!(
                matches!(result, Err(NetError::NonPublicAddress)),
                "{target} must still be rejected"
            );
        }
    }

    #[tokio::test]
    async fn rejects_unusable_proxy_urls_without_echoing_them() {
        for proxy in [
            "socks5://127.0.0.1:1080",
            "file:///x",
            "not a url",
            "http://",
        ] {
            let error = match Endpoint::new_via_proxy(
                "https://8.8.8.8",
                "x",
                NetworkAccess::PublicOnly,
                Duration::from_secs(1),
                &secret(proxy),
            )
            .await
            {
                Err(error) => error,
                Ok(_) => panic!("{proxy} should be rejected"),
            };
            assert!(matches!(error, NetError::InvalidProxy), "{proxy}");
            assert!(!error.to_string().contains(proxy));
        }
    }
}
