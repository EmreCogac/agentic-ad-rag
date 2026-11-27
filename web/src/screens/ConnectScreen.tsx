import { useState, type FormEvent } from 'react';
import { isMixedContent, normalizeBaseUrl } from '../api/client';
import { Button, Card, Field, Notice } from '../components/ui';
import { useT } from '../i18n';
import { describeError } from '../lib/errors';
import { useConnection } from '../state/connection';
import { loadBaseUrl } from '../state/storage';

export function ConnectScreen() {
  const t = useT();
  const { connect, restoring } = useConnection();
  const [baseUrl, setBaseUrl] = useState<string>(() => loadBaseUrl());
  const [apiKey, setApiKey] = useState('');
  const [remember, setRemember] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const normalized = normalizeBaseUrl(baseUrl);
  const mixedContent = normalized.ok && isMixedContent(normalized.url, window.location.protocol);

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    setBusy(true);
    setError(null);
    try {
      await connect({ baseUrl, apiKey, remember });
    } catch (failure) {
      setError(describeError(t, failure));
      setBusy(false);
    }
    // On success this screen unmounts, so the typed key leaves component state.
  };

  if (restoring) {
    return (
      <main className="flex min-h-[70vh] items-center justify-center px-6">
        <p role="status" className="text-xs text-secondary-text">
          {t('connect.restoring')}
        </p>
      </main>
    );
  }

  return (
    <main className="flex min-h-[80vh] items-center justify-center px-4 py-10">
      <Card className="w-full max-w-md space-y-6 p-8">
        <div className="space-y-2 text-center">
          <h1 className="text-2xl font-black tracking-tight">{t('connect.title')}</h1>
          <p className="text-xs text-secondary-text">{t('connect.subtitle')}</p>
        </div>

        <form onSubmit={submit} className="space-y-4" noValidate>
          <Field
            label={t('connect.baseUrl.label')}
            hint={t('connect.baseUrl.hint')}
            type="text"
            inputMode="url"
            placeholder={t('connect.baseUrl.placeholder')}
            autoCapitalize="none"
            autoCorrect="off"
            spellCheck={false}
            autoComplete="off"
            value={baseUrl}
            onChange={(event) => setBaseUrl(event.target.value)}
          />
          <Field
            label={t('connect.apiKey.label')}
            hint={t('connect.apiKey.hint')}
            type="password"
            autoCapitalize="none"
            autoCorrect="off"
            spellCheck={false}
            autoComplete="off"
            value={apiKey}
            onChange={(event) => setApiKey(event.target.value)}
          />

          <div className="flex items-start gap-2.5">
            <input
              id="connect-remember"
              type="checkbox"
              className="mt-0.5 h-4 w-4 cursor-pointer accent-primary"
              checked={remember}
              onChange={(event) => setRemember(event.target.checked)}
              aria-describedby="connect-remember-hint"
            />
            <div className="space-y-0.5">
              <label htmlFor="connect-remember" className="cursor-pointer text-xs font-semibold">
                {t('connect.remember.label')}
              </label>
              <p id="connect-remember-hint" className="text-[11px] text-secondary-text">
                {t('connect.remember.hint')}
              </p>
            </div>
          </div>

          {mixedContent ? <Notice kind="warning">{t('connect.mixedContent')}</Notice> : null}
          {error === null ? null : <Notice kind="error">{error}</Notice>}

          <Button type="submit" loading={busy} className="w-full py-3">
            {busy ? t('connect.submitting') : t('connect.submit')}
          </Button>
        </form>
      </Card>
    </main>
  );
}
