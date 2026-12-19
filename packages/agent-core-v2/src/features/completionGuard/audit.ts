import { appendFile, mkdir } from 'node:fs/promises';
import { homedir } from 'node:os';
import { dirname, join } from 'pathe';

import type { GuardAuditEvent } from './types';

export function resolveAuditLogPath(raw: string | undefined): string | undefined {
  if (raw === undefined) return undefined;
  const trimmed = raw.trim();
  if (trimmed.length === 0) return undefined;
  if (trimmed === '~') return homedir();
  if (trimmed.startsWith('~/') || trimmed.startsWith('~\\')) {
    return join(homedir(), trimmed.slice(2));
  }
  return trimmed;
}

export async function appendAuditEvent(
  rawPath: string | undefined,
  event: GuardAuditEvent,
  onError?: (error: unknown) => void,
): Promise<void> {
  const path = resolveAuditLogPath(rawPath);
  if (path === undefined) return;
  try {
    await mkdir(dirname(path), { recursive: true });
    await appendFile(path, `${JSON.stringify(event)}\n`, 'utf8');
  } catch (error) {
    onError?.(error);
  }
}
