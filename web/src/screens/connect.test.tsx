import { screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { SETTINGS, TEST_KEY, connectWith, errorResponse, jsonResponse, makeFetch, renderApp, serverRoutes } from '../test/helpers';

function storedValues(): string {
  const values: string[] = [];
  for (const storage of [localStorage, sessionStorage]) {
    for (let index = 0; index < storage.length; index += 1) {
      const key = storage.key(index);
      if (key !== null) values.push(`${key}=${storage.getItem(key) ?? ''}`);
    }
  }
  return values.join('\n');
}

describe('Connect screen', () => {
  it('shows the form and no navigation before connecting', () => {
    renderApp(makeFetch({}));
    expect(screen.getByRole('heading', { name: /connect to your server/i })).toBeInTheDocument();
    expect(screen.getByLabelText(/api base url/i)).toBeInTheDocument();
    expect(screen.getByLabelText(/^api key$/i)).toHaveAttribute('type', 'password');
    expect(screen.queryByRole('navigation')).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /disconnect/i })).not.toBeInTheDocument();
  });

  it('checks health, then verifies the key, then shows the settings', async () => {
    const fetchFn = makeFetch(serverRoutes());
    const { user } = renderApp(fetchFn);
    await connectWith(user, screen);

    expect(await screen.findByRole('heading', { name: /^knowledge$/i })).toBeInTheDocument();
    expect(screen.getByText(/connected to this server/i)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /disconnect/i })).toBeInTheDocument();
    expect(fetchFn.mock.calls.slice(0, 2).map(([url]) => url)).toEqual(['/healthz', '/v1/settings']);
    expect(new Headers(fetchFn.mock.calls[0]?.[1]?.headers).has('Authorization')).toBe(false);
    expect(new Headers(fetchFn.mock.calls[1]?.[1]?.headers).get('Authorization')).toBe(`Bearer ${TEST_KEY}`);
    // The form (and the typed key) is gone from the page.
    expect(screen.queryByLabelText(/^api key$/i)).not.toBeInTheDocument();
  });

  it('keeps the key in memory only by default', async () => {
    const { user } = renderApp(makeFetch(serverRoutes()));
    await connectWith(user, screen, { baseUrl: 'https://api.example.com' });
    // The page uses a stubbed fetch, so the address is only validated, not called.
    await screen.findByRole('button', { name: /disconnect/i });
    expect(storedValues()).not.toContain(TEST_KEY);
    expect(sessionStorage.length).toBe(0);
    // The non-secret address is remembered for next time.
    expect(localStorage.getItem('adrag.baseUrl')).toBe('https://api.example.com');
  });

  it('saves the key in sessionStorage only when asked, never in localStorage', async () => {
    const { user } = renderApp(makeFetch(serverRoutes()));
    await connectWith(user, screen, { remember: true });
    await screen.findByRole('button', { name: /disconnect/i });
    expect(sessionStorage.getItem('adrag.session')).toContain(TEST_KEY);
    for (let index = 0; index < localStorage.length; index += 1) {
      const key = localStorage.key(index) ?? '';
      expect(localStorage.getItem(key) ?? '').not.toContain(TEST_KEY);
    }
  });

  it('disconnect returns to the form and clears the saved session', async () => {
    const { user } = renderApp(makeFetch(serverRoutes()));
    await connectWith(user, screen, { remember: true });
    await user.click(await screen.findByRole('button', { name: /disconnect/i }));
    expect(await screen.findByLabelText(/^api key$/i)).toHaveValue('');
    expect(sessionStorage.length).toBe(0);
    expect(screen.queryByRole('heading', { name: /server settings/i })).not.toBeInTheDocument();
  });

  it('restores a saved tab session at start-up', async () => {
    sessionStorage.setItem('adrag.session', JSON.stringify({ baseUrl: '', apiKey: TEST_KEY }));
    const fetchFn = makeFetch(serverRoutes());
    renderApp(fetchFn);
    expect(await screen.findByRole('button', { name: /disconnect/i })).toBeInTheDocument();
    expect(screen.queryByLabelText(/^api key$/i)).not.toBeInTheDocument();
  });

  it('drops a saved session the server no longer accepts', async () => {
    sessionStorage.setItem('adrag.session', JSON.stringify({ baseUrl: '', apiKey: 'revoked-key' }));
    renderApp(makeFetch(serverRoutes()));
    expect(await screen.findByLabelText(/^api key$/i)).toBeInTheDocument();
    await waitFor(() => expect(sessionStorage.length).toBe(0));
  });

  it('shows a clear error for a rejected key and stays on the form', async () => {
    const { user } = renderApp(makeFetch(serverRoutes()));
    await connectWith(user, screen, { key: 'wrong-key' });
    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent(/did not accept this api key/i);
    expect(alert).not.toHaveTextContent(/server text that must never be shown/);
    expect(screen.getByLabelText(/^api key$/i)).toBeInTheDocument();
    expect(sessionStorage.length).toBe(0);
  });

  it('shows a network error without echoing the address or key', async () => {
    const fetchFn = makeFetch({
      'GET /healthz': () => {
        throw new TypeError(`connect ECONNREFUSED internal-host ${TEST_KEY}`);
      },
    });
    const { user } = renderApp(fetchFn);
    await connectWith(user, screen);
    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent(/cannot reach the server/i);
    expect(document.body.textContent).not.toContain('internal-host');
    expect(document.body.textContent).not.toContain(TEST_KEY);
  });

  it('shows the retry delay when rate limited', async () => {
    const fetchFn = makeFetch(
      serverRoutes({ 'GET /v1/settings': () => errorResponse(429, 'rate_limited', { 'Retry-After': '7' }) }),
    );
    const { user } = renderApp(fetchFn);
    await connectWith(user, screen);
    expect(await screen.findByRole('alert')).toHaveTextContent(/try again in 7 s/i);
  });

  it('validates the address and key before any request', async () => {
    const fetchFn = makeFetch(serverRoutes());
    const { user } = renderApp(fetchFn);
    await connectWith(user, screen, { baseUrl: 'ftp://example.com' });
    expect(await screen.findByRole('alert')).toHaveTextContent(/http:\/\/ or https:\/\//i);
    expect(fetchFn).not.toHaveBeenCalled();

    const input = screen.getByLabelText(/api base url/i);
    await user.clear(input);
    await user.clear(screen.getByLabelText(/^api key$/i));
    await user.click(screen.getByRole('button', { name: /^connect$/i }));
    expect(await screen.findByRole('alert')).toHaveTextContent(/enter your api key/i);
    expect(fetchFn).not.toHaveBeenCalled();
  });

  it('submits with the Enter key', async () => {
    const { user } = renderApp(makeFetch(serverRoutes()));
    await user.type(screen.getByLabelText(/^api key$/i), `${TEST_KEY}{Enter}`);
    expect(await screen.findByRole('button', { name: /disconnect/i })).toBeInTheDocument();
  });
});

describe('Settings screen', () => {
  it('shows provider names and limits read-only', async () => {
    const { user } = renderApp(makeFetch(serverRoutes()));
    await connectWith(user, screen);
    await user.click(await screen.findByRole('button', { name: /^settings$/i }));
    await screen.findByRole('button', { name: /disconnect/i });

    const embedding = screen.getByRole('heading', { name: /embedding model/i }).closest('section');
    expect(embedding).not.toBeNull();
    const scoped = within(embedding as HTMLElement);
    expect(scoped.getByText('API provider')).toBeInTheDocument();
    expect(scoped.getByText('openai-compatible')).toBeInTheDocument();
    expect(scoped.getByText('text-embedding-3-small')).toBeInTheDocument();
    expect(scoped.getByText(String(SETTINGS.embedding.dimensions))).toBeInTheDocument();
    expect(screen.getByText('1 MiB')).toBeInTheDocument();
    expect(screen.getByText('2 MiB')).toBeInTheDocument();
    expect(screen.getByText(/read-only for now/i)).toBeInTheDocument();
    expect(screen.queryByRole('textbox')).not.toBeInTheDocument();
    expect(screen.queryByRole('combobox')).not.toBeInTheDocument();
  });

  it('renders server-supplied names as text, never as HTML', async () => {
    const hostile = 'api:<img src=x onerror=alert(1)>:<b>bold</b>';
    const fetchFn = makeFetch(
      serverRoutes({
        'GET /v1/settings': () =>
          jsonResponse({ ...SETTINGS, llm: { id: hostile } }),
      }),
    );
    const { user, container } = renderApp(fetchFn);
    await connectWith(user, screen);
    await user.click(await screen.findByRole('button', { name: /^settings$/i }));
    await screen.findByRole('button', { name: /disconnect/i });
    expect(container.querySelector('img')).toBeNull();
    expect(container.querySelector('b')).toBeNull();
    expect(screen.getAllByText(/<img src=x onerror=alert\(1\)>/).length).toBeGreaterThan(0);
  });
});
