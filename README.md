# agentic-ad-rag

Open-source, self-hostable platform: a company enters its own knowledge (brand
voice, products, past campaigns, documents) and a pipeline of cooperating AI
agents generates ad content from it, using per-company RAG on Qdrant.

Status: early scaffold. See `AGENTS.md` for architecture and rules.

## Quick start

```
docker compose up -d      # Qdrant
cargo test --workspace
cargo run -p agentic-ad-api -- --config config.toml   # see config.example.toml, docs/api.md
cd web && npm ci && npm run dev                        # web UI, see docs/ui.md
```

## Layout

- `crates/core` domain types, `TenantScope`
- `crates/net` guarded outbound HTTP (SSRF rules in one place)
- `crates/embeddings` `EmbeddingProvider` trait (API or local models)
- `crates/rag` chunking, ingestion, tenant-scoped Qdrant retrieval
- `crates/agents` agent trait and pipeline orchestrator
- `crates/api` Axum server
- `web/` React + TypeScript (Vite) UI, see `docs/ui.md`

## License

MIT OR Apache-2.0
