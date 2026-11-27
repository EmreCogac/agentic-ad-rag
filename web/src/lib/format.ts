import type { MessageKey } from '../i18n/en';

/** Human-readable byte size using binary units, for example `1 MiB`. */
export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return '-';
  const units = ['B', 'KiB', 'MiB', 'GiB'];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  const rounded = Number.isInteger(value) ? String(value) : value.toFixed(1);
  return `${rounded} ${units[unit]}`;
}

export interface ProviderDescription {
  typeKey: MessageKey;
  provider: string;
  model: string;
}

/**
 * Split a provider id such as `api:openai-compatible:text-embedding-3-small`
 * into a type, provider and model. Unknown shapes fall back to showing the id
 * as the model so nothing is hidden.
 */
export function describeProviderId(id: string): ProviderDescription {
  const [kind, provider, ...rest] = id.split(':');
  const model = rest.join(':');
  if (kind && provider && model) {
    const typeKey: MessageKey =
      kind === 'api' ? 'settings.type.api' : kind === 'local' ? 'settings.type.local' : 'settings.type.other';
    return { typeKey, provider, model };
  }
  if (kind === 'fake' && provider) {
    return { typeKey: 'settings.type.test', provider: 'fake', model: provider };
  }
  return { typeKey: 'settings.type.other', provider: '-', model: id };
}
