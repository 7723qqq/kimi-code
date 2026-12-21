import { logWarn } from './log';

export function safeGetString(key: string): string | null {
  try {
    return globalThis.localStorage.getItem(key);
  } catch {
    return null;
  }
}

export function safeSetString(key: string, value: string): void {
  try {
    globalThis.localStorage.setItem(key, value);
  } catch (error) {
    if (!(error instanceof DOMException && (error.name === 'SecurityError' || error.name === 'QuotaExceededError'))) {
      logWarn('[safeStorage] setItem failed', key, error);
    }
  }
}

export function safeRemove(key: string): void {
  try {
    globalThis.localStorage.removeItem(key);
  } catch (error) {
    if (!(error instanceof DOMException && error.name === 'SecurityError')) {
      logWarn('[safeStorage] removeItem failed', key, error);
    }
  }
}

export function safeSetJson(key: string, value: unknown): void {
  try {
    globalThis.localStorage.setItem(key, JSON.stringify(value));
  } catch (error) {
    if (!(error instanceof DOMException && (error.name === 'SecurityError' || error.name === 'QuotaExceededError'))) {
      logWarn('[safeStorage] setJson failed', key, error);
    }
  }
}
