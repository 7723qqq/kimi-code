import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'pathe';
import { afterEach, beforeEach, describe, expect, it, spyOn } from 'bun:test';

import {
  drainLogCloses,
  drainQueryStoreDisposals,
  drainSessionIndexMirror,
} from '#/index';
import type { Scope } from '#/_base/di/scope';
import { logSeed } from '#/_base/log/logConfig';
import { bootstrap } from '#/app/composition/bootstrap';
import { IProjectService } from '#/app/project/project';
import { ISessionIndex, ISessionIndexMirror } from '#/app/sessionIndex/sessionIndex';
import { ISessionManager } from '#/app/sessionManager/sessionManager';

import { stubClientIdentity } from '../../app/bootstrap/stubs';

describe('session fork rollback', () => {
  let homeDir: string;
  let workDir: string;
  let app: Scope | undefined;

  beforeEach(async () => {
    homeDir = await mkdtemp(join(tmpdir(), 'kimi-fork-rollback-home-'));
    workDir = await mkdtemp(join(tmpdir(), 'kimi-fork-rollback-work-'));
  });

  afterEach(async () => {
    if (app !== undefined) {
      await app.accessor.get(ISessionIndexMirror).drain().catch(() => undefined);
      app.dispose();
      await app.instantiation.disposeAsync().catch(() => undefined);
      app = undefined;
    }
    await drainSessionIndexMirror();
    await drainQueryStoreDisposals();
    await drainLogCloses();
    await rm(homeDir, { recursive: true, force: true, maxRetries: 20, retryDelay: 50 });
    await rm(workDir, { recursive: true, force: true, maxRetries: 20, retryDelay: 50 });
  });

  it('leaves no session index entry when widening the project visibility fails', async () => {
    app = bootstrap(
      {
        homeDir,
        clientIdentity: stubClientIdentity,
        env: { ...process.env, KIMI_CODE_PERSISTENCE_MINIDB_READMODEL: '1' },
        args: { clientKind: 'cli' },
      },
      logSeed({
        level: 'off',
        globalLogPath: join(homeDir, 'logs/kimi-code.log'),
        globalMaxBytes: 1024 * 1024,
        globalFiles: 1,
        sessionMaxBytes: 1024 * 1024,
        sessionFiles: 1,
      }),
    ).app;
    const sessions = app.accessor.get(ISessionManager);
    const index = app.accessor.get(ISessionIndex);
    expect((await index.prepare()).state).toBe('ready');
    await sessions.create({ workDir, sessionId: 'session-source' });
    spyOn(app.accessor.get(IProjectService), 'addVisibleClients').mockRejectedValueOnce(
      new Error('projects.json write failed'),
    );

    let thrown: unknown;
    try {
      await sessions.fork({
        sourceSessionId: 'session-source',
        newSessionId: 'session-fork',
        clientKind: 'desktop',
      });
    } catch (error) {
      thrown = error;
    }
    expect(thrown).toBeInstanceOf(Error);
    expect((thrown as Error).message).toContain('projects.json write failed');

    expect(await index.get('session-fork')).toBeUndefined();
    expect((await index.listRecent({})).items.map((summary) => summary.id)).toEqual([
      'session-source',
    ]);
  });
});
