import { ApiClientError } from '../api/client';
import type { Translate } from '../i18n';

/** Turn any thrown value into a translated, safe-to-display message. */
export function describeError(t: Translate, error: unknown): string {
  if (!(error instanceof ApiClientError)) return t('error.generic');
  if (error.code === 'rate_limited') {
    return error.retryAfterSeconds === undefined
      ? t('error.rate_limited_soon')
      : t('error.rate_limited', { seconds: error.retryAfterSeconds });
  }
  return t(`error.${error.code}`);
}
