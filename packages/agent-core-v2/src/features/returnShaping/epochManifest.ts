import { existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { dirname } from 'pathe';

import type { FactCard } from './types';

export interface EpochManifest {
  readonly version: 1;
  readonly updatedAt: string;
  readonly sessionId: string;
  readonly conversationRootHash: string;
  readonly rawPrefixHash?: string;
  readonly epochRevision: number;
  readonly frozenWatermarkIndex: number;
  readonly workspaceMutationEpoch: number;
  readonly prefixHashes: readonly string[];
  readonly frozenFactCards: readonly FactCard[];
  readonly foldedIndices: readonly number[];
  readonly eligibleUnpinIndices: readonly number[];
  readonly frozenPrefix?: readonly unknown[];
}

export function loadEpochManifestSync(
  filePath: string,
  onWarn?: (error: unknown) => void,
): EpochManifest | undefined {
  if (!existsSync(filePath)) return undefined;
  try {
    const raw = readFileSync(filePath, 'utf8');
    const parsed: unknown = JSON.parse(raw);
    if (typeof parsed !== 'object' || parsed === null) return undefined;
    const obj = parsed as Partial<EpochManifest>;
    if (obj.version !== 1 || typeof obj.epochRevision !== 'number') return undefined;
    return {
      version: 1,
      updatedAt: typeof obj.updatedAt === 'string' ? obj.updatedAt : '',
      sessionId: typeof obj.sessionId === 'string' ? obj.sessionId : '',
      conversationRootHash:
        typeof obj.conversationRootHash === 'string' ? obj.conversationRootHash : '',
      ...(typeof obj.rawPrefixHash === 'string' ? { rawPrefixHash: obj.rawPrefixHash } : {}),
      epochRevision: obj.epochRevision,
      frozenWatermarkIndex:
        typeof obj.frozenWatermarkIndex === 'number' ? obj.frozenWatermarkIndex : 0,
      workspaceMutationEpoch:
        typeof obj.workspaceMutationEpoch === 'number' ? obj.workspaceMutationEpoch : 0,
      prefixHashes: Array.isArray(obj.prefixHashes) ? obj.prefixHashes : [],
      frozenFactCards: Array.isArray(obj.frozenFactCards) ? obj.frozenFactCards : [],
      foldedIndices: Array.isArray(obj.foldedIndices) ? obj.foldedIndices : [],
      eligibleUnpinIndices: Array.isArray(obj.eligibleUnpinIndices)
        ? obj.eligibleUnpinIndices
        : [],
      ...(Array.isArray(obj.frozenPrefix) ? { frozenPrefix: obj.frozenPrefix } : {}),
    };
  } catch (error) {
    onWarn?.(error);
    return undefined;
  }
}

export function saveEpochManifestSync(
  filePath: string,
  manifest: EpochManifest,
  onWarn?: (error: unknown) => void,
): boolean {
  try {
    mkdirSync(dirname(filePath), { recursive: true });
    const tmp = `${filePath}.${process.pid}.tmp`;
    writeFileSync(tmp, JSON.stringify(manifest, null, 2), 'utf8');
    renameSync(tmp, filePath);
    return true;
  } catch (error) {
    onWarn?.(error);
    return false;
  }
}
