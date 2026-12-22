import type { ILogService } from '#/_base/log/log';
import { errorMessage } from '#/_base/utils/errorMessage';
import type { IHostProcessService } from '#/os/interface/hostProcess';

import {
  buildIndex,
  cachePath,
  readAnyIndex,
  readIndex,
  removeLegacyIndex,
  writeIndex,
} from './cache';
import { readGitHistory, readRepoHead, readRepoTree } from './gitReader';
import type { GitUnavailableReason, RepoHead, RepoHeadResult } from './gitReader';
import { GIT_MEMORY_WINDOW } from './types';
import type { GitMemoryIndex } from './types';

const TRANSIENT_FAILURE_COOLDOWN_MS = 10_000;
const DETERMINISTIC_HEAD_FAILURE_TTL_MS = 60_000;

export interface GitMemoryIndexLoaderDeps {
  readonly process: IHostProcessService;
  readonly storeDir: string;
  readonly cwd: string;
  readonly log: ILogService;
  readonly now: () => number;
  readonly onIndexChanged: () => void;
  readonly onHeadUnavailable: (reason: GitUnavailableReason) => void;
  readonly readIndex?: typeof readIndex;
  readonly readAnyIndex?: typeof readAnyIndex;
  readonly writeIndex?: typeof writeIndex;
}

export class GitMemoryIndexLoader {
  private index: GitMemoryIndex | undefined;
  private indexLoaded = false;
  private indexFailure: { readonly at: number } | undefined;
  private loading: Promise<void> | undefined;
  private refresh: Promise<void> | undefined;
  private headValue: RepoHead | undefined;
  private headLoaded = false;
  private headFailure: { readonly reason: GitUnavailableReason; readonly at: number } | undefined;
  private headLoading: Promise<void> | undefined;
  private rootValue = '';
  private prefixValue = '';
  private cleanedLegacyRoot = '';
  private epoch = 0;

  constructor(private readonly deps: GitMemoryIndexLoaderDeps) {}

  get repoRoot(): string {
    return this.rootValue;
  }

  get pathPrefix(): string {
    return this.prefixValue;
  }

  invalidate(): void {
    this.epoch += 1;
    this.index = undefined;
    this.indexLoaded = false;
    this.indexFailure = undefined;
    this.headValue = undefined;
    this.headLoaded = false;
    this.headFailure = undefined;
    this.loading = undefined;
    this.headLoading = undefined;
    this.refresh = undefined;
  }

  async ensureIndex(): Promise<GitMemoryIndex | undefined> {
    if (this.indexLoaded) return this.index;
    if (
      this.indexFailure !== undefined &&
      this.deps.now() - this.indexFailure.at < TRANSIENT_FAILURE_COOLDOWN_MS
    ) {
      return undefined;
    }
    if (this.loading === undefined) {
      const epoch = this.epoch;
      this.loading = (async () => {
        try {
          const index = await this.loadIndex(epoch);
          if (this.epoch !== epoch) return;
          if (index === undefined) {
            if (this.headValue !== undefined) this.indexFailure = { at: this.deps.now() };
            return;
          }
          this.index = index;
          this.deps.onIndexChanged();
          this.indexLoaded = true;
          this.indexFailure = undefined;
        } catch (error) {
          if (this.epoch !== epoch) return;
          this.deps.log.warn('git memory index load failed', { error });
          if (this.headValue !== undefined) this.indexFailure = { at: this.deps.now() };
        } finally {
          if (this.epoch === epoch) this.loading = undefined;
        }
      })();
    }
    await this.loading;
    return this.index;
  }

  async ensureHead(): Promise<RepoHead | undefined> {
    if (this.headLoaded) return this.headValue;
    if (this.headFailure !== undefined) {
      const cooldown =
        this.headFailure.reason === 'timeout'
          ? TRANSIENT_FAILURE_COOLDOWN_MS
          : DETERMINISTIC_HEAD_FAILURE_TTL_MS;
      if (this.deps.now() - this.headFailure.at < cooldown) return undefined;
    }
    if (this.headLoading === undefined) {
      const epoch = this.epoch;
      this.headLoading = (async () => {
        try {
          const result = await this.loadHead();
          if (this.epoch !== epoch) return;
          if (result.kind === 'ok') {
            this.rootValue = result.head.repoRoot;
            this.prefixValue = result.head.prefix;
            this.headValue = result.head;
            this.headLoaded = true;
            this.headFailure = undefined;
            return;
          }
          this.headFailure = { reason: result.reason, at: this.deps.now() };
          this.deps.log.warn('git memory head lookup failed', {
            cwd: this.deps.cwd,
            reason: result.reason,
            detail: result.detail,
          });
          this.deps.onHeadUnavailable(result.reason);
        } catch (error) {
          if (this.epoch !== epoch) return;
          const detail = errorMessage(error);
          this.headFailure = { reason: 'timeout', at: this.deps.now() };
          this.deps.log.warn('git memory head lookup failed', {
            cwd: this.deps.cwd,
            reason: 'timeout',
            detail,
          });
          this.deps.onHeadUnavailable('timeout');
        } finally {
          if (this.epoch === epoch) this.headLoading = undefined;
        }
      })();
    }
    await this.headLoading;
    return this.headValue;
  }

  protected async loadIndex(epoch = this.epoch): Promise<GitMemoryIndex | undefined> {
    const head = await this.ensureHead();
    if (epoch !== this.epoch) return undefined;
    if (head === undefined) return undefined;
    await this.cleanLegacyIndex(head.repoRoot);
    if (epoch !== this.epoch) return undefined;

    const path = cachePath(this.deps.storeDir, head.repoRoot);
    const readIndexFn = this.deps.readIndex ?? readIndex;
    const cached = await readIndexFn(path, head.headSha, GIT_MEMORY_WINDOW);
    if (epoch !== this.epoch) return undefined;
    if (cached.kind === 'hit') return cached.index;
    if (cached.kind === 'miss') {
      const readAnyIndexFn = this.deps.readAnyIndex ?? readAnyIndex;
      const stale = await readAnyIndexFn(path);
      if (epoch !== this.epoch) return undefined;
      if (stale !== undefined) {
        this.scheduleRefresh(head, path, epoch);
        return stale;
      }
    } else {
      this.deps.log.warn('git memory cache was corrupted; rebuilding it');
    }
    return this.rebuild(head, path, epoch);
  }

  protected loadHead(): Promise<RepoHeadResult> {
    return readRepoHead(this.deps.process, this.deps.cwd);
  }

  private async cleanLegacyIndex(repoRoot: string): Promise<void> {
    if (this.cleanedLegacyRoot === repoRoot) return;
    this.cleanedLegacyRoot = repoRoot;
    const removed = await removeLegacyIndex(repoRoot);
    if (removed) this.deps.log.debug('git memory legacy cache removed', { repoRoot });
  }

  private scheduleRefresh(head: RepoHead, path: string, epoch: number): void {
    if (this.refresh !== undefined) return;
    this.refresh = (async () => {
      try {
        const index = await this.rebuild(head, path, epoch);
        if (this.epoch !== epoch) return;
        if (index !== undefined) {
          this.index = index;
          this.deps.onIndexChanged();
        }
      } catch (error) {
        if (this.epoch !== epoch) return;
        this.deps.log.warn('git memory refresh failed', { error });
      } finally {
        if (this.epoch === epoch) this.refresh = undefined;
      }
    })();
  }

  private async rebuild(
    head: RepoHead,
    path: string,
    epoch: number,
  ): Promise<GitMemoryIndex | undefined> {
    if (epoch !== this.epoch) return undefined;
    const history = await readGitHistory(
      this.deps.process,
      head.repoRoot,
      GIT_MEMORY_WINDOW,
      head.headSha,
    );
    if (epoch !== this.epoch) return undefined;
    if (history.kind !== 'ok') return undefined;
    const dirs = await readRepoTree(this.deps.process, head.repoRoot);
    if (epoch !== this.epoch) return undefined;
    const index = buildIndex(
      head.repoRoot,
      history.headSha,
      GIT_MEMORY_WINDOW,
      history.commits,
      new Date().toISOString(),
      dirs ?? [],
    );
    const writeIndexFn = this.deps.writeIndex ?? writeIndex;
    const written = await writeIndexFn(path, index, () => epoch === this.epoch);
    if (epoch !== this.epoch) return undefined;
    if (!written) {
      this.deps.log.warn('git memory cache could not be written; continuing without it');
    }
    return index;
  }
}
