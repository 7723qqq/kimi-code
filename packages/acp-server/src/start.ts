/**
 * acp-server bootstrap — wires `@moonshot-ai/agent-core-v2` (the DI × Scope
 * engine) into an ACP (Agent Client Protocol) stdio server.
 *
 * Composition root: `bootstrap()` builds the App `Scope`; a `@moonshot-ai/
 * klient` facade over the in-memory transport is created on top of it, and
 * every ACP method handler drives the engine through that facade. The
 * ACP-backed `IAcpConnection` is seeded at App scope, and the ACP-backed
 * `IHostFileSystem` / `IAgentEnvironmentOverlay` are contributed as seeds to
 * every Session scope it creates, so the `acp` handlers replace the engine's
 * defaults on the same scope the memory transport dispatches against.
 */

import { Readable, Writable } from 'node:stream';

import { ndJsonStream, type AgentConnection, type Stream } from '@agentclientprotocol/sdk';
import {
  activateEdgeRuntimeForHost,
  bootstrap,
  stopBuiltInEdgeRuntimeForHost,
  drainLogCloses,
  drainQueryStoreDisposals,
  drainSessionIndexMirror,
  drainSessionMetadataWrites,
  getLiveSessionById,
  IAgentEnvironmentOverlay,
  IAgentLifecycleService,
  IAgentPermissionModeService,
  IAgentStateService,
  IAppendLogStore,
  IEventBus,
  IHostFileSystem,
  ISessionContext,
  ISessionIndexMirror,
  ISessionManager,
  ISessionMediaStore,
  logSeed,
  MAIN_AGENT_ID,
  planKey,
  resolveConfigPath,
  resolveKimiHome,
  resolveLoggingConfig,
  SyncDescriptor,
  type Scope,
  type ScopeSeed,
  type ClientKind,
  sessionMediaOriginalsDir,
  IImageLimitsService,
} from '@moonshot-ai/agent-core-v2';
import type { Klient } from '@moonshot-ai/klient';
import { createKlient } from '@moonshot-ai/klient/memory';

import { acpClientFromContext } from './acp-client';
import { AcpConnection, AcpHostFileSystem, IAcpConnection } from './acp-fs';
import { AcpEnvironmentOverlay } from './acp-terminal';
import { log } from './log';
import { DEFAULT_MODE_ID } from './modes';
import { AcpServer, type AcpServerOptions, createAcpAgentApp } from './server';

const ACP_CLIENT_KIND = 'acp' satisfies ClientKind;

export interface RunAcpServerOptions extends Omit<AcpServerOptions, 'resolveSessionMode' | 'imageLimits' | 'resolveMainAgentBus' | 'resolveMediaStore'> {
  readonly homeDir?: string;
  readonly configPath?: string;
  readonly input?: NodeJS.ReadableStream;
  readonly output?: NodeJS.WritableStream;
  /**
   * Extra App-scope service seeds forwarded to `bootstrap()`. Intended for
   * tests — e.g. seeding a scripted `IProtocolAdapterRegistry` to drive a
   * deterministic turn without a real LLM. Seeds shadow any registered
   * binding with the same service identifier.
   */
  readonly extraSeeds?: ScopeSeed;
  readonly signal?: AbortSignal;
}

export interface RunningAcpServer {
  readonly core: Scope;
  readonly klient: Klient;
  readonly conn: AgentConnection;
  close(): Promise<void>;
}

/**
 * Redirect `console.*` to stderr. Stdout is the ACP JSON-RPC channel; any stray
 * write from a dependency would corrupt the protocol stream.
 */
function redirectConsoleToStderr(): void {
  const sink = (...args: unknown[]): void => {
    process.stderr.write(`${args.map(String).join(' ')}\n`);
  };
  globalThis.console.log = sink;
  globalThis.console.info = sink;
  globalThis.console.warn = sink;
  globalThis.console.debug = sink;
}

/**
 * Drive an {@link AcpServer} over an arbitrary ACP {@link Stream}.
 *
 * Boots `agent-core-v2`, creates the in-memory `Klient` facade over the app
 * scope, binds the ACP client connection into {@link IAcpConnection} (so the
 * `acp` `IHostFileSystem` can reverse-RPC file IO), and resolves when the
 * connection closes.
 */
export async function runAcpServerWithStream(
  stream: Stream,
  opts: RunAcpServerOptions = {},
): Promise<RunningAcpServer> {
  const homeDir = resolveKimiHome(opts.homeDir);
  const configPath = resolveConfigPath({ homeDir, configPath: opts.configPath });
  // `ILogOptions` (logSeed) is required by the Session-scoped log writer; any
  // session creation would otherwise fail to instantiate the Session scope.
  const logging = resolveLoggingConfig({ homeDir, env: process.env });
  const edgeActivation = await activateEdgeRuntimeForHost(process.env);
  // `bootstrap()` seeds `IFileSystemStorageService` with a `FileStorageService`
  // rooted at `homeDir`, so session metadata, wire records, blobs, and the
  // session index all persist to disk. `clientIdentity` is required by the
  // engine: reuse the advertised ACP `agentInfo` (the embedding CLI's
  // name/version) with the CLI platform — the literal matches
  // `KIMI_CODE_PLATFORM` from `@moonshot-ai/kimi-code-account`, which this
  // package does not depend on.
  const { app: core } = bootstrap(
    {
      homeDir,
      configPath,
      clientIdentity: {
        productName: opts.agentInfo?.name ?? 'kimi-code-acp',
        version: opts.agentInfo?.version ?? '0.0.0',
        platform: 'kimi_code_cli',
      },
      args: {
        clientKind: ACP_CLIENT_KIND,
      },
    },
    [
      ...logSeed(logging),
      [IAcpConnection, new SyncDescriptor(AcpConnection)],
      ...(opts.extraSeeds ?? []),
    ],
  );
  const acpConnection = core.accessor.get(IAcpConnection);
  const sessionOverrides = core.accessor.get(ISessionManager).onWillCreateSession?.((event) => {
    const session = event.readSeed(ISessionContext);
    event.contributeSeed(IHostFileSystem, new AcpHostFileSystem(session, acpConnection));
    event.contributeSeed(
      IAgentEnvironmentOverlay,
      new AcpEnvironmentOverlay(session, acpConnection),
    );
  });

  // The klient dispatches against the same app scope — calls and events stay
  // in-process but observe wire-shaped (JSON-cloned) data. The klient does
  // NOT own the scope: lifecycle stays with this composition root.
  const klient = createKlient({ scope: core, validate: false, clonePayloads: false });

  // Route every inbound ACP method to the `AcpServer`. The app must be
  // connected before the outbound client surface (`conn.client`) — and thus
  // the server — exists, so handlers await `serverReady` instead of
  // dereferencing a half-initialized binding.
  let resolveServer: ((server: AcpServer) => void) | undefined;
  const serverReady = new Promise<AcpServer>((resolve) => {
    resolveServer = resolve;
  });
  const app = createAcpAgentApp(() => serverReady);
  const conn = app.connect(stream);
  const client = acpClientFromContext(conn.client);
  // Bind the process-wide ACP client connection before any session performs
  // file IO. The `acp` `IHostFileSystem` reads it lazily via
  // `IAcpConnection.get()`.
  acpConnection.bind(client);
  const server = new AcpServer(client, klient, acpConnection, {
    agentInfo: opts.agentInfo,
    disableAuth: opts.disableAuth,
    terminalAuthEnv: opts.terminalAuthEnv,
    terminalAuthLegacyCommand: opts.terminalAuthLegacyCommand,
    slashCommands: opts.slashCommands,
    imageLimits: core.accessor.get(IImageLimitsService),
    resolveSessionMode: (sessionId) => {
      const session = getLiveSessionById(core.accessor, sessionId);
      const main = session?.accessor.get(IAgentLifecycleService).handleOf(MAIN_AGENT_ID);
      if (main === undefined) return undefined;
      const states = main.accessor.get(IAgentStateService);
      if (states.has(planKey) && states.get(planKey).active) return 'plan';
      const permission = main.accessor.get(IAgentPermissionModeService).mode;
      if (permission === 'manual') return DEFAULT_MODE_ID;
      if (permission === 'unrestricted') return 'auto';
      return permission;
    },
    // Prompt-image compression persists originals into the session's own
    // media-originals dir (same resolution as kap-server's prompt route):
    // live session scope → `ISessionContext.sessionDir`. A session that is
    // not live in this process yields undefined → temp-dir fallback.
    resolveOriginalsDir: (sessionId) => {
      const handle = getLiveSessionById(core.accessor, sessionId);
      return handle === undefined
        ? undefined
        : sessionMediaOriginalsDir(handle.accessor.get(ISessionContext).sessionDir);
    },
    resolveMediaStore: (sessionId) =>
      getLiveSessionById(core.accessor, sessionId)?.accessor.get(ISessionMediaStore),
    resolveMainAgentBus: (sessionId) => {
      const session = getLiveSessionById(core.accessor, sessionId);
      return session
        ?.accessor.get(IAgentLifecycleService)
        .handleOf(MAIN_AGENT_ID)
        ?.accessor.get(IEventBus);
    },
  });
  resolveServer?.(server);

  let closePromise: Promise<void> | undefined;
  const close = async (): Promise<void> => {
    if (closePromise !== undefined) return closePromise;
    closePromise = (async () => {
      sessionOverrides?.dispose();
      // Detach the klient's event subscriptions first so disposal below cannot
      // deliver into a torn-down scope.
      await klient.close();
      // Flush the append-log write-behind before disposing, so a clean shutdown
      // never races a pending drain against teardown (and doesn't drop the last
      // persisted ops). Best-effort: a flush failure must not block disposal.
      const appendLogStore = core.accessor.get(IAppendLogStore);
      try {
        await appendLogStore.flush();
      } catch {
        // ignore — disposal proceeds regardless
      }
      // Same shutdown order as kap-server: settle queued session-metadata
      // writes, then drain the session-index mirror while the query store is
      // still open, so a queued summary lands in the read model.
      await drainSessionMetadataWrites();
      await core.accessor.get(ISessionIndexMirror).drain();
      core.dispose();
      await core.instantiation.disposeAsync();
      // `core.dispose()` runs the mirror's and the query store's synchronous
      // `dispose()`, whose drains/closes are asynchronous — await them so an
      // embedding host that removes homeDir right after close() never races
      // an in-flight shard close (ENOTEMPTY on teardown). The same window
      // exists for the append-log retirement flushes released by disposal.
      await appendLogStore.drainRetirements();
      await drainSessionIndexMirror();
      await drainQueryStoreDisposals();
      await drainSessionMetadataWrites();
      await drainLogCloses();
      if (edgeActivation.builtInNativeActive) {
        await stopBuiltInEdgeRuntimeForHost().catch(() => { return; });
      }
    })();
    return closePromise;
  };

  void conn.closed
    .then(() => close())
    .catch((error: unknown) => {
      log.error('acp: server close after the connection ended failed', {
        error: error instanceof Error ? error.message : String(error),
      });
    });

  return { core, klient, conn, close };
}

/**
 * Drive an {@link AcpServer} over Node stdio (or the supplied streams).
 *
 * The ACP SDK speaks Web `ReadableStream` / `WritableStream`, so Node stdio is
 * bridged through `Readable.toWeb` / `Writable.toWeb`.
 */
export async function runAcpServer(opts: RunAcpServerOptions = {}): Promise<void> {
  redirectConsoleToStderr();
  const input = (opts.input ?? process.stdin) as Readable;
  const output = (opts.output ?? process.stdout) as Writable;
  const stream = ndJsonStream(Writable.toWeb(output), Readable.toWeb(input));
  const server = await runAcpServerWithStream(stream, opts);
  await Promise.race([server.conn.closed, abortedPromise(opts.signal)]);
  await server.close();
}

function abortedPromise(signal: AbortSignal | undefined): Promise<void> {
  return new Promise((resolve) => {
    if (signal === undefined) return;
    if (signal.aborted) {
      resolve();
      return;
    }
    signal.addEventListener('abort', () => {
      resolve();
    }, { once: true });
  });
}
