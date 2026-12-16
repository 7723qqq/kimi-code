/**
 * `kimi acp`
 *
 * Verifies that the ACP sub-command is registered on the program and that
 * the action wires `@moonshot-ai/acp-server`'s `runAcpServer` (the real server
 * is stubbed so the test doesn't actually take over stdio). The module is
 * loaded via a lazy dynamic import in the action, so the mock intercepts that
 * import.
 */

import { afterEach, beforeEach, describe, expect, it, jest, mock, spyOn } from 'bun:test';
import type { Mock } from 'bun:test';

import * as sdkModule from '@moonshot-ai/kimi-code-sdk';
import { Command } from 'commander';

import { restoreEnvs } from '#test/helpers/stubs';

void mock.module('@moonshot-ai/acp-server', () => ({
  runAcpServer: mock(async () => undefined),
}));

import { runAcpServer } from '@moonshot-ai/acp-server';

import { registerAcpCommand } from '#/cli/sub/acp';
import { getDataDir } from '#/utils/paths';

// `mock.module` swaps the implementation at runtime, but the imported binding
// keeps its real signature, so the assertions below need the mock surface.
const runAcpServerMock = runAcpServer as unknown as Mock<typeof runAcpServer>;

class ExitCalled extends Error {
  constructor(public code: number | string | null | undefined) {
    super(`process.exit(${String(code)})`);
  }
}

describe('kimi acp', () => {
  let exitSpy: ReturnType<typeof spyOn>;
  let stderrSpy: ReturnType<typeof spyOn>;
  let finalizeSpy: ReturnType<typeof spyOn>;

  beforeEach(async () => {
    runAcpServerMock.mockClear();
    exitSpy = spyOn(process, 'exit').mockImplementation(((code?: number | string | null) => {
      throw new ExitCalled(code);
    }) as never);
    stderrSpy = spyOn(process.stderr, 'write').mockImplementation(() => true);
    finalizeSpy = spyOn(await import('#/cli/headless-exit'), 'finalizeHeadlessRun').mockResolvedValue(
      undefined,
    );
  });

  afterEach(() => {
    exitSpy.mockRestore();
    stderrSpy.mockRestore();
    finalizeSpy.mockRestore();
    restoreEnvs();
  });

  it('registers an `acp` subcommand on the program', () => {
    const program = new Command('kimi');
    registerAcpCommand(program);

    const acp = program.commands.find((c) => c.name() === 'acp');
    expect(acp).toBeDefined();
    expect(acp?.description()).toMatch(/Agent Client Protocol/);
  });

  it('invokes runAcpServer with the host options and finalizes the run on success', async () => {
    const program = new Command('kimi').exitOverride();
    registerAcpCommand(program);

    await program.parseAsync(['node', 'kimi', 'acp']);

    expect(runAcpServerMock).toHaveBeenCalledTimes(1);
    const optsArg = runAcpServerMock.mock.calls[0]?.[0];
    expect(optsArg).toEqual(
      expect.objectContaining({
        homeDir: getDataDir(),
        agentInfo: { name: 'Kimi Code CLI', version: expect.any(String) },
      }),
    );
    expect(exitSpy).not.toHaveBeenCalled();
    expect(finalizeSpy).toHaveBeenCalledWith(
      process,
      [process.stdout, process.stderr],
      expect.any(Function),
    );
  });

  it('forwards KIMI_CODE_HOME to terminalAuthEnv and homeDir when set', async () => {
    const previous = process.env['KIMI_CODE_HOME'];
    process.env['KIMI_CODE_HOME'] = '/tmp/kimi-debug';
    try {
      const program = new Command('kimi').exitOverride();
      registerAcpCommand(program);

      await program.parseAsync(['node', 'kimi', 'acp']);

      const optsArg = runAcpServerMock.mock.calls[0]?.[0];
      expect(optsArg).toEqual(
        expect.objectContaining({
          homeDir: '/tmp/kimi-debug',
          terminalAuthEnv: { KIMI_CODE_HOME: '/tmp/kimi-debug' },
        }),
      );
    } finally {
      if (previous === undefined) {
        delete process.env['KIMI_CODE_HOME'];
      } else {
        process.env['KIMI_CODE_HOME'] = previous;
      }
    }
  });

  it('omits terminalAuthEnv when KIMI_CODE_HOME is unset', async () => {
    const previous = process.env['KIMI_CODE_HOME'];
    delete process.env['KIMI_CODE_HOME'];
    try {
      const program = new Command('kimi').exitOverride();
      registerAcpCommand(program);

      await program.parseAsync(['node', 'kimi', 'acp']);

      const optsArg = runAcpServerMock.mock.calls[0]?.[0] as {
        terminalAuthEnv?: unknown;
      };
      expect(optsArg.terminalAuthEnv).toBeUndefined();
    } finally {
      if (previous !== undefined) {
        process.env['KIMI_CODE_HOME'] = previous;
      }
    }
  });

  it('advertises process.execPath on a native install and argv[1] on a script install', async () => {
    const detectSpy = spyOn(await import('#/cli/update/source'), 'detectNativeInstall');

    detectSpy.mockReturnValue({ native: true, kind: 'bun' });
    const nativeProgram = new Command('kimi').exitOverride();
    registerAcpCommand(nativeProgram);
    await nativeProgram.parseAsync(['node', 'kimi', 'acp']);
    const nativeOpts = runAcpServerMock.mock.calls[0]?.[0] as {
      terminalAuthLegacyCommand?: string;
    };
    // A single-file build's argv[1] is a /$bunfs virtual path that no client
    // can spawn; execPath is the real binary.
    expect(nativeOpts.terminalAuthLegacyCommand).toBe(process.execPath);

    runAcpServerMock.mockClear();
    detectSpy.mockReturnValue({ native: false });
    const scriptProgram = new Command('kimi').exitOverride();
    registerAcpCommand(scriptProgram);
    await scriptProgram.parseAsync(['node', 'kimi', 'acp']);
    const scriptOpts = runAcpServerMock.mock.calls[0]?.[0] as {
      terminalAuthLegacyCommand?: string;
    };
    // A global script install's bin IS the script, so pointing at execPath
    // would advertise node/bun itself.
    expect(scriptOpts.terminalAuthLegacyCommand).toBe(process.argv[1]);
    detectSpy.mockRestore();
  });

  it('signs in without starting the ACP server when --login is passed, and leaves the process to exit on its own with 0', async () => {
    // Stub the SDK harness so runLoginFlow doesn't hit a real OAuth endpoint:
    // harness.auth.login resolves immediately and triggers exit 0.
    const loginStub = mock(async () => ({ providerName: 'kimi-code' }));
    void mock.module('@moonshot-ai/kimi-code-sdk', () => ({
      ...sdkModule,
      // The login flow boots the v2-backed SDK harness (`createKimiHarness`).
      createKimiHarness: () =>
        ({
          auth: { login: loginStub },
          getConfig: () => Promise.resolve({ telemetry: false }),
        }) as unknown as ReturnType<typeof sdkModule.createKimiHarness>,
    }));
    try {
      const program = new Command('kimi').exitOverride();
      registerAcpCommand(program);

      await program.parseAsync(['node', 'kimi', 'acp', '--login']);

      expect(loginStub).toHaveBeenCalledTimes(1);
      expect(runAcpServerMock).not.toHaveBeenCalled();
      expect(exitSpy).not.toHaveBeenCalled();
      expect(process.exitCode).toBe(0);
      expect(finalizeSpy).toHaveBeenCalledTimes(1);
      const call = finalizeSpy.mock.calls[0] as unknown[] | undefined;
      expect((call?.[2] as () => number)()).toBe(0);
    } finally {
      process.exitCode = undefined;
      mock.restore();
    }
  });

  describe('on a termination signal', () => {
    const signals = ['SIGINT', 'SIGTERM', 'SIGHUP'] as const;
    let before: Map<NodeJS.Signals, readonly unknown[]>;

    beforeEach(() => {
      before = new Map(signals.map((signal) => [signal, process.listeners(signal)]));
    });

    afterEach(() => {
      process.exitCode = undefined;
      for (const signal of signals) {
        for (const listener of process.listeners(signal)) {
          if (!(before.get(signal) ?? []).includes(listener)) process.removeListener(signal, listener);
        }
      }
    });

    function ownHandler(signal: NodeJS.Signals): (signal: NodeJS.Signals) => void {
      const handler = process.listeners(signal).find((listener) => !before.get(signal)?.includes(listener));
      expect(handler).toBeDefined();
      return handler as (signal: NodeJS.Signals) => void;
    }

    function serveUntil(stop: 'abort' | 'never'): Promise<AbortSignal> {
      return new Promise((started) => {
        runAcpServerMock.mockImplementationOnce(async (opts) => {
          const signal = opts?.signal;
          if (signal === undefined) throw new Error('runAcpServer was started without an abort signal');
          started(signal);
          await new Promise<void>((resolve) => {
            if (stop === 'abort') signal.addEventListener('abort', () => {
              resolve();
            }, { once: true });
          });
        });
      });
    }

    function registerSignalExitTest(signal: NodeJS.Signals, code: number): void {
      it(`closes the server on ${signal}, exits ${code}, and drops its handlers`, async () => {
        const started = serveUntil('abort');
        const program = new Command('kimi').exitOverride();
        registerAcpCommand(program);
        const parsing = program.parseAsync(['node', 'kimi', 'acp']);
        const abortSignal = await started;

        ownHandler(signal)(signal);
        await parsing;

        expect(abortSignal.aborted).toBe(true);
        expect(exitSpy).not.toHaveBeenCalled();
        expect((finalizeSpy.mock.calls[0]?.[2] as (() => number) | undefined)?.()).toBe(code);
        expect(process.exitCode).toBe(code);
        for (const each of signals) expect(process.listeners(each) as unknown[]).toEqual(before.get(each) as unknown[]);
      });
    }
    for (const [signal, code] of [
      ['SIGINT', 130],
      ['SIGTERM', 143],
      ['SIGHUP', 129],
    ] as const) {
      registerSignalExitTest(signal, code);
    }

    it('exits at once on a second signal while the server is still closing', async () => {
      const started = serveUntil('never');
      const program = new Command('kimi').exitOverride();
      registerAcpCommand(program);
      void program.parseAsync(['node', 'kimi', 'acp']).catch(() => undefined);
      await started;

      ownHandler('SIGTERM')('SIGTERM');
      expect(exitSpy).not.toHaveBeenCalled();

      expect(() => {
        ownHandler('SIGINT')('SIGINT');
      }).toThrow(ExitCalled);
      expect(exitSpy).toHaveBeenCalledWith(130);
    });

    it('exits once the server has had the headless cleanup budget to close', async () => {
      const { PROMPT_CLEANUP_TIMEOUT_MS } = await import('#/constant/app');
      jest.useFakeTimers();
      try {
        const started = serveUntil('never');
        const program = new Command('kimi').exitOverride();
        registerAcpCommand(program);
        void program.parseAsync(['node', 'kimi', 'acp']).catch(() => undefined);
        await started;

        ownHandler('SIGTERM')('SIGTERM');
        jest.advanceTimersByTime(PROMPT_CLEANUP_TIMEOUT_MS - 1);
        expect(exitSpy).not.toHaveBeenCalled();

        expect(() => jest.advanceTimersByTime(1)).toThrow(ExitCalled);
        expect(exitSpy).toHaveBeenCalledWith(143);
      } finally {
        jest.useRealTimers();
      }
    });
  });
});
