import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from 'react';
import { ApiClient, ApiClientError, normalizeBaseUrl, type FetchFn, type Settings } from '../api/client';
import { clearSession, loadSession, saveBaseUrl, saveSession } from './storage';

/** A verified connection: the server answered and accepted the key. */
export interface Connection {
  client: ApiClient;
  settings: Settings;
  /** Normalized base URL; empty means this page's own server. */
  baseUrl: string;
}

export interface ConnectInput {
  baseUrl: string;
  apiKey: string;
  /** Opt in to keeping the key in sessionStorage for this tab. */
  remember: boolean;
}

interface ConnectionApi {
  connection: Connection | null;
  /** True while a saved tab session is being verified at start-up. */
  restoring: boolean;
  /** Verify the server and key; throws {@link ApiClientError} on failure. */
  connect: (input: ConnectInput) => Promise<void>;
  disconnect: () => void;
}

const ConnectionContext = createContext<ConnectionApi | null>(null);

interface ProviderProps {
  children: ReactNode;
  /** Injected in tests so no real network is used. */
  fetchFn?: FetchFn | undefined;
}

export function ConnectionProvider({ children, fetchFn }: ProviderProps) {
  const [connection, setConnection] = useState<Connection | null>(null);
  const [restoring, setRestoring] = useState<boolean>(() => loadSession() !== null);

  const verify = useCallback(
    async (baseUrl: string, apiKey: string, signal?: AbortSignal): Promise<Connection> => {
      const client = new ApiClient({ baseUrl, apiKey, fetchFn });
      await client.health(signal);
      // /v1/settings needs authentication, so this also proves the key works.
      const settings = await client.settings(signal);
      return { client, settings, baseUrl };
    },
    [fetchFn],
  );

  useEffect(() => {
    const saved = loadSession();
    if (saved === null) return;
    const controller = new AbortController();
    verify(saved.baseUrl, saved.apiKey, controller.signal)
      .then((verified) => setConnection(verified))
      .catch(() => {
        if (!controller.signal.aborted) clearSession();
      })
      .finally(() => {
        if (!controller.signal.aborted) setRestoring(false);
      });
    return () => controller.abort();
  }, [verify]);

  const connect = useCallback(
    async ({ baseUrl, apiKey, remember }: ConnectInput) => {
      const normalized = normalizeBaseUrl(baseUrl);
      if (!normalized.ok) throw new ApiClientError('invalid_url');
      const key = apiKey.trim();
      if (key === '') throw new ApiClientError('key_required');
      const verified = await verify(normalized.url, key);
      saveBaseUrl(normalized.url);
      if (remember) saveSession({ baseUrl: normalized.url, apiKey: key });
      else clearSession();
      setConnection(verified);
    },
    [verify],
  );

  const disconnect = useCallback(() => {
    clearSession();
    setConnection(null);
  }, []);

  const value = useMemo(
    () => ({ connection, restoring, connect, disconnect }),
    [connection, restoring, connect, disconnect],
  );
  return <ConnectionContext.Provider value={value}>{children}</ConnectionContext.Provider>;
}

export function useConnection(): ConnectionApi {
  const value = useContext(ConnectionContext);
  if (value === null) throw new Error('useConnection must be used inside ConnectionProvider');
  return value;
}
