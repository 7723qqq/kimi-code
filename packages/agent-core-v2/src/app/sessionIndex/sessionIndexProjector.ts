import type { ILogService } from '#/_base/log/log';
import type { SessionIndexReconciledEvent } from '#/app/telemetry/events';
import type { ITelemetryService } from '#/app/telemetry/telemetry';
import type { IAtomicDocumentStore } from '#/persistence/interface/atomicDocumentStore';
import type { IQueryStore} from '#/persistence/interface/queryStore';
import { type WriteOp } from '#/persistence/interface/queryStore';
import type { IFileSystemStorageService } from '#/persistence/interface/storage';
import { normalizeSessionDirs } from '#/session/workspaceContext/workspaceRoots';

import type { SessionSummary } from './sessionIndex';
import { clearDirtyMarks, dirtyMarkSessionIds, listDirtyMarks } from './sessionIndexDirtyJournal';
import {
  SESSION_COLLECTION,
  SESSION_INDEX_MANIFEST,
  SESSION_INDEX_SCHEMA_VERSION,
} from './sessionIndexModel';
import {
  listSessionIds,
  listProjectIds,
  mapBounded,
  readSessionScanCache,
  readSessionSummary,

  statSessionStateFile,
  summaryEquals,
  writeSessionScanCache,
  type SessionScanCacheEntry,
} from './sessionIndexSource';

const WRITE_CHUNK = 4096;
const SCAN_CONCURRENCY = 16;
const STAT_CONCURRENCY = 64;
const SHARED_SCAN_REUSE_MS = 30_000;

export interface SessionIndexProjectorDeps {
  readonly storage: IFileSystemStorageService;
  readonly docs: IAtomicDocumentStore;
  readonly queryStore: IQueryStore;
  readonly log: ILogService;
  readonly telemetry: ITelemetryService;
  readonly sessionsScope: string;
  readonly shutdownSignal: AbortSignal;
  readonly primaryByProject: () => Promise<Readonly<Record<string, string>>>;
}

export interface ProjectionResult {
  readonly generation: number;
  readonly sessions: number;
}

export interface ReconcileResult {
  readonly sessions: number;
  readonly upserted: number;
  readonly removed: number;
}

export interface AuthoritativeScan {
  readonly summaries: SessionSummary[];
  readonly sourceSessionCount: number;
  readonly projectSignals?: Record<string, number>;
  readonly primaryByProject: Readonly<Record<string, string>>;
}

interface ScanSlot {
  readonly promise: Promise<AuthoritativeScan>;
  reusableUntil: number;
  settled: boolean;
  value?: AuthoritativeScan;
}

export class SessionIndexProjector {
  private scanSlot: ScanSlot | undefined;

  constructor(private readonly deps: SessionIndexProjectorDeps) {}

  invalidateScan(): void {
    this.scanSlot = undefined;
  }

  sharedScan(): Promise<AuthoritativeScan> {
    const slot = this.scanSlot;
    if (slot !== undefined && (!slot.settled || Date.now() < slot.reusableUntil)) {
      return slot.promise;
    }
    return this.startScan();
  }

  async sharedScanForRead(
    isFresh?: (scan: AuthoritativeScan) => Promise<boolean>,
  ): Promise<AuthoritativeScan> {
    if (isFresh === undefined) return this.sharedScan();
    const slot = this.scanSlot;
    if (slot !== undefined && !slot.settled) return slot.promise;
    if (slot?.value !== undefined && Date.now() < slot.reusableUntil) {
      if (await isFresh(slot.value)) return slot.value;
      if (this.scanSlot !== slot && this.scanSlot !== undefined) return this.scanSlot.promise;
    }
    return this.startScan();
  }

  private startScan(): Promise<AuthoritativeScan> {
    this.deps.shutdownSignal.throwIfAborted();
    const slot: ScanSlot = {
      promise: this.scanAuthoritative(),
      reusableUntil: 0,
      settled: false,
    };
    const markResolved = (value: AuthoritativeScan): void => {
      slot.value = value;
      slot.reusableUntil = Date.now() + SHARED_SCAN_REUSE_MS;
      slot.settled = true;
    };
    const markRejected = (): void => {
      slot.settled = true;
      if (this.scanSlot === slot) this.scanSlot = undefined;
    };
    void slot.promise.then(markResolved, markRejected);
    this.scanSlot = slot;
    return slot.promise;
  }

  async project(generation: number): Promise<ProjectionResult> {
    const scan = this.sharedScan();
    try {
      return await this.doProject(generation, scan);
    } finally {
      if (this.scanSlot?.promise === scan) this.scanSlot = undefined;
    }
  }

  private async doProject(
    generation: number,
    scan: Promise<AuthoritativeScan>,
  ): Promise<ProjectionResult> {
    const { queryStore, log } = this.deps;
    const epoch = queryStore.storeEpoch();
    const { summaries, sourceSessionCount, projectSignals, primaryByProject } = await scan;
    const liveIds = new Set(summaries.map((summary) => summary.id));
    const unscanned = (await queryStore.listKeys(SESSION_COLLECTION)).filter(
      (key) => !liveIds.has(key),
    );
    const carried =
      generation > 1 ? await this.readCarriedSummaries(unscanned) : [];
    await this.batchChunks(
      summaries.map((summary) => ({
        kind: 'put' as const,
        collection: SESSION_COLLECTION,
        key: summary.id,
        value: summary,
      })),
    );
    if (carried.length > 0) {
      await this.batchChunks(
        carried.map((summary) => ({
          kind: 'put' as const,
          collection: SESSION_COLLECTION,
          key: summary.id,
          value: summary,
        })),
      );
    }
    const carriedIds = new Set(carried.map((summary) => summary.id));
    await this.batchChunks(
      unscanned
        .filter((key) => !carriedIds.has(key))
        .map((key) => ({
          kind: 'delete' as const,
          collection: SESSION_COLLECTION,
          key,
        })),
    );
    const publishedCount = summaries.length + carried.length;
    await queryStore.setCheckpoint(
      SESSION_INDEX_MANIFEST,
      {
        seq: generation,
        sourceSessionCount,
        schemaVersion: SESSION_INDEX_SCHEMA_VERSION,
        projectSignals,
        projectPrimaries: primaryByProject,
      },
      epoch,
    );
    log.info('session index generation published', {
      generation,
      sessions: publishedCount,
    });
    return { generation, sessions: publishedCount };
  }

  private async readCarriedSummaries(
    unscanned: readonly string[],
  ): Promise<readonly SessionSummary[]> {
    const { queryStore, docs, storage, sessionsScope } = this.deps;
    if (unscanned.length === 0) return [];
    const stored = await queryStore.getMany<SessionSummary>(SESSION_COLLECTION, unscanned);
    const carried = await mapBounded(unscanned, SCAN_CONCURRENCY, async (key) => {
      const projectId = stored.get(key)?.projectId;
      if (projectId === undefined) return;
      if ((await statSessionStateFile(storage, sessionsScope, projectId, key)) === undefined) {
        return;
      }
      return readSessionSummary(docs, sessionsScope, projectId, key);
    });
    return carried.filter((summary): summary is SessionSummary => summary !== undefined);
  }

  async reconcile(
    generation: number,
    trigger: SessionIndexReconciledEvent['trigger'],
  ): Promise<ReconcileResult> {
    const { queryStore, docs, storage, log, sessionsScope, telemetry } = this.deps;
    const startedAt = Date.now();
    const epoch = queryStore.storeEpoch();
    const marks = await listDirtyMarks(storage, sessionsScope);
    const changed = dirtyMarkSessionIds(marks);

    const projectIds = await listProjectIds(storage, sessionsScope);
    const primaryByProject = await this.deps.primaryByProject();
    const authoritative = new Map<string, string>();
    const projectSignals: Record<string, number> = {};
    let signalsComplete = true;
    const projectEntries = await mapBounded(projectIds, SCAN_CONCURRENCY, async (projectId) => {
      const [signal, sessionIds] = await Promise.all([
        storage.mtime(sessionsScope, projectId),
        listSessionIds(storage, sessionsScope, projectId),
      ]);
      return { projectId, signal, sessionIds };
    });
    for (const { projectId, signal, sessionIds } of projectEntries) {
      if (signal === undefined) signalsComplete = false;
      else projectSignals[projectId] = signal;
      for (const sessionId of sessionIds) {
        authoritative.set(sessionId, projectId);
      }
    }
    const storedKeys = await queryStore.listKeys(SESSION_COLLECTION);
    const stored = new Set(storedKeys);
    for (const sessionId of authoritative.keys()) {
      if (!stored.has(sessionId)) changed.add(sessionId);
    }
    for (const key of storedKeys) {
      if (!authoritative.has(key)) changed.add(key);
    }

    const olds = await queryStore.getMany<SessionSummary>(SESSION_COLLECTION, [...changed]);
    const upserts: WriteOp[] = [];
    const removals: WriteOp[] = [];
    await mapBounded([...changed], SCAN_CONCURRENCY, async (sessionId) => {
      const projectId = authoritative.get(sessionId);
      const summary =
        projectId === undefined
          ? undefined
          : await readSessionSummary(
              docs,
              sessionsScope,
              projectId,
              sessionId,
              primaryByProject[projectId],
            );
      if (summary === undefined) {
        if (olds.get(sessionId) !== undefined) {
          removals.push({ kind: 'delete', collection: SESSION_COLLECTION, key: sessionId });
        }
        return;
      }
      const existing = olds.get(sessionId);
      if (existing === undefined || !summaryEquals(existing, summary)) {
        upserts.push({
          kind: 'put',
          collection: SESSION_COLLECTION,
          key: sessionId,
          value: summary,
        });
      }
    });

    await this.batchChunks([...upserts, ...removals]);
    const manifest = await queryStore.getCheckpoint(SESSION_INDEX_MANIFEST);
    if (manifest?.seq === generation) {
      await queryStore.setCheckpoint(
        SESSION_INDEX_MANIFEST,
        {
          seq: generation,
          sourceSessionCount: authoritative.size,
          schemaVersion: SESSION_INDEX_SCHEMA_VERSION,
          projectSignals: signalsComplete ? projectSignals : undefined,
          projectPrimaries: primaryByProject,
        },
        epoch,
      );
    }
    await clearDirtyMarks(storage, sessionsScope, marks);
    const result = {
      sessions: authoritative.size,
      upserted: upserts.length,
      removed: removals.length,
    };
    if (result.upserted > 0 || result.removed > 0) {
      log.info('session index reconciliation repaired drift', { generation, ...result });
    }
    telemetry.track2('session_index_reconciled', {
      trigger,
      duration_ms: Date.now() - startedAt,
      scanned_sessions: result.sessions,
      upserted: result.upserted,
      removed: result.removed,
    });
    return result;
  }

  private async scanAuthoritative(): Promise<AuthoritativeScan> {
    const { storage, docs, sessionsScope } = this.deps;
    const primaryByProject = await this.deps.primaryByProject();
    const cache = await readSessionScanCache(storage, sessionsScope);
    const nextCache = new Map<string, SessionScanCacheEntry>();
    const summaries: SessionSummary[] = [];
    const projectSignals: Record<string, number> = {};
    let signalsComplete = true;
    let sourceSessionCount = 0;
    const projectIds = await listProjectIds(storage, sessionsScope);
    const projectListings = await mapBounded(projectIds, SCAN_CONCURRENCY, async (projectId) => {
      const [signal, sessionIds] = await Promise.all([
        storage.mtime(sessionsScope, projectId),
        listSessionIds(storage, sessionsScope, projectId),
      ]);
      return { projectId, signal, sessionIds };
    });
    const allSessions: { readonly projectId: string; readonly sessionId: string }[] = [];
    for (const listing of projectListings) {
      if (listing.signal === undefined) signalsComplete = false;
      else projectSignals[listing.projectId] = listing.signal;
      sourceSessionCount += listing.sessionIds.length;
      for (const sessionId of listing.sessionIds) {
        allSessions.push({ projectId: listing.projectId, sessionId });
      }
    }
    const checks = await mapBounded(allSessions, STAT_CONCURRENCY, async ({ projectId, sessionId }) => {
      const cached = cache.get(sessionId);
      const stat = await statSessionStateFile(storage, sessionsScope, projectId, sessionId);
      if (stat === undefined) return;
      const hit =
        cached !== undefined &&
        cached.projectId === projectId &&
        cached.meta === stat.meta &&
        cached.mtimeMs === stat.mtimeMs &&
        cached.size === stat.size &&
        cached.primaryDir === primaryByProject[projectId];
      return { projectId, sessionId, stat, cached: hit ? cached : undefined };
    });
    const found = await mapBounded(checks, SCAN_CONCURRENCY, async (check) => {
      if (check === undefined) return;
      if (check.cached !== undefined) {
        return {
          sessionId: check.sessionId,
          cacheEntry: check.cached,
          summary: normalizeSessionDirs(check.cached.summary),
        };
      }
      const summary = await readSessionSummary(
        docs,
        sessionsScope,
        check.projectId,
        check.sessionId,
        primaryByProject[check.projectId],
      );
      if (summary === undefined) return;
      return {
        sessionId: check.sessionId,
        cacheEntry: {
          projectId: check.projectId,
          meta: check.stat.meta,
          mtimeMs: check.stat.mtimeMs,
          size: check.stat.size,
          primaryDir: primaryByProject[check.projectId],
          summary,
        },
        summary,
      };
    });
    for (const entry of found) {
      if (entry === undefined) continue;
      nextCache.set(entry.sessionId, entry.cacheEntry);
      summaries.push(entry.summary);
    }
    try {
      await writeSessionScanCache(storage, sessionsScope, nextCache);
    } catch (error) {
      this.deps.log.warn('session index scan cache write failed', { error: String(error) });
    }
    return {
      summaries,
      sourceSessionCount,
      projectSignals: signalsComplete ? projectSignals : undefined,
      primaryByProject,
    };
  }

  private async batchChunks(ops: readonly WriteOp[]): Promise<void> {
    for (let start = 0; start < ops.length; start += WRITE_CHUNK) {
      await this.deps.queryStore.batch(ops.slice(start, start + WRITE_CHUNK));
    }
  }
}
