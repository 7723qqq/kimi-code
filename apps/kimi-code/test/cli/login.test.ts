/**
 * `kimi login`
 *
 * Verifies that the login sub-command is registered on the program and
 * that the action drives `harness.auth.login`, prints the device code to
 * stderr, and exits with the right code on success / failure.
 */

import { afterEach, beforeEach, describe, expect, it, mock, spyOn } from 'bun:test';
import type { Mock } from 'bun:test';

import { OAuthAccessDeniedError } from '@moonshot-ai/kimi-code-account';
import { KIMI_REGION_PROFILES } from '@moonshot-ai/agent-core-v2/features/serviceRegion/profile';
import * as sdkModule from '@moonshot-ai/kimi-code-sdk';
import * as telemetryModule from '@moonshot-ai/kimi-telemetry';
import { Command } from 'commander';

import { CLI_SHUTDOWN_TIMEOUT_MS } from '#/constant/app';
import { currentKimiProfile, currentKimiRegion } from '#/utils/region';
import { waitForAssertion } from '#test/helpers/waitFor';

import { restoreProcessListenersAfterTest } from '../helpers/process';

const mockLogin = mock();
const mockGetAccountProfile = mock();
const mockInitializeTelemetry = mock();
const mockFlushTelemetry = mock(() => Promise.resolve());

void mock.module('@moonshot-ai/kimi-code-sdk', () => {
  return {
    ...sdkModule,
    createKimiHarness: mock(() => ({
      auth: {
        login: mockLogin,
        getAccountProfile: mockGetAccountProfile,
      },
      getConfig: mock(async () => ({ providers: {}, models: {} })),
      setConfig: mock(async () => {}),
    })),
  };
});

void mock.module('@moonshot-ai/kimi-telemetry', () => {
  return {
    ...telemetryModule,
    initializeTelemetry: mockInitializeTelemetry,
    flushTelemetry: mockFlushTelemetry,
  };
});

void mock.module('#/utils/open-url', () => ({ openUrl: mock() }));

const mockFinalizeHeadlessRun = mock(async () => {});
void mock.module('#/cli/headless-exit', () => ({ finalizeHeadlessRun: mockFinalizeHeadlessRun }));

import { createKimiHarness } from '@moonshot-ai/kimi-code-sdk';

import { finalizeHeadlessRun } from '#/cli/headless-exit';
import { registerLoginCommand } from '#/cli/sub/login';
import { openUrl } from '#/utils/open-url';

// The mocked exports keep their real signatures, so the assertions need the mock surface.
const openUrlMock = openUrl as unknown as Mock<typeof openUrl>;
const createKimiHarnessMock = createKimiHarness as unknown as Mock<typeof createKimiHarness>;

class ExitCalled extends Error {
  constructor(public code: number | string | null | undefined) {
    super(`process.exit(${String(code)})`);
  }
}

describe('kimi login', () => {
  let exitSpy: ReturnType<typeof spyOn>;
  let stderrSpy: ReturnType<typeof spyOn>;

  beforeEach(() => {
    restoreProcessListenersAfterTest('SIGINT');
    mockLogin.mockReset();
    mockInitializeTelemetry.mockReset();
    mockFlushTelemetry.mockReset();
    mockGetAccountProfile.mockReset();
    mockGetAccountProfile.mockResolvedValue(undefined);
    mockFinalizeHeadlessRun.mockClear();
    openUrlMock.mockReset();
    createKimiHarnessMock.mockClear();
    exitSpy = spyOn(process, 'exit').mockImplementation(((code?: number | string | null) => {
      throw new ExitCalled(code);
    }) as never);
    stderrSpy = spyOn(process.stderr, 'write').mockImplementation(() => true);
  });

  afterEach(() => {
    exitSpy.mockRestore();
    stderrSpy.mockRestore();
    process.exitCode = undefined;
  });

  function expectExitCode(code: number): void {
    expect(exitSpy).not.toHaveBeenCalled();
    expect(process.exitCode).toBe(code);
    expect(mockFinalizeHeadlessRun).toHaveBeenCalledTimes(1);
    expect(mockFinalizeHeadlessRun).toHaveBeenCalledWith(process, [process.stdout, process.stderr], expect.any(Function));
    const call = mockFinalizeHeadlessRun.mock.calls[0] as unknown[] | undefined;
    expect((call?.[2] as () => number)()).toBe(code);
  }

  it('registers a `login` subcommand on the program', () => {
    const program = new Command('kimi');
    registerLoginCommand(program);

    const login = program.commands.find((c) => c.name() === 'login');
    expect(login).toBeDefined();
    expect(login?.description()).toMatch(/[Aa]uthenticat/);
  });

  it('invokes harness.auth.login and exits 0 on success', async () => {
    mockLogin.mockResolvedValue({ providerName: 'kimi-code', ok: true });

    const program = new Command('kimi').exitOverride();
    registerLoginCommand(program);

    await program.parseAsync(['node', 'kimi', 'login']);

    expect(mockLogin).toHaveBeenCalledTimes(1);
    expect(mockLogin).toHaveBeenCalledWith(
      undefined,
      expect.objectContaining({
        signal: expect.any(AbortSignal),
        onDeviceCode: expect.any(Function),
      }),
    );
    expectExitCode(0);
  });

  it.each([
    ['succeeds', 0, () => mockLogin.mockResolvedValue({ providerName: 'kimi-code', ok: true })],
    ['fails', 1, () => mockLogin.mockRejectedValue(new Error('boom'))],
  ] as const)('leaves the process to exit on its own when the login %s instead of exiting at once', async (_outcome, code, setup) => {
    setup();

    const program = new Command('kimi').exitOverride();
    registerLoginCommand(program);

    await program.parseAsync(['node', 'kimi', 'login']);

    expectExitCode(code);
  });

  it('prints "Login cancelled." and exits 1 when the user presses Ctrl+C during the login', async () => {
    const before = process.listeners('SIGINT');
    let pressCtrlC: (() => void) | undefined;
    mockLogin.mockImplementation(
      (_providerName: string | undefined, options: { signal: AbortSignal }) =>
        new Promise((_resolve, reject) => {
          options.signal.addEventListener('abort', () =>{  reject(new Error('aborted')); }, { once: true });
          const handler = process.listeners('SIGINT').find((listener) => !before.includes(listener));
          pressCtrlC = () => handler?.('SIGINT');
        }),
    );

    const program = new Command('kimi').exitOverride();
    registerLoginCommand(program);
    const parsing = program.parseAsync(['node', 'kimi', 'login']);
    await waitForAssertion(() =>{  expect(pressCtrlC).toBeDefined(); });
    pressCtrlC?.();
    await parsing;

    const written = stderrSpy.mock.calls.map((call: unknown[]) => String(call[0])).join('');
    expect(written).toContain('Login cancelled.\n');
    expectExitCode(1);
  });

  it('initializes telemetry with the profile endpoint and flushes before exiting', async () => {
    mockLogin.mockResolvedValue({ providerName: 'kimi-code', ok: true });
    let flushed = false;
    mockFlushTelemetry.mockImplementation(() => {
      flushed = true;
      return Promise.resolve();
    });

    const program = new Command('kimi').exitOverride();
    registerLoginCommand(program);

    await program.parseAsync(['node', 'kimi', 'login']);

    expect(mockInitializeTelemetry).toHaveBeenCalledTimes(1);
    const init = mockInitializeTelemetry.mock.calls[0]?.[0] as {
      endpoint?: () => string | undefined;
    };
    expect(typeof init.endpoint).toBe('function');
    expect(init.endpoint?.()).toBe(currentKimiProfile().telemetryEndpoint);
    expect(init.endpoint?.()?.length).toBeGreaterThan(0);
    expect(mockFlushTelemetry).toHaveBeenCalledWith({ timeoutMs: CLI_SHUTDOWN_TIMEOUT_MS });
    expect(flushed).toBe(true);
    expect(mockFlushTelemetry.mock.invocationCallOrder[0]).toBeLessThan(
      mockFinalizeHeadlessRun.mock.invocationCallOrder[0]!,
    );
  });

  it('routes telemetry to the requested --region instead of the persisted profile', async () => {
    mockLogin.mockRejectedValue(new Error('access_denied'));
    const alternateRegion: Record<'mainland-cn' | 'global', 'mainland-cn' | 'global'> = {
      'mainland-cn': 'global',
      global: 'mainland-cn',
    };
    const requested = alternateRegion[currentKimiRegion()];

    const program = new Command('kimi').exitOverride();
    registerLoginCommand(program);

    await program.parseAsync(['node', 'kimi', 'login', '--region', requested]);

    const init = mockInitializeTelemetry.mock.calls[0]?.[0] as {
      region?: string;
      resolveRegion?: () => { region: string };
      endpoint?: () => string | undefined;
    };
    expect(init.region).toBe(requested);
    expect(init.resolveRegion?.().region).toBe(requested);
    expect(init.endpoint?.()).toBe(KIMI_REGION_PROFILES[requested].telemetryEndpoint);
    expectExitCode(1);
  });

  it('prints device code prompt to stderr', async () => {
    mockLogin.mockImplementation(
      async (
        _providerName: string | undefined,
        options: {
          onDeviceCode?: (data: {
            userCode: string;
            verificationUri: string;
            verificationUriComplete: string;
            expiresIn: number | null;
          }) => void | Promise<void>;
        },
      ) => {
        await options.onDeviceCode?.({
          userCode: 'ABCD-EFGH',
          verificationUri: 'https://example.com/v',
          verificationUriComplete: 'https://example.com/v?code=ABCD-EFGH',
          expiresIn: 600,
        });
        return { providerName: 'kimi-code', ok: true };
      },
    );

    const program = new Command('kimi').exitOverride();
    registerLoginCommand(program);

    await program.parseAsync(['node', 'kimi', 'login']);

    const writtenChunks = stderrSpy.mock.calls.map((call: unknown[]) => String(call[0]));
    expect(writtenChunks.some((chunk: string) => chunk.includes('ABCD-EFGH'))).toBe(true);
    expect(writtenChunks.some((chunk: string) => chunk.includes('https://example.com/v'))).toBe(
      true,
    );
    expect(openUrlMock).toHaveBeenCalledWith('https://example.com/v?code=ABCD-EFGH');
    expectExitCode(0);
  });

  it('still prints device code prompt when opening the browser fails', async () => {
    openUrlMock.mockImplementation(() => {
      throw new Error('no browser');
    });
    mockLogin.mockImplementation(
      async (
        _providerName: string | undefined,
        options: {
          onDeviceCode?: (data: {
            userCode: string;
            verificationUri: string;
            verificationUriComplete: string;
            expiresIn: number | null;
          }) => void | Promise<void>;
        },
      ) => {
        await options.onDeviceCode?.({
          userCode: 'ABCD-EFGH',
          verificationUri: 'https://example.com/v',
          verificationUriComplete: 'https://example.com/v?code=ABCD-EFGH',
          expiresIn: 600,
        });
        return { providerName: 'kimi-code', ok: true };
      },
    );

    const program = new Command('kimi').exitOverride();
    registerLoginCommand(program);

    await program.parseAsync(['node', 'kimi', 'login']);

    const writtenChunks = stderrSpy.mock.calls.map((call: unknown[]) => String(call[0]));
    expect(writtenChunks.some((chunk: string) => chunk.includes('ABCD-EFGH'))).toBe(true);
    expect(writtenChunks.some((chunk: string) => chunk.includes('https://example.com/v'))).toBe(
      true,
    );
    expect(openUrlMock).toHaveBeenCalledWith('https://example.com/v?code=ABCD-EFGH');
    expectExitCode(0);
  });

  it('exits 1 when auth.login throws', async () => {
    mockLogin.mockRejectedValue(new Error('boom'));

    const program = new Command('kimi').exitOverride();
    registerLoginCommand(program);

    await program.parseAsync(['node', 'kimi', 'login']);

    const writtenChunks = stderrSpy.mock.calls.map((call: unknown[]) => String(call[0]));
    expect(writtenChunks.some((chunk: string) => chunk.includes('boom'))).toBe(true);
    expectExitCode(1);
  });

  it('prints "Login cancelled" with the original message when the user denies authorization', async () => {
    mockLogin.mockRejectedValue(
      new OAuthAccessDeniedError('Authorization denied: The resource owner denied the request'),
    );

    const program = new Command('kimi').exitOverride();
    registerLoginCommand(program);

    await program.parseAsync(['node', 'kimi', 'login']);

    const writtenChunks = stderrSpy.mock.calls.map((call: unknown[]) => String(call[0]));
    expect(
      writtenChunks.some((chunk: string) =>
        chunk.includes(
          'Login cancelled: Authorization denied: The resource owner denied the request',
        ),
      ),
    ).toBe(true);
    expectExitCode(1);
  });

  it('drives Google login flow when --provider google is passed', async () => {
    const mockStartLoginFlow = mock().mockImplementation(
      async (options: { onAuthUrl?: (data: { authUrl: string }) => void }) => {
        options.onAuthUrl?.({ authUrl: 'https://accounts.google.com/o/oauth2/auth?test=1' });
        return { providerName: 'google-gemini', ok: true };
      },
    );

    const oauthModule = await import('@moonshot-ai/kimi-code-account');
    spyOn(oauthModule.GoogleOAuthManager, 'detectAntigravityCredentials').mockReturnValue({
      available: false,
    });
    // Keep the real class (the static above lives on it) and stub the one
    // instance method the flow drives.
    spyOn(oauthModule.GoogleOAuthManager.prototype, 'startLoginFlow').mockImplementation(
      mockStartLoginFlow as unknown as () => never,
    );

    const program = new Command('kimi').exitOverride();
    registerLoginCommand(program);

    await program.parseAsync(['node', 'kimi', 'login', '--provider', 'google']);

    expect(mockStartLoginFlow).toHaveBeenCalledTimes(1);
    expect(openUrlMock).toHaveBeenCalledWith('https://accounts.google.com/o/oauth2/auth?test=1');
    expectExitCode(0);
  });

  it('prints the business workspace switch hint for multi-workspace accounts', async () => {
    mockLogin.mockResolvedValue({ providerName: 'managed:kimi-code', ok: true });
    mockGetAccountProfile.mockResolvedValue({
      kind: 'ok',
      profile: {
        userId: 'user-1',
        nickname: 'Alice',
        userLevelName: 'Premium',
        workspaceName: 'Acme Studio',
        workspaces: [
          { id: 'ws-acme', name: 'Acme Studio' },
          { id: 'ws-second', name: 'Second Studio' },
        ],
        hasBusinessWorkspace: true,
        activeWorkspaceName: 'Acme Studio',
      },
    });

    const program = new Command('kimi').exitOverride();
    registerLoginCommand(program);

    await program.parseAsync(['node', 'kimi', 'login']);

    const written = stderrSpy.mock.calls.map((call: unknown[]) => String(call[0])).join('');
    expect(written).toContain('Logged in to Acme Studio. Run /workspace to switch.\n');
    expect(mockGetAccountProfile).toHaveBeenCalledWith('managed:kimi-code');
    expectExitCode(0);
  });

  it('drives Antigravity sync flow when --provider antigravity is passed', async () => {
    const oauthModule = await import('@moonshot-ai/kimi-code-account');
    spyOn(oauthModule.GoogleOAuthManager, 'detectAntigravityCredentials').mockReturnValue({
      available: true,
      email: 'test@gmail.com',
      credsPath: '/mock/creds.json',
    });
    const mockImport = mock().mockResolvedValue({ accessToken: 'test-token' });
    spyOn(
      oauthModule.GoogleOAuthManager.prototype,
      'importAntigravityCredentials',
    ).mockImplementation(mockImport as unknown as () => never);

    const program = new Command('kimi').exitOverride();
    registerLoginCommand(program);

    await program.parseAsync(['node', 'kimi', 'login', '--provider', 'antigravity']);

    expect(mockImport).toHaveBeenCalledTimes(1);
    expectExitCode(0);
  });

  it('prints the personal workspace switch hint when a business workspace exists', async () => {
    mockLogin.mockResolvedValue({ providerName: 'managed:kimi-code', ok: true });
    mockGetAccountProfile.mockResolvedValue({
      kind: 'ok',
      profile: {
        userId: 'user-1',
        nickname: 'Alice',
        userLevelName: 'Premium',
        workspaceName: 'Personal workspace',
        workspaces: [
          { id: 'ws-personal', name: 'Personal workspace' },
          { id: 'ws-acme', name: 'Acme Studio' },
        ],
        hasBusinessWorkspace: true,
        activeWorkspaceName: 'Personal workspace',
      },
    });

    const program = new Command('kimi').exitOverride();
    registerLoginCommand(program);

    await program.parseAsync(['node', 'kimi', 'login']);

    const written = stderrSpy.mock.calls.map((call: unknown[]) => String(call[0])).join('');
    expect(written).toContain('Logged in to Personal workspace. Run /workspace to switch.\n');
    expectExitCode(0);
  });

  it('prints the active business workspace without /workspace switch hint for single-business-workspace accounts', async () => {
    mockLogin.mockResolvedValue({ providerName: 'managed:kimi-code', ok: true });
    mockGetAccountProfile.mockResolvedValue({
      kind: 'ok',
      profile: {
        userId: 'user-1',
        nickname: 'Alice',
        userLevelName: 'Premium',
        workspaceName: 'Acme Studio',
        workspaces: [{ id: 'ws-acme', name: 'Acme Studio' }],
        hasBusinessWorkspace: true,
        activeWorkspaceName: 'Acme Studio',
      },
    });

    const program = new Command('kimi').exitOverride();
    registerLoginCommand(program);

    await program.parseAsync(['node', 'kimi', 'login']);

    const written = stderrSpy.mock.calls.map((call: unknown[]) => String(call[0])).join('');
    expect(written).toContain('Logged in to Acme Studio.\n');
    expect(written).not.toContain('Run /workspace to switch.');
    expectExitCode(0);
  });

  it.each([
    {
      name: 'single-workspace personal account',
      setup: () =>
        mockGetAccountProfile.mockResolvedValue({
          kind: 'ok',
          profile: {
            userId: 'user-2',
            nickname: 'Bob',
            userLevelName: 'Pro',
            workspaces: [],
            hasBusinessWorkspace: false,
            activeWorkspaceName: 'Personal workspace',
          },
        }),
    },
    {
      name: 'blank activeWorkspaceName',
      setup: () =>
        mockGetAccountProfile.mockResolvedValue({
          kind: 'ok',
          profile: {
            userId: 'user-3',
            nickname: 'Carol',
            userLevelName: 'Premium',
            workspaces: [],
            hasBusinessWorkspace: true,
            activeWorkspaceName: '   ',
          },
        }),
    },
    {
      name: 'getAccountProfile error result',
      setup: () =>
        mockGetAccountProfile.mockResolvedValue({
          kind: 'error',
          status: 502,
          message: 'Upstream unavailable',
        }),
    },
    {
      name: 'getAccountProfile rejection',
      setup: () => mockGetAccountProfile.mockRejectedValue(new Error('network down')),
    },
  ])(
    'falls back to the provider login message on $name',
    async ({ setup }) => {
      mockLogin.mockResolvedValue({ providerName: 'kimi-code', ok: true });
      setup();

      const program = new Command('kimi').exitOverride();
      registerLoginCommand(program);

      await program.parseAsync(['node', 'kimi', 'login']);

      const written = stderrSpy.mock.calls.map((call: unknown[]) => String(call[0])).join('');
      expect(written).toContain('Logged in to kimi-code.\n');
      expect(written).not.toContain('Run /workspace to switch.');
      expectExitCode(0);
    },
  );
});
