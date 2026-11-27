import { describe, expect, it } from 'vitest';
import indexHtml from '../../index.html?raw';

/** Every non-test source file, as text. */
const sources = import.meta.glob<string>(['/src/**/*.{ts,tsx}', '!/src/**/*.test.{ts,tsx}', '!/src/test/**'], {
  query: '?raw',
  import: 'default',
  eager: true,
});

describe('source hygiene', () => {
  it('finds the sources it is meant to check', () => {
    expect(Object.keys(sources).length).toBeGreaterThan(8);
  });

  it('never builds HTML from text', () => {
    const forbidden = [/dangerouslySetInnerHTML/, /\binnerHTML\b/, /\bouterHTML\b/, /insertAdjacentHTML/, /document\.write/, /\beval\s*\(/, /new Function\s*\(/];
    for (const [file, text] of Object.entries(sources)) {
      for (const pattern of forbidden) {
        expect(pattern.test(text), `${file} matches ${String(pattern)}`).toBe(false);
      }
    }
  });

  it('never logs', () => {
    for (const [file, text] of Object.entries(sources)) {
      expect(/\bconsole\./.test(text), `${file} uses console`).toBe(false);
    }
  });

  it('touches browser storage only in the storage module and the theme toggle', () => {
    const allowed = ['/src/state/storage.ts', '/src/components/Header.tsx'];
    for (const [file, text] of Object.entries(sources)) {
      if (allowed.includes(file)) continue;
      expect(/localStorage|sessionStorage|document\.cookie/.test(code(text)), `${file} uses storage`).toBe(false);
    }
    // The theme toggle may store only the theme; the key must never go to localStorage.
    const storage = sources['/src/state/storage.ts'] ?? '';
    const localStorageUses = storage.match(/localStorage\.\w+\([^)]*\)/g) ?? [];
    for (const use of localStorageUses) expect(use).toContain('BASE_URL_KEY');
    expect(sources['/src/components/Header.tsx']).not.toMatch(/apiKey/);
  });

  it('loads no third-party origins', () => {
    // Only the documented example address may appear (as a placeholder).
    const hostname = /https?:\/\/(?!localhost\b|127\.0\.0\.1\b|api\.example\.com\b)[a-z0-9[]/i;
    for (const [file, text] of Object.entries(sources)) {
      expect(hostname.test(code(text)), `${file} references an external URL`).toBe(false);
    }
  });

  it('keeps index.html free of inline scripts, inline styles and event handlers', () => {
    expect(indexHtml).not.toMatch(/<script(?![^>]*\bsrc=)[^>]*>/i);
    expect(indexHtml).not.toMatch(/\sstyle\s*=/i);
    expect(indexHtml).not.toMatch(/\son[a-z]+\s*=/i);
    expect(indexHtml).not.toMatch(/https?:\/\//i);
  });
});

/** Source with comments removed, so the checks look at code and strings only. */
function code(text: string): string {
  return text
    .replace(/\/\*[\s\S]*?\*\//g, '')
    .split('\n')
    .filter((line) => !/^\s*\/\//.test(line))
    .join('\n');
}
