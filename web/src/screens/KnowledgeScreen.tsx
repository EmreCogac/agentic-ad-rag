import { useId, useState, type ChangeEvent, type FormEvent } from 'react';
import { KNOWLEDGE_KINDS, isValidDocId, type ApiClient, type DocumentSummary, type KnowledgeKind } from '../api/client';
import { Button, Card, Field, Notice, Spinner } from '../components/ui';
import { useT } from '../i18n';
import { describeError } from '../lib/errors';
import { formatBytes } from '../lib/format';
import { useConnection } from '../state/connection';
import { useDocuments } from '../state/documents';

const utf8 = new TextEncoder();
const byteLength = (text: string): number => utf8.encode(text).length;

export function KnowledgeScreen() {
  const t = useT();
  const { connection } = useConnection();
  if (connection === null) return null;
  const { client, settings } = connection;

  return <KnowledgeContent client={client} maxBytes={settings.limits.max_document_bytes} t={t} />;
}

type T = ReturnType<typeof useT>;

function KnowledgeContent({ client, maxBytes, t }: { client: ApiClient; maxBytes: number; t: T }) {
  const { state, reload } = useDocuments(client);
  return (
    <div className="space-y-6">
      <div className="space-y-1">
        <h1 className="text-xl font-black tracking-tight">{t('knowledge.title')}</h1>
        <p className="text-xs text-secondary-text">{t('knowledge.subtitle')}</p>
      </div>
      <UploadForm client={client} maxBytes={maxBytes} onStored={reload} t={t} />
      <DocumentList client={client} state={state} reload={reload} t={t} />
    </div>
  );
}

function UploadForm({
  client,
  maxBytes,
  onStored,
  t,
}: {
  client: ApiClient;
  maxBytes: number;
  onStored: () => void;
  t: T;
}) {
  const kindId = useId();
  const textId = useId();
  const [kind, setKind] = useState<KnowledgeKind>('product');
  const [docId, setDocId] = useState('');
  const [text, setText] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [success, setSuccess] = useState<string | null>(null);

  const used = byteLength(text);
  const tooLarge = used > maxBytes;
  const docIdInvalid = docId !== '' && !isValidDocId(docId);
  const canSubmit = text.trim() !== '' && !tooLarge && !docIdInvalid;

  const loadFile = async (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    event.target.value = '';
    if (file === undefined) return;
    setSuccess(null);
    if (file.size > maxBytes) {
      setError(t('knowledge.file.tooLarge', { max: formatBytes(maxBytes) }));
      return;
    }
    try {
      setText(await file.text());
      setError(null);
    } catch {
      setError(t('knowledge.file.unreadable'));
    }
  };

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (!canSubmit) return;
    setBusy(true);
    setError(null);
    setSuccess(null);
    try {
      const result = await client.uploadDocument({ docId: docId === '' ? undefined : docId, kind, text });
      setSuccess(t('knowledge.uploaded', { docId: result.doc_id, chunks: result.chunks }));
      setText('');
      setDocId('');
      onStored();
    } catch (failure) {
      // The text stays in the box so nothing the user typed is lost.
      setError(describeError(t, failure));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Card>
      <h2 className="mb-4 text-sm font-black tracking-tight">{t('knowledge.upload.title')}</h2>
      <form onSubmit={submit} className="space-y-4" noValidate>
        <div className="grid gap-4 sm:grid-cols-2">
          <div className="space-y-1.5">
            <label htmlFor={kindId} className="block text-[11px] font-bold tracking-wider text-secondary-text uppercase">
              {t('knowledge.kind.label')}
            </label>
            <select
              id={kindId}
              value={kind}
              onChange={(event) => setKind(event.target.value as KnowledgeKind)}
              className="w-full cursor-pointer rounded-lg border border-divider bg-bg-page px-3.5 py-2.5 text-xs text-primary-text focus:border-primary focus:outline-none"
            >
              {KNOWLEDGE_KINDS.map((value) => (
                <option key={value} value={value}>
                  {t(`kind.${value}`)}
                </option>
              ))}
            </select>
          </div>
          <div className="space-y-1.5">
            <Field
              label={t('knowledge.docId.label')}
              hint={t('knowledge.docId.hint')}
              value={docId}
              onChange={(event) => setDocId(event.target.value.trim())}
              maxLength={128}
              spellCheck={false}
              autoComplete="off"
              aria-invalid={docIdInvalid || undefined}
            />
            {docIdInvalid ? <Notice kind="error">{t('knowledge.docId.invalid')}</Notice> : null}
          </div>
        </div>

        <div className="space-y-1.5">
          <label htmlFor={textId} className="block text-[11px] font-bold tracking-wider text-secondary-text uppercase">
            {t('knowledge.text.label')}
          </label>
          <textarea
            id={textId}
            rows={8}
            value={text}
            onChange={(event) => setText(event.target.value)}
            placeholder={t('knowledge.text.placeholder')}
            aria-invalid={tooLarge || undefined}
            className="w-full rounded-lg border border-divider bg-bg-page px-3.5 py-2.5 font-mono text-xs text-primary-text placeholder:text-secondary-text/60 focus:border-primary focus:outline-none"
          />
          <div className="flex flex-wrap items-center justify-between gap-2 text-[11px] text-secondary-text">
            <label className="cursor-pointer underline-offset-2 hover:underline">
              <span>{t('knowledge.file.label')}</span>
              <input type="file" accept=".txt,.md,text/plain,text/markdown" onChange={loadFile} className="sr-only" />
            </label>
            <span aria-live="polite">
              {t('knowledge.text.count', { used: formatBytes(used), max: formatBytes(maxBytes) })}
            </span>
          </div>
          {tooLarge ? <Notice kind="error">{t('knowledge.text.tooLarge', { max: formatBytes(maxBytes) })}</Notice> : null}
        </div>

        {error === null ? null : <Notice kind="error">{error}</Notice>}
        {success === null ? null : <Notice>{success}</Notice>}

        <Button type="submit" loading={busy} disabled={!canSubmit}>
          {busy ? t('knowledge.submitting') : t('knowledge.submit')}
        </Button>
      </form>
    </Card>
  );
}

function DocumentList({
  client,
  state,
  reload,
  t,
}: {
  client: ApiClient;
  state: ReturnType<typeof useDocuments>['state'];
  reload: () => void;
  t: T;
}) {
  return (
    <Card>
      <div className="mb-4 flex items-center justify-between gap-3">
        <h2 className="text-sm font-black tracking-tight">{t('knowledge.list.title')}</h2>
        <Button variant="secondary" className="px-4 py-1.5" onClick={reload}>
          {t('knowledge.list.refresh')}
        </Button>
      </div>

      {state.status === 'loading' ? (
        <p role="status" className="flex items-center gap-2 text-xs text-secondary-text">
          <Spinner /> {t('knowledge.list.loading')}
        </p>
      ) : null}

      {state.status === 'error' ? (
        <div className="space-y-3">
          <Notice kind="error">{describeError(t, state.error)}</Notice>
          <Button variant="secondary" onClick={reload}>
            {t('knowledge.list.retry')}
          </Button>
        </div>
      ) : null}

      {state.status === 'ready' ? (
        state.documents.length === 0 ? (
          <p className="text-xs text-secondary-text">{t('knowledge.list.empty')}</p>
        ) : (
          <div className="space-y-3">
            <DocumentTable client={client} documents={state.documents} onDeleted={reload} t={t} />
            {state.truncated ? <Notice kind="warning">{t('knowledge.list.truncated')}</Notice> : null}
          </div>
        )
      ) : null}
    </Card>
  );
}

function DocumentTable({
  client,
  documents,
  onDeleted,
  t,
}: {
  client: ApiClient;
  documents: DocumentSummary[];
  onDeleted: () => void;
  t: T;
}) {
  const [confirming, setConfirming] = useState<string | null>(null);
  const [deleting, setDeleting] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const remove = async (docId: string) => {
    setDeleting(docId);
    setError(null);
    try {
      await client.deleteDocument(docId);
      setConfirming(null);
      onDeleted();
    } catch (failure) {
      setError(describeError(t, failure));
    } finally {
      setDeleting(null);
    }
  };

  return (
    <div className="space-y-3">
      {error === null ? null : <Notice kind="error">{error}</Notice>}
      <div className="overflow-x-auto">
        <table className="w-full text-left text-xs">
          <thead className="text-[11px] tracking-wider text-secondary-text uppercase">
            <tr>
              <th scope="col" className="py-2 pr-4 font-bold">{t('knowledge.col.id')}</th>
              <th scope="col" className="py-2 pr-4 font-bold">{t('knowledge.col.kind')}</th>
              <th scope="col" className="py-2 pr-4 font-bold">{t('knowledge.col.chunks')}</th>
              <th scope="col" className="py-2 pr-4 font-bold">{t('knowledge.col.model')}</th>
              <th scope="col" className="py-2 font-bold">{t('knowledge.col.actions')}</th>
            </tr>
          </thead>
          <tbody>
            {documents.map((document) => (
              <tr key={document.doc_id} className="border-t border-divider align-top">
                {/* Text nodes only: ids and model names come from the server. */}
                <td className="py-2.5 pr-4 font-mono break-all">{document.doc_id}</td>
                <td className="py-2.5 pr-4">{t(`kind.${document.kind}`)}</td>
                <td className="py-2.5 pr-4">{document.chunks}</td>
                <td className="py-2.5 pr-4 font-mono break-all">{document.embedding_model_ids.join(', ')}</td>
                <td className="py-2.5">
                  {confirming === document.doc_id ? (
                    <div role="group" aria-label={t('knowledge.delete.ask', { docId: document.doc_id })} className="flex flex-wrap items-center gap-2">
                      <span>{t('knowledge.delete.ask', { docId: document.doc_id })}</span>
                      <Button
                        variant="danger"
                        className="px-3 py-1"
                        loading={deleting === document.doc_id}
                        onClick={() => void remove(document.doc_id)}
                      >
                        {deleting === document.doc_id ? t('knowledge.delete.deleting') : t('knowledge.delete.confirm')}
                      </Button>
                      <Button
                        variant="ghost"
                        className="px-3 py-1"
                        disabled={deleting !== null}
                        onClick={() => setConfirming(null)}
                      >
                        {t('knowledge.delete.cancel')}
                      </Button>
                    </div>
                  ) : (
                    <Button
                      variant="danger"
                      className="px-3 py-1"
                      aria-label={`${t('knowledge.delete')} ${document.doc_id}`}
                      onClick={() => {
                        setError(null);
                        setConfirming(document.doc_id);
                      }}
                    >
                      {t('knowledge.delete')}
                    </Button>
                  )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}
