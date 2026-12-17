import { existsSync, readFileSync } from 'node:fs';
import * as fsPromises from 'node:fs/promises';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterEach, describe, expect, it, jest, spyOn } from 'bun:test';

import { atomicWrite, atomicWriteStream, forceReplaceFile, replaceFile } from '#/utils/fs';

const directories: string[] = [];

async function temporaryDirectory(): Promise<string> {
  const directory = await mkdtemp(join(tmpdir(), 'core-fs-'));
  directories.push(directory);
  return directory;
}

afterEach(async () => {
  await Promise.all(directories.splice(0).map(async (directory) => {
    await rm(directory, { recursive: true, force: true });
  }));
});

async function* singleChunk(text: string): AsyncGenerator<Uint8Array> {
  yield new TextEncoder().encode(text);
}

async function advanceTimers(ms: number): Promise<void> {
  const step = 2;
  for (let elapsed = 0; elapsed < ms; elapsed += step) {
    jest.advanceTimersByTime(Math.min(step, ms - elapsed));
    for (let index = 0; index < 20; index += 1) await Promise.resolve();
  }
}

function onPlatform(platform: NodeJS.Platform): () => void {
  const descriptor = Object.getOwnPropertyDescriptor(process, 'platform')!;
  Object.defineProperty(process, 'platform', { value: platform, configurable: true });
  return () => {
    Object.defineProperty(process, 'platform', descriptor);
  };
}

function failure(code: string): NodeJS.ErrnoException {
  return Object.assign(new Error(`${code}: rename failed`), { code });
}

function rejectRenameTimes(
  rename: { mockRejectedValueOnce(error: unknown): unknown },
  count: number,
  code: string,
): void {
  for (let index = 0; index < count; index += 1) {
    rename.mockRejectedValueOnce(failure(code));
  }
}

describe('atomicWrite', () => {
  it('replaces an existing destination without unlinking it first', async () => {
    const directory = await temporaryDirectory();
    const target = join(directory, 'target.txt');
    await writeFile(target, 'old');

    const originalRename = fsPromises.rename;
    const observations: { readonly existedAtRename: boolean; readonly unlinkedDestination: boolean }[] = [];
    const rename = spyOn(fsPromises, 'rename');
    const unlink = spyOn(fsPromises, 'unlink');
    try {
      rename.mockImplementation(async (from, to) => {
        observations.push({
          existedAtRename: existsSync(String(to)),
          unlinkedDestination: unlink.mock.calls.some(([path]) => String(path) === String(to)),
        });
        await originalRename(from, to);
      });
      await atomicWrite(target, 'new');
    } finally {
      rename.mockRestore();
      unlink.mockRestore();
    }

    expect(readFileSync(target, 'utf8')).toBe('new');
    expect(observations).toHaveLength(1);
    expect(observations[0]?.existedAtRename).toBe(true);
    expect(observations[0]?.unlinkedDestination).toBe(false);
  });

  it('replaces an existing destination through the stream writer without unlinking it first', async () => {
    const directory = await temporaryDirectory();
    const target = join(directory, 'stream.txt');
    await writeFile(target, 'old');

    const originalRename = fsPromises.rename;
    const observations: { readonly existedAtRename: boolean; readonly unlinkedDestination: boolean }[] = [];
    const rename = spyOn(fsPromises, 'rename');
    const unlink = spyOn(fsPromises, 'unlink');
    try {
      rename.mockImplementation(async (from, to) => {
        observations.push({
          existedAtRename: existsSync(String(to)),
          unlinkedDestination: unlink.mock.calls.some(([path]) => String(path) === String(to)),
        });
        await originalRename(from, to);
      });
      await atomicWriteStream(target, singleChunk('new'));
    } finally {
      rename.mockRestore();
      unlink.mockRestore();
    }

    expect(readFileSync(target, 'utf8')).toBe('new');
    expect(observations).toHaveLength(1);
    expect(observations[0]?.existedAtRename).toBe(true);
    expect(observations[0]?.unlinkedDestination).toBe(false);
  });

  it('waits for a reader that blocks the replace instead of removing the file', async () => {
    const directory = await temporaryDirectory();
    const target = join(directory, 'state.json');
    await writeFile(target, 'old');
    const restorePlatform = onPlatform('win32');
    const originalRename = fsPromises.rename;
    const rename = spyOn(fsPromises, 'rename')
      .mockRejectedValueOnce(failure('EPERM'))
      .mockRejectedValueOnce(failure('EBUSY'))
      .mockImplementation((from, to) => originalRename(from, to));
    const unlink = spyOn(fsPromises, 'unlink');
    try {
      await atomicWrite(target, 'new');
      expect(rename).toHaveBeenCalledTimes(3);
      expect(unlink).not.toHaveBeenCalledWith(target);
      expect(readFileSync(target, 'utf8')).toBe('new');
    } finally {
      rename.mockRestore();
      unlink.mockRestore();
      restorePlatform();
    }
  });
});

describe('replaceFile', () => {
  afterEach(() => {
    jest.useRealTimers();
  });

  it('retries a blocked replace on Windows without unlinking the target', async () => {
    const directory = await temporaryDirectory();
    const source = join(directory, 'state.json.tmp');
    const target = join(directory, 'state.json');
    await writeFile(source, 'new');
    await writeFile(target, 'old');
    const restorePlatform = onPlatform('win32');
    const originalRename = fsPromises.rename;
    const rename = spyOn(fsPromises, 'rename')
      .mockRejectedValueOnce(failure('EPERM'))
      .mockRejectedValueOnce(failure('EBUSY'))
      .mockImplementation((from, to) => originalRename(from, to));
    const unlink = spyOn(fsPromises, 'unlink');
    try {
      await replaceFile(source, target);
      expect(rename).toHaveBeenCalledTimes(3);
      expect(unlink).not.toHaveBeenCalled();
      expect(readFileSync(target, 'utf8')).toBe('new');
    } finally {
      rename.mockRestore();
      unlink.mockRestore();
      restorePlatform();
    }
  });

  it('gives up after every retry is blocked on Windows and leaves the target in place', async () => {
    const restorePlatform = onPlatform('win32');
    jest.useFakeTimers();
    const rename = spyOn(fsPromises, 'rename').mockRejectedValue(failure('EACCES'));
    const unlink = spyOn(fsPromises, 'unlink');
    try {
      const replacing = replaceFile('state.json.tmp', 'state.json').then(
        () => undefined,
        (error: unknown) => (error as NodeJS.ErrnoException).code,
      );
      await advanceTimers(100 * 10 + 20);
      expect(rename).toHaveBeenCalledTimes(100);
      expect(unlink).not.toHaveBeenCalled();
      expect(await replacing).toBe('EACCES');
    } finally {
      rename.mockRestore();
      unlink.mockRestore();
      restorePlatform();
      jest.useRealTimers();
    }
  });

  it('reports a non-transient failure and a blocked replace outside Windows at once', async () => {
    let restorePlatform = onPlatform('win32');
    const rename = spyOn(fsPromises, 'rename').mockRejectedValueOnce(failure('EXDEV'));
    const unlink = spyOn(fsPromises, 'unlink');
    try {
      const outcome = await replaceFile('state.json.tmp', 'state.json').then(
        () => 'resolved',
        (error: unknown) => (error as NodeJS.ErrnoException).code,
      );
      expect(outcome).toBe('EXDEV');
      expect(rename).toHaveBeenCalledTimes(1);
      expect(unlink).not.toHaveBeenCalled();
    } finally {
      rename.mockRestore();
      unlink.mockRestore();
      restorePlatform();
    }
    restorePlatform = onPlatform('linux');
    const renameAgain = spyOn(fsPromises, 'rename').mockRejectedValueOnce(failure('EPERM'));
    try {
      const outcome = await replaceFile('state.json.tmp', 'state.json').then(
        () => 'resolved',
        (error: unknown) => (error as NodeJS.ErrnoException).code,
      );
      expect(outcome).toBe('EPERM');
      expect(renameAgain).toHaveBeenCalledTimes(1);
    } finally {
      renameAgain.mockRestore();
      restorePlatform();
    }
  });
});

describe('forceReplaceFile', () => {
  afterEach(() => {
    jest.useRealTimers();
  });

  it('unlinks the target only after every retry is blocked on Windows', async () => {
    const directory = await temporaryDirectory();
    const source = join(directory, 'state.json.tmp');
    const target = join(directory, 'state.json');
    await writeFile(source, 'new');
    await writeFile(target, 'old');
    const restorePlatform = onPlatform('win32');
    jest.useFakeTimers();
    const originalRename = fsPromises.rename;
    const originalUnlink = fsPromises.unlink;
    let unlinked = 0;
    const rename = spyOn(fsPromises, 'rename');
    rejectRenameTimes(rename, 100, 'EACCES');
    rename.mockImplementation((from, to) => originalRename(from, to));
    const unlink = spyOn(fsPromises, 'unlink').mockImplementation((path) => {
      unlinked += 1;
      return originalUnlink(path);
    });
    try {
      const replacing = forceReplaceFile(source, target);
      await advanceTimers(100 * 10 + 20);
      await replacing;
      expect(rename).toHaveBeenCalledTimes(101);
      expect(unlinked).toBe(1);
      expect(readFileSync(target, 'utf8')).toBe('new');
    } finally {
      rename.mockRestore();
      unlink.mockRestore();
      restorePlatform();
      jest.useRealTimers();
    }
  });

  it('reports a replace that fails for another reason without removing the target', async () => {
    const restorePlatform = onPlatform('win32');
    const rename = spyOn(fsPromises, 'rename').mockRejectedValueOnce(failure('EXDEV'));
    const unlink = spyOn(fsPromises, 'unlink');
    try {
      const outcome = await forceReplaceFile('state.json.tmp', 'state.json').then(
        () => 'resolved',
        (error: unknown) => (error as NodeJS.ErrnoException).code,
      );
      expect(outcome).toBe('EXDEV');
      expect(unlink).not.toHaveBeenCalled();
    } finally {
      rename.mockRestore();
      unlink.mockRestore();
      restorePlatform();
    }
  });
});
