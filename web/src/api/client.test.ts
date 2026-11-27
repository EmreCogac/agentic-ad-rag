import { afterEach, describe, expect, it, vi } from 'vitest';
import { errorResponse, jsonResponse, makeFetch, SETTINGS, TEST_KEY } from '../test/helpers';
import { ApiClient, ApiClientError, isMixedContent, isValidDocId, normalizeBaseUrl } from './client';

afterEach(() => vi.useRealTimers());

function clientWith(fetchFn: ReturnType<typeof makeFetch>, baseUrl = '') {
  return new ApiClient({ baseUrl, apiKey: TEST_KEY, fetchFn });
}

async function failure(promise: Promise<unknown>): Promise<ApiClientError> {
  try {
    await promise;
  } catch (error) {
    if (error instanceof ApiClientError) return error;
    throw error;
  }
  throw new Error('expected the call to fail');
}

describe('normalizeBaseUrl', () => {
  it('treats empty input as the same origin', () => {
    expect(normalizeBaseUrl('')).toEqual({ ok: true, url: '' });
    expect(normalizeBaseUrl('   ')).toEqual({ ok: true, url: '' });
  });

  it('accepts http(s) URLs and strips trailing slashes', () => {
    expect(normalizeBaseUrl('https://api.example.com/')).toEqual({ ok: true, url: 'https://api.example.com' });
    expect(normalizeBaseUrl(' http://localhost:8080 ')).toEqual({ ok: true, url: 'http://localhost:8080' });
    expect(normalizeBaseUrl('https://example.com/api//')).toEqual({ ok: true, url: 'https://example.com/api' });
  });

  it('rejects other schemes, credentials, queries and fragments', () => {
    for (const bad of [
      'ftp://example.com',
      'javascript:alert(1)',
      'file:///etc/passwd',
      'not a url',
      '//example.com',
      'https://user:pass@example.com',
      'https://example.com/?token=1',
      'https://example.com/#frag',
    ]) {
      expect(normalizeBaseUrl(bad), bad).toEqual({ ok: false });
    }
  });
});

describe('isMixedContent', () => {
  it('flags only plain-http, non-loopback APIs on https pages', () => {
    expect(isMixedContent('http://api.example.com', 'https:')).toBe(true);
    expect(isMixedContent('https://api.example.com', 'https:')).toBe(false);
    expect(isMixedContent('http://localhost:8080', 'https:')).toBe(false);
    expect(isMixedContent('http://api.example.com', 'http:')).toBe(false);
    expect(isMixedContent('', 'https:')).toBe(false);
  });
});

describe('ApiClient requests', () => {
  it('sends the key only in the Authorization header and never in a URL', async () => {
    const fetchFn = makeFetch({
      'GET /v1/settings': () => jsonResponse(SETTINGS),
    });
    const settings = await clientWith(fetchFn, 'https://api.example.com').settings();
    expect(settings).toEqual(SETTINGS);
    const [url, init] = fetchFn.mock.calls[0] ?? [];
    expect(url).toBe('https://api.example.com/v1/settings');
    expect(String(url)).not.toContain(TEST_KEY);
    expect(new Headers(init?.headers).get('Authorization')).toBe(`Bearer ${TEST_KEY}`);
  });

  it('does not send the key to /healthz', async () => {
    const fetchFn = makeFetch({ 'GET /healthz': () => jsonResponse({ status: 'ok' }) });
    await clientWith(fetchFn).health();
    const [, init] = fetchFn.mock.calls[0] ?? [];
    expect(new Headers(init?.headers).has('Authorization')).toBe(false);
  });

  it('uses relative URLs for the same origin', async () => {
    const fetchFn = makeFetch({ 'GET /v1/settings': () => jsonResponse(SETTINGS) });
    await clientWith(fetchFn, '').settings();
    expect(fetchFn.mock.calls[0]?.[0]).toBe('/v1/settings');
  });

  it('never sends cookies, caches, referrers, and refuses redirects', async () => {
    const fetchFn = makeFetch({ 'GET /v1/settings': () => jsonResponse(SETTINGS) });
    await clientWith(fetchFn).settings();
    const init = fetchFn.mock.calls[0]?.[1];
    expect(init).toMatchObject({
      credentials: 'omit',
      cache: 'no-store',
      redirect: 'error',
      referrerPolicy: 'no-referrer',
    });
  });

  it('keeps the key out of the client object and its serialization', () => {
    const client = clientWith(makeFetch({}));
    expect(JSON.stringify(client)).not.toContain(TEST_KEY);
    expect(String(client)).not.toContain(TEST_KEY);
    expect(Object.values(client).join(',')).not.toContain(TEST_KEY);
  });
});

describe('ApiClient errors', () => {
  it('maps the standard error shape to a code without copying server text', async () => {
    const fetchFn = makeFetch({ 'GET /v1/settings': () => errorResponse(401, 'unauthorized') });
    const error = await failure(clientWith(fetchFn).settings());
    expect(error.code).toBe('unauthorized');
    expect(error.status).toBe(401);
    expect(error.message).toBe('unauthorized');
    expect(JSON.stringify(error)).not.toContain('server text');
  });

  it.each([
    [413, 'payload_too_large'],
    [429, 'rate_limited'],
    [502, 'upstream_error'],
    [503, 'storage_unavailable'],
    [404, 'not_found'],
  ])('maps %i %s', async (status, code) => {
    const fetchFn = makeFetch({ 'GET /v1/settings': () => errorResponse(status, code) });
    const error = await failure(clientWith(fetchFn).settings());
    expect(error.code).toBe(code);
    expect(error.status).toBe(status);
  });

  it('reads Retry-After from rate-limit responses', async () => {
    const fetchFn = makeFetch({
      'GET /v1/settings': () => errorResponse(429, 'rate_limited', { 'Retry-After': '3' }),
    });
    const error = await failure(clientWith(fetchFn).settings());
    expect(error.retryAfterSeconds).toBe(3);
  });

  it('treats unknown codes and non-JSON error pages as unknown', async () => {
    const odd = makeFetch({ 'GET /v1/settings': () => errorResponse(500, 'something_new') });
    expect((await failure(clientWith(odd).settings())).code).toBe('unknown');
    const html = makeFetch({
      'GET /v1/settings': () => new Response('<html>Bad gateway sk-leak</html>', { status: 502 }),
    });
    const error = await failure(clientWith(html).settings());
    expect(error.code).toBe('unknown');
    expect(error.status).toBe(502);
    expect(JSON.stringify(error)).not.toContain('sk-leak');
  });

  it('rejects malformed success bodies', async () => {
    const wrongShape = makeFetch({ 'GET /v1/settings': () => jsonResponse({ embedding: 1 }) });
    expect((await failure(clientWith(wrongShape).settings())).code).toBe('invalid_response');
    const notJson = makeFetch({ 'GET /v1/settings': () => new Response('nope', { status: 200 }) });
    expect((await failure(clientWith(notJson).settings())).code).toBe('invalid_response');
  });

  it('reports network failures without leaking the key or URL', async () => {
    const fetchFn = makeFetch({
      'GET /v1/settings': () => {
        throw new TypeError(`Failed to fetch https://internal-host/?k=${TEST_KEY}`);
      },
    });
    const error = await failure(clientWith(fetchFn, 'https://internal-host').settings());
    expect(error.code).toBe('network');
    const everything = [error.message, String(error), JSON.stringify(error), error.stack ?? ''].join(' ');
    expect(everything).not.toContain(TEST_KEY);
    expect(everything).not.toContain('internal-host');
  });

  it('times out slow requests', async () => {
    vi.useFakeTimers();
    const hang = vi.fn<(input: string, init?: RequestInit) => Promise<Response>>(
      (_input, init) =>
        new Promise((_resolve, reject) => {
          init?.signal?.addEventListener('abort', () => reject(new DOMException('aborted', 'AbortError')));
        }),
    );
    const client = new ApiClient({ baseUrl: '', apiKey: TEST_KEY, fetchFn: hang, timeoutMs: 5_000 });
    const pending = failure(client.settings());
    await vi.advanceTimersByTimeAsync(5_001);
    expect((await pending).code).toBe('timeout');
  });

  it('reports a caller abort as aborted', async () => {
    const controller = new AbortController();
    const hang = vi.fn<(input: string, init?: RequestInit) => Promise<Response>>(
      (_input, init) =>
        new Promise((_resolve, reject) => {
          init?.signal?.addEventListener('abort', () => reject(new DOMException('aborted', 'AbortError')));
        }),
    );
    const client = new ApiClient({ baseUrl: '', apiKey: TEST_KEY, fetchFn: hang });
    const pending = failure(client.settings(controller.signal));
    controller.abort();
    expect((await pending).code).toBe('aborted');
  });
});

describe('ApiClient knowledge methods', () => {
  const doc = {
    doc_id: 'tea-guide',
    kind: 'product',
    chunks: 3,
    embedding_model_ids: ['api:openai-compatible:m'],
  };

  it('parses the document list', async () => {
    const fetchFn = makeFetch({
      'GET /v1/documents': () => jsonResponse({ documents: [doc], truncated: true }),
    });
    const list = await clientWith(fetchFn).listDocuments();
    expect(list).toEqual({ documents: [doc], truncated: true });
  });

  it.each([
    ['unknown kind', { documents: [{ ...doc, kind: 'secret' }], truncated: false }],
    ['missing chunks', { documents: [{ ...doc, chunks: undefined }], truncated: false }],
    ['bad models', { documents: [{ ...doc, embedding_model_ids: [1] }], truncated: false }],
    ['no truncated flag', { documents: [] }],
    ['not an object', []],
  ])('rejects a malformed list (%s)', async (_name, body) => {
    const fetchFn = makeFetch({ 'GET /v1/documents': () => jsonResponse(body) });
    expect((await failure(clientWith(fetchFn).listDocuments())).code).toBe('invalid_response');
  });

  it('uploads as JSON without any tenant field', async () => {
    const fetchFn = makeFetch({
      'POST /v1/documents': () => jsonResponse({ doc_id: 'my-doc', chunks: 2 }, { status: 201 }),
    });
    const result = await clientWith(fetchFn).uploadDocument({ docId: 'my-doc', kind: 'brand_voice', text: 'Hello' });
    expect(result).toEqual({ doc_id: 'my-doc', chunks: 2 });
    const [url, init] = fetchFn.mock.calls[0] ?? [];
    expect(url).toBe('/v1/documents');
    expect(init?.method).toBe('POST');
    expect(new Headers(init?.headers).get('Content-Type')).toBe('application/json');
    const body = JSON.parse(String(init?.body)) as Record<string, unknown>;
    expect(body).toEqual({ kind: 'brand_voice', text: 'Hello', doc_id: 'my-doc' });
    expect(Object.keys(body).join()).not.toMatch(/tenant/i);
  });

  it('omits doc_id when none is given so the server generates one', async () => {
    const fetchFn = makeFetch({
      'POST /v1/documents': () => jsonResponse({ doc_id: 'generated', chunks: 1 }, { status: 201 }),
    });
    const client = clientWith(fetchFn);
    await client.uploadDocument({ kind: 'other', text: 'x' });
    await client.uploadDocument({ docId: '', kind: 'other', text: 'x' });
    for (const [, init] of fetchFn.mock.calls) {
      expect(JSON.parse(String(init?.body))).not.toHaveProperty('doc_id');
    }
  });

  it('rejects a malformed upload answer', async () => {
    const fetchFn = makeFetch({ 'POST /v1/documents': () => jsonResponse({ ok: true }, { status: 201 }) });
    const error = await failure(clientWith(fetchFn).uploadDocument({ kind: 'other', text: 'x' }));
    expect(error.code).toBe('invalid_response');
  });

  it('deletes with an encoded path and accepts 204', async () => {
    const fetchFn = makeFetch({ 'DELETE /v1/documents/*': () => new Response(null, { status: 204 }) });
    await clientWith(fetchFn).deleteDocument('a/b?c#d');
    const [url, init] = fetchFn.mock.calls[0] ?? [];
    expect(url).toBe('/v1/documents/a%2Fb%3Fc%23d');
    expect(init?.method).toBe('DELETE');
    expect(init?.body ?? null).toBeNull();
  });
});

describe('isValidDocId', () => {
  it('matches the server rule', () => {
    expect(isValidDocId('abc_DEF-123')).toBe(true);
    expect(isValidDocId('a'.repeat(128))).toBe(true);
    for (const bad of ['', 'a'.repeat(129), 'a b', 'a.b', '../x', 'ü', 'a/b']) {
      expect(isValidDocId(bad), bad).toBe(false);
    }
  });
});

describe('ApiClient brand profile', () => {
  const profile = {
    voice: 'Warm and direct',
    audience: 'Tea shoppers',
    key_products: ['tea'],
    do_not_say: ['cheap'],
    tone_words: ['warm'],
    sources: ['doc-1'],
  };

  it('posts the focus and parses the profile', async () => {
    const fetchFn = makeFetch({ 'POST /v1/brand-profile': () => jsonResponse(profile) });
    const result = await clientWith(fetchFn).brandProfile({ focus: 'Spring launch' });
    expect(result).toEqual(profile);
    const [url, init] = fetchFn.mock.calls[0] ?? [];
    expect(url).toBe('/v1/brand-profile');
    expect(init?.method).toBe('POST');
    expect(JSON.parse(String(init?.body))).toEqual({ focus: 'Spring launch' });
  });

  it('sends an empty object when there is no focus', async () => {
    const fetchFn = makeFetch({ 'POST /v1/brand-profile': () => jsonResponse(profile) });
    const client = clientWith(fetchFn);
    await client.brandProfile({});
    await client.brandProfile({ focus: '' });
    for (const [, init] of fetchFn.mock.calls) expect(JSON.parse(String(init?.body))).toEqual({});
  });

  it.each([
    ['missing voice', { ...profile, voice: undefined }],
    ['non-string list item', { ...profile, tone_words: ['ok', 3] }],
    ['list not an array', { ...profile, sources: 'doc-1' }],
    ['not an object', 'nope'],
  ])('rejects a malformed profile (%s)', async (_name, body) => {
    const fetchFn = makeFetch({ 'POST /v1/brand-profile': () => jsonResponse(body) });
    expect((await failure(clientWith(fetchFn).brandProfile({}))).code).toBe('invalid_response');
  });

  it('allows far longer than the default timeout for the model call', async () => {
    vi.useFakeTimers();
    const slow = vi.fn<(input: string, init?: RequestInit) => Promise<Response>>(
      (_input, init) =>
        new Promise((resolve, reject) => {
          const timer = setTimeout(() => resolve(jsonResponse(profile)), 60_000);
          init?.signal?.addEventListener('abort', () => {
            clearTimeout(timer);
            reject(new DOMException('aborted', 'AbortError'));
          });
        }),
    );
    const client = new ApiClient({ baseUrl: '', apiKey: TEST_KEY, fetchFn: slow }); // default 30 s timeout
    const pending = client.brandProfile({});
    await vi.advanceTimersByTimeAsync(60_001);
    expect(await pending).toEqual(profile);
  });
});
