import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import type { DocumentSummary } from '../api/client';
import {
  TEST_KEY,
  connectWith,
  errorResponse,
  jsonResponse,
  makeFetch,
  renderApp,
  serverRoutes,
  type Handler,
} from '../test/helpers';

const MODEL = 'api:openai-compatible:text-embedding-3-small';

function doc(docId: string, kind: DocumentSummary['kind'] = 'product', chunks = 3): DocumentSummary {
  return { doc_id: docId, kind, chunks, embedding_model_ids: [MODEL] };
}

/** An in-memory server: uploads, lists and deletes behave like the real API. */
function knowledgeServer(initial: DocumentSummary[] = [], overrides: Record<string, Handler> = {}) {
  const store = [...initial];
  const posts: Array<Record<string, unknown>> = [];
  const deletes: string[] = [];
  const routes = serverRoutes({
    'GET /v1/documents': () =>
      jsonResponse({ documents: [...store].sort((a, b) => a.doc_id.localeCompare(b.doc_id)), truncated: false }),
    'POST /v1/documents': (init) => {
      const body = JSON.parse(String(init.body)) as Record<string, unknown>;
      posts.push(body);
      const id = typeof body.doc_id === 'string' ? body.doc_id : 'generated-id';
      const index = store.findIndex((item) => item.doc_id === id);
      const entry = doc(id, body.kind as DocumentSummary['kind'], 2);
      if (index >= 0) store[index] = entry;
      else store.push(entry);
      return jsonResponse({ doc_id: id, chunks: 2 }, { status: 201 });
    },
    'DELETE /v1/documents/*': (_init, url) => {
      const id = decodeURIComponent(url.split('/').pop() ?? '');
      deletes.push(id);
      const index = store.findIndex((item) => item.doc_id === id);
      if (index >= 0) store.splice(index, 1);
      return new Response(null, { status: 204 });
    },
    ...overrides,
  });
  return { routes, store, posts, deletes };
}

async function openKnowledge(server: ReturnType<typeof knowledgeServer>) {
  const fetchFn = makeFetch(server.routes);
  const rendered = renderApp(fetchFn);
  await connectWith(rendered.user, screen);
  await screen.findByRole('heading', { name: /^knowledge$/i });
  return { ...rendered, fetchFn };
}

const textbox = () => screen.getByLabelText(/^text$/i);

describe('Knowledge list', () => {
  it('shows the tenant documents as plain metadata', async () => {
    await openKnowledge(knowledgeServer([doc('tea-guide'), doc('voice-notes', 'brand_voice', 1)]));
    const table = await screen.findByRole('table');
    const rows = within(table).getAllByRole('row');
    expect(rows).toHaveLength(3); // header + two documents
    expect(within(rows[1] as HTMLElement).getByText('tea-guide')).toBeInTheDocument();
    expect(within(rows[1] as HTMLElement).getByText('Product')).toBeInTheDocument();
    expect(within(rows[1] as HTMLElement).getByText('3')).toBeInTheDocument();
    expect(within(rows[1] as HTMLElement).getByText(MODEL)).toBeInTheDocument();
    expect(within(rows[2] as HTMLElement).getByText('Brand voice')).toBeInTheDocument();
  });

  it('shows an empty state', async () => {
    await openKnowledge(knowledgeServer());
    expect(await screen.findByText(/no documents yet/i)).toBeInTheDocument();
    expect(screen.queryByRole('table')).not.toBeInTheDocument();
  });

  it('renders ids and model names from the server as text, never HTML', async () => {
    const hostile: DocumentSummary = {
      doc_id: '<img src=x onerror=alert(1)>',
      kind: 'other',
      chunks: 1,
      embedding_model_ids: ['<script>alert(2)</script>'],
    };
    const { container } = await openKnowledge(knowledgeServer([hostile]));
    expect(await screen.findByText('<img src=x onerror=alert(1)>')).toBeInTheDocument();
    expect(screen.getByText('<script>alert(2)</script>')).toBeInTheDocument();
    expect(container.querySelector('img')).toBeNull();
    expect(container.querySelector('script')).toBeNull();
  });

  it('shows a load error and retries', async () => {
    let fail = true;
    const server = knowledgeServer([doc('tea-guide')], {
      'GET /v1/documents': () =>
        fail
          ? errorResponse(503, 'storage_unavailable')
          : jsonResponse({ documents: [doc('tea-guide')], truncated: false }),
    });
    const { user } = await openKnowledge(server);
    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent(/knowledge store is unavailable/i);
    expect(alert).not.toHaveTextContent(/server text that must never be shown/);
    fail = false;
    await user.click(screen.getByRole('button', { name: /try again/i }));
    expect(await screen.findByText('tea-guide')).toBeInTheDocument();
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });

  it('warns when the list is truncated', async () => {
    const server = knowledgeServer([], {
      'GET /v1/documents': () => jsonResponse({ documents: [doc('a')], truncated: true }),
    });
    await openKnowledge(server);
    expect(await screen.findByText(/only the first part/i)).toBeInTheDocument();
  });
});

describe('Knowledge upload', () => {
  it('uploads with the chosen type and id, then refreshes the list and clears the form', async () => {
    const server = knowledgeServer([doc('older')]);
    const { user, fetchFn } = await openKnowledge(server);
    await screen.findByText('older');

    await user.selectOptions(screen.getByLabelText(/^type$/i), 'brand_voice');
    await user.type(screen.getByLabelText(/document id/i), 'voice-2024');
    await user.type(textbox(), 'Warm and direct');
    await user.click(screen.getByRole('button', { name: /add document/i }));

    expect(await screen.findByText(/stored “voice-2024” in 2 chunk\(s\)/i)).toBeInTheDocument();
    expect(server.posts).toEqual([{ kind: 'brand_voice', text: 'Warm and direct', doc_id: 'voice-2024' }]);
    // The list was fetched again and now includes the new document.
    expect(await screen.findByText('voice-2024')).toBeInTheDocument();
    const listCalls = fetchFn.mock.calls.filter(([url, init]) => url === '/v1/documents' && (init?.method ?? 'GET') === 'GET');
    expect(listCalls.length).toBeGreaterThanOrEqual(2);
    expect(textbox()).toHaveValue('');
    expect(screen.getByLabelText(/document id/i)).toHaveValue('');
    // The key is only ever in the Authorization header.
    for (const [url, init] of fetchFn.mock.calls) {
      expect(url).not.toContain(TEST_KEY);
      expect(String(init?.body ?? '')).not.toContain(TEST_KEY);
    }
  });

  it('lets the server generate the id when none is given', async () => {
    const server = knowledgeServer();
    const { user } = await openKnowledge(server);
    await user.type(textbox(), 'Some text');
    await user.click(screen.getByRole('button', { name: /add document/i }));
    expect(await screen.findByText(/stored “generated-id”/i)).toBeInTheDocument();
    expect(server.posts[0]).not.toHaveProperty('doc_id');
    expect(server.posts[0]).toMatchObject({ kind: 'product', text: 'Some text' });
  });

  it('never sends a tenant field', async () => {
    const server = knowledgeServer();
    const { user } = await openKnowledge(server);
    await user.type(textbox(), 'x');
    await user.click(screen.getByRole('button', { name: /add document/i }));
    await screen.findByText(/stored/i);
    expect(JSON.stringify(server.posts)).not.toMatch(/tenant/i);
  });

  it.each([
    [413, 'payload_too_large', /too large for the server/i],
    [502, 'upstream_error', /embedding or language model provider failed/i],
    [503, 'storage_unavailable', /knowledge store is unavailable/i],
    [401, 'unauthorized', /did not accept this api key/i],
    [400, 'bad_request', /rejected the request as invalid/i],
  ])('shows a clear error for %i and keeps the text', async (status, code, message) => {
    const server = knowledgeServer([], { 'POST /v1/documents': () => errorResponse(status, code) });
    const { user } = await openKnowledge(server);
    await user.type(textbox(), 'My precious text');
    await user.click(screen.getByRole('button', { name: /add document/i }));
    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent(message);
    expect(alert).not.toHaveTextContent(/server text that must never be shown/);
    expect(textbox()).toHaveValue('My precious text');
    expect(screen.getByRole('button', { name: /add document/i })).toBeEnabled();
  });

  it('shows the retry delay on rate limiting', async () => {
    const server = knowledgeServer([], {
      'POST /v1/documents': () => errorResponse(429, 'rate_limited', { 'Retry-After': '12' }),
    });
    const { user } = await openKnowledge(server);
    await user.type(textbox(), 'x');
    await user.click(screen.getByRole('button', { name: /add document/i }));
    expect(await screen.findByRole('alert')).toHaveTextContent(/try again in 12 s/i);
  });

  it('shows a network failure without details', async () => {
    const server = knowledgeServer([], {
      'POST /v1/documents': () => {
        throw new TypeError('connect ECONNREFUSED 10.0.0.1:8080');
      },
    });
    const { user } = await openKnowledge(server);
    await user.type(textbox(), 'x');
    await user.click(screen.getByRole('button', { name: /add document/i }));
    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent(/cannot reach the server/i);
    expect(document.body.textContent).not.toContain('10.0.0.1');
  });

  it('validates before sending: empty text, bad id, oversize text', async () => {
    const server = knowledgeServer();
    const { user } = await openKnowledge(server);
    const submit = screen.getByRole('button', { name: /add document/i });
    expect(submit).toBeDisabled();

    await user.type(textbox(), 'ok');
    expect(submit).toBeEnabled();

    await user.type(screen.getByLabelText(/document id/i), 'bad id!');
    expect(screen.getByRole('alert')).toHaveTextContent(/1 to 128 letters, digits, dashes or underscores/i);
    expect(submit).toBeDisabled();
    await user.clear(screen.getByLabelText(/document id/i));
    expect(submit).toBeEnabled();

    fireEvent.change(textbox(), { target: { value: 'x'.repeat(1_048_577) } });
    expect(screen.getByRole('alert')).toHaveTextContent(/larger than the server accepts \(1 MiB\)/i);
    expect(submit).toBeDisabled();
    expect(server.posts).toHaveLength(0);
  });

  it('counts bytes, not characters', async () => {
    await openKnowledge(knowledgeServer());
    fireEvent.change(textbox(), { target: { value: 'ğ'.repeat(600) } }); // 2 bytes each in UTF-8
    expect(screen.getByText(/1\.2 KiB of 1 MiB/)).toBeInTheDocument();
  });

  it('loads a text file into the box and rejects oversize files', async () => {
    const { user } = await openKnowledge(knowledgeServer());
    const input = screen.getByLabelText(/load from a \.txt or \.md file/i);
    await user.upload(input, new File(['Merhaba dünya'], 'notes.txt', { type: 'text/plain' }));
    await waitFor(() => expect(textbox()).toHaveValue('Merhaba dünya'));

    await user.upload(input, new File(['x'.repeat(1_048_577)], 'huge.txt', { type: 'text/plain' }));
    expect(await screen.findByRole('alert')).toHaveTextContent(/file is larger than the server accepts/i);
    expect(textbox()).toHaveValue('Merhaba dünya');
  });
});

describe('Knowledge delete', () => {
  it('asks for confirmation, then deletes and refreshes', async () => {
    const server = knowledgeServer([doc('keep-me'), doc('delete-me')]);
    const { user } = await openKnowledge(server);
    await screen.findByText('delete-me');

    await user.click(screen.getByRole('button', { name: 'Delete delete-me' }));
    expect(screen.getByText(/delete “delete-me”\?/i)).toBeInTheDocument();
    expect(server.deletes).toHaveLength(0);

    await user.click(screen.getByRole('button', { name: /yes, delete/i }));
    await waitFor(() => expect(screen.queryByText('delete-me')).not.toBeInTheDocument());
    expect(server.deletes).toEqual(['delete-me']);
    expect(screen.getByText('keep-me')).toBeInTheDocument();
  });

  it('does nothing when cancelled', async () => {
    const server = knowledgeServer([doc('keep-me')]);
    const { user } = await openKnowledge(server);
    await user.click(await screen.findByRole('button', { name: 'Delete keep-me' }));
    await user.click(screen.getByRole('button', { name: /^cancel$/i }));
    expect(server.deletes).toHaveLength(0);
    expect(screen.getByRole('button', { name: 'Delete keep-me' })).toBeInTheDocument();
  });

  it('keeps the row and shows the error when deleting fails', async () => {
    const server = knowledgeServer([doc('stuck')], {
      'DELETE /v1/documents/*': () => errorResponse(503, 'storage_unavailable'),
    });
    const { user } = await openKnowledge(server);
    await user.click(await screen.findByRole('button', { name: 'Delete stuck' }));
    await user.click(screen.getByRole('button', { name: /yes, delete/i }));
    expect(await screen.findByRole('alert')).toHaveTextContent(/knowledge store is unavailable/i);
    expect(screen.getByText('stuck')).toBeInTheDocument();
  });

  it('encodes unusual ids in the request path', async () => {
    const server = knowledgeServer([doc('a_b-1')]);
    const { user, fetchFn } = await openKnowledge(server);
    await user.click(await screen.findByRole('button', { name: 'Delete a_b-1' }));
    await user.click(screen.getByRole('button', { name: /yes, delete/i }));
    await waitFor(() => expect(server.deletes).toEqual(['a_b-1']));
    const call = fetchFn.mock.calls.find(([, init]) => init?.method === 'DELETE');
    expect(call?.[0]).toBe('/v1/documents/a_b-1');
  });
});
