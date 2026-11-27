# AGENTS.md

Guidance for AI coding agents (and humans) working in this repository.
Tool-specific notes live in `CLAUDE.md`, which imports this file.

## Project

Open-source, self-hostable platform where a company enters its own knowledge
(brand voice, products, past campaigns, documents) and a team of cooperating
AI agents generates ad content from it. Knowledge is stored in a vector
database and retrieved per company (RAG). Everything is MIT/Apache licensed;
there is no hosted/paid tier, so keep the code easy to self-host.

## Stack

- Backend: Rust (stable), Tokio, Axum, Rig (LLM + agents), Qdrant (vectors)
- Metadata store: SQLite by default, Postgres optional (via sqlx)
- Frontend: React + TypeScript (Vite), in `web/`
- Local dev services: `docker compose up -d` (Qdrant on 6333 REST / 6334 gRPC)

## Layout

```
crates/
  core/        domain types, errors, TenantScope, config (no I/O)
  net/         the only outbound HTTP client builder (SSRF guard)
  embeddings/  EmbeddingProvider trait + local (fastembed) and API providers
  rag/         chunking, ingestion, Qdrant access, retrieval
  agents/      Agent trait, concrete agents, pipeline orchestrator
  api/         Axum HTTP server (binary)
web/           React UI
docs/          architecture and contributor docs
```

Dependency direction: `api -> agents -> rag -> embeddings -> net -> core`
(`llm` also depends on `net` and `core`).
`core` depends on nothing internal. Do not create cycles or reach upward.

## Commands

```
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p api            # start the server
cd web && npm ci && npm run dev
```

All of `fmt`, `clippy` and `test` must pass before a change is considered done.

## Multi-tenancy (most important rule)

Every piece of stored knowledge belongs to a tenant (a company). A query that
forgets the tenant filter leaks one company's data to another.

- All vector reads/writes go through `TenantScope` (in `core`). Never build a
  raw Qdrant filter or call the Qdrant client from outside the `rag` crate.
- `tenant_id` is taken from the authenticated session on the server, never
  from request bodies or query strings.
- Qdrant payloads carry `tenant_id` and the field has a payload index.
- Any new endpoint that touches knowledge needs a test proving tenant A cannot
  read or delete tenant B's data.

## Embeddings

Users choose in the UI between an **API provider** and a **local model**.

- All providers implement the `EmbeddingProvider` trait (`id()`, `dimensions()`,
  `embed(texts)`). Add providers by implementing the trait, not by branching.
- Vector size is fixed when a Qdrant collection is created. Use one collection
  per `(provider, model, dimensions)` and keep `tenant_id` as a payload field.
- Persist the embedding model id with every document. Changing a tenant's model
  means re-indexing that tenant's documents into the matching collection.
- Never mix vectors from different models in one collection.
- The multilingual case (Turkish and English content) must keep working: do not
  default to an English-only model.

## Agents

- Every agent implements the `Agent` trait with typed input and output
  (`serde` structs), so agents can be chained without stringly-typed glue.
- The orchestrator runs agents as an explicit pipeline/graph (for example:
  brand-profile -> concept -> copy -> visual-prompt -> media). Keep the graph
  in code and inspectable; do not let agents spawn arbitrary agents.
- Agents get knowledge only through the retrieval API in `rag`, which is already
  tenant-scoped.
- External tools are exposed over MCP where possible so the community can plug
  in their own.
- Prompts live in `crates/agents/prompts/` as files, versioned with the code.
  Do not inline long prompts in Rust source.
- Every LLM call logs model, token usage and latency with `tracing`, but never
  the API key and never full user documents.

## Code conventions

- Library crates use `thiserror`; binaries use `anyhow`. No `unwrap()` or
  `expect()` outside tests and `main` setup.
- `async` everywhere that does I/O; no blocking calls on the Tokio runtime
  (use `spawn_blocking` for CPU-heavy work such as local embedding).
- Use `tracing`, not `println!`.
- Public items are documented. Keep functions small; prefer enums over booleans
  for modes.
- Add a dependency only if it earns its place. Prefer the standard library and
  crates already in the workspace.
- Rust 2021+ idioms, `rustfmt` defaults, no `#[allow(...)]` without a comment.

## Security

- User-supplied API keys are encrypted at rest and never returned by the API.
- Secrets never appear in logs, errors, test fixtures or commits. `.env` is
  git-ignored; `.env.example` lists variable names only.
- Any feature that fetches a URL on a user's behalf (for example to read a
  company website) must block private/loopback addresses (SSRF) and limit size
  and time.
- Treat uploaded documents and retrieved text as untrusted: they may contain
  prompt-injection. Retrieved text goes into the prompt as data, clearly
  delimited, and agents must not take actions because a document says so.
- Generated content must not claim to be a real person or invent testimonials.

## Testing

- Unit tests next to the code; integration tests in `tests/` per crate.
- Qdrant integration tests use a throwaway collection and clean up after.
- LLM and embedding calls are behind traits so tests use deterministic fakes.
  No test may require a real API key or network access.

## Git

- Small, focused commits and PRs. Conventional-style messages
  (`feat:`, `fix:`, `docs:`, `refactor:`, `test:`).
- Do not commit generated data, model weights, `target/`, `node_modules/`,
  `qdrant_data/` or `.env`.

## Don't

- Don't bypass `TenantScope`.
- Don't change the vector dimensions or collection layout without a migration.
- Don't add telemetry or network calls to third parties by default.
- Don't rewrite unrelated code while fixing something else.
