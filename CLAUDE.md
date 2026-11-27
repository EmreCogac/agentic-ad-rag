@AGENTS.md

# Claude Code notes

The shared project rules are in `AGENTS.md` (imported above). This file only
adds what is specific to working with Claude Code.

## Workflow

- Before saying a task is done, run `cargo fmt --all`, `cargo clippy --workspace
  --all-targets -- -D warnings` and `cargo test --workspace`, and report the
  actual result. If you could not run something, say so.
- For changes that touch more than one crate, or anything in `TenantScope`,
  the embedding layout or the agent pipeline, write a short plan first and wait
  for approval.
- Read the existing code in the affected crate before adding new abstractions.
  Follow its patterns instead of introducing a second style.
- Prefer the smallest change that solves the problem. Do not refactor unrelated
  code in the same change.

## Ask first

- Adding or upgrading a dependency.
- Changing Qdrant collection layout, vector dimensions or payload fields.
- Anything that sends data to an external service.
- Deleting files, data or Docker volumes.

## Never run

- `docker system prune -a`, `docker volume prune` or anything that removes
  volumes: `qdrant_data/` holds real ingested knowledge during development.
- `git push --force`, or any push or PR, unless explicitly asked.
- Commands that print or upload `.env` contents.

## Environment

- The primary dev machine is Windows (PowerShell, MSVC toolchain). Write shell
  snippets for PowerShell unless a file is clearly for Linux/CI, and use
  forward-slash paths in code and config.
- Disk space on the dev machine is tight: avoid creating large artifacts, and
  mention it when a step downloads models or builds large images.

## Writing

- Code, comments, commit messages and docs are in English (open-source
  community). Conversation with the maintainer may be in Turkish.
- Keep answers short and direct; list changed files and how you verified them.
