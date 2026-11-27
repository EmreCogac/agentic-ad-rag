# Web UI

A small React + TypeScript + Vite app in `web/` for the HTTP API (see `api.md`).
Screens: **Connect** (API address and key), **Knowledge** (add, list and delete
documents), **Brand profile** (run the agent, view the result) and **Settings**
(read-only provider names and limits; choosing providers comes later).

## Run it

Development, with the API on `127.0.0.1:8080`:

```
cargo run -p agentic-ad-api -- --config config.toml
cd web
npm ci
npm run dev          # http://127.0.0.1:5173
```

The dev server proxies `/v1` and `/healthz` to the API (`web/vite.config.ts`), so
the UI and API share one origin and no CORS is needed. Leave "API base URL"
empty on the Connect screen.

Production, served by the api binary (same origin, no CORS):

```
cd web && npm ci && npm run build        # writes web/dist
# config.toml:  [ui]  static_dir = "web/dist"
cargo run -p agentic-ad-api -- --config config.toml
```

A UI hosted somewhere else also works: type the API address on the Connect
screen, add the UI's origin to `cors.allowed_origins` on the server, and allow
the API origin in that host's `connect-src`.

Checks: `npm run lint`, `npm run typecheck`, `npm test`, `npm run build`.

## Where the API key lives

| Where | Persistence | Risk |
| --- | --- | --- |
| Memory only (**default**) | Gone on reload or tab close | Readable by script running in the page while it is open |
| `sessionStorage` (opt-in checkbox) | Survives reloads in that tab, gone when the tab closes | Same, plus readable by any script on the origin until the tab closes |
| `localStorage` | Survives restarts | Never used for the key |

The key is held in a private field of the API client and sent only in the
`Authorization` header. It is never put in a URL, never logged (lint forbids
`console`), and never copied into error messages. Disconnecting clears it, and
a saved session that the server rejects is deleted. The (non-secret) API
address is remembered in `localStorage`.

## Security rules in the code

- Document text, ids, model names and model output are rendered as React text
  nodes. No `dangerouslySetInnerHTML`, `innerHTML` or Markdown rendering;
  ESLint and a test (`src/test/security.test.ts`) enforce this, and component
  tests render hostile strings.
- No third-party scripts, fonts, analytics or remote assets. The theme is
  applied by `public/theme-init.js` (an external file) so the Content Security
  Policy can forbid inline scripts; there are no inline styles either.
- Requests use `credentials: 'omit'`, `cache: 'no-store'`,
  `referrerPolicy: 'no-referrer'` and `redirect: 'error'` (a redirect would
  forward the key).
- Errors show a fixed, translated message chosen by the server's error code.
  Server text, URLs and response bodies are never displayed.
- Uploads never include a tenant: the server takes it from the API key.

When the api binary serves the UI it sends
`Content-Security-Policy: default-src 'self'; script-src 'self'; style-src 'self';
img-src 'self' data:; connect-src 'self'; object-src 'none'; base-uri 'none';
frame-ancestors 'none'; form-action 'self'`, plus `Referrer-Policy: no-referrer`,
`X-Frame-Options: DENY` and `X-Content-Type-Options: nosniff`. Another static
host should send an equivalent policy.

## Code layout

- `src/api/client.ts` typed client, error codes, address validation.
- `src/state/` connection (verify key, restore tab session), storage, documents
  hook, brand-profile result store.
- `src/screens/` one file per screen; `src/components/` shared UI.
- `src/i18n/en.ts` every user-visible string. To add Turkish, create
  `src/i18n/tr.ts` exporting an object of type `Messages` (the compiler lists
  missing keys) and pass it to `<I18nProvider messages={tr}>`.
- Tests sit next to the code and use a fake `fetch`; none touches a network.
