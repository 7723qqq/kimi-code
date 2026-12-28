import { describe, expect, it } from 'bun:test';

import { encodeWorkDirKey } from '#/_base/utils/workdir-slug';
import {
  dropFileHistorySession,
  FILE_HISTORY_SESSION_WINDOW,
  touchFileHistorySession,
  touchQueues,
} from '#/features/fileHistory/fileHistoryRetention';
import type { IHostFileSystem } from '#/os/interface/hostFileSystem';
import type { IAtomicDocumentStore } from '#/persistence/interface/atomicDocumentStore';
import { JsonAtomicDocumentStore } from '#/persistence/backends/node-fs/atomicDocumentStore';
import { InMemoryStorageService } from '#/persistence/backends/memory/inMemoryStorageService';

const emptyDocs = {
  get: () => Promise.resolve(undefined),
  set: () => Promise.resolve(),
} as unknown as IAtomicDocumentStore;

const emptyHostFs = {
  readdir: () => Promise.resolve([]),
  remove: () => Promise.resolve(),
} as unknown as IHostFileSystem;

describe('file history session lists', () => {
  const ownListOf = (docs: JsonAtomicDocumentStore, dir: string) =>
    docs.get<{ sessions: { id: string }[] }>('file-history', `wd_app.${encodeWorkDirKey(dir)}`);

  function retention() {
    const docs = new JsonAtomicDocumentStore(new InMemoryStorageService());
    const evicted: string[] = [];
    const hostFs = {
      readdir: () => Promise.resolve([{ name: 'main', isDirectory: true }]),
      remove: (path: string) => {
        evicted.push(path.split('/').at(-4)!);
        return Promise.resolve();
      },
    } as unknown as IHostFileSystem;
    const session = (sessionId: string, ownDir?: string, environmentId?: string) => ({
      docs,
      hostFs,
      workspaceId: 'wd_app',
      projectRoot: '/app',
      placement:
        environmentId === undefined
          ? { environmentCwd: ownDir }
          : { environmentId, environmentCwd: ownDir },
      sessionDir: `/home/sessions/wd_app/${sessionId}`,
      sessionId,
    });
    return {
      docs,
      evicted,
      touch: (sessionId: string, ownDir?: string) =>
        touchFileHistorySession(session(sessionId, ownDir)),
      drop: (sessionId: string, ownDir?: string) =>
        dropFileHistorySession(session(sessionId, ownDir)),
      fill: async (prefix: string, ownDir?: string, environmentId?: string) => {
        for (let index = 0; index < FILE_HISTORY_SESSION_WINDOW; index += 1) {
          await touchFileHistorySession(session(`${prefix}-${String(index)}`, ownDir, environmentId));
        }
      },
    };
  }

  it('keeps the newest sessions of every working directory of a project', async () => {
    const { evicted, fill, touch } = retention();
    await fill('main');
    await fill('fix', '/app-fix');
    expect(evicted).toEqual([]);

    await touch('main-new');
    expect(evicted).toEqual(['main-0']);

    await touch('fix-new', '/app-fix');
    expect(evicted).toEqual(['main-0', 'fix-0']);
  });

  it('counts a session pinned to the primary directory in the list of the project', async () => {
    const { evicted, fill, touch } = retention();
    await fill('main');

    await touch('pinned', '/app');

    expect(evicted).toEqual(['main-0']);
  });

  it('frees the place of a deleted session pinned to the primary directory in the list of the project', async () => {
    const { docs, drop, evicted, touch } = retention();
    const pinned = Array.from({ length: FILE_HISTORY_SESSION_WINDOW }, (_, index) => ({
      id: `pinned-${String(index)}`,
      touchedAt: index,
    }));
    await docs.set('file-history', 'wd_app', { sessions: pinned });
    await drop('pinned-3', '/app');

    await touch('main-new');

    expect(evicted).toEqual([]);
  });

  it('counts remote sessions in the list of their project, where earlier versions counted them', async () => {
    const { evicted, fill, touch } = retention();
    await fill('box-a', '/srv/a', 'box');
    expect(evicted).toEqual([]);

    await touch('main-new');
    expect(evicted).toEqual(['box-a-0']);
  });

  it('keeps counting the sessions of the primary directory in the list earlier versions wrote', async () => {
    const { docs, evicted, touch } = retention();
    const earlier = Array.from({ length: FILE_HISTORY_SESSION_WINDOW }, (_, index) => ({
      id: `earlier-${String(index)}`,
      touchedAt: index,
    }));
    await docs.set('file-history', 'wd_app', { sessions: earlier });

    await touch('main-new');

    expect(evicted).toEqual(['earlier-0']);
  });

  it('never evicts a session with a directory of its own through the list earlier versions counted it in', async () => {
    const { docs, evicted, fill, touch } = retention();
    await docs.set('file-history', 'wd_app', { sessions: [{ id: 'fix', touchedAt: 0 }] });

    await touch('fix', '/app-fix');
    await fill('main');

    expect(evicted).toEqual([]);
  });

  it('keeps a session out of its own list until it has left the list earlier versions counted it in', async () => {
    const { docs, touch } = retention();
    await docs.set('file-history', 'wd_app', { sessions: [{ id: 'fix', touchedAt: 0 }] });
    const set = docs.set.bind(docs);
    docs.set = (() => Promise.reject(new Error('disk full'))) as typeof docs.set;

    await touch('fix', '/app-fix');
    expect(
      (await docs.get<{ sessions: { id: string }[] }>('file-history', 'wd_app'))?.sessions.map(
        (entry) => entry.id,
      ),
    ).toEqual(['fix']);
    expect(await ownListOf(docs, '/app-fix')).toBeUndefined();

    docs.set = set;
    await touch('fix', '/app-fix');
    expect(
      (await docs.get<{ sessions: { id: string }[] }>('file-history', 'wd_app'))?.sessions,
    ).toEqual([]);
    expect(
      (await ownListOf(docs, '/app-fix'))?.sessions.map((entry) => entry.id),
    ).toEqual(['fix']);
  });

  it('frees the place of a deleted session in the list of its working directory', async () => {
    const { evicted, drop, fill, touch } = retention();
    await fill('fix', '/app-fix');
    await drop('fix-3', '/app-fix');

    await touch('fix-new', '/app-fix');

    expect(evicted).toEqual([]);
  });
});

describe('file history retention touch queue', () => {
  it('releases the workspace queue key once the tail settles', async () => {
    await touchFileHistorySession({
      docs: emptyDocs,
      hostFs: emptyHostFs,
      workspaceId: 'ws-queue',
      placement: {},
      sessionDir: '/sessions/s1',
      sessionId: 's1',
    });
    await Promise.resolve();
    expect(touchQueues.has('ws-queue')).toBe(false);

    await dropFileHistorySession({
      docs: emptyDocs,
      workspaceId: 'ws-queue',
      placement: {},
      sessionId: 's1',
    });
    await Promise.resolve();
    expect(touchQueues.has('ws-queue')).toBe(false);
  });

  it('keeps a newer queued run in place while an older run settles', async () => {
    const first = touchFileHistorySession({
      docs: emptyDocs,
      hostFs: emptyHostFs,
      workspaceId: 'ws-serialized',
      placement: {},
      sessionDir: '/sessions/s1',
      sessionId: 's1',
    });
    const second = touchFileHistorySession({
      docs: emptyDocs,
      hostFs: emptyHostFs,
      workspaceId: 'ws-serialized',
      placement: {},
      sessionDir: '/sessions/s2',
      sessionId: 's2',
    });
    expect(touchQueues.has('ws-serialized')).toBe(true);

    await Promise.all([first, second]);
    await Promise.resolve();
    expect(touchQueues.has('ws-serialized')).toBe(false);
  });
});
