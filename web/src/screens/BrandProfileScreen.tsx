import { useEffect, useRef, useState, type FormEvent, type ReactNode } from 'react';
import { ApiClientError, type BrandProfile } from '../api/client';
import { Button, Card, Field, Notice } from '../components/ui';
import { useT, type MessageKey } from '../i18n';
import { describeError } from '../lib/errors';
import { useBrandProfileStore } from '../state/brandProfile';
import { useConnection } from '../state/connection';

/** Same limit as the server. */
const MAX_FOCUS_CHARS = 500;

export function BrandProfileScreen() {
  const t = useT();
  const { connection } = useConnection();
  const { result, setResult } = useBrandProfileStore();
  const [focus, setFocus] = useState('');
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<{ kind: 'error' | 'info'; text: string } | null>(null);
  const running = useRef<AbortController | null>(null);

  // Leaving the screen cancels an unfinished request instead of updating an unmounted view.
  useEffect(() => () => running.current?.abort(), []);

  if (connection === null) return null;
  const { client } = connection;

  const used = [...focus].length;
  const tooLong = used > MAX_FOCUS_CHARS;

  const run = async (event: FormEvent) => {
    event.preventDefault();
    if (busy || tooLong) return;
    const controller = new AbortController();
    running.current = controller;
    const usedFocus = focus.trim();
    setBusy(true);
    setMessage(null);
    try {
      const profile = await client.brandProfile({ focus: usedFocus }, controller.signal);
      setResult({ profile, focus: usedFocus });
    } catch (failure) {
      if (failure instanceof ApiClientError && failure.code === 'aborted') {
        setMessage({ kind: 'info', text: t('brand.cancelled') });
      } else if (failure instanceof ApiClientError && failure.code === 'not_found') {
        setMessage({ kind: 'error', text: t('brand.noKnowledge') });
      } else {
        setMessage({ kind: 'error', text: describeError(t, failure) });
      }
    } finally {
      if (running.current === controller) running.current = null;
      setBusy(false);
    }
  };

  return (
    <div className="space-y-6">
      <div className="space-y-1">
        <h1 className="text-xl font-black tracking-tight">{t('brand.title')}</h1>
        <p className="text-xs text-secondary-text">{t('brand.subtitle')}</p>
      </div>

      <Card>
        <form onSubmit={run} className="space-y-4" noValidate>
          <Field
            label={t('brand.focus.label')}
            hint={t('brand.focus.hint')}
            value={focus}
            onChange={(event) => setFocus(event.target.value)}
            disabled={busy}
            spellCheck={false}
            autoComplete="off"
            aria-invalid={tooLong || undefined}
          />
          <p className="text-[11px] text-secondary-text" aria-live="polite">
            {t('brand.focus.count', { used, max: MAX_FOCUS_CHARS })}
          </p>
          {tooLong ? <Notice kind="error">{t('brand.focus.tooLong', { max: MAX_FOCUS_CHARS })}</Notice> : null}

          {message === null ? null : <Notice kind={message.kind}>{message.text}</Notice>}
          {busy ? <Notice>{t('brand.runningHint')}</Notice> : null}

          <div className="flex flex-wrap items-center gap-3">
            <Button type="submit" loading={busy} disabled={tooLong}>
              {busy ? t('brand.running') : t('brand.run')}
            </Button>
            {busy ? (
              <Button variant="secondary" onClick={() => running.current?.abort()}>
                {t('brand.cancel')}
              </Button>
            ) : null}
          </div>
        </form>
      </Card>

      {result === null ? null : <ProfileView profile={result.profile} focus={result.focus} />}
    </div>
  );
}

function ProfileView({ profile, focus }: { profile: BrandProfile; focus: string }) {
  const t = useT();
  return (
    <Card className="space-y-5">
      <div className="space-y-1">
        <h2 className="text-sm font-black tracking-tight">{t('brand.result.title')}</h2>
        {focus === '' ? null : <p className="text-[11px] text-secondary-text">{t('brand.result.focus', { focus })}</p>}
      </div>
      <ResultSection labelKey="brand.field.voice">
        <Paragraph text={profile.voice} />
      </ResultSection>
      <ResultSection labelKey="brand.field.audience">
        <Paragraph text={profile.audience} />
      </ResultSection>
      <ResultSection labelKey="brand.field.key_products">
        <Chips items={profile.key_products} />
      </ResultSection>
      <ResultSection labelKey="brand.field.do_not_say">
        <Chips items={profile.do_not_say} />
      </ResultSection>
      <ResultSection labelKey="brand.field.tone_words">
        <Chips items={profile.tone_words} />
      </ResultSection>
      <ResultSection labelKey="brand.field.sources" hintKey="brand.sources.hint">
        <Chips items={profile.sources} mono />
      </ResultSection>
    </Card>
  );
}

/** One labelled section of the result. */
function ResultSection({ labelKey, hintKey, children }: { labelKey: MessageKey; hintKey?: MessageKey; children: ReactNode }) {
  const t = useT();
  return (
    <section className="space-y-1.5">
      <h3 className="text-[11px] font-bold tracking-wider text-secondary-text uppercase">{t(labelKey)}</h3>
      {hintKey === undefined ? null : <p className="text-[11px] text-secondary-text">{t(hintKey)}</p>}
      {children}
    </section>
  );
}

// All model output below is rendered as React text nodes: never parsed as HTML or Markdown.

function Paragraph({ text }: { text: string }) {
  return <p className="text-xs leading-relaxed break-words whitespace-pre-wrap">{text}</p>;
}

function Chips({ items, mono = false }: { items: string[]; mono?: boolean }) {
  const t = useT();
  if (items.length === 0) return <p className="text-xs text-secondary-text">{t('brand.none')}</p>;
  return (
    <ul className="flex flex-wrap gap-2">
      {items.map((item, index) => (
        <li
          key={`${index}-${item}`}
          className={`rounded-full border border-divider bg-bg-page px-3 py-1 text-xs break-all ${mono ? 'font-mono' : ''}`}
        >
          {item}
        </li>
      ))}
    </ul>
  );
}
