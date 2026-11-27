import type { ReactNode } from 'react';
import { Card, Notice } from '../components/ui';
import { useT, type MessageKey } from '../i18n';
import { describeProviderId, formatBytes } from '../lib/format';
import { useConnection } from '../state/connection';

function Section({ titleKey, children }: { titleKey: MessageKey; children: ReactNode }) {
  const t = useT();
  return (
    <Card>
      <h2 className="mb-4 text-sm font-black tracking-tight">{t(titleKey)}</h2>
      <dl className="grid grid-cols-[max-content_1fr] gap-x-6 gap-y-2 text-xs">{children}</dl>
    </Card>
  );
}

function Row({ label, value }: { label: string; value: string }) {
  return (
    <>
      <dt className="text-secondary-text">{label}</dt>
      {/* Text node on purpose: provider ids come from the server and are never treated as HTML. */}
      <dd className="font-mono break-all">{value}</dd>
    </>
  );
}

/** Read-only view of the server's configured providers and limits. */
export function SettingsScreen() {
  const t = useT();
  const { connection } = useConnection();
  if (connection === null) return null;
  const { settings } = connection;
  const embedding = describeProviderId(settings.embedding.id);
  const llm = describeProviderId(settings.llm.id);

  return (
    <div className="space-y-5">
      <h1 className="text-xl font-black tracking-tight">{t('settings.title')}</h1>
      <Notice>{t('settings.readOnly')}</Notice>

      <Section titleKey="settings.embedding">
        <Row label={t('settings.type')} value={t(embedding.typeKey)} />
        <Row label={t('settings.provider')} value={embedding.provider} />
        <Row label={t('settings.model')} value={embedding.model} />
        <Row label={t('settings.dimensions')} value={String(settings.embedding.dimensions)} />
        <Row label={t('settings.id')} value={settings.embedding.id} />
      </Section>

      <Section titleKey="settings.llm">
        <Row label={t('settings.type')} value={t(llm.typeKey)} />
        <Row label={t('settings.provider')} value={llm.provider} />
        <Row label={t('settings.model')} value={llm.model} />
        <Row label={t('settings.id')} value={settings.llm.id} />
      </Section>

      <Section titleKey="settings.limits">
        <Row label={t('settings.maxDocument')} value={formatBytes(settings.limits.max_document_bytes)} />
        <Row label={t('settings.maxBody')} value={formatBytes(settings.limits.max_body_bytes)} />
      </Section>
    </div>
  );
}
