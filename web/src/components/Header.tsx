import { useState } from 'react';
import { useT, type MessageKey } from '../i18n';
import { Button, cn } from './ui';

export interface NavItem<Id extends string> {
  id: Id;
  labelKey: MessageKey;
}

function ThemeToggle() {
  const t = useT();
  const [theme, setTheme] = useState<'light' | 'dark'>(() =>
    document.documentElement.getAttribute('data-theme') === 'light' ? 'light' : 'dark',
  );

  const toggle = () => {
    const next = theme === 'dark' ? 'light' : 'dark';
    setTheme(next);
    document.documentElement.setAttribute('data-theme', next);
    try {
      localStorage.setItem('theme', next);
    } catch {
      // Not remembered; the choice still applies for this page.
    }
  };

  const label = t(theme === 'dark' ? 'theme.toLight' : 'theme.toDark');
  return (
    <button
      type="button"
      onClick={toggle}
      aria-label={label}
      title={label}
      className="flex h-9 w-9 cursor-pointer items-center justify-center rounded-full border border-divider text-secondary-text transition-colors hover:bg-bg-card-hover hover:text-primary-text focus-visible:outline-2 focus-visible:outline-primary"
    >
      <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="2" aria-hidden="true">
        {theme === 'dark' ? (
          <>
            <circle cx="12" cy="12" r="4" />
            <path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4" />
          </>
        ) : (
          <path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z" />
        )}
      </svg>
    </button>
  );
}

interface HeaderProps<Id extends string> {
  items: ReadonlyArray<NavItem<Id>>;
  active: Id;
  onSelect: (id: Id) => void;
  /** Where the UI is connected, for display only (never the key). */
  target: string | null;
  onDisconnect: () => void;
}

export function Header<Id extends string>({ items, active, onSelect, target, onDisconnect }: HeaderProps<Id>) {
  const t = useT();
  return (
    <header className="glass-panel sticky top-0 z-10 w-full">
      <div className="mx-auto flex max-w-5xl flex-wrap items-center justify-between gap-x-6 gap-y-2 px-4 py-3 sm:px-6">
        <span className="text-base font-black tracking-tight text-primary-text">{t('app.name')}</span>

        {target === null ? null : (
          <nav aria-label={t('nav.label')} className="order-last flex w-full gap-1 sm:order-none sm:w-auto">
            {items.map((item) => (
              <button
                key={item.id}
                type="button"
                onClick={() => onSelect(item.id)}
                aria-current={item.id === active ? 'page' : undefined}
                className={cn(
                  'cursor-pointer rounded-full px-4 py-1.5 text-xs font-semibold transition-colors focus-visible:outline-2 focus-visible:outline-primary',
                  item.id === active
                    ? 'bg-primary/10 text-primary'
                    : 'text-secondary-text hover:text-primary-text',
                )}
              >
                {t(item.labelKey)}
              </button>
            ))}
          </nav>
        )}

        <div className="flex items-center gap-3">
          {target === null ? null : (
            <>
              <span className="hidden max-w-48 truncate text-[11px] text-secondary-text sm:inline">
                {t('nav.connectedTo', { target })}
              </span>
              <Button variant="secondary" className="px-4 py-1.5" onClick={onDisconnect}>
                {t('nav.disconnect')}
              </Button>
            </>
          )}
          <ThemeToggle />
        </div>
      </div>
    </header>
  );
}
