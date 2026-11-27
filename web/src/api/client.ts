/**
 * Typed client for the HTTP API (see docs/api.md).
 *
 * Safety rules enforced here:
 * - The API key lives in a `#private` field. It is sent only in the
 *   `Authorization` header, never in a URL, and never appears in errors.
 * - Requests never carry cookies, are never cached, never send a referrer and
 *   never follow redirects (a redirect would forward the key elsewhere).
 * - Errors carry a code and status only: server text, URLs and response
 *   bodies are not copied into them, so nothing sensitive can be displayed.
 */

export type ApiErrorCode =
  | 'unauthorized'
  | 'bad_request'
  | 'not_found'
  | 'method_not_allowed'
  | 'request_timeout'
  | 'payload_too_large'
  | 'unsupported_media_type'
  | 'rate_limited'
  | 'upstream_error'
  | 'overloaded'
  | 'storage_unavailable'
  | 'internal_error'
  // Raised by the client itself:
  | 'network'
  | 'timeout'
  | 'aborted'
  | 'invalid_response'
  | 'invalid_url'
  | 'key_required'
  | 'unknown';

const SERVER_CODES: ReadonlySet<string> = new Set([
  'unauthorized',
  'bad_request',
  'not_found',
  'method_not_allowed',
  'request_timeout',
  'payload_too_large',
  'unsupported_media_type',
  'rate_limited',
  'upstream_error',
  'overloaded',
  'storage_unavailable',
  'internal_error',
]);

/** A failed API call. `message` is just the code; never user-visible server text. */
export class ApiClientError extends Error {
  readonly code: ApiErrorCode;
  readonly status: number;
  readonly retryAfterSeconds: number | undefined;

  constructor(code: ApiErrorCode, status = 0, retryAfterSeconds?: number) {
    super(code);
    this.name = 'ApiClientError';
    this.code = code;
    this.status = status;
    this.retryAfterSeconds = retryAfterSeconds;
  }
}

export interface Settings {
  embedding: { id: string; dimensions: number };
  llm: { id: string };
  limits: { max_document_bytes: number; max_body_bytes: number };
}

export const KNOWLEDGE_KINDS = ['product', 'brand_voice', 'campaign', 'other'] as const;
export type KnowledgeKind = (typeof KNOWLEDGE_KINDS)[number];

/** Metadata about one stored document. The server never sends the text back. */
export interface DocumentSummary {
  doc_id: string;
  kind: KnowledgeKind;
  chunks: number;
  embedding_model_ids: string[];
}

export interface DocumentList {
  documents: DocumentSummary[];
  /** True if the server left documents out because of its listing caps. */
  truncated: boolean;
}

export interface UploadInput {
  /** Omit to let the server generate an id. An existing id replaces that document. */
  docId?: string | undefined;
  kind: KnowledgeKind;
  text: string;
}

export interface UploadResult {
  doc_id: string;
  chunks: number;
}

/** A summary of the tenant's brand knowledge, written by the language model. */
export interface BrandProfile {
  voice: string;
  audience: string;
  key_products: string[];
  do_not_say: string[];
  tone_words: string[];
  /** Ids of stored documents the profile is based on (verified by the server). */
  sources: string[];
}

/** Generating a profile calls a language model, so it gets a longer timeout. */
export const BRAND_PROFILE_TIMEOUT_MS = 120_000;

/** Same rule as the server: 1-128 characters of A-Z a-z 0-9 _ - */
export function isValidDocId(docId: string): boolean {
  return /^[A-Za-z0-9_-]{1,128}$/.test(docId);
}

export type FetchFn = (input: string, init?: RequestInit) => Promise<Response>;

export interface ClientOptions {
  /** Normalized base URL ("" for same origin). See {@link normalizeBaseUrl}. */
  baseUrl: string;
  apiKey: string;
  /** Injected in tests; defaults to the global `fetch`. */
  fetchFn?: FetchFn;
  /** Per-request timeout in milliseconds. */
  timeoutMs?: number;
}

export interface RequestOptions {
  body?: unknown;
  /** Send the Authorization header (everything except /healthz). */
  auth?: boolean;
  signal?: AbortSignal | undefined;
  timeoutMs?: number | undefined;
}

const DEFAULT_TIMEOUT_MS = 30_000;

export type BaseUrlResult = { ok: true; url: string } | { ok: false };

/**
 * Validate the API address typed by the user. Empty means "same origin".
 * Only http(s) URLs without credentials, query or fragment are accepted; a
 * trailing slash is removed.
 */
export function normalizeBaseUrl(input: string): BaseUrlResult {
  const trimmed = input.trim();
  if (trimmed === '') return { ok: true, url: '' };
  let parsed: URL;
  try {
    parsed = new URL(trimmed);
  } catch {
    return { ok: false };
  }
  if (
    (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') ||
    parsed.username !== '' ||
    parsed.password !== '' ||
    parsed.search !== '' ||
    parsed.hash !== ''
  ) {
    return { ok: false };
  }
  return { ok: true, url: `${parsed.origin}${parsed.pathname}`.replace(/\/+$/, '') };
}

/** True if an https page would call a plain-http, non-loopback API (browsers block it). */
export function isMixedContent(baseUrl: string, pageProtocol: string): boolean {
  if (pageProtocol !== 'https:' || baseUrl === '') return false;
  try {
    const url = new URL(baseUrl);
    const loopback = url.hostname === 'localhost' || url.hostname === '127.0.0.1' || url.hostname === '[::1]';
    return url.protocol === 'http:' && !loopback;
  } catch {
    return false;
  }
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function parseSettings(value: unknown): Settings {
  if (
    isRecord(value) &&
    isRecord(value.embedding) &&
    typeof value.embedding.id === 'string' &&
    typeof value.embedding.dimensions === 'number' &&
    isRecord(value.llm) &&
    typeof value.llm.id === 'string' &&
    isRecord(value.limits) &&
    typeof value.limits.max_document_bytes === 'number' &&
    typeof value.limits.max_body_bytes === 'number'
  ) {
    return {
      embedding: { id: value.embedding.id, dimensions: value.embedding.dimensions },
      llm: { id: value.llm.id },
      limits: {
        max_document_bytes: value.limits.max_document_bytes,
        max_body_bytes: value.limits.max_body_bytes,
      },
    };
  }
  throw new ApiClientError('invalid_response', 200);
}

function isKnowledgeKind(value: unknown): value is KnowledgeKind {
  return typeof value === 'string' && (KNOWLEDGE_KINDS as readonly string[]).includes(value);
}

function parseDocumentList(value: unknown): DocumentList {
  if (isRecord(value) && Array.isArray(value.documents) && typeof value.truncated === 'boolean') {
    const documents: DocumentSummary[] = [];
    for (const item of value.documents as unknown[]) {
      if (
        isRecord(item) &&
        typeof item.doc_id === 'string' &&
        isKnowledgeKind(item.kind) &&
        typeof item.chunks === 'number' &&
        Array.isArray(item.embedding_model_ids) &&
        item.embedding_model_ids.every((id: unknown) => typeof id === 'string')
      ) {
        documents.push({
          doc_id: item.doc_id,
          kind: item.kind,
          chunks: item.chunks,
          embedding_model_ids: item.embedding_model_ids as string[],
        });
      } else {
        throw new ApiClientError('invalid_response', 200);
      }
    }
    return { documents, truncated: value.truncated };
  }
  throw new ApiClientError('invalid_response', 200);
}

function isStringArray(value: unknown): value is string[] {
  return Array.isArray(value) && value.every((item: unknown) => typeof item === 'string');
}

function parseBrandProfile(value: unknown): BrandProfile {
  if (
    isRecord(value) &&
    typeof value.voice === 'string' &&
    typeof value.audience === 'string' &&
    isStringArray(value.key_products) &&
    isStringArray(value.do_not_say) &&
    isStringArray(value.tone_words) &&
    isStringArray(value.sources)
  ) {
    return {
      voice: value.voice,
      audience: value.audience,
      key_products: value.key_products,
      do_not_say: value.do_not_say,
      tone_words: value.tone_words,
      sources: value.sources,
    };
  }
  throw new ApiClientError('invalid_response', 200);
}

function parseUploadResult(value: unknown): UploadResult {
  if (isRecord(value) && typeof value.doc_id === 'string' && typeof value.chunks === 'number') {
    return { doc_id: value.doc_id, chunks: value.chunks };
  }
  throw new ApiClientError('invalid_response', 201);
}

export class ApiClient {
  readonly #apiKey: string;
  readonly #baseUrl: string;
  readonly #fetchFn: FetchFn;
  readonly #timeoutMs: number;

  constructor(options: ClientOptions) {
    this.#apiKey = options.apiKey;
    this.#baseUrl = options.baseUrl;
    this.#fetchFn = options.fetchFn ?? ((input, init) => globalThis.fetch(input, init));
    this.#timeoutMs = options.timeoutMs ?? DEFAULT_TIMEOUT_MS;
  }

  /** Check that the server is reachable (no authentication). */
  async health(signal?: AbortSignal): Promise<void> {
    await this.request('GET', '/healthz', { auth: false, signal });
  }

  /** Read the server's provider names and limits. Also verifies the key. */
  async settings(signal?: AbortSignal): Promise<Settings> {
    return parseSettings(await this.request('GET', '/v1/settings', { signal }));
  }

  /** List this key's tenant's documents (metadata only). */
  async listDocuments(signal?: AbortSignal): Promise<DocumentList> {
    return parseDocumentList(await this.request('GET', '/v1/documents', { signal }));
  }

  /**
   * Store a document. The body never contains a tenant: the server takes it
   * from the API key.
   */
  async uploadDocument(input: UploadInput, signal?: AbortSignal): Promise<UploadResult> {
    const body: Record<string, string> = { kind: input.kind, text: input.text };
    if (input.docId !== undefined && input.docId !== '') body.doc_id = input.docId;
    return parseUploadResult(await this.request('POST', '/v1/documents', { body, signal }));
  }

  /** Delete one of this tenant's documents. Succeeds even if it does not exist. */
  async deleteDocument(docId: string, signal?: AbortSignal): Promise<void> {
    await this.request('DELETE', `/v1/documents/${encodeURIComponent(docId)}`, { signal });
  }

  /**
   * Run the brand-profile agent for this key's tenant. `focus` is optional
   * free text (at most 500 characters on the server).
   */
  async brandProfile(input: { focus?: string | undefined }, signal?: AbortSignal): Promise<BrandProfile> {
    const body: Record<string, string> = {};
    if (input.focus !== undefined && input.focus !== '') body.focus = input.focus;
    return parseBrandProfile(
      await this.request('POST', '/v1/brand-profile', { body, signal, timeoutMs: BRAND_PROFILE_TIMEOUT_MS }),
    );
  }

  /** One authenticated JSON request. Resolves to the parsed body (or undefined for 204). */
  async request(method: string, path: string, options: RequestOptions = {}): Promise<unknown> {
    const controller = new AbortController();
    let timedOut = false;
    const timer = setTimeout(() => {
      timedOut = true;
      controller.abort();
    }, options.timeoutMs ?? this.#timeoutMs);
    const onAbort = () => controller.abort();
    options.signal?.addEventListener('abort', onAbort, { once: true });
    if (options.signal?.aborted) controller.abort();

    try {
      const headers: Record<string, string> = { Accept: 'application/json' };
      if (options.auth !== false) headers.Authorization = `Bearer ${this.#apiKey}`;
      if (options.body !== undefined) headers['Content-Type'] = 'application/json';

      let response: Response;
      try {
        response = await this.#fetchFn(`${this.#baseUrl}${path}`, {
          method,
          headers,
          body: options.body === undefined ? null : JSON.stringify(options.body),
          signal: controller.signal,
          credentials: 'omit',
          cache: 'no-store',
          redirect: 'error',
          referrerPolicy: 'no-referrer',
        });
      } catch {
        throw new ApiClientError(timedOut ? 'timeout' : options.signal?.aborted ? 'aborted' : 'network');
      }

      if (!response.ok) throw await readError(response);
      if (response.status === 204) return undefined;
      try {
        return (await response.json()) as unknown;
      } catch {
        throw new ApiClientError(
          timedOut ? 'timeout' : options.signal?.aborted ? 'aborted' : 'invalid_response',
          response.status,
        );
      }
    } finally {
      clearTimeout(timer);
      options.signal?.removeEventListener('abort', onAbort);
    }
  }
}

/** Build an error from a non-2xx response, keeping only the code and Retry-After. */
async function readError(response: Response): Promise<ApiClientError> {
  const retryHeader = Number(response.headers.get('Retry-After'));
  const retryAfter = Number.isFinite(retryHeader) && retryHeader > 0 ? Math.ceil(retryHeader) : undefined;
  let code: ApiErrorCode = 'unknown';
  try {
    const body: unknown = await response.json();
    const serverCode = isRecord(body) && isRecord(body.error) ? body.error.code : undefined;
    if (typeof serverCode === 'string' && SERVER_CODES.has(serverCode)) {
      code = serverCode as ApiErrorCode;
    }
  } catch {
    // Not the standard error shape (for example a proxy error page): keep 'unknown'.
  }
  return new ApiClientError(code, response.status, retryAfter);
}
