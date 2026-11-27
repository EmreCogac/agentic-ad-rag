import { render } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { vi } from 'vitest';
import App from '../App';
import type { FetchFn, Settings } from '../api/client';
import { I18nProvider } from '../i18n';
import { ConnectionProvider } from '../state/connection';

export const TEST_KEY = 'test-api-key-SECRET-123';

export const SETTINGS: Settings = {
  embedding: { id: 'api:openai-compatible:text-embedding-3-small', dimensions: 1536 },
  llm: { id: 'api:openai-compatible:gpt-4o-mini' },
  limits: { max_document_bytes: 1_048_576, max_body_bytes: 2_097_152 },
};

export function jsonResponse(body: unknown, init: ResponseInit = {}): Response {
  return new Response(JSON.stringify(body), {
    status: 200,
    headers: { 'Content-Type': 'application/json' },
    ...init,
  });
}

export function errorResponse(status: number, code: string, headers: Record<string, string> = {}): Response {
  return jsonResponse({ error: { code, message: 'server text that must never be shown' } }, { status, headers });
}

export type Handler = (init: RequestInit, url: string) => Response | Promise<Response>;

/**
 * A fake `fetch`: routes are keyed `"METHOD /path"` (query strings ignored).
 * Unrouted calls fail loudly so a test can never reach a real network.
 */
export function makeFetch(routes: Record<string, Handler>) {
  return vi.fn<FetchFn>(async (input, init = {}) => {
    const url = new URL(input, 'http://localhost');
    const method = init.method ?? 'GET';
    const key = `${method} ${url.pathname}`;
    // A route ending in "/*" matches any single trailing path segment.
    const wildcard = `${method} ${url.pathname.slice(0, url.pathname.lastIndexOf('/'))}/*`;
    const handler = routes[key] ?? routes[wildcard];
    if (handler === undefined) throw new Error(`unexpected request: ${key}`);
    return handler(init, input);
  });
}

/** Routes for a server that accepts TEST_KEY. */
export function serverRoutes(extra: Record<string, Handler> = {}): Record<string, Handler> {
  return {
    'GET /healthz': () => jsonResponse({ status: 'ok' }),
    'GET /v1/settings': (init) =>
      new Headers(init.headers).get('Authorization') === `Bearer ${TEST_KEY}`
        ? jsonResponse(SETTINGS)
        : errorResponse(401, 'unauthorized'),
    'GET /v1/documents': () => jsonResponse({ documents: [], truncated: false }),
    ...extra,
  };
}

export function renderApp(fetchFn: FetchFn) {
  const user = userEvent.setup();
  const view = render(
    <I18nProvider>
      <ConnectionProvider fetchFn={fetchFn}>
        <App />
      </ConnectionProvider>
    </I18nProvider>,
  );
  return { user, ...view };
}

/** Fill the Connect form and submit it. */
export async function connectWith(
  user: ReturnType<typeof userEvent.setup>,
  screen: typeof import('@testing-library/react').screen,
  options: { key?: string; baseUrl?: string; remember?: boolean } = {},
) {
  if (options.baseUrl !== undefined) {
    const input = screen.getByLabelText(/api base url/i);
    await user.clear(input);
    await user.type(input, options.baseUrl);
  }
  await user.type(screen.getByLabelText(/^api key$/i), options.key ?? TEST_KEY);
  if (options.remember === true) await user.click(screen.getByLabelText(/keep me connected/i));
  await user.click(screen.getByRole('button', { name: /^connect$/i }));
}
