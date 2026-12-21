/**
 * `kimi -p` print-mode entry and shared print-mode utilities.
 *
 * `runPrompt` now always dispatches to the native v2 runner
 * (`cli/v2/run-v2-print.ts`) — the agent-core-v2 engine is the only engine, so
 * there is no legacy `createKimiHarness` path left to exercise. This suite
 * covers the v2 dispatch and the shared utilities (`raceWithTimeout`,
 * `installPromptTerminationCleanup`, model resolution, signal exit codes).
 */

import { afterEach, beforeEach, describe, expect, it, mock } from 'bun:test';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { Readable } from 'node:stream';

import { runPrompt } from '#/cli/run-prompt';
import {
  configuredModel,
  installPromptTerminationCleanup,
  readStdinText,
  requireConfiguredModel,
  resolvePromptInput,
  signalExitCode,
  raceWithTimeout,
} from '#/cli/run-prompt';
import { createFakeClock } from '#test/helpers/fake-clock';

const mocks = (() => ({
  runV2Print: mock(async () => {}),
}))();

void mock.module('../../src/cli/v2/run-v2-print', () => ({
  runV2Print: mocks.runV2Print,
}));

function opts(overrides: Partial<Parameters<typeof runPrompt>[0]> = {}) {
  return {
    session: undefined,
    continue: false,
    yolo: false,
    auto: false,
    plan: false,
    model: undefined,
    outputFormat: undefined,
    prompt: 'say hello',
    skillsDirs: [],
    agent: undefined,
    agentFiles: [],
    environment: undefined,
    addDirs: [],
    ...overrides,
  };
}

describe('runPrompt', () => {
  beforeEach(() => {
    mocks.runV2Print.mockClear();
  });

  afterEach(() => {
    mock.clearAllMocks();
  });

  it('dispatches to the native v2 runner with the CLI options', async () => {
    const cliOpts = opts({ prompt: 'ship it', model: 'kimi-code/k2.5' });

    await runPrompt(cliOpts, '1.2.3-test');

    expect(mocks.runV2Print).toHaveBeenCalledTimes(1);
    expect(mocks.runV2Print).toHaveBeenCalledWith(cliOpts, '1.2.3-test', {});
  });

  it('forwards the injected stdout/stderr/process io to the v2 runner', async () => {
    const stdout = { write: mock(() => true) };
    const stderr = { write: mock(() => true) };
    const processMock = {
      on: mock(),
      off: mock(),
      exit: mock(),
    };

    await runPrompt(opts(), '1.2.3-test', { stdout, stderr, process: processMock });

    expect(mocks.runV2Print).toHaveBeenCalledWith(opts(), '1.2.3-test', {
      stdout,
      stderr,
      process: processMock,
    });
  });

  it('propagates v2 runner failures to the caller', async () => {
    mocks.runV2Print.mockRejectedValueOnce(new Error('provider error'));

    await expect(runPrompt(opts(), '1.2.3-test')).rejects.toThrow('provider error');
  });
});

describe('readStdinText / resolvePromptInput', () => {
  it('reads UTF-8 text from a readable stream', async () => {
    const stream = Readable.from([Buffer.from('hello '), 'world']);
    await expect(readStdinText(stream)).resolves.toBe('hello world');
  });

  it('loads prompt text from --file and clears promptFile', async () => {
    const dir = await mkdtemp(path.join(os.tmpdir(), 'kimi-prompt-file-'));
    try {
      const filePath = path.join(dir, 'prompt.txt');
      await writeFile(filePath, 'prompt from file', 'utf8');
      const resolved = await resolvePromptInput(
        opts({ print: true, prompt: undefined, promptFile: filePath }),
      );
      expect(resolved.prompt).toBe('prompt from file');
      expect(resolved.promptFile).toBeUndefined();
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });
});

describe('configuredModel / requireConfiguredModel', () => {
  it('picks the first non-empty model', () => {
    expect(configuredModel(undefined, '', 'k2')).toBe('k2');
    expect(configuredModel('kimi-code/k2.5', 'k2')).toBe('kimi-code/k2.5');
    expect(configuredModel()).toBeUndefined();
  });

  it('requireConfiguredModel throws with the friendly message when none is set', () => {
    expect(requireConfiguredModel('k2')).toBe('k2');
    expect(() => requireConfiguredModel(undefined, '')).toThrow('No model configured');
  });
});

describe('signalExitCode', () => {
  it('maps signals to 128+signum', () => {
    expect(signalExitCode('SIGINT')).toBe(130);
    expect(signalExitCode('SIGTERM')).toBe(143);
    expect(signalExitCode('SIGHUP')).toBe(129);
    expect(signalExitCode('SIGQUIT')).toBe(143);
  });
});

describe('installPromptTerminationCleanup', () => {
  function fakeProcess() {
    const listeners = new Map<NodeJS.Signals, () => Promise<void> | void>();
    return {
      on: mock((signal: NodeJS.Signals, listener: () => Promise<void> | void) => {
        listeners.set(signal, listener);
      }),
      off: mock((signal: NodeJS.Signals, listener: () => Promise<void> | void) => {
        if (listeners.get(signal) === listener) {
          listeners.delete(signal);
        }
      }),
      exit: mock(),
      listener: (signal: NodeJS.Signals) => listeners.get(signal),
    };
  }

  it('registers SIGINT/SIGTERM/SIGHUP handlers that clean up then exit', async () => {
    const processMock = fakeProcess();
    const cleanup = mock(async () => {});

    installPromptTerminationCleanup(processMock, cleanup);

    expect(processMock.listener('SIGINT')).toBeDefined();
    expect(processMock.listener('SIGTERM')).toBeDefined();
    expect(processMock.listener('SIGHUP')).toBeDefined();

    await processMock.listener('SIGINT')?.();

    expect(cleanup).toHaveBeenCalledTimes(1);
    expect(processMock.exit).toHaveBeenCalledWith(130);
  });

  it('exits at once with the later signal code when a signal arrives during cleanup', async () => {
    const processMock = fakeProcess();
    let finishCleanup!: () => void;
    const cleanup = mock(
      () =>
        new Promise<void>((resolve) => {
          finishCleanup = resolve;
        }),
    );
    installPromptTerminationCleanup(processMock, cleanup);

    const first = processMock.listener('SIGTERM')?.();
    expect(processMock.exit).not.toHaveBeenCalled();

    await processMock.listener('SIGINT')?.();
    expect(processMock.exit).toHaveBeenCalledTimes(1);
    expect(processMock.exit).toHaveBeenCalledWith(130);
    expect(cleanup).toHaveBeenCalledTimes(1);

    await processMock.listener('SIGTERM')?.();
    expect(processMock.exit).toHaveBeenLastCalledWith(143);

    finishCleanup();
    await first;
    expect(cleanup).toHaveBeenCalledTimes(1);
  });

  it('removes the handlers when the returned disposer runs', () => {
    const processMock = fakeProcess();

    const dispose = installPromptTerminationCleanup(processMock, mock());
    dispose();

    expect(processMock.listener('SIGINT')).toBeUndefined();
    expect(processMock.listener('SIGTERM')).toBeUndefined();
    expect(processMock.listener('SIGHUP')).toBeUndefined();
  });

  it('exits even when cleanup fails', async () => {
    const processMock = fakeProcess();

    installPromptTerminationCleanup(processMock, async () => {
      throw new Error('cleanup failed');
    });

    // The exit still runs in the finally block; the cleanup rejection
    // propagates to the (already-exiting) caller.
    await expect(processMock.listener('SIGTERM')?.()).rejects.toThrow('cleanup failed');
    expect(processMock.exit).toHaveBeenCalledWith(143);
  });
});

describe('raceWithTimeout', () => {
  it('propagates a fast rejection (cleanup failure must surface)', async () => {
    await expect(raceWithTimeout(Promise.reject(new Error('close failed')), 1000)).rejects.toThrow(
      'close failed',
    );
  });

  it('resolves when the timeout wins and swallows the late rejection', async () => {
    const clock = createFakeClock(0);
    let settled = false;
    const done = raceWithTimeout(
      new Promise<void>((_, reject) => {
        clock.setTimeout(() => reject(new Error('late rejection')), 2000);
      }),
      1000,
      clock,
    ).then(() => {
      settled = true;
    });

    clock.advance(1000);
    await done;
    expect(settled).toBe(true);

    // The late rejection must not surface as an unhandled rejection.
    clock.advance(2000);
    await Promise.resolve();
    expect(settled).toBe(true);
  });

  it('propagates a fast rejection without waiting for the timeout', async () => {
    const clock = createFakeClock(0);

    await expect(
      raceWithTimeout(Promise.reject(new Error('close failed')), 1000, clock),
    ).rejects.toThrow('close failed');

    expect(clock.activeTimers).toBe(0);
  });
});
