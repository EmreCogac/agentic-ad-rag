import { createContext, useContext, type ReactNode } from 'react';
import { en, type MessageKey, type Messages } from './en';

export type { MessageKey, Messages };
export type Translate = (key: MessageKey, values?: Record<string, string | number>) => string;

function createTranslate(messages: Messages): Translate {
  return (key, values) =>
    messages[key].replace(/\{(\w+)\}/g, (placeholder, name: string) => {
      const value = values?.[name];
      return value === undefined ? placeholder : String(value);
    });
}

const I18nContext = createContext<Translate>(createTranslate(en));

/** Provide a different language. Only English ships today; add `tr.ts` later. */
export function I18nProvider({ messages = en, children }: { messages?: Messages; children: ReactNode }) {
  return <I18nContext.Provider value={createTranslate(messages)}>{children}</I18nContext.Provider>;
}

/** Look up a message: `const t = useT(); t('connect.title')`. */
export function useT(): Translate {
  return useContext(I18nContext);
}
