import { afterEach, beforeEach, describe, expect, it, jest, mock } from 'bun:test';

import { deferred } from '@moonshot-ai/testkit/fixtures';

import { SyncDescriptor } from '#/_base/di/descriptors';
import { DisposableStore } from '#/_base/di/lifecycle';
import { TestInstantiationService } from '#/_base/di/test';
import { ILogService } from '#/_base/log/log';
import { IBootstrapService } from '#/app/bootstrap/bootstrap';
import { IProjectService } from '#/app/project/project';
import { ISessionIndexMirror } from '#/app/sessionIndex/sessionIndex';
import { ITelemetryService, noopTelemetryService } from '#/app/telemetry/telemetry';
import { AppendLogStore } from '#/persistence/backends/node-fs/appendLogStore';
import { InMemorySessionLockService } from '#/persistence/backends/memory/sessionLockService';
import { InMemoryStorageService } from '#/persistence/backends/memory/inMemoryStorageService';
import { JsonAtomicDocumentStore } from '#/persistence/backends/node-fs/atomicDocumentStore';
import { IAppendLogStore } from '#/persistence/interface/appendLogStore';
import { IAtomicDocumentStore } from '#/persistence/interface/atomicDocumentStore';
import { ISessionLockService } from '#/persistence/interface/sessionLock';
import { IFileSystemStorageService } from '#/persistence/interface/storage';
import { ISessionContext, makeSessionContext } from '#/session/sessionContext/sessionContext';
import { ISessionMetadata, type SessionMeta } from '#/session/sessionMetadata/sessionMetadata';
import { SessionMetadata } from '#/session/sessionMetadata/sessionMetadataService';
import { ISessionProjectInfo } from '#/session/projectInfo/projectInfo';
import { ISessionSnapshotService } from '#/session/sessionSnapshot/sessionSnapshot';
import { SessionSnapshotService } from '#/session/sessionSnapshot/sessionSnapshotService';
import { ISessionStateService } from '#/session/state/sessionState';
import { SessionStateService } from '#/session/state/sessionStateService';
import { waitForAssertion } from '#test/helpers/waitFor';

import { stubBootstrap } from '../../app/bootstrap/stubs';
import { stubSessionIndexMirror } from '../../app/sessionIndex/stubs';
import { stubLog } from '../../_base/log/stubs';

const META_SCOPE = 'sessions/wd_test/s1/session-meta';

function stubServices(ix: TestInstantiationService, locks: ISessionLockService): void {
  ix.stub(ITelemetryService, noopTelemetryService);
  ix.stub(ILogService, stubLog());
  ix.stub(IBootstrapService, stubBootstrap());
  ix.stub(ISessionIndexMirror, stubSessionIndexMirror());
  ix.stub(ISessionLockService, locks);
  ix.stub(ISessionContext, makeSessionContext({
    sessionId: 's1',
    workspaceId: 'wd_test',
    sessionDir: '/tmp/sessions/wd_test/s1',
    sessionScope: 'sessions/wd_test/s1',
    metaScope: META_SCOPE,
    cwd: '/tmp/sessions/wd_test/s1',
  }));
  ix.stub(ISessionProjectInfo, {
    _serviceBrand: undefined,
    ready: Promise.resolve(),
    additionalDirs: [],
    ISessionProjectInfo: {},
    onDidChange: () => ({ dispose: () => {} }),
  });
  ix.stub(IProjectService, {
    _serviceBrand: undefined,
    get: async () => undefined,
    addVisibleClients: async () => undefined,
  } as unknown as IProjectService);
  ix.set(ISessionStateService, new SyncDescriptor(SessionStateService));
  ix.set(IFileSystemStorageService, new SyncDescriptor(InMemoryStorageService));
  ix.set(IAppendLogStore, new SyncDescriptor(AppendLogStore));
  ix.set(IAtomicDocumentStore, new SyncDescriptor(JsonAtomicDocumentStore));
  ix.set(ISessionMetadata, new SyncDescriptor(SessionMetadata));
  ix.set(ISessionSnapshotService, new SyncDescriptor(SessionSnapshotService));
}

describe('SessionSnapshotService', () => {
  let disposables: DisposableStore;
  let ix: TestInstantiationService;

  beforeEach(() => {
    disposables = new DisposableStore();
    ix = disposables.add(new TestInstantiationService());
    stubServices(ix, new InMemorySessionLockService());
  });

  afterEach(() => {
    disposables.dispose();
    jest.restoreAllMocks();
  });

  it('returns undefined before a key is initialized', async () => {
    await ix.get(ISessionSnapshotService).ready;

    expect(await ix.get(ISessionSnapshotService).get('organizationInstructions')).toBeUndefined();
  });

  it('persists string values and reloads them without rerunning the initializer', async () => {
    const snapshots = ix.get(ISessionSnapshotService);
    await snapshots.initializeOnce('organizationInstructions', async () => 'ORGANIZATION');

    const reloaded = disposables.add(new TestInstantiationService());
    stubServices(reloaded, ix.get(ISessionLockService));
    reloaded.stub(IFileSystemStorageService, ix.get(IFileSystemStorageService));

    const reloadedSnapshots = reloaded.get(ISessionSnapshotService);
    const initializer = mock(async () => 'LATEST');
    expect(await reloadedSnapshots.initializeOnce('organizationInstructions', initializer)).toBe('ORGANIZATION');
    expect(await reloadedSnapshots.get('organizationInstructions')).toBe('ORGANIZATION');
    expect(initializer).not.toHaveBeenCalled();
  });

  it('treats explicit null as initialized and does not rerun the initializer', async () => {
    const snapshots = ix.get(ISessionSnapshotService);
    expect(await snapshots.initializeOnce('organizationInstructions', async () => null)).toBeNull();

    const stored = await ix.get(IAtomicDocumentStore).get<SessionMeta>(META_SCOPE, 'state.json');
    expect(stored?.snapshot).toEqual({ organizationInstructions: null });

    const initializer = mock(async () => 'LATEST');
    expect(await snapshots.initializeOnce('organizationInstructions', initializer)).toBeNull();
    expect(await snapshots.get('organizationInstructions')).toBeNull();
    expect(initializer).not.toHaveBeenCalled();
  });

  it('runs only one initializer for concurrent initializeOnce calls on the same key', async () => {
    const snapshots = ix.get(ISessionSnapshotService);
    const release = deferred();
    const initializer = mock(async () => {
      await release.promise;
      return 'ORGANIZATION';
    });

    const first = snapshots.initializeOnce('organizationInstructions', initializer);
    const second = snapshots.initializeOnce('organizationInstructions', initializer);
    await waitForAssertion(() => expect(initializer).toHaveBeenCalledTimes(1));
    release.resolve();

    await expect(Promise.all([first, second])).resolves.toEqual(['ORGANIZATION', 'ORGANIZATION']);
    expect(initializer).toHaveBeenCalledTimes(1);
  });

  it('merges into an existing snapshot object and preserves forward fields', async () => {
    const store = ix.get(IAtomicDocumentStore);
    await store.set(META_SCOPE, 'state.json', {
      id: 's1',
      version: 2,
      createdAt: 1,
      updatedAt: 1,
      archived: false,
      snapshot: { futureField: 'keep-me' },
    });

    await ix.get(ISessionSnapshotService).initializeOnce('organizationInstructions', async () => 'ORGANIZATION');

    const stored = await store.get<SessionMeta & { snapshot: Record<string, unknown> }>(META_SCOPE, 'state.json');
    expect(stored?.snapshot).toEqual({
      futureField: 'keep-me',
      organizationInstructions: 'ORGANIZATION',
    });
  });

  it('does not touch updatedAt when initializing a snapshot', async () => {
    const metadata = ix.get(ISessionMetadata);
    const before = await metadata.read();

    await ix.get(ISessionSnapshotService).initializeOnce('organizationInstructions', async () => 'ORGANIZATION');

    expect((await metadata.read()).updatedAt).toBe(before.updatedAt);
  });

  it('does not persist partial state when the initializer fails and allows retry', async () => {
    const snapshots = ix.get(ISessionSnapshotService);

    await expect(
      snapshots.initializeOnce('organizationInstructions', async () => {
        throw new Error('capture failed');
      }),
    ).rejects.toThrow('capture failed');
    expect(await snapshots.get('organizationInstructions')).toBeUndefined();

    expect(await snapshots.initializeOnce('organizationInstructions', async () => 'RETRY')).toBe('RETRY');
    expect(await snapshots.get('organizationInstructions')).toBe('RETRY');
  });
});
