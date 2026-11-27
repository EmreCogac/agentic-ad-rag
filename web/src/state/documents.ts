import { useCallback, useEffect, useState } from 'react';
import type { ApiClient, DocumentSummary } from '../api/client';

export type DocumentsState =
  | { status: 'loading' }
  | { status: 'error'; error: unknown }
  | { status: 'ready'; documents: DocumentSummary[]; truncated: boolean };

/**
 * Load this tenant's documents and expose a `reload`. A reload keeps the
 * current list on screen until the new one arrives; late answers from an
 * older request are discarded.
 */
export function useDocuments(client: ApiClient): { state: DocumentsState; reload: () => void } {
  const [state, setState] = useState<DocumentsState>({ status: 'loading' });
  const [version, setVersion] = useState(0);

  useEffect(() => {
    const controller = new AbortController();
    client.listDocuments(controller.signal).then(
      (list) => {
        if (!controller.signal.aborted) {
          setState({ status: 'ready', documents: list.documents, truncated: list.truncated });
        }
      },
      (error: unknown) => {
        if (!controller.signal.aborted) setState({ status: 'error', error });
      },
    );
    return () => controller.abort();
  }, [client, version]);

  const reload = useCallback(() => {
    setState((current) => (current.status === 'ready' ? current : { status: 'loading' }));
    setVersion((value) => value + 1);
  }, []);

  return { state, reload };
}
