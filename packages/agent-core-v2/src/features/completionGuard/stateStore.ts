import { mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'pathe';

import type { ExecutionLedgerSnapshot } from './ledger';

export interface PersistedGuardState {
  readonly version: 1;
  readonly updatedAt: string;
  readonly downgradedModels: readonly string[];
  readonly prefillDisabledModels: readonly string[];
  readonly ledgerByScope: Readonly<Record<string, ExecutionLedgerSnapshot>>;
}

export function resolveStateFilePath(
  explicitStateFile: string | undefined,
  auditLogPath: string | undefined,
): string | undefined {
  const explicit = explicitStateFile?.trim();
  if (explicit !== undefined && explicit.length > 0) return explicit;
  const audit = auditLogPath?.trim();
  if (audit !== undefined && audit.length > 0) {
    return join(dirname(audit), 'guard-state.json');
  }
  return undefined;
}

export function makeLedgerScopeKey(agentId: string, cwd: string): string {
  const normCwd = cwd.replaceAll('\\', '/').replace(/\/+$/, '').toLowerCase();
  return `${agentId}::${normCwd}`;
}

export function loadPersistedStateSync(
  filePath: string,
  onError?: (error: unknown) => void,
): PersistedGuardState | undefined {
  try {
    const raw = readFileSync(filePath, 'utf8');
    const parsed: unknown = JSON.parse(raw);
    if (typeof parsed !== 'object' || parsed === null) return undefined;
    const obj = parsed as Record<string, unknown>;
    if (obj['version'] !== 1) return undefined;
    const downgradedModels = Array.isArray(obj['downgradedModels'])
      ? obj['downgradedModels'].filter((v): v is string => typeof v === 'string')
      : [];
    const prefillDisabledModels = Array.isArray(obj['prefillDisabledModels'])
      ? obj['prefillDisabledModels'].filter((v): v is string => typeof v === 'string')
      : [];
    const rawLedgers = obj['ledgerByScope'];
    const ledgerByScope: Record<string, ExecutionLedgerSnapshot> = {};
    if (typeof rawLedgers === 'object' && rawLedgers !== null && !Array.isArray(rawLedgers)) {
      for (const [k, v] of Object.entries(rawLedgers as Record<string, unknown>)) {
        if (typeof v === 'object' && v !== null && Array.isArray((v as ExecutionLedgerSnapshot).items)) {
          ledgerByScope[k] = v as ExecutionLedgerSnapshot;
        }
      }
    }
    return {
      version: 1,
      updatedAt: typeof obj['updatedAt'] === 'string' ? obj['updatedAt'] : new Date().toISOString(),
      downgradedModels,
      prefillDisabledModels,
      ledgerByScope,
    };
  } catch (error) {
    if ((error as NodeJS.ErrnoException)?.code !== 'ENOENT') {
      onError?.(error);
    }
    return undefined;
  }
}

export function savePersistedStateSync(
  filePath: string,
  state: PersistedGuardState,
  onError?: (error: unknown) => void,
): void {
  try {
    mkdirSync(dirname(filePath), { recursive: true });
    const tmpPath = `${filePath}.${process.pid}.tmp`;
    writeFileSync(tmpPath, JSON.stringify(state, null, 2), 'utf8');
    renameSync(tmpPath, filePath);
  } catch (error) {
    onError?.(error);
  }
}
