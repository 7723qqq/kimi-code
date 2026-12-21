import { mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'pathe';

import type { AdaptiveModelStats, VerifiedRecipe } from '#/features/returnShaping/types';
import type { ExecutionLedgerSnapshot } from './ledger';

export interface PersistedGuardState {
  readonly version: 1;
  readonly updatedAt: string;
  readonly downgradedModels: readonly string[];
  readonly prefillDisabledModels: readonly string[];
  readonly ledgerByScope: Readonly<Record<string, ExecutionLedgerSnapshot>>;
  readonly modelStatsByKey?: Readonly<Record<string, AdaptiveModelStats>>;
  readonly verifiedRecipesByScope?: Readonly<Record<string, readonly VerifiedRecipe[]>>;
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
    const rawModelStats = obj['modelStatsByKey'];
    const modelStatsByKey: Record<string, AdaptiveModelStats> = {};
    if (typeof rawModelStats === 'object' && rawModelStats !== null && !Array.isArray(rawModelStats)) {
      for (const [k, v] of Object.entries(rawModelStats as Record<string, unknown>)) {
        if (typeof v === 'object' && v !== null && typeof (v as AdaptiveModelStats).samples === 'number') {
          modelStatsByKey[k] = v as AdaptiveModelStats;
        }
      }
    }
    const rawRecipes = obj['verifiedRecipesByScope'];
    const verifiedRecipesByScope: Record<string, readonly VerifiedRecipe[]> = {};
    if (typeof rawRecipes === 'object' && rawRecipes !== null && !Array.isArray(rawRecipes)) {
      for (const [k, v] of Object.entries(rawRecipes as Record<string, unknown>)) {
        if (Array.isArray(v)) {
          verifiedRecipesByScope[k] = v as VerifiedRecipe[];
        }
      }
    }
    return {
      version: 1,
      updatedAt: typeof obj['updatedAt'] === 'string' ? obj['updatedAt'] : new Date().toISOString(),
      downgradedModels,
      prefillDisabledModels,
      ledgerByScope,
      modelStatsByKey,
      verifiedRecipesByScope,
    };
  } catch (error) {
    if ((error as NodeJS.ErrnoException)?.code !== 'ENOENT') {
      onError?.(error);
    }
    return undefined;
  }
}

export function mergePersistedGuardStates(
  disk: PersistedGuardState | undefined,
  incoming: PersistedGuardState,
): PersistedGuardState {
  if (disk === undefined) return incoming;
  const downgradedModels = [...new Set([...disk.downgradedModels, ...incoming.downgradedModels])];
  const prefillDisabledModels = [
    ...new Set([...disk.prefillDisabledModels, ...incoming.prefillDisabledModels]),
  ];

  const ledgerByScope: Record<string, ExecutionLedgerSnapshot> = { ...disk.ledgerByScope };
  for (const [scope, snap] of Object.entries(incoming.ledgerByScope)) {
    const prev = ledgerByScope[scope];
    if (prev === undefined || snap.updatedAt >= prev.updatedAt) {
      ledgerByScope[scope] = snap;
    }
  }

  const modelStatsByKey: Record<string, AdaptiveModelStats> = {
    ...disk.modelStatsByKey,
  };
  for (const [key, stats] of Object.entries(incoming.modelStatsByKey ?? {})) {
    const prev = modelStatsByKey[key];
    if (
      prev === undefined ||
      stats.samples > prev.samples ||
      (stats.samples === prev.samples && stats.lastUpdatedAt >= prev.lastUpdatedAt)
    ) {
      modelStatsByKey[key] = stats;
    }
  }

  const verifiedRecipesByScope: Record<string, readonly VerifiedRecipe[]> = {
    ...disk.verifiedRecipesByScope,
  };
  for (const [scope, recipes] of Object.entries(incoming.verifiedRecipesByScope ?? {})) {
    const prev = verifiedRecipesByScope[scope] ?? [];
    const byId = new Map<string, VerifiedRecipe>();
    for (const r of prev) byId.set(r.id, r);
    for (const r of recipes) byId.set(r.id, r);
    verifiedRecipesByScope[scope] = [...byId.values()].slice(-40);
  }

  return {
    version: 1,
    updatedAt: incoming.updatedAt >= disk.updatedAt ? incoming.updatedAt : disk.updatedAt,
    downgradedModels,
    prefillDisabledModels,
    ledgerByScope,
    modelStatsByKey,
    verifiedRecipesByScope,
  };
}

export function savePersistedStateSync(
  filePath: string,
  state: PersistedGuardState,
  onError?: (error: unknown) => void,
): void {
  try {
    mkdirSync(dirname(filePath), { recursive: true });
    const disk = loadPersistedStateSync(filePath);
    const merged = mergePersistedGuardStates(disk, state);
    const tmpPath = `${filePath}.${process.pid}.${Date.now()}.tmp`;
    writeFileSync(tmpPath, JSON.stringify(merged, null, 2), 'utf8');
    renameSync(tmpPath, filePath);
  } catch (error) {
    onError?.(error);
  }
}
