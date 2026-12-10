import { afterEach, beforeEach, describe, expect, it, mock } from 'bun:test';
import * as nodeFsPromises from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const realExports = { ...nodeFsPromises };

interface RenameState {
  calls: Array<readonly [string, string]>;
  unlinkCalls: string[];
  failQueue: string[];
  alwaysFailCode: string | undefined;
  failUntilUnlink: boolean;
  unlinked: boolean;
}

const state: RenameState = {
  calls: [],
  unlinkCalls: [],
  failQueue: [],
  alwaysFailCode: undefined,
  failUntilUnlink: false,
  unlinked: false,
};

function failure(code: string): NodeJS.ErrnoException {
  return Object.assign(new Error(`${code}: rename failed`), { code });
}

type RenameFn = (source: string, target: string) => Promise<void>;

const realRename = realExports.rename as RenameFn;
const realUnlink = realExports.unlink as (path: string) => Promise<void>;

void mock.module('node:fs/promises', () => ({
  ...realExports,
  rename: (source: unknown, target: unknown) => {
    state.calls.push([String(source), String(target)]);
    if (state.alwaysFailCode !== undefined) return Promise.reject(failure(state.alwaysFailCode));
    if (state.failUntilUnlink && !state.unlinked) return Promise.reject(failure('EACCES'));
    const queued = state.failQueue.shift();
    if (queued !== undefined) return Promise.reject(failure(queued));
    return realRename(source as string, target as string);
  },
  unlink: (path: unknown) => {
    state.unlinkCalls.push(String(path));
    state.unlinked = true;
    return realUnlink(path as string);
  },
}));

async function rejectionOf(promise: Promise<unknown>): Promise<Error> {
  try {
    await promise;
  } catch (error) {
    return error as Error;
  }
  throw new Error('expected the promise to reject');
}

const { atomicWrite, forceReplaceFile, replaceFile } = await import('#/utils/fs');

const platformDescriptor = Object.getOwnPropertyDescriptor(process, 'platform');

function onPlatform(platform: NodeJS.Platform): void {
  Object.defineProperty(process, 'platform', { value: platform, configurable: true });
}

beforeEach(() => {
  state.calls = [];
  state.unlinkCalls = [];
  state.failQueue = [];
  state.alwaysFailCode = undefined;
  state.failUntilUnlink = false;
  state.unlinked = false;
});

afterEach(() => {
  if (platformDescriptor !== undefined) {
    Object.defineProperty(process, 'platform', platformDescriptor);
  }
});

describe('atomicWrite on Windows', () => {
  let dir: string;
  let target: string;

  beforeEach(async () => {
    dir = await realExports.mkdtemp(join(tmpdir(), 'atomic-write-'));
    target = join(dir, 'state.json');
    await realExports.writeFile(target, 'old');
  });

  afterEach(async () => {
    await realExports.rm(dir, { recursive: true, force: true });
  });

  it('replaces an existing file without removing it first', async () => {
    onPlatform('win32');

    await atomicWrite(target, 'new');

    expect(await realExports.readFile(target, 'utf8')).toBe('new');
    expect(state.unlinkCalls).not.toContain(target);
  });

  it('waits for a reader that blocks the replace instead of removing the file', async () => {
    onPlatform('win32');
    state.failQueue = ['EPERM', 'EBUSY'];

    await atomicWrite(target, 'new');

    expect(await realExports.readFile(target, 'utf8')).toBe('new');
    expect(state.calls).toHaveLength(3);
    expect(state.unlinkCalls).not.toContain(target);
  });
});

describe('replaceFile', () => {
  it('gives up on a reader that keeps blocking the replace on Windows and leaves the target in place', async () => {
    onPlatform('win32');
    state.alwaysFailCode = 'EACCES';

    expect(await rejectionOf(replaceFile('state.json.tmp', 'state.json'))).toMatchObject({ code: 'EACCES' });

    expect(state.calls).toHaveLength(100);
    expect(state.unlinkCalls).toEqual([]);
  });

  it('reports a replace that fails for another reason at once', async () => {
    onPlatform('win32');
    state.failQueue = ['EXDEV'];

    expect(await rejectionOf(replaceFile('state.json.tmp', 'state.json'))).toMatchObject({ code: 'EXDEV' });

    expect(state.calls).toHaveLength(1);
    expect(state.unlinkCalls).toEqual([]);
  });

  it('reports a blocked replace at once outside Windows', async () => {
    onPlatform('linux');
    state.failQueue = ['EPERM'];

    expect(await rejectionOf(replaceFile('state.json.tmp', 'state.json'))).toMatchObject({ code: 'EPERM' });

    expect(state.calls).toHaveLength(1);
    expect(state.unlinkCalls).toEqual([]);
  });
});

describe('forceReplaceFile', () => {
  it('removes and replaces the target only once a reader has blocked every retry on Windows', async () => {
    onPlatform('win32');
    state.failUntilUnlink = true;

    const dir = await realExports.mkdtemp(join(tmpdir(), 'force-replace-'));
    try {
      const source = join(dir, 'state.json.tmp');
      const target = join(dir, 'state.json');
      await realExports.writeFile(target, 'old');
      await realExports.writeFile(source, 'new');

      await forceReplaceFile(source, target);

      expect(await realExports.readFile(target, 'utf8')).toBe('new');
      expect(state.unlinkCalls).toEqual([target]);
      expect(state.calls).toHaveLength(101);
      expect(state.calls.at(-1)).toEqual([source, target]);
    } finally {
      await realExports.rm(dir, { recursive: true, force: true });
    }
  });

  it('reports a replace that fails for another reason without removing the target', async () => {
    onPlatform('win32');
    state.failQueue = ['EXDEV'];

    expect(await rejectionOf(forceReplaceFile('state.json.tmp', 'state.json'))).toMatchObject({ code: 'EXDEV' });

    expect(state.unlinkCalls).toEqual([]);
  });
});
