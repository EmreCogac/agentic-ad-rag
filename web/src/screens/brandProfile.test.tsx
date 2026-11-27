import { fireEvent, screen, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import type { BrandProfile } from '../api/client';
import {
  connectWith,
  errorResponse,
  jsonResponse,
  makeFetch,
  renderApp,
  serverRoutes,
  type Handler,
} from '../test/helpers';

const PROFILE: BrandProfile = {
  voice: 'Warm and direct, never pushy.',
  audience: 'Tea lovers in Turkey and abroad.',
  key_products: ['Black tea', 'Herbal blends'],
  do_not_say: ['cheap', 'miracle cure'],
  tone_words: ['warm', 'honest'],
  sources: ['brand-voice-2024', 'tea-guide'],
};

function brandServer(handler?: Handler) {
  const posts: Array<Record<string, unknown>> = [];
  const routes = serverRoutes({
    'POST /v1/brand-profile':
      handler ??
      ((init) => {
        posts.push(JSON.parse(String(init.body)) as Record<string, unknown>);
        return jsonResponse(PROFILE);
      }),
  });
  return { routes, posts };
}

async function openBrandProfile(routes: Record<string, Handler>) {
  const fetchFn = makeFetch(routes);
  const rendered = renderApp(fetchFn);
  await connectWith(rendered.user, screen);
  await rendered.user.click(await screen.findByRole('button', { name: /^brand profile$/i }));
  await screen.findByRole('heading', { name: /^brand profile$/i, level: 1 });
  return { ...rendered, fetchFn };
}

const runButton = () => screen.getByRole('button', { name: /generate profile/i });
const section = (name: RegExp) => within(screen.getByRole('heading', { name, level: 3 }).closest('section') as HTMLElement);

describe('Brand profile', () => {
  it('runs without a focus and shows every part of the result', async () => {
    const server = brandServer();
    const { user } = await openBrandProfile(server.routes);
    expect(screen.queryByText(/warm and direct/i)).not.toBeInTheDocument();

    await user.click(runButton());
    expect(await screen.findByText(PROFILE.voice)).toBeInTheDocument();
    expect(server.posts).toEqual([{}]);

    expect(section(/^voice$/i).getByText(PROFILE.voice)).toBeInTheDocument();
    expect(section(/^audience$/i).getByText(PROFILE.audience)).toBeInTheDocument();
    const products = section(/^key products$/i).getAllByRole('listitem');
    expect(products.map((item) => item.textContent)).toEqual(['Black tea', 'Herbal blends']);
    expect(section(/^do not say$/i).getAllByRole('listitem').map((item) => item.textContent)).toEqual([
      'cheap',
      'miracle cure',
    ]);
    expect(section(/^tone words$/i).getAllByRole('listitem').map((item) => item.textContent)).toEqual([
      'warm',
      'honest',
    ]);
    expect(section(/^sources$/i).getAllByRole('listitem').map((item) => item.textContent)).toEqual([
      'brand-voice-2024',
      'tea-guide',
    ]);
    // Sources are identifiers, not links.
    expect(screen.queryByRole('link')).not.toBeInTheDocument();
  });

  it('sends the trimmed focus and remembers which focus was used', async () => {
    const server = brandServer();
    const { user } = await openBrandProfile(server.routes);
    await user.type(screen.getByLabelText(/focus/i), '  Spring launch  ');
    await user.click(runButton());
    expect(await screen.findByText(PROFILE.voice)).toBeInTheDocument();
    expect(server.posts).toEqual([{ focus: 'Spring launch' }]);
    expect(screen.getByText(/focus: spring launch/i)).toBeInTheDocument();
  });

  it('shows "None" for empty lists', async () => {
    const empty: BrandProfile = { ...PROFILE, do_not_say: [], tone_words: [] };
    const { user } = await openBrandProfile(brandServer(() => jsonResponse(empty)).routes);
    await user.click(runButton());
    expect(await screen.findByText(empty.voice)).toBeInTheDocument();
    expect(section(/^do not say$/i).getByText('None')).toBeInTheDocument();
    expect(section(/^tone words$/i).getByText('None')).toBeInTheDocument();
  });

  it('renders model output as plain text, never as HTML or Markdown', async () => {
    const hostile: BrandProfile = {
      voice: '<img src=x onerror=alert(1)> **bold** [link](javascript:alert(2))',
      audience: '<script>alert(3)</script>',
      key_products: ['<b>bold product</b>'],
      do_not_say: ['<a href="https://evil.example">click</a>'],
      tone_words: ['<style>body{display:none}</style>'],
      sources: ['<iframe src="https://evil.example"></iframe>'],
    };
    const { user, container } = await openBrandProfile(brandServer(() => jsonResponse(hostile)).routes);
    await user.click(runButton());
    expect(await screen.findByText(/onerror=alert\(1\)/)).toBeInTheDocument();
    expect(screen.getByText('<script>alert(3)</script>')).toBeInTheDocument();
    expect(screen.getByText('<b>bold product</b>')).toBeInTheDocument();
    expect(container.querySelector('img, script, iframe, a, b, strong, style')).toBeNull();
    expect(screen.queryByRole('link')).not.toBeInTheDocument();
    // Markdown is not interpreted either: the asterisks stay.
    expect(screen.getByText(/\*\*bold\*\*/)).toBeInTheDocument();
  });

  it('keeps line breaks in model text without interpreting them as markup', async () => {
    const multiline: BrandProfile = { ...PROFILE, voice: 'Line one\nLine two' };
    const { user } = await openBrandProfile(brandServer(() => jsonResponse(multiline)).routes);
    await user.click(runButton());
    const voice = await screen.findByText(/Line one/);
    expect(voice.textContent).toBe('Line one\nLine two');
    expect(voice.className).toContain('whitespace-pre-wrap');
  });
});

describe('Brand profile progress and cancel', () => {
  const never: Handler = (init) =>
    new Promise((_resolve, reject) => {
      init.signal?.addEventListener('abort', () => reject(new DOMException('aborted', 'AbortError')));
    });

  it('shows progress, blocks double runs, and can be cancelled', async () => {
    let calls = 0;
    const { user } = await openBrandProfile(
      brandServer((init, url) => {
        calls += 1;
        return never(init, url);
      }).routes,
    );
    await user.click(runButton());
    const running = await screen.findByRole('button', { name: /generating/i });
    expect(running).toBeDisabled();
    expect(screen.getByText(/can take a minute/i)).toBeInTheDocument();
    await user.click(running);
    expect(calls).toBe(1);

    await user.click(screen.getByRole('button', { name: /^cancel$/i }));
    expect(await screen.findByText(/^cancelled\.$/i)).toBeInTheDocument();
    expect(runButton()).toBeEnabled();
    expect(screen.queryByRole('button', { name: /^cancel$/i })).not.toBeInTheDocument();
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });
});

describe('Brand profile errors', () => {
  it('explains when there is no knowledge yet', async () => {
    const { user } = await openBrandProfile(brandServer(() => errorResponse(404, 'not_found')).routes);
    await user.click(runButton());
    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent(/no knowledge to work from yet/i);
    expect(alert).toHaveTextContent(/knowledge tab/i);
  });

  it.each([
    [502, 'upstream_error', /embedding or language model provider failed/i],
    [503, 'storage_unavailable', /knowledge store is unavailable/i],
    [503, 'overloaded', /server is busy/i],
    [401, 'unauthorized', /did not accept this api key/i],
    [408, 'request_timeout', /timed out handling the request/i],
  ])('shows a clear message for %i %s without server text', async (status, code, message) => {
    const { user } = await openBrandProfile(brandServer(() => errorResponse(status, code)).routes);
    await user.click(runButton());
    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent(message);
    expect(alert).not.toHaveTextContent(/server text that must never be shown/);
    expect(runButton()).toBeEnabled();
  });

  it('shows the retry delay when rate limited', async () => {
    const { user } = await openBrandProfile(
      brandServer(() => errorResponse(429, 'rate_limited', { 'Retry-After': '30' })).routes,
    );
    await user.click(runButton());
    expect(await screen.findByRole('alert')).toHaveTextContent(/try again in 30 s/i);
  });

  it('keeps the previous result visible when a later run fails', async () => {
    let fail = false;
    const { user } = await openBrandProfile(
      brandServer(() => (fail ? errorResponse(502, 'upstream_error') : jsonResponse(PROFILE))).routes,
    );
    await user.click(runButton());
    await screen.findByText(PROFILE.voice);
    fail = true;
    await user.click(runButton());
    expect(await screen.findByRole('alert')).toBeInTheDocument();
    expect(screen.getByText(PROFILE.voice)).toBeInTheDocument();
  });

  it('shows a malformed answer as an error, not a half-empty result', async () => {
    const { user } = await openBrandProfile(brandServer(() => jsonResponse({ voice: 'only this' })).routes);
    await user.click(runButton());
    expect(await screen.findByRole('alert')).toHaveTextContent(/not in the expected format/i);
    expect(screen.queryByText('only this')).not.toBeInTheDocument();
  });

  it('limits the focus to 500 characters', async () => {
    const server = brandServer();
    const { user } = await openBrandProfile(server.routes);
    fireEvent.change(screen.getByLabelText(/focus/i), { target: { value: 'x'.repeat(501) } });
    expect(screen.getByText(/501 of 500 characters/i)).toBeInTheDocument();
    expect(screen.getByRole('alert')).toHaveTextContent(/at most 500 characters/i);
    expect(runButton()).toBeDisabled();
    await user.click(runButton());
    expect(server.posts).toHaveLength(0);
    fireEvent.change(screen.getByLabelText(/focus/i), { target: { value: 'x'.repeat(500) } });
    expect(runButton()).toBeEnabled();
  });
});

describe('Brand profile across tabs', () => {
  it('keeps the result when switching tabs, and discards it on disconnect', async () => {
    const server = brandServer();
    const { user } = await openBrandProfile(server.routes);
    await user.click(runButton());
    await screen.findByText(PROFILE.voice);

    await user.click(screen.getByRole('button', { name: /^settings$/i }));
    expect(screen.queryByText(PROFILE.voice)).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: /^brand profile$/i }));
    expect(await screen.findByText(PROFILE.voice)).toBeInTheDocument();
    expect(server.posts).toHaveLength(1); // no second (paid) model call

    await user.click(screen.getByRole('button', { name: /disconnect/i }));
    await connectWith(user, screen);
    await user.click(await screen.findByRole('button', { name: /^brand profile$/i }));
    await screen.findByRole('heading', { name: /^brand profile$/i, level: 1 });
    expect(screen.queryByText(PROFILE.voice)).not.toBeInTheDocument();
  });
});
