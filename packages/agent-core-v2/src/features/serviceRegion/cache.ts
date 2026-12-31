import { randomBytes } from 'node:crypto';
import { mkdirSync, readFileSync, renameSync, unlinkSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

import type { KimiRegion } from './profile';

export const KIMI_REGION_CACHE_FILENAME = 'region.json';

export interface KimiRegionCacheRecord {
  readonly version: 1;
  readonly authState: 'logged-out';
  readonly region: KimiRegion;
  readonly source: 'local-signals';
}

function cachePath(homeDir: string): string {
  return join(homeDir, KIMI_REGION_CACHE_FILENAME);
}

function parseCache(raw: string): KimiRegionCacheRecord | undefined {
  try {
    const value = JSON.parse(raw) as Record<string, unknown>;
    if (
      value['version'] === 1 &&
      value['authState'] === 'logged-out' &&
      (value['region'] === 'mainland-cn' || value['region'] === 'global') &&
      value['source'] === 'local-signals'
    ) {
      return {
        version: 1,
        authState: 'logged-out',
        region: value['region'],
        source: 'local-signals',
      };
    }
  } catch {
    return undefined;
  }
  return undefined;
}

export function readKimiRegionCache(homeDir: string): KimiRegionCacheRecord | undefined {
  let raw: string;
  try {
    raw = readFileSync(cachePath(homeDir), 'utf-8');
  } catch {
    return undefined;
  }
  return parseCache(raw);
}

export function writeKimiRegionCache(homeDir: string, region: KimiRegion): void {
  const record: KimiRegionCacheRecord = {
    version: 1,
    authState: 'logged-out',
    region,
    source: 'local-signals',
  };
  const filePath = cachePath(homeDir);
  const tempPath = join(
    homeDir,
    `.${KIMI_REGION_CACHE_FILENAME}.${process.pid}.${randomBytes(6).toString('hex')}.tmp`,
  );
  try {
    mkdirSync(homeDir, { recursive: true, mode: 0o700 });
    writeFileSync(tempPath, `${JSON.stringify(record)}\n`, {
      encoding: 'utf-8',
      mode: 0o600,
    });
    renameSync(tempPath, filePath);
  } catch {
    try {
      unlinkSync(tempPath);
    } catch {
      return;
    }
  }
}

export function clearKimiRegionCache(homeDir: string): void {
  try {
    unlinkSync(cachePath(homeDir));
  } catch {
    return;
  }
}
