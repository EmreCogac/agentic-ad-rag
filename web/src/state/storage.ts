/**
 * The only module that touches browser storage for connection data.
 *
 * - The API base URL is not secret, so it is remembered in localStorage.
 * - The API key is never written to localStorage. It is written to
 *   sessionStorage only when the user explicitly opts in, and is removed on
 *   disconnect or when the saved session no longer works.
 */

const BASE_URL_KEY = 'adrag.baseUrl';
const SESSION_KEY = 'adrag.session';

export interface SavedSession {
  baseUrl: string;
  apiKey: string;
}

export function loadBaseUrl(): string {
  try {
    return localStorage.getItem(BASE_URL_KEY) ?? '';
  } catch {
    return '';
  }
}

export function saveBaseUrl(baseUrl: string): void {
  try {
    localStorage.setItem(BASE_URL_KEY, baseUrl);
  } catch {
    // Storage unavailable (private mode, quota): the address is simply not remembered.
  }
}

export function loadSession(): SavedSession | null {
  try {
    const raw = sessionStorage.getItem(SESSION_KEY);
    if (raw === null) return null;
    const value: unknown = JSON.parse(raw);
    if (
      typeof value === 'object' &&
      value !== null &&
      'baseUrl' in value &&
      'apiKey' in value &&
      typeof value.baseUrl === 'string' &&
      typeof value.apiKey === 'string' &&
      value.apiKey !== ''
    ) {
      return { baseUrl: value.baseUrl, apiKey: value.apiKey };
    }
  } catch {
    // Corrupt or unavailable: treated as no session.
  }
  return null;
}

export function saveSession(session: SavedSession): void {
  try {
    sessionStorage.setItem(SESSION_KEY, JSON.stringify(session));
  } catch {
    // Not saved; the user stays connected in memory for this page load.
  }
}

export function clearSession(): void {
  try {
    sessionStorage.removeItem(SESSION_KEY);
  } catch {
    // Nothing to clear.
  }
}
