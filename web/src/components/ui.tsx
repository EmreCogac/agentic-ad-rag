import type { ButtonHTMLAttributes, InputHTMLAttributes, ReactNode } from 'react';

/** Join class names, skipping falsy values. */
export function cn(...parts: Array<string | false | null | undefined>): string {
  return parts.filter(Boolean).join(' ');
}

export function Spinner({ className }: { className?: string }) {
  return (
    <span
      aria-hidden="true"
      className={cn(
        'inline-block h-4 w-4 animate-spin rounded-full border-2 border-current border-t-transparent',
        className,
      )}
    />
  );
}

type ButtonVariant = 'primary' | 'secondary' | 'danger' | 'ghost';

const BUTTON_VARIANTS: Record<ButtonVariant, string> = {
  primary: 'bg-primary text-white shadow-md shadow-primary/20 hover:bg-primary-hover',
  secondary: 'border border-divider text-primary-text hover:bg-bg-card-hover',
  danger: 'border border-red-500/40 text-red-500 hover:bg-red-500/10',
  ghost: 'text-secondary-text hover:bg-bg-card-hover hover:text-primary-text',
};

interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  loading?: boolean;
}

export function Button({
  variant = 'primary',
  loading = false,
  className,
  disabled,
  type = 'button',
  children,
  ...rest
}: ButtonProps) {
  return (
    <button
      type={type}
      disabled={disabled === true || loading}
      aria-busy={loading || undefined}
      className={cn(
        'inline-flex cursor-pointer items-center justify-center gap-2 rounded-full px-5 py-2.5 text-xs font-bold transition-colors',
        'focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary',
        'disabled:cursor-not-allowed disabled:opacity-50',
        BUTTON_VARIANTS[variant],
        className,
      )}
      {...rest}
    >
      {loading ? <Spinner /> : null}
      {children}
    </button>
  );
}

export function Card({ children, className }: { children: ReactNode; className?: string }) {
  return (
    <section className={cn('rounded-xl border border-divider bg-bg-card p-6 shadow-lg', className)}>
      {children}
    </section>
  );
}

type NoticeKind = 'error' | 'warning' | 'info';

const NOTICE_STYLES: Record<NoticeKind, string> = {
  error: 'border-red-500/40 bg-red-500/10 text-red-500',
  warning: 'border-amber-500/40 bg-amber-500/10 text-amber-500',
  info: 'border-divider bg-bg-page text-secondary-text',
};

/** Inline message. Errors use role="alert" so screen readers announce them. */
export function Notice({ kind = 'info', children }: { kind?: NoticeKind; children: ReactNode }) {
  return (
    <p
      role={kind === 'error' ? 'alert' : 'status'}
      className={cn('rounded-lg border px-3.5 py-2.5 text-xs leading-relaxed', NOTICE_STYLES[kind])}
    >
      {children}
    </p>
  );
}

interface FieldProps extends InputHTMLAttributes<HTMLInputElement> {
  label: string;
  hint?: string | undefined;
}

/** A labelled text input; the hint is wired up with aria-describedby. */
export function Field({ label, hint, id, className, ...rest }: FieldProps) {
  const inputId = id ?? `field-${label.toLowerCase().replace(/[^a-z0-9]+/g, '-')}`;
  const hintId = hint === undefined ? undefined : `${inputId}-hint`;
  return (
    <div className="space-y-1.5">
      <label htmlFor={inputId} className="block text-[11px] font-bold tracking-wider text-secondary-text uppercase">
        {label}
      </label>
      <input
        id={inputId}
        aria-describedby={hintId}
        className={cn(
          'w-full rounded-lg border border-divider bg-bg-page px-3.5 py-2.5 text-xs text-primary-text',
          'placeholder:text-secondary-text/60 focus:border-primary focus:outline-none',
          className,
        )}
        {...rest}
      />
      {hint === undefined ? null : (
        <p id={hintId} className="text-[11px] text-secondary-text">
          {hint}
        </p>
      )}
    </div>
  );
}
