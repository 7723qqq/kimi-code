import { ILogService } from '#/_base/log/log';
import { IAtomicDocumentStore } from '#/persistence/interface/atomicDocumentStore';
import { IQueryStore, type WriteOp } from '#/persistence/interface/queryStore';
import { IFileSystemStorageService } from '#/persistence/interface/storage';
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
  readonly sessionsScope: string;
  readonly shutdownSignal: AbortSignal;
  readonly ISessionProjectInfo: () => Promise<Readonly<Record<string, string>>>;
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
  readonly workspaceSignals?: Record<string, number>;
  readonly ISessionProjectInfo: Readonly<Record<string, string>>;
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
    const { summaries, sourceSessionCount, workspaceSignals, ISessionProjectInfo } = await scan;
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
        workspaceSignals,
        workspacePrimaries: ISessionProjectInfo,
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
      const workspaceId = stored.get(key)?.workspaceId;
      if (workspaceId === undefined) return undefined;
      if ((await statSessionStateFile(storage, sessionsScope, workspaceId, key)) === undefined) {
        return undefined;
      }
      return readSessionSummary(docs, sessionsScope, workspaceId, key);
    });
    return carried.filter((summary): summary is SessionSummary => summary !== undefined);
  }

  async reconcile(generation: number): Promise<ReconcileResult> {
    const { queryStore, docs, storage, log, sessionsScope } = this.deps;
    const epoch = queryStore.storeEpoch();
    const marks = await listDirtyMarks(storage, sessionsScope);
    const changed = dirtyMarkSessionIds(marks);

    const workspaceIds = await listProjectIds(storage, sessionsScope);
    const ISessionProjectInfo = await this.deps.ISessionProjectInfo();
    const authoritative = new Map<string, string>();
    const workspaceSignals: Record<string, number> = {};
    let signalsComplete = true;
    for (const workspaceId of workspaceIds) {
      const signal = await storage.mtime(sessionsScope, workspaceId);
      if (signal === undefined) signalsComplete = false;
      else workspaceSignals[workspaceId] = signal;
      for (const sessionId of await listSessionIds(storage, sessionsScope, workspaceId)) {
        authoritative.set(sessionId, workspaceId);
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
      const workspaceId = authoritative.get(sessionId);
      const summary =
        workspaceId === undefined
          ? undefined
          : await readSessionSummary(
              docs,
              sessionsScope,
              workspaceId,
              sessionId,
              ISessionProjectInfo[workspaceId],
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
          workspaceSignals: signalsComplete ? workspaceSignals : undefined,
          workspacePrimaries: ISessionProjectInfo,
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
    return result;
  }

  private async scanAuthoritative(): Promise<AuthoritativeScan> {
    const { storage, docs, sessionsScope } = this.deps;
    const ISessionProjectInfo = await this.deps.ISessionProjectInfo();
    const cache = await readSessionScanCache(storage, sessionsScope);
    const nextCache = new Map<string, SessionScanCacheEntry>();
    const summaries: SessionSummary[] = [];
    const workspaceSignals: Record<string, number> = {};
    let signalsComplete = true;
    let sourceSessionCount = 0;
    for (const workspaceId of await listProjectIds(storage, sessionsScope)) {
      const signal = await storage.mtime(sessionsScope, workspaceId);
      if (signal === undefined) signalsComplete = false;
      else workspaceSignals[workspaceId] = signal;
      const sessionIds = await listSessionIds(storage, sessionsScope, workspaceId);
      sourceSessionCount += sessionIds.length;
      const checks = await mapBounded(sessionIds, STAT_CONCURRENCY, async (sessionId) => {
        const cached = cache.get(sessionId);
        const stat = await statSessionStateFile(storage, sessionsScope, workspaceId, sessionId);
        if (stat === undefined) return undefined;
        const hit =
          cached !== undefined &&
          cached.ws === workspaceId &&
          cached.meta === stat.meta &&
          cached.mtimeMs === stat.mtimeMs &&
          cached.size === stat.size &&
          cached.primaryDir === ISessionProjectInfo[workspaceId];
        return { sessionId, stat, cached: hit ? cached : undefined };
      });
      const found = await mapBounded(checks, SCAN_CONCURRENCY, async (check) => {
        if (check === undefined) return undefined;
        if (check.cached !== undefined) {
          nextCache.set(check.sessionId, check.cached);
          return normalizeSessionDirs(check.cached.summary);
        }
        const summary = await readSessionSummary(
          docs,
          sessionsScope,
          workspaceId,
          check.sessionId,
          ISessionProjectInfo[workspaceId],
        );
        if (summary === undefined) return undefined;
        nextCache.set(check.sessionId, {
          ws: workspaceId,
          meta: check.stat.meta,
          mtimeMs: check.stat.mtimeMs,
          size: check.stat.size,
          primaryDir: ISessionProjectInfo[workspaceId],
          summary,
        });
        return summary;
      });
      for (const summary of found) {
        summaries.push(summary);
      }
    }
    try {
      await writeSessionScanCache(storage, sessionsScope, nextCache);
    } catch (error) {
      this.deps.log.warn('session index scan cache write failed', { error: String(error) });
    }
    return {
      summaries,
      sourceSessionCount,
      workspaceSignals: signalsComplete ? workspaceSignals : undefined,
      ISessionProjectInfo,
    };
  }

  private async batchChunks(ops: readonly WriteOp[]): Promise<void> {
    for (let start = 0; start < ops.length; start += WRITE_CHUNK) {
      await this.deps.queryStore.batch(ops.slice(start, start + WRITE_CHUNK));
    }
  }
}
