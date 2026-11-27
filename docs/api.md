# HTTP API (v1)

`cargo run -p agentic-ad-api -- --config config.toml` (see `config.example.toml`).
Helpers: `api gen-key` prints a new random key and its SHA-256; `api hash-key`
hashes a key read from stdin.

## Authentication

`Authorization: Bearer <key>`. Keys live in server config as SHA-256 hashes,
each mapped to one tenant. The tenant is **never** read from the body, path or
query; request bodies reject unknown fields, so a `tenant_id` field is a 400.
Missing, malformed and wrong keys return the same 401. Authentication sits
behind the `Authenticator` trait so JWT can replace static keys later.

## Endpoints

| Method | Path | Body | Success |
| --- | --- | --- | --- |
| GET | `/healthz` | - | 200 `{"status":"ok"}` (no auth) |
| POST | `/v1/documents` | `{"doc_id"?, "kind", "text"}` | 201 `{"doc_id","chunks"}` |
| DELETE | `/v1/documents/{doc_id}` | - | 204 (also when the id does not exist or belongs to another tenant) |
| POST | `/v1/brand-profile` | `{"focus"?}` | 200 brand profile JSON |
| GET | `/v1/documents` | - | 200 `{"documents":[{"doc_id","kind","chunks","embedding_model_ids"}],"truncated"}` |
| GET | `/v1/settings` | - | 200 `{"embedding":{"id","dimensions"},"llm":{"id"},"limits":{...}}` |

`GET /v1/documents` lists only the caller's tenant, sorted by `doc_id`, as metadata only (never text).
It scans at most 500 documents / ~50,000 chunks and sets `truncated` if more exist. There is no
created-at field because none is stored. `GET /v1/settings` is read-only and returns provider ids
(for example `api:openai-compatible:<model>`), the embedding size and size limits: no URLs, keys
or environment variable names. All `/v1/*` responses are sent with `Cache-Control: no-store`.

`kind` is `product`, `brand_voice`, `campaign` or `other`. `doc_id` is 1-128 of
`A-Z a-z 0-9 _ -`; if omitted a UUID v4 is generated. Re-uploading a `doc_id`
replaces that tenant's document.

## Serving the web UI

Set `[ui] static_dir = "web/dist"` (a directory containing `index.html`, from `npm run build` in
`web/`) and the api binary serves the UI from the same origin, so no CORS is needed. The UI has no
client-side routes, so there is no "index.html for unknown paths" fallback. Every `/v1/*` path is
an API route or a JSON 404 and can never reach the static files; API authentication and rate
limits are unchanged. UI responses carry `Content-Security-Policy` (same-origin scripts, styles
and `connect-src` only; no inline code, framing, plugins or `<base>`), `Referrer-Policy:
no-referrer` and `X-Frame-Options: DENY`. The UI is off by default. To use a UI served from
another origin instead, list that origin under `cors.allowed_origins` and allow the API origin
in that host's `connect-src`.

## Errors

Always `{"error":{"code","message"}}` with fixed messages: `unauthorized` 401,
`bad_request` 400, `not_found` 404, `method_not_allowed` 405, `request_timeout`
408, `payload_too_large` 413, `unsupported_media_type` 415, `rate_limited` 429
(with `Retry-After`), `upstream_error` 502, `overloaded` and
`storage_unavailable` 503, `internal_error` 500. Provider response bodies,
URLs, keys and internal error text are logged at most as sanitized messages on
the server and never returned.

## Limits

Body size, per-request timeout, global concurrency, a per-key bucket (default
60/min, burst 10), a stricter per-key bucket for `/v1/brand-profile` (10/min,
burst 3) and one global bucket for failed authentication. No client address is
trusted (`X-Forwarded-For` is ignored). Put a reverse proxy in front for
per-IP limits and TLS. CORS allows no origin unless `cors.allowed_origins`
lists exact origins.

## Providers and outbound requests

Embedding and LLM providers come from server config; base URLs are never taken
from requests. Provider keys are read from the environment variables named in
config. All outbound HTTP goes through `crates/net`, which resolves hostnames
and rejects non-public addresses (unless `allow_private_network` is set),
pins the resolved addresses, never follows redirects and bounds time and size.

Environment proxy variables (`HTTP_PROXY` and friends) are ignored. A proxy is
used only if `proxy_url_env` in `[embedding]` or `[llm]` names an environment
variable holding an `http(s)` proxy URL (it may contain credentials, so it is
never read from the file). The target URL is still validated and resolved
locally and non-public targets are rejected, but the proxy resolves the name
itself when it connects, so DNS pinning is then the proxy's responsibility.

## Logging

Request logs record method, route template, status, latency and tenant id.
They never include the URI, query string, headers or bodies.
