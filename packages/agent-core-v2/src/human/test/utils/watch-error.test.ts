import { afterEach, describe, expect, it, mock } from 'bun:test';
import * as nodeFs from 'node:fs';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const realExports = { ...nodeFs };
const realWatch = nodeFs.watch;

const opened: nodeFs.FSWatcher[] = [];

void mock.module('node:fs', () => ({
  ...realExports,
  watch: ((...args: Parameters<typeof realWatch>) => {
    const watcher = realWatch(...args);
    opened.push(watcher);
    return watcher;
  }) as typeof realWatch,
}));

const { createWatchService } = await import('#/utils/watch');

const { waitForAssertion } = await import('../../../../test/helpers/waitFor');

describe('watch file error reporting', () => {
  let root: string;
  let dispose: (() => void) | undefined;

  afterEach(async () => {
    dispose?.();
    dispose = undefined;
    if (root) await rm(root, { recursive: true, force: true });
    root = '';
  });

  it('reports an error from the file watch on a watched file instead of throwing it', async () => {
    root = await mkdtemp(join(tmpdir(), 'watch-error-'));
    const file = join(root, 'projects.json');
    await writeFile(file, '{}');
    const reported: unknown[] = [];
    const handle = createWatchService({
      platform: process.platform,
      watchNative: () => {
        throw new Error('a plain file watch does not use the native signal watch');
      },
      scheduleRetry: () => ({ dispose: () => {} }),
      reportError: (error) => {
        reported.push(error);
      },
    }).watch(file);
    dispose = () => {
      handle.dispose();
    };
    await handle.ready;
    expect(opened.length).toBeGreaterThan(0);

    const failure = Object.assign(new Error('EPERM: operation not permitted, watch'), {
      code: 'EPERM',
      errno: -4048,
      syscall: 'watch',
    });
    expect(() => {
      opened[0].emit('error', failure);
    }).not.toThrow();
    await waitForAssertion(() => {
      expect(reported).toEqual([failure]);
    });
  });
});
