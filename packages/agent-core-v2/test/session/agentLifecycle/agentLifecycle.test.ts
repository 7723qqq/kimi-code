import { afterEach, beforeEach, describe, expect, it, jest, spyOn } from 'bun:test';

import type { ProfileBindingSnapshot } from '#/agent/profile/profile';
import { AgentProfileService } from '#/agent/profile/profileService';
import { DEFAULT_AGENT_PROFILE_NAME } from '#/app/agentProfileCatalog/agentProfileCatalog';
import { IManagedPolicyService } from '#/app/managedPolicy/managedPolicy';
import { IKosongConfigService } from '#/features/providerCatalog/config/kosongConfig';
import {
  ToolSelectInitialized,
  ToolSelectToolsChanged,
  toolSelectKey,
  type ToolSelectTool,
} from '#/features/toolSelect/toolSelectOps';

import { stubManagedPolicyService } from '../../app/managedPolicy/stubs';

async function viWaitFor(
  fn: () => void | Promise<void>,
  opts?: { timeout?: number },
): Promise<void> {
  const deadline = Date.now() + (opts?.timeout ?? 1000);
  for (;;) {
    try {
      await fn();
      return;
    } catch {
      if (Date.now() > deadline) throw new Error('waitFor timed out');
      await new Promise((r) => setTimeout(r, 10));
    }
  }
}

function ensureToolSelectKey(handle: IAgentScopeHandle): void {
  const states = handle.accessor.get(IAgentStateService);
  if (!states.has(toolSelectKey)) states.contributeState(toolSelectKey);
}

import type { OAuthTokens } from '@modelcontextprotocol/sdk/shared/auth.js';

import { SyncDescriptor } from '#/_base/di/descriptors';
import { ScopeUnits, type Fiber } from '#/_base/di/fiber';
import { IInstantiationService } from '#/_base/di/instantiation';
import type { InstantiationService } from '#/_base/di/instantiationService';
import { Disposable, DisposableStore, toDisposable } from '#/_base/di/lifecycle';
import { type IAgentScopeHandle, type ISessionScopeHandle } from '#/_base/di/scope';
import { TestInstantiationService } from '#/_base/di/test';
import { Event } from '#/_base/event';
import '#/agent/profile/profileService';
import { Ledger } from '#/_base/lifecycle/ledger';
import { ILogService } from '#/_base/log/log';
import { IAgentAgentsMdReminderService } from '#/agent/agentsMdReminder/agentsMdReminder';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import { INHERITED_IN_FLIGHT_TOOL_OUTPUT } from '#/agent/contextMemory/openToolExchange';
import type { ContextMessage } from '#/agent/contextMemory/types';
import {
  IAgentEnvironmentOverlay,
  IAgentEnvironmentService,
} from '#/agent/environmentBinding/agentEnvironment';
import { IAgentEnvironmentBindingService } from '#/agent/environmentBinding/environmentBinding';
import { IAgentFullCompactionService } from '#/features/compaction/fullCompaction';
import '#/agent/permissionMode/permissionModeService';
import { CoreLoopEvent } from '#/agent/loop/coreLoopEvent';
import { IAgentLoopService, type LoopRunResult } from '#/agent/loop/loop';
import { IAgentMcpService } from '#/features/mcp/agent/mcp';
import '#/agent/permissionRules/permissionRulesService';
import { ISessionMediaStore } from '#/agent/media/sessionMediaStore';
import { SessionMediaStoreService } from '#/agent/media/sessionMediaStoreService';
import { DEFAULT_PERMISSION_MODE_SECTION } from '#/agent/permissionMode/configSection';
import { IAgentPermissionModeService } from '#/agent/permissionMode/permissionMode';
import {
  permissionModeConfiguredKey,
  permissionModeKey,
} from '#/agent/permissionMode/permissionModeOps';
import { PERMISSION_SECTION } from '#/agent/permissionRules/configSection';
import { IAgentPermissionRulesService } from '#/agent/permissionRules/permissionRules';
import '#/agent/contextMemory/contextMemoryService';
import { IProjectPermissionRulesService } from '#/agent/permissionRules/projectPermissionRules';
import { IAgentPluginService } from '#/features/plugin/agent/agentPlugin';
import { IAgentProfileService } from '#/agent/profile/profile';
import { agentContextOf, IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { IAgentStateService } from '#/agent/state/agentState';
import { AgentStateService } from '#/agent/state/agentStateService';
import { IAgentTaskService } from '#/features/task/agent/task';
import { IAgentToolApprovalService } from '#/agent/toolApproval/toolApproval';
import { IAgentToolExecutorService } from '#/agent/toolExecutor/toolExecutor';
import { _clearAgentToolContributionsForTests } from '#/agent/toolRegistry/toolContribution';
import { IAgentToolRegistryService } from '#/agent/toolRegistry/toolRegistry';
import { IAgentIdentity } from '#/app/agentIdentity/agentIdentity';
import { IBuiltinAgentProfileLoader } from '#/app/agentProfileCatalog/builtinAgentProfileLoader';
import { IBootstrapService } from '#/app/bootstrap/bootstrap';
import { IConfigService } from '#/app/config/config';
import { IEnvironmentService, type EnvironmentResolver } from '#/app/environment/environment';
import { ISessionEventBus } from '#/app/event/eventBus';
import { EventBusService } from '#/app/event/eventBusService';
import { IFlagService } from '#/app/flag/flag';
import { createMcpOAuthStore } from '#/features/mcp/app/mcpConfig/oauthStore';
import { IPluginService } from '#/features/plugin/app/plugin';
import { LifecycleScope } from '#/app/scopes';
import { ITelemetryService } from '#/app/telemetry/telemetry';
import type { EnvironmentBinding } from '#/environment/environment';
import { EnvironmentError } from '#/environment/environmentRegistry';
import { FakeEnvironment } from '#/environment/fakeEnvironment';
import { ISessionBtwService, SIDE_QUESTION_SYSTEM_REMINDER } from '#/features/btw/btw';
import { SessionBtwService } from '#/features/btw/btwService';
import { CRON_SECTION } from '#/features/cron/configSection';
import '#/features/mcp/agent/mcpService';
import { AgentCronService, IAgentCronService } from '#/features/cron/cronService';
import '#/state/eventDispatcherService';
import { ICronCreateTool } from '#/features/cron/tools/cron-create/cron-create';
import { ICronDeleteTool } from '#/features/cron/tools/cron-delete/cron-delete';
import { ICronListTool } from '#/features/cron/tools/cron-list/cron-list';
import {
  cancelInteractionsForTurn,
  detachInteractionAgent,
} from '#/features/interaction/interactionWiring';
import { ISessionNotify } from '#/features/notify/sessionNotify';
import { IProviderDiscoveryService } from '#/features/providerCatalog/config/discovery';
import { AgentReminderService, IAgentReminderService } from '#/features/reminder/reminderService';
import { ISessionSkillCatalog } from '#/features/skill/session/skillCatalog';
import '#/agent/toolDedupe/toolDedupeService';
import { AgentTodoService, IAgentTodoService } from '#/features/todo/todoService';
import { ISessionTokenCountingService } from '#/features/tokenCounting/session/sessionTokenCounting';
import { interactions } from '#/human/interaction/facade';
import type { ToolCall } from '#/human/llm/message';
import { IModelCatalog } from '#/llm-adapter/model/catalog';
import { IProtocolAdapterRegistry } from '#/llm-adapter/protocol/protocol';
import { McpConnectionManager } from '#/mcpCore/connection-manager';
import { McpOAuthService } from '#/mcpCore/oauth/service';
import { IHostClock } from '#/os/interface/hostClock';
import { IHostEnvironment } from '#/os/interface/hostEnvironment';
import { IHostFileSystem } from '#/os/interface/hostFileSystem';
import { InMemoryStorageService } from '#/persistence/backends/memory/inMemoryStorageService';
import { InMemorySessionLockService } from '#/persistence/backends/memory/sessionLockService';
import { BlobStoreService } from '#/persistence/backends/node-fs/blobStoreService';
import { IAppendLogStore } from '#/persistence/interface/appendLogStore';
import { IAtomicDocumentStore } from '#/persistence/interface/atomicDocumentStore';
import { IBlobStore } from '#/persistence/interface/blobStore';
import { ISessionLockService } from '#/persistence/interface/sessionLock';
import { IFileSystemStorageService } from '#/persistence/interface/storage';
import { IProjectInstanceManager } from '#/project/projectInstance/projectInstanceManager';
import { IProjectTrust } from '#/project/projectTrust/projectTrust';
import { IAgentLifecycleService } from '#/session/agentLifecycle/agentLifecycle';
import {
  AgentLifecycleService,
  agentLifecycleTiming,
} from '#/session/agentLifecycle/agentLifecycleService';
import { getOrRestoreAgent } from '#/session/agentLifecycle/getOrRestoreAgent';
import { ensureMainAgent } from '#/session/agentLifecycle/mainAgent';
import { ISessionMcpHandle } from '#/features/mcp/session/sessionMcpHandle';
import { ISessionPermissionModeCoordinator } from '#/session/permissionMode/sessionPermissionModeCoordinator';
import { SessionPermissionModeCoordinator } from '#/session/permissionMode/sessionPermissionModeCoordinatorService';
import { ISessionProjectInfo } from '#/session/projectInfo/projectInfo';
import { ISessionAgentProfileCatalog } from '#/session/sessionAgentProfileCatalog/sessionAgentProfileCatalog';
import { ISessionContext } from '#/session/sessionContext/sessionContext';
import { ISessionInstructionsProvider } from '#/session/sessionInstructions/instructionsProvider';
import {
  ISessionMetadata,
  type AgentMeta,
  type SessionMeta,
} from '#/session/sessionMetadata/sessionMetadata';
import { ISessionSnapshotService } from '#/session/sessionSnapshot/sessionSnapshot';
import { SessionSnapshotService } from '#/session/sessionSnapshot/sessionSnapshotService';
import { ISessionToolPolicy } from '#/session/sessionToolPolicy/sessionToolPolicy';
import { ISessionToolPolicyGate } from '#/session/sessionToolPolicyGate/sessionToolPolicyGate';
import { ISessionStateService } from '#/session/state/sessionState';
import '#/agent/toolActivation/toolActivationService';
import { SessionStateService } from '#/session/state/sessionStateService';
import { ISessionSubagentService } from '#/features/subagent/session/subagent';
import { SessionSubagentService } from '#/features/subagent/session/subagentService';
import { ISessionWorkdir } from '#/session/workdir/workdir';
import { ISessionWorkspaceContext } from '#/session/workspaceContext/workspaceContext';
import { IEventDispatcher } from '#/state/eventDispatcher';
import { createWireMetadataRecord, type WireRecord } from '#/wire/record';
import { IWireService } from '#/wire/wire';
import type { AgentEventStore } from '#human/agent/slices';

import { stubAgentContext } from '../../agent/agentContext/stubs';
import { recordingTelemetry, type TelemetryRecord } from '../../app/telemetry/stubs';
import { stubProviderDiscovery } from '../../stubs';

const noopLog = {
  _serviceBrand: undefined,
  level: 'off',
  setLevel: () => {},
  flush: async () => {},
  error: () => {},
  warn: () => {},
  info: () => {},
  debug: () => {},
  child: () => noopLog,
} as unknown as ILogService;

const pluginServiceStub = {
  _serviceBrand: undefined,
  onDidReload: () => ({ dispose: () => {} }),
  listPlugins: async () => [],
  installPlugin: async () => ({ id: '' }) as never,
  setPluginEnabled: async () => {},
  setPluginMcpServerEnabled: async () => {},
  removePlugin: async () => {},
  reloadPlugins: async () => ({ added: [], removed: [], errors: [] }),
  getPluginInfo: async () => {
    throw new Error('getPluginInfo is not used by these tests');
  },
  listPluginCommands: async () => [],
  checkUpdates: async () => [],
  pluginSkillRoots: async () => [],
  enabledSessionStarts: async () => [],
  enabledMcpServers: async () => ({}),
  enabledHooks: async () => [],
} as unknown as IPluginService;







function recordingAppendLog(initial: readonly WireRecord[] = []): {
  readonly appended: WireRecord[];
  readonly store: IAppendLogStore;
  rewritten?: readonly WireRecord[];
} {
  const records = [...initial];
  const appended: WireRecord[] = [];
  const state: { rewritten?: readonly WireRecord[] } = {};
  const store: IAppendLogStore = {
    _serviceBrand: undefined,
    onDidWrite: Event.None as IAppendLogStore['onDidWrite'],
    append: <R>(_scope: string, _key: string, record: R) => {
      const persisted = record as unknown as WireRecord;
      records.push(persisted);
      appended.push(persisted);
    },
    read: async function* <R>(): AsyncIterable<R> {
      for (const record of records) {
        yield record as R;
      }
    },
    rewrite: <R>(_scope: string, _key: string, next: readonly R[]) => {
      const persisted = next as readonly WireRecord[];
      state.rewritten = persisted;
      records.splice(0, records.length, ...persisted);
      return Promise.resolve();
    },
    flush: () => Promise.resolve(),
    flushLog: () => Promise.resolve(),
    close: () => Promise.resolve(),
    acquire: () => ({ dispose: () => {} }),
    drainRetirements: () => Promise.resolve(),
    externallyModified: () => false,
    bindWriteGuard: () => ({ dispose: () => {} }),
  };
  return {
    appended,
    get rewritten() {
      return state.rewritten;
    },
    store,
  };
}

describe('AgentLifecycleService', () => {
  let disposables: DisposableStore;
  let ix: TestInstantiationService;
  let registerAgent: ReturnType<typeof jest.fn<ISessionMetadata['registerAgent']>>;
  let atomicDocs: Map<string, unknown>;
  let stopAllOnExit: ReturnType<typeof jest.fn>;
  let suppressAllTerminalNotifications: ReturnType<typeof jest.fn>;
  let loopActiveTurnId: number | undefined;
  let loopPendingPromptIds: string[];
  let loopCancel: ReturnType<typeof jest.fn<IAgentLoopService['cancel']>>;
  let loopSettled: ReturnType<typeof jest.fn<IAgentLoopService['settled']>>;
  let loopInitializeHistory: ReturnType<typeof jest.fn>;
  let loopReady: ReturnType<typeof jest.fn>;
  let loopHasPersistedState: boolean;
  let beforeExecuteListeners: number;
  let didExecuteHookIds: string[];

  beforeEach(() => {
    _clearAgentToolContributionsForTests();
    disposables = new DisposableStore();
    ix = disposables.add(new TestInstantiationService());
    ix.stub(IManagedPolicyService, stubManagedPolicyService());
    ix.set(ISessionStateService, new SessionStateService());
    ix.set(ISessionPermissionModeCoordinator, disposables.add(new SessionPermissionModeCoordinator()));
    ix.set(IAgentStateService, new AgentStateService());
    ix.stub(IAgentEnvironmentOverlay, {
      _serviceBrand: undefined,
      decorate: (lease) => lease,
    });
    ix.set(ISessionEventBus, new SyncDescriptor(EventBusService));
    ix.get(IAgentStateService).contributeState(permissionModeKey);
    ix.get(IAgentStateService).contributeState(permissionModeConfiguredKey);
    ix.stub(IAppendLogStore, recordingAppendLog().store);
    ix.stub(IFileSystemStorageService, new InMemoryStorageService());
    ix.stub(IBlobStore, new BlobStoreService(new InMemoryStorageService()));
    ix.set(ISessionMediaStore, new SyncDescriptor(SessionMediaStoreService));
    registerAgent = jest.fn<ISessionMetadata['registerAgent']>().mockResolvedValue();
    atomicDocs = new Map();
    ix.stub(ISessionContext, {
      _serviceBrand: undefined,
      sessionId: 'sess_test',
      workspaceId: 'ws_test',
      sessionDir: '/tmp/kimi-agentLifecycle-test',
      metaScope: 'test',
      cwd: '/tmp/kimi-agentLifecycle-work',
      scope: (subKey?: string) =>
        subKey === undefined || subKey === ''
          ? 'sessions/ws_test/sess_test'
          : `sessions/ws_test/sess_test/${subKey}`,
    } as unknown as ISessionContext);
    ix.stub(ISessionProjectInfo, {
      _serviceBrand: undefined,
      ready: Promise.resolve(),
      ISessionProjectInfo: {},
      additionalDirs: [],
      onDidChange: Event.None,
    } as ISessionProjectInfo);
    ix.stub(IEnvironmentService, {
      onDidChange: () => ({ dispose: () => {} }),
      _serviceBrand: undefined,
      current: () => {},
      inspect: (binding) => new FakeEnvironment({ ...binding, generation: `${binding.environmentId}-one` }),
      acquire: (binding) => ({
        environment: new FakeEnvironment({ ...binding, generation: `${binding.environmentId}-one` }),
        track: (resource) => resource,
        dispose: () => {},
      }),
    });
    ix.stub(ISessionWorkdir, {
      _serviceBrand: undefined,
      environmentId: 'local',
      fs: undefined,
    } as unknown as ISessionWorkdir);
    ix.stub(IProjectTrust, {
      get: async () => false,
    } as unknown as IProjectTrust);
    ix.stub(IProjectPermissionRulesService, {
      _serviceBrand: undefined,
      ready: Promise.resolve(),
      rules: [],
      appendRules: async () => {},
    });
    ix.stub(IProjectInstanceManager, {
      _serviceBrand: undefined,
      onDidChange: () => ({ dispose: () => {} }),
      get: () => {},
    });
    let sessionMeta: SessionMeta = { id: 'sess_test', createdAt: 0, updatedAt: 0, archived: false };
    ix.stub(ISessionMetadata, {
      _serviceBrand: undefined,
      ready: Promise.resolve(),
      onDidChangeMetadata: () => ({ dispose: () => {} }),
      read: () => Promise.resolve(sessionMeta),
      update: (patch) => {
        sessionMeta = { ...sessionMeta, ...patch };
        return Promise.resolve();
      },
      updateSnapshot: (snapshot) => {
        sessionMeta = { ...sessionMeta, snapshot };
        return Promise.resolve();
      },
      setTitle: () => Promise.resolve(),
      setArchived: () => Promise.resolve(),
      registerAgent,
    });
    ix.set(ISessionSnapshotService, new SyncDescriptor(SessionSnapshotService));
    ix.stub(IBootstrapService, {
      _serviceBrand: undefined,
      homeDir: '/tmp/kimi-agentLifecycle-home',
      cwd: '/tmp/kimi-agentLifecycle-home',
      getEnv: () => {},
    } as unknown as IBootstrapService);
    ix.stub(IFlagService, {
      _serviceBrand: undefined,
      enabled: () => false,
    } as unknown as IFlagService);
    ix.stub(ISessionNotify, { _serviceBrand: undefined, ready: Promise.resolve(), enabled: false });
    ix.stub(ISessionWorkspaceContext, {
      _serviceBrand: undefined,
      workDir: '/tmp/kimi-agentLifecycle-work',
      additionalDirs: [],
      setWorkDir: () => {},
    } as unknown as ISessionWorkspaceContext);
    ix.stub(IPluginService, pluginServiceStub);
    ix.stub(IProviderDiscoveryService, stubProviderDiscovery());
    ix.stub(IConfigService, {
      ready: Promise.resolve(),
      assertValid: () => {},
      get: (() => {}) as IConfigService['get'],
      onDidSectionChange: (() => ({ dispose: () => {} })) as IConfigService['onDidSectionChange'],
    } as unknown as IConfigService);
    const atomicDocsStore: IAtomicDocumentStore = {
      _serviceBrand: undefined,
      get: async <T>(scope: string, key: string): Promise<T | undefined> =>
        atomicDocs.get(`${scope}/${key}`) as T | undefined,
      set: async <T>(scope: string, key: string, value: T): Promise<void> => {
        atomicDocs.set(`${scope}/${key}`, value);
      },
      delete: async (scope: string, key: string): Promise<void> => {
        atomicDocs.delete(`${scope}/${key}`);
      },
      list: async (scope: string, prefix = ''): Promise<readonly string[]> =>
        [...atomicDocs.keys()]
          .filter((key) => key.startsWith(`${scope}/${prefix}`))
          .map((key) => key.slice(scope.length + 1)),
      acquire: () => ({ dispose: () => {} }),
    };
    ix.stub(IAtomicDocumentStore, atomicDocsStore);
    ix.stub(ILogService, noopLog);
    ix.stub(IAgentPluginService, {
      _serviceBrand: undefined,
      refreshSessionStart: async () => {},
    });
    ix.stub(IAgentToolRegistryService, {
      _serviceBrand: undefined,
      register: () => ({ dispose: () => {} }),
      resolve: () => {},
      list: () => [],
    } as unknown as IAgentToolRegistryService);
    beforeExecuteListeners = 0;
    didExecuteHookIds = [];
    ix.stub(IAgentToolExecutorService, {
      _serviceBrand: undefined,
      registerHook: (hook: {
        starting?: unknown;
        beforeExecute?: unknown;
        afterExecute?: unknown;
      }) => {
        if (hook.starting !== undefined || hook.beforeExecute !== undefined) {
          beforeExecuteListeners += 1;
        }
        if (hook.afterExecute !== undefined) {
          didExecuteHookIds.push('hook');
        }
        return { dispose: () => {} };
      },
      onBeforeExecuteTool: () => {
        beforeExecuteListeners += 1;
        return { dispose: () => {} };
      },
      onWillExecuteTool: () => ({ dispose: () => {} }),
      hooks: {
        onDidExecuteTool: {
          register: (id: string) => {
            didExecuteHookIds.push(id);
            return { dispose: () => {} };
          },
        },
      },
    } as unknown as IAgentToolExecutorService);
    loopActiveTurnId = undefined;
    loopPendingPromptIds = [];
    loopCancel = jest.fn<IAgentLoopService['cancel']>((target) => {
      if (target?.promptId !== undefined) {
        loopPendingPromptIds = loopPendingPromptIds.filter((id) => id !== target.promptId);
        return true;
      }
      if (target?.turnId === undefined) {
        loopActiveTurnId = undefined;
      }
      return true;
    });
    loopSettled = jest.fn<IAgentLoopService['settled']>(async () => {
      if (loopActiveTurnId !== undefined || loopPendingPromptIds.length > 0) {
        throw new Error('Agent loop did not settle');
      }
    });
    loopInitializeHistory = jest.fn(async () => {});
    loopReady = jest.fn(async () => {});
    loopHasPersistedState = false;
    ix.stub(IAgentLoopService, {
      _serviceBrand: undefined,
      hooks: {
        onWillBeginStep: { register: () => ({ dispose: () => {} }) },
        onDidFinishStep: { register: () => ({ dispose: () => {} }) },
      },
      registerLoopErrorHandler: () => ({ dispose: () => {} }),
      snapshot: () => ({
        state: loopActiveTurnId === undefined ? 'idle' : 'running',
        activeTurnId: loopActiveTurnId,
        activePromptId: undefined,
        queue: loopPendingPromptIds.map((promptId) => ({
          message: { role: 'user', content: [] },
          attributes: { promptId },
        })),
        notificationCount: 0,
        paused: false,
        hasPendingRequests: loopActiveTurnId !== undefined || loopPendingPromptIds.length > 0,
        turn: undefined,
        activeTraceId: undefined,
      }),
      cancel: loopCancel,
      settled: loopSettled,
      loop: { tryAcquireHold: jest.fn(() => ({ dispose: jest.fn() })) },
      tryAcquireHold: jest.fn(() => ({ dispose: jest.fn() })),
      quiesceAndClose: jest.fn(async (options?: { reason?: unknown }) => {
        for (const promptId of [...loopPendingPromptIds]) loopCancel({ promptId }, options?.reason);
        loopCancel(undefined, options?.reason);
        await loopSettled();
      }),
      data: () => ({ profileName: 'default', modelAlias: 'mock-model', thinkingLevel: 'off' }),
      baselineTools: () => [],
      history: () => [],
      initializeHistory: (messages: readonly ContextMessage[]) => loopInitializeHistory(messages),
      setProfile: async () => {},
      setModel: async () => {},
      setThinking: () => {},
      ready: loopReady,
      beforeStart: () => toDisposable(() => {}),
      get hasPersistedState() { return loopHasPersistedState; },
      close: jest.fn(async () => {}),
      resetLoop: async () => {},
    } as unknown as IAgentLoopService);
    ix.stub(ITelemetryService, {
      _serviceBrand: undefined,
      track2: () => {},
      withContext: () => ({
        _serviceBrand: undefined,
        track2: () => {},
      }) as unknown as ITelemetryService,
    } as unknown as ITelemetryService);
    ix.stub(IHostEnvironment, { _serviceBrand: undefined } as IHostEnvironment);
    ix.stub(IHostFileSystem, { _serviceBrand: undefined } as IHostFileSystem);
    ix.stub(IHostClock, { _serviceBrand: undefined } as IHostClock);
    ix.stub(IModelCatalog, { _serviceBrand: undefined } as IModelCatalog);
    ix.stub(ISessionTokenCountingService, {
      estimateText: () => 0,
      estimateMessage: () => 0,
      estimateMessages: () => 0,
      recordTruncation: () => {},
    } as unknown as ISessionTokenCountingService);
    ix.stub(IProtocolAdapterRegistry, {
      _serviceBrand: undefined,
    } as IProtocolAdapterRegistry);
    ix.stub(IBuiltinAgentProfileLoader, {
      _serviceBrand: undefined,
    } as IBuiltinAgentProfileLoader);
    ix.stub(IAgentIdentity, {
      _serviceBrand: undefined,
      resolved: async () => {},
    } as unknown as IAgentIdentity);
    ix.stub(IAgentAgentsMdReminderService, {
      _serviceBrand: undefined,
    } as IAgentAgentsMdReminderService);
    ix.stub(ISessionAgentProfileCatalog, {
      _serviceBrand: undefined,
      ready: Promise.resolve(),
      get: () => ({}),
      getDefault: () => {
        throw new Error('catalog resolution is not expected');
      },
      list: () => [],
      load: () => Promise.resolve(),
      reload: () => Promise.resolve(),
      onDidChange: Event.None,
    } as unknown as ISessionAgentProfileCatalog);
    ix.stub(ISessionSkillCatalog, {
      _serviceBrand: undefined,
      catalog: { skills: [] },
      ready: Promise.resolve(),
      onDidChange: Event.None,
      load: () => Promise.resolve(),
      reload: () => Promise.resolve(),
    } as unknown as ISessionSkillCatalog);
    ix.stub(ISessionToolPolicy, {
      _serviceBrand: undefined,
      ready: Promise.resolve(),
      onDidChange: Event.None,
      disabledTools: () => [],
      setDisabledTools: () => Promise.resolve(),
      allowedTools: () => [],
      setAllowedTools: () => Promise.resolve(),
    } as unknown as ISessionToolPolicy);
    ix.stub(ISessionToolPolicyGate, {
      _serviceBrand: undefined,
      disabledTools: [],
      onDidChange: Event.None as Event<void>,
    } satisfies ISessionToolPolicyGate);
    ix.stub(IAgentPermissionModeService, {
      _serviceBrand: undefined,
      mode: 'manual',
      applyStartupDefault: () => {},
      setMode: () => {},
      onDidChangeMode: Event.None,
    } as unknown as IAgentPermissionModeService);
    ix.stub(ISessionInstructionsProvider, {
      _serviceBrand: undefined,
      ready: Promise.resolve(),
      agentsMd: undefined,
      agentsMdWarning: undefined,
      agentsMdPaths: undefined,
      onDidChange: Event.None as ISessionInstructionsProvider['onDidChange'],
    } satisfies ISessionInstructionsProvider);
    ix.stub(IAgentAgentsMdReminderService, {
      _serviceBrand: undefined,
      seedInjected: () => {},
    });
    ix.stub(ISessionMcpHandle, {
      _serviceBrand: undefined,
      ready: Promise.resolve(),
      connectionManager: new McpConnectionManager({
        log: noopLog,
        oauthService: new McpOAuthService({ store: createMcpOAuthStore(atomicDocsStore) }),
      }),
    } satisfies ISessionMcpHandle);
    stopAllOnExit = jest.fn(async () => []);
    suppressAllTerminalNotifications = jest.fn(async () => {});
    ix.stub(IAgentTaskService, {
      _serviceBrand: undefined,
      stopAllOnExit,
      suppressAllTerminalNotifications,
    } as unknown as IAgentTaskService);
    ix.stub(IAgentFullCompactionService, {
      _serviceBrand: undefined,
      compacting: null,
    } as unknown as IAgentFullCompactionService);
    ix.fiberHost.addCollectionRecord(
      ScopeUnits(LifecycleScope.Agent),
      'test-reminder',
      new Ledger('test-reminder'),
      {
        name: 'test:agentReminderService',
        apply(fiber: Fiber): void {
          fiber.provide(IAgentReminderService, AgentReminderService);
        },
      },
    );
    ix.stub(ISessionLockService, new InMemorySessionLockService());
    ix.set(IAgentLifecycleService, new SyncDescriptor(AgentLifecycleService));
  });
  afterEach(() => {
    disposables.dispose();
    jest.restoreAllMocks();
  });

  function contributeTodoService(): void {
    ix.fiberHost.addCollectionRecord(ScopeUnits(LifecycleScope.Agent), 'test', new Ledger('test'), {
      name: 'test:agentTodoService',
      apply(fiber: Fiber): void {
        fiber.provide(IAgentTodoService, AgentTodoService);
      },
    });
  }

  function contributeCronService(): void {
    ix.fiberHost.addCollectionRecord(ScopeUnits(LifecycleScope.Agent), 'test', new Ledger('test'), {
      name: 'test:agentCronService',
      apply(fiber: Fiber): void {
        fiber.provide(IAgentCronService, AgentCronService);
      },
    });
  }

  it('create / get / list / remove', async () => {
    const svc = ix.get(IAgentLifecycleService);
    const main = await svc.create({ agentId: 'main' });
    expect(main.agentId).toBe('main');
    expect(svc.get('main')).toBe(main);
    expect(svc.handleOf('main')).toBeDefined();
    expect(loopReady).toHaveBeenCalledTimes(1);
    expect(svc.list()).toEqual([main]);
    await svc.remove(main);
    expect(svc.get('main')).toBeUndefined();
    expect(svc.handleOf('main')).toBeUndefined();
  });

  it('binds the default profile on a fresh main agent and skips binding for subagents', async () => {
    const snapshot = {
      profileName: DEFAULT_AGENT_PROFILE_NAME,
      modelAlias: 'kimi-test',
      thinkingLevel: 'off',
      systemPrompt: 'bound prompt',
    } as unknown as ProfileBindingSnapshot;
    const bindSpy = spyOn(AgentProfileService.prototype, 'bind').mockResolvedValue(snapshot);
    try {
      const svc = ix.get(IAgentLifecycleService);
      await svc.create({ agentId: 'main' });
      expect(bindSpy).toHaveBeenCalledTimes(1);
      expect(bindSpy).toHaveBeenCalledWith({ profile: DEFAULT_AGENT_PROFILE_NAME });
      expect(svc.handleOf('main')).toBeDefined();
      await svc.create({ agentId: 'sub-1' });
      expect(bindSpy).toHaveBeenCalledTimes(1);
    } finally {
      bindSpy.mockRestore();
    }
  });

  it('starts the loop at create only for persisted state, an initial profile, or initial tools', async () => {
    const svc = ix.get(IAgentLifecycleService);
    await svc.create({ agentId: 'fresh' });
    expect(loopReady).toHaveBeenCalledTimes(1);

    loopReady.mockClear();
    loopHasPersistedState = true;
    await svc.create({ agentId: 'restored' });
    expect(loopReady).toHaveBeenCalledTimes(1);

    loopReady.mockClear();
    loopHasPersistedState = false;
    await svc.create({ agentId: 'with-profile', initialProfile: { thinkingLevel: 'off', systemPrompt: '' } });
    expect(loopReady).toHaveBeenCalledTimes(1);

    loopReady.mockClear();
    await svc.create({ agentId: 'with-tools', initialTools: [] });
    expect(loopReady).toHaveBeenCalledTimes(1);
  });

  it('waits for the kosong config bridge before restoring an agent', async () => {
    let release!: () => void;
    const gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    ix.stub(IKosongConfigService, { _serviceBrand: undefined, ready: gate });

    const svc = ix.get(IAgentLifecycleService);
    const creating = svc.create({ agentId: 'main' });
    try {
      await viWaitFor(() => {
        expect(svc.handleOf('main')?.accessor.get(IEventDispatcher).restorePhase).toBe('new');
      });
      expect(loopReady).not.toHaveBeenCalled();

      release();
      const main = await creating;
      expect(main.agentId).toBe('main');
      expect(svc.handleOf('main')?.accessor.get(IEventDispatcher).restorePhase).toBe('ready');
    } finally {
      release();
      await creating.catch(() => {});
    }
  });

  it('remove flushes the agent wire journal before disposal', async () => {
    const svc = ix.get(IAgentLifecycleService);
    await svc.create({ agentId: 'main' });
    const handle = svc.handleOf('main')!;
    const dispatcher = handle.accessor.get(IEventDispatcher);
    expect((dispatcher as unknown as { wire: IWireService }).wire).toBe(
      handle.accessor.get(IWireService),
    );
    const flush = jest.spyOn(dispatcher, 'flush');
    await svc.remove(svc.get('main')!);
    expect(flush).toHaveBeenCalled();
  });

  it('remove keeps the lifecycle context active through async scope teardown', async () => {
    const svc = ix.get(IAgentLifecycleService);
    const bus = ix.get(ISessionEventBus);
    const main = await svc.create({ agentId: 'main' });
    const seen: string[] = [];
    disposables.add(bus.subscribe(CoreLoopEvent, () => seen.push('delivered')));
    const agentScope = ix.children.find((child) => child.debugLabel === 'main');
    expect(agentScope).toBeDefined();
    let releaseDrain!: () => void;
    let gateEntered!: () => void;
    const entered = new Promise<void>((resolve) => {
      gateEntered = resolve;
    });
    agentScope!.anchorKernelEntry(() => {
      gateEntered();
      return new Promise<void>((resolve) => {
        releaseDrain = () =>{  resolve(); };
      });
    }, 'test-async-disposer');
    const unhandled: unknown[] = [];
    const onUnhandled = (reason: unknown): void => {
      unhandled.push(reason);
    };
    process.on('unhandledRejection', onUnhandled);
    try {
      const removal = svc.remove(main);
      await entered;
      bus.publish(new CoreLoopEvent({ agentId: 'main', event: { type: 'turn.resumed', turnId: 1, step: 1 , trigger: 'normal', promptIds: []} }), main);
      expect(seen).toEqual(['delivered']);
      releaseDrain();
      await removal;
      expect(() =>{ 
        bus.publish(new CoreLoopEvent({ agentId: 'main', event: { type: 'turn.resumed', turnId: 2, step: 1 , trigger: 'normal', promptIds: []} }), main); },
      ).toThrow("Agent event 'core.loop.event' has no active lifecycle context");
      expect(unhandled).toEqual([]);
    } finally {
      process.off('unhandledRejection', onUnhandled);
    }
  });

  function contributeDisposeBeacon(
    dispose: (eventBus: ISessionEventBus, scope: IAgentScopeContext) => void | Promise<void>,
  ): void {
    class DisposeBeacon {
      constructor(
        @ISessionEventBus private readonly eventBus: ISessionEventBus,
        @IAgentScopeContext private readonly scope: IAgentScopeContext,
      ) {}

      dispose(): void | Promise<void> {
        return dispose(this.eventBus, this.scope);
      }
    }

    ix.fiberHost.addCollectionRecord(
      ScopeUnits(LifecycleScope.Agent),
      'test',
      new Ledger('test'),
      DisposeBeacon,
    );
  }

  function publishDisposed(eventBus: ISessionEventBus, scope: IAgentScopeContext): void {
    eventBus.publish(
      new CoreLoopEvent({ agentId: scope.agentId, event: { type: 'turn.resumed', turnId: 1, step: 1 , trigger: 'normal', promptIds: []} }),
      scope.agentContext,
    );
  }

  it('remove deactivates after scope-units contributed units are torn down', async () => {
    const svc = ix.get(IAgentLifecycleService);
    const bus = ix.get(ISessionEventBus);
    const seen: string[] = [];
    disposables.add(bus.subscribe(CoreLoopEvent, () => seen.push('delivered')));

    contributeDisposeBeacon(publishDisposed);

    const unhandled: unknown[] = [];
    const onUnhandled = (reason: unknown): void => {
      unhandled.push(reason);
    };
    process.on('unhandledRejection', onUnhandled);
    try {
      const main = await svc.create({ agentId: 'main' });
      await svc.remove(main);
      expect(seen).toEqual(['delivered']);
      expect(unhandled).toEqual([]);
    } finally {
      process.off('unhandledRejection', onUnhandled);
    }
  });

  it('create failure after scope creation keeps the context active through async teardown', async () => {
    registerAgent.mockRejectedValueOnce(new Error('boom'));
    const svc = ix.get(IAgentLifecycleService);
    const bus = ix.get(ISessionEventBus);
    const seen: string[] = [];
    disposables.add(bus.subscribe(CoreLoopEvent, () => seen.push('delivered')));

    class GatedBeacon {
      constructor(
        @ISessionEventBus private readonly eventBus: ISessionEventBus,
        @IAgentScopeContext private readonly scope: IAgentScopeContext,
        @IInstantiationService instantiation: IInstantiationService,
      ) {
        (instantiation as InstantiationService).anchorKernelEntry(
          () => new Promise<void>((resolve) => setTimeout(resolve, 20)),
          'beacon-gate',
        );
      }

      dispose(): void {
        publishDisposed(this.eventBus, this.scope);
      }
    }

    ix.fiberHost.addCollectionRecord(
      ScopeUnits(LifecycleScope.Agent),
      'test',
      new Ledger('test'),
      GatedBeacon,
    );

    const unhandled: unknown[] = [];
    const onUnhandled = (reason: unknown): void => {
      unhandled.push(reason);
    };
    process.on('unhandledRejection', onUnhandled);
    try {
      await expect(svc.create({ agentId: 'main' })).rejects.toThrow('boom');
      expect(seen).toEqual(['delivered']);
      expect(unhandled).toEqual([]);
    } finally {
      process.off('unhandledRejection', onUnhandled);
    }
  });

  it('remove awaits asynchronous contributed-unit teardown before deactivating', async () => {
    const svc = ix.get(IAgentLifecycleService);
    const bus = ix.get(ISessionEventBus);
    const seen: string[] = [];
    disposables.add(bus.subscribe(CoreLoopEvent, () => seen.push('delivered')));

    contributeDisposeBeacon(async (eventBus, scope) => {
      await new Promise((resolve) => setTimeout(resolve, 0));
      publishDisposed(eventBus, scope);
    });

    const unhandled: unknown[] = [];
    const onUnhandled = (reason: unknown): void => {
      unhandled.push(reason);
    };
    process.on('unhandledRejection', onUnhandled);
    try {
      const main = await svc.create({ agentId: 'main' });
      await svc.remove(main);
      expect(seen).toEqual(['delivered']);
      expect(unhandled).toEqual([]);
    } finally {
      process.off('unhandledRejection', onUnhandled);
    }
  });

  it('remove stops the agent background tasks before disposal', async () => {
    const svc = ix.get(IAgentLifecycleService);
    const main = await svc.create({ agentId: 'main' });

    await svc.remove(main);

    expect(stopAllOnExit).toHaveBeenCalledWith('Session closed');
    expect(loopSettled).toHaveBeenCalled();
    expect(suppressAllTerminalNotifications).toHaveBeenCalledTimes(1);
    expect(suppressAllTerminalNotifications.mock.invocationCallOrder[0]).toBeLessThan(
      loopSettled.mock.invocationCallOrder[0]!,
    );
    expect(stopAllOnExit.mock.invocationCallOrder[0]).toBeGreaterThan(
      loopSettled.mock.invocationCallOrder[0]!,
    );
  });

  it('remove finishes teardown instead of reactivating a partially torn-down scope', async () => {
    const svc = ix.get(IAgentLifecycleService);
    const main = await svc.create({ agentId: 'main' });
    const closed: string[] = [];
    disposables.add(svc.onDidClose((agent) => closed.push(agent.agentId)));
    stopAllOnExit.mockRejectedValueOnce(new Error('stop failed'));

    await expect(svc.remove(main)).rejects.toThrow('stop failed');

    expect(svc.get('main')).toBeUndefined();
    expect(svc.handleOf('main')).toBeUndefined();
    expect(closed).toEqual(['main']);

    await svc.remove(main);
    expect(stopAllOnExit).toHaveBeenCalledTimes(1);
  });

  it('remove waits for prompt intake to drain before disposing the agent scope', async () => {
    let releaseDrain!: () => void;
    let markDrainStarted!: () => void;
    const drainStarted = new Promise<void>((resolve) => {
      markDrainStarted = resolve;
    });
    loopSettled.mockImplementationOnce(() => {
      markDrainStarted();
      return new Promise<LoopRunResult | undefined>((resolve) => {
        releaseDrain = () => { resolve(undefined); };
      });
    });
    const svc = ix.get(IAgentLifecycleService);
    const main = await svc.create({ agentId: 'main' });
    const disposed: string[] = [];
    disposables.add(svc.onDidClose((agent) => disposed.push(agent.agentId)));

    const removal = svc.remove(main);
    await drainStarted;
    await Promise.resolve();

    expect(disposed).toEqual([]);

    releaseDrain();
    await removal;
    expect(disposed).toEqual(['main']);
  });

  it('remove delegates the quiesce deadline to quiesceAndClose even if the agent loop never settles', async () => {
    const svc = ix.get(IAgentLifecycleService);
    const main = await svc.create({ agentId: 'main' });
    const disposed: string[] = [];
    disposables.add(svc.onDidClose((agent) => disposed.push(agent.agentId)));
    const loop = svc.handleOf('main')!.accessor.get(IAgentLoopService);
    let releaseClose!: () => void;
    const closing = new Promise<void>((resolve) => {
      releaseClose = resolve;
    });
    const quiesceAndClose = loop.quiesceAndClose as unknown as ReturnType<typeof jest.fn>;
    quiesceAndClose.mockImplementation(() => Promise.resolve(closing));
    loopSettled.mockImplementation(() => new Promise<LoopRunResult | undefined>(() => {}));

    const removal = svc.remove(main);
    await viWaitFor(() => {
      expect(loop.quiesceAndClose).toHaveBeenCalledWith(expect.objectContaining({ timeoutMs: 3_000 }));
    });
    expect(disposed).toEqual([]);

    releaseClose();
    await removal;
    expect(disposed).toEqual(['main']);
  });

  it('remove waits for forced loop cleanup after the quiesce deadline before disposing the agent scope', async () => {
    const svc = ix.get(IAgentLifecycleService);
    const main = await svc.create({ agentId: 'main' });
    const order: string[] = [];
    disposables.add(svc.onDidClose(() => order.push('scope disposed')));
    const loop = svc.handleOf('main')!.accessor.get(IAgentLoopService);
    let finishForcedCleanup!: () => void;
    const forcedCleanup = new Promise<void>((resolve) => {
      finishForcedCleanup = resolve;
    });
    const quiesceAndClose = loop.quiesceAndClose as unknown as ReturnType<typeof jest.fn>;
    quiesceAndClose.mockImplementation(async () => {
      await forcedCleanup;
      order.push('quiesceAndClose finished');
    });
    const previousTimeout = agentLifecycleTiming.removePromptQuiesceTimeoutMs;
    agentLifecycleTiming.removePromptQuiesceTimeoutMs = 20;
    try {
      const removal = svc.remove(main);
      await new Promise((resolve) => setTimeout(resolve, 80));

      expect(order).toEqual([]);

      finishForcedCleanup();
      await removal;
      expect(order).toEqual(['quiesceAndClose finished', 'scope disposed']);
    } finally {
      agentLifecycleTiming.removePromptQuiesceTimeoutMs = previousTimeout;
    }
  });

  it('remove cancels queued turns before waiting for the active turn to settle', async () => {
    loopActiveTurnId = 1;
    loopPendingPromptIds = ['q2', 'q3'];
    const svc = ix.get(IAgentLifecycleService);
    const main = await svc.create({ agentId: 'main' });

    await svc.remove(main);

    expect(loopCancel.mock.calls.map(([target]) => target)).toEqual([
      { promptId: 'q2' },
      { promptId: 'q3' },
      undefined,
    ]);
    expect(loopSettled).toHaveBeenCalledTimes(1);
  });

  it('remove waits for an active full compaction to reject after aborting it', async () => {
    const abortController = new AbortController();
    let rejectCompaction!: (reason: unknown) => void;
    const promise = new Promise<never>((_resolve, reject) => {
      rejectCompaction = reject;
    });
    const aborted = new Promise<void>((resolve) => {
      abortController.signal.addEventListener(
        'abort',
        () => {
          resolve();
        },
        { once: true },
      );
    });
    ix.stub(IAgentFullCompactionService, {
      _serviceBrand: undefined,
      compacting: {
        abortController,
        promise,
        trigger: 'manual',
        tokenCount: 100,
        startedAt: Date.now(),
      },
    } as unknown as IAgentFullCompactionService);
    const svc = ix.get(IAgentLifecycleService);
    const main = await svc.create({ agentId: 'main' });

    let removed = false;
    const removal = svc.remove(main).then(() => {
      removed = true;
    });
    await aborted;
    await Promise.resolve();
    expect(removed).toBe(false);

    rejectCompaction(abortController.signal.reason);
    await removal;
    expect(removed).toBe(true);
  });

  it('ignites the self-wiring toolDedupe plugin so its listeners exist before the first turn', async () => {
    const svc = ix.get(IAgentLifecycleService);
    await svc.create({ agentId: 'main' });
    expect(beforeExecuteListeners).toBeGreaterThan(0);
    expect(didExecuteHookIds).toContain('hook');
  });

  it('create skips auto ids that collide with agents persisted by a previous run', async () => {
    ix.stub(ISessionMetadata, {
      _serviceBrand: undefined,
      ready: Promise.resolve(),
      onDidChangeMetadata: () => ({ dispose: () => {} }),
      read: () =>
        Promise.resolve({
          id: 'sess_test',
          createdAt: 0,
          updatedAt: 0,
          archived: false,
          agents: {
            'agent-0': { homedir: '/tmp/kimi-agentLifecycle-test/agents/agent-0', type: 'sub' },
            'agent-1': { homedir: '/tmp/kimi-agentLifecycle-test/agents/agent-1', type: 'sub' },
          },
        }),
      update: () => Promise.resolve(),
      setTitle: () => Promise.resolve(),
      setArchived: () => Promise.resolve(),
      registerAgent,
    });
    const svc = ix.get(IAgentLifecycleService);

    const first = await svc.create({});
    expect(first.agentId).toBe('agent-2');

    const second = await svc.create({});
    expect(second.agentId).toBe('agent-3');
  });

  it('seeds each agent scope with a telemetry view bound to its own agent id', async () => {
    const records: TelemetryRecord[] = [];
    ix.stub(ITelemetryService, recordingTelemetry(records));
    const svc = ix.get(IAgentLifecycleService);
    await svc.create({ agentId: 'main' });
    const sub = await svc.create({});

    svc.handleOf('main')!.accessor.get(ITelemetryService).track2('yolo_toggle', { enabled: true });
    svc.handleOf(sub.agentId)!.accessor.get(ITelemetryService).track2('yolo_toggle', { enabled: false });

    expect(records).toContainEqual({
      event: 'yolo_toggle',
      properties: { agent_id: 'main', enabled: true, mode: 'agent' },
    });
    expect(records).toContainEqual({
      event: 'yolo_toggle',
      properties: { agent_id: sub.agentId, enabled: false, mode: 'agent' },
    });
  });

  it('create assigns sequential ids when unspecified', async () => {
    const svc = ix.get(IAgentLifecycleService);
    const a = await svc.create({});
    const b = await svc.create({});
    expect(a.agentId).not.toBe(b.agentId);
  });

  it('persists complete agent metadata when creating a child', async () => {
    const svc = ix.get(IAgentLifecycleService);

    const child = await svc.create({
      agentId: 'child',
      forkedFrom: 'main',
      labels: { swarmItem: 'swarm-item-1' },
    });

    expect(child.agentId).toBe('child');
    expect(registerAgent).toHaveBeenCalledWith('child', {
      homedir: '/tmp/kimi-agentLifecycle-home/sessions/ws_test/sess_test/agents/child',
      type: 'sub',
      parentAgentId: 'main',
      forkedFrom: 'main',
      labels: { swarmItem: 'swarm-item-1' },
    });
  });

  it('seals a fresh wire log with the metadata envelope as the first record', async () => {
    const log = recordingAppendLog();
    ix.stub(IAppendLogStore, log.store);
    const svc = ix.get(IAgentLifecycleService);

    await svc.create({ agentId: 'main' });

    expect(log.appended[0]).toMatchObject({
      type: 'metadata',
      protocol_version: createWireMetadataRecord().protocol_version,
    });
  });

  it('does not re-seal a wire log that already has records', async () => {
    const existing: WireRecord = {
      type: 'turn.prompt',
      input: [{ type: 'text', text: 'existing' }],
      origin: { kind: 'user' },
    };
    const log = recordingAppendLog([existing]);
    ix.stub(IAppendLogStore, log.store);
    const svc = ix.get(IAgentLifecycleService);

    await svc.create({ agentId: 'main' });

    expect(log.appended.some((record) => record.type === 'metadata')).toBe(false);
  });

  it('leaves permission mode at the default when permissionMode is omitted', async () => {
    const svc = ix.get(IAgentLifecycleService);

    await svc.create({ agentId: 'child' });
    expect(svc.handleOf('child')!.accessor.get(IAgentPermissionModeService).mode).toBe('manual');
  });

  it('applies the configured permission mode when the Agent has no persisted mode', async () => {
    ix.stub(IConfigService, {
      ready: Promise.resolve(),
      assertValid: () => {},
      get: ((section: unknown) =>
        section === DEFAULT_PERMISSION_MODE_SECTION ? 'auto' : undefined) as IConfigService['get'],
      onDidSectionChange: (() => ({ dispose: () => {} })) as IConfigService['onDidSectionChange'],
    } as unknown as IConfigService);

    const svc = ix.get(IAgentLifecycleService);
    await svc.create({ agentId: 'main' });

    expect(svc.handleOf('main')!.accessor.get(IAgentStateService).get(permissionModeKey)).toBe('auto');
  });

  it('seeds [permission] config rules into the agent rules service', async () => {
    ix.stub(IConfigService, {
      ready: Promise.resolve(),
      assertValid: () => {},
      get: ((section: string) =>
        section === PERMISSION_SECTION
          ? { rules: [{ decision: 'deny', scope: 'user', pattern: 'Bash(rm *)' }] }
          : undefined) as IConfigService['get'],
      onDidSectionChange: (() => ({ dispose: () => {} })) as IConfigService['onDidSectionChange'],
    } as unknown as IConfigService);

    const svc = ix.get(IAgentLifecycleService);
    await svc.create({ agentId: 'main' });

    expect(svc.handleOf('main')!.accessor.get(IAgentPermissionRulesService).rules).toEqual([
      { decision: 'deny', scope: 'user', pattern: 'Bash(rm *)' },
    ]);
  });

  it('keeps the restored permission mode instead of overwriting it with the default', async () => {
    ix.stub(IAppendLogStore, recordingAppendLog([
      createWireMetadataRecord(1),
      { type: 'permission.set_mode', mode: 'manual', time: 2 },
    ]).store);
    ix.stub(IConfigService, {
      ready: Promise.resolve(),
      assertValid: () => {},
      get: ((section: unknown) =>
        section === DEFAULT_PERMISSION_MODE_SECTION ? 'auto' : undefined) as IConfigService['get'],
      onDidSectionChange: (() => ({ dispose: () => {} })) as IConfigService['onDidSectionChange'],
    } as unknown as IConfigService);

    const svc = ix.get(IAgentLifecycleService);
    await svc.create({ agentId: 'main' });

    expect(svc.handleOf('main')!.accessor.get(IAgentPermissionModeService).mode).toBe('manual');
  });

  it('restores the environment binding without persisting a generation', async () => {
    ix.stub(IAppendLogStore, recordingAppendLog([
      createWireMetadataRecord(1),
      { type: 'environment.set_binding', workspaceId: 'ws_test', environmentId: 'remote', time: 2 },
    ]).store);

    const svc = ix.get(IAgentLifecycleService);
    await svc.create({ agentId: 'main' });
    const agent = svc.handleOf('main')!;

    expect(agent.accessor.get(IAgentEnvironmentBindingService).current).toEqual({
      environmentId: 'remote',
    });
    expect(agent.accessor.get(IAgentEnvironmentService).inspect().identity.generation).toBe('remote-one');
  });

  function stubRemoteResolver(options: { remoteStatus?: 'ready' | 'disconnected' } = {}) {
    const connectCalls: string[] = [];
    const localEnvironment = new FakeEnvironment(
      { environmentId: 'local', generation: 'local-one' },
      { status: 'ready', capabilities: ['fs', 'process'] },
    );
    const remoteEnvironment = new FakeEnvironment(
      { environmentId: 'remote', generation: 'remote-one' },
      { status: options.remoteStatus ?? 'disconnected', capabilities: ['fs', 'process'] },
    );
    Object.assign(remoteEnvironment, {
      connect: async () => {
        connectCalls.push('remote');
        remoteEnvironment.setStatus('ready');
      },
    });
    const environmentFor = (binding: EnvironmentBinding): FakeEnvironment => {
      if (binding.environmentId === 'local') return localEnvironment;
      if (binding.environmentId === 'remote') return remoteEnvironment;
      throw new EnvironmentError('environment.not_found', `environment ${binding.environmentId} does not exist in workspace ws_test`);
    };
    ix.stub(IEnvironmentService, {
      onDidChange: () => ({ dispose: () => {} }),
      _serviceBrand: undefined,
      inspect: (binding: EnvironmentBinding) => environmentFor(binding),
      acquire: (binding: EnvironmentBinding) => ({
        environment: environmentFor(binding),
        track: (resource: unknown) => resource,
        dispose: () => {},
      }),
    } as unknown as EnvironmentResolver);
    return { connectCalls, remoteEnvironment };
  }

  function expectCurrentBinding(agentId: string, expected: EnvironmentBinding): void {
    const svc = ix.get(IAgentLifecycleService);
    expect(svc.handleOf(agentId)!.accessor.get(IAgentEnvironmentBindingService).current).toEqual(expected);
  }

  it('persists a create-seeded remote binding at create time', async () => {
    const log = recordingAppendLog();
    ix.stub(IAppendLogStore, log.store);
    stubRemoteResolver({ remoteStatus: 'ready' });

    const svc = ix.get(IAgentLifecycleService);
    await svc.create({ agentId: 'agent-1', environmentId: 'remote', environmentCwd: '/remote/work' });

    expect(log.appended.filter((record) => record.type === 'environment.set_binding')).toEqual([
      expect.objectContaining({
        agentId: 'agent-1',
        environmentId: 'remote',
        cwd: '/remote/work',
      }),
    ]);
    expectCurrentBinding('agent-1', { environmentId: 'remote', cwd: '/remote/work' });
  });

  it('inherits the session workdir when create omits the environment', async () => {
    const log = recordingAppendLog();
    ix.stub(IAppendLogStore, log.store);
    stubRemoteResolver({ remoteStatus: 'ready' });
    ix.stub(ISessionWorkdir, {
      _serviceBrand: undefined,
      environmentId: 'remote',
      cwd: '/remote/work',
      fs: undefined,
    } as unknown as ISessionWorkdir);

    const svc = ix.get(IAgentLifecycleService);
    await svc.create({ agentId: 'agent-1' });

    expect(log.appended.filter((record) => record.type === 'environment.set_binding')).toEqual([
      expect.objectContaining({
        agentId: 'agent-1',
        environmentId: 'remote',
        cwd: '/remote/work',
      }),
    ]);
    expectCurrentBinding('agent-1', { environmentId: 'remote', cwd: '/remote/work' });
  });

  it('keeps an explicit local binding when the session workdir is remote', async () => {
    const log = recordingAppendLog();
    ix.stub(IAppendLogStore, log.store);
    stubRemoteResolver({ remoteStatus: 'ready' });
    ix.stub(ISessionWorkdir, {
      _serviceBrand: undefined,
      environmentId: 'remote',
      cwd: '/remote/work',
      fs: undefined,
    } as unknown as ISessionWorkdir);

    const svc = ix.get(IAgentLifecycleService);
    await svc.create({ agentId: 'agent-1', environmentId: 'local' });

    expect(log.appended.filter((record) => record.type === 'environment.set_binding')).toEqual([
      expect.objectContaining({ agentId: 'agent-1', environmentId: 'local' }),
    ]);
    expect(log.appended.some((record) => record['cwd'] === '/remote/work')).toBe(false);
    expectCurrentBinding('agent-1', { environmentId: 'local' });
  });

  it('keeps a restored gone environment declaration bound and fails explicitly at use', async () => {
    ix.stub(IAppendLogStore, recordingAppendLog([
      createWireMetadataRecord(1),
      { type: 'environment.set_binding', agentId: 'agent-1', workspaceId: 'ws_test', environmentId: 'ghost', cwd: '/ghost/work', time: 2 },
    ]).store);
    stubRemoteResolver();

    const svc = ix.get(IAgentLifecycleService);
    await svc.create({ agentId: 'agent-1' });
    const agent = svc.handleOf('agent-1')!;

    expectCurrentBinding('agent-1', { environmentId: 'ghost', cwd: '/ghost/work' });
    expect(() => agent.accessor.get(IAgentEnvironmentService).acquire()).toThrowError(
      expect.objectContaining({ code: 'environment.not_found' }),
    );
  });

  it('attaches durable environments before restore and replays their records', async () => {
    ix.stub(IAppendLogStore, recordingAppendLog([
      createWireMetadataRecord(1),
      {
        type: 'tools.update_store',
        key: 'todo',
        value: [{ title: 'bridged', status: 'pending' }],
        time: 2,
      },
      {
        type: 'cron.add',
        task: { id: 'cron-1', cron: '0 9 * * *', prompt: 'ping', createdAt: 1, recurring: true },
        time: 4,
      },
    ]).store);
    ix.stub(IConfigService, {
      ready: Promise.resolve(),
      assertValid: () => {},
      get: ((section: unknown) =>
        section === CRON_SECTION ? { disabled: true } : undefined) as IConfigService['get'],
      onDidSectionChange: (() => ({ dispose: () => {} })) as IConfigService['onDidSectionChange'],
    } as unknown as IConfigService);
    ix.stub(IAgentToolRegistryService, {
      _serviceBrand: undefined,
      register: () => ({ dispose: () => {} }),
    } as unknown as IAgentToolRegistryService);
    ix.stub(ICronCreateTool, { _serviceBrand: undefined });
    ix.stub(ICronListTool, { _serviceBrand: undefined });
    ix.stub(ICronDeleteTool, { _serviceBrand: undefined });
    contributeTodoService();
    contributeCronService();

    const svc = ix.get(IAgentLifecycleService);
    const main = await svc.create({ agentId: 'main' });

    expect(svc.handleOf('main')!.accessor.get(IAgentTodoService).get()).toEqual([
      { id: 'T1', parentId: null, kind: 'task', title: 'bridged', status: 'pending' },
    ]);
    expect(svc.handleOf('main')!.accessor.get(IAgentCronService).list()).toEqual([
      { id: 'cron-1', cron: '0 9 * * *', prompt: 'ping', recurring: true, createdAt: 1, lastFiredAt: undefined },
    ]);
  });

  it('waits for Cron restore readiness before create returns', async () => {
    let releaseConfig!: () => void;
    const configReady = new Promise<void>((resolve) => { releaseConfig = resolve; });
    ix.stub(IConfigService, {
      ready: configReady,
      assertValid: () => {},
      get: ((section: unknown) => section === CRON_SECTION
        ? { debug: false, noJitter: true, noStale: false, disabled: false, manualTick: true }
        : undefined) as IConfigService['get'],
      onDidSectionChange: (() => ({ dispose: () => {} })) as IConfigService['onDidSectionChange'],
    } as unknown as IConfigService);
    contributeCronService();
    const svc = ix.get(IAgentLifecycleService);
    let created = false;

    const creation = svc.create({ agentId: 'main' }).then((agent) => {
      created = true;
      return agent;
    });
    await viWaitFor(() => { expect(registerAgent).toHaveBeenCalledTimes(1); });

    expect(created).toBe(false);

    releaseConfig();
    await creation;

    expect(created).toBe(true);
    expect(svc.handleOf('main')!.accessor.get(IAgentCronService).isDisabled()).toBe(false);
  });

  it('wires MCP OAuth credentials through the session atomic document store', async () => {
    const svc = ix.get(IAgentLifecycleService);
    await svc.create({ agentId: 'main' });

    const mcp = svc.handleOf('main')!.accessor.get(IAgentMcpService);
    const oauth = mcp.oauthService;
    if (oauth === undefined) throw new Error('Expected session MCP manager to provide OAuth');
    const provider = oauth.getProvider('linear', 'https://linear.example.com/mcp');
    await provider.ready;

    await provider.saveTokens({
      access_token: 'session-token',
      token_type: 'Bearer',
    } satisfies OAuthTokens);

    const tokenKeys = [...atomicDocs.keys()].filter(
      (key) => key.startsWith('credentials/mcp/') && key.endsWith('-tokens.json'),
    );
    expect(tokenKeys).toEqual([expect.stringMatching(/^credentials\/mcp\/linear-[a-f0-9]{24}-tokens\.json$/)]);

    await expect(provider.tokens()).resolves.toMatchObject({
      access_token: 'session-token',
      token_type: 'Bearer',
    });
  });

  it('returns an agent without waiting for the MCP handle readiness', async () => {
    let releaseReady!: () => void;
    const ready = new Promise<void>((resolve) => {
      releaseReady = resolve;
    });
    ix.stub(ISessionMcpHandle, {
      _serviceBrand: undefined,
      ready,
      connectionManager: new McpConnectionManager({ log: noopLog }),
    } satisfies ISessionMcpHandle);

    const svc = ix.get(IAgentLifecycleService);
    const handle = await svc.create({ agentId: 'main' });
    expect(handle.agentId).toBe('main');

    releaseReady();
  });

  it('exposes the in-flight handle and joins it after bootstrap', async () => {
    let releaseRegister!: () => void;
    let registerStarted!: () => void;
    const registerCalled = new Promise<void>((resolve) => {
      registerStarted = resolve;
    });
    registerAgent.mockImplementationOnce(() => {
      registerStarted();
      return new Promise<void>((resolve) => {
        releaseRegister = resolve;
      });
    });
    const svc = ix.get(IAgentLifecycleService);
    const create = svc.create({ agentId: 'main' });

    const joined = svc.create({ agentId: 'main' });
    await registerCalled;
    const early = svc.handleOf('main');
    expect(early).toBeDefined();
    releaseRegister();
    const handle = await joined;
    const created = await create;
    expect(handle).toBe(created);
    expect(svc.handleOf('main')).toBe(early);
  });

  it('ensureMainAgent returns one handle when calls start concurrently', async () => {
    const session: ISessionScopeHandle = {
      id: 'sess_test',
      kind: LifecycleScope.Session,
      accessor: ix,
      dispose: () => {},
    };

    const [first, second] = await Promise.all([
      ensureMainAgent(session),
      ensureMainAgent(session),
    ]);

    expect(first).toBe(second);
    expect(registerAgent).toHaveBeenCalledTimes(1);
    expect(ix.get(IAgentLifecycleService).list()).toEqual([first]);
  });

  function sessionHandle(): ISessionScopeHandle {
    return { id: 'sess_test', kind: LifecycleScope.Session, accessor: ix, dispose: () => {} };
  }

  function stubPersistedAgents(
    agents: Record<string, AgentMeta>,
  ): ReturnType<typeof jest.fn<ISessionMetadata['registerAgent']>> {
    const tracked = jest.fn<ISessionMetadata['registerAgent']>(async (agentId, meta) => {
      agents[agentId] = meta;
    });
    ix.stub(ISessionMetadata, {
      _serviceBrand: undefined,
      ready: Promise.resolve(),
      onDidChangeMetadata: () => ({ dispose: () => {} }),
      read: () =>
        Promise.resolve({ id: 'sess_test', createdAt: 0, updatedAt: 0, archived: false, agents }),
      update: () => Promise.resolve(),
      setTitle: () => Promise.resolve(),
      setArchived: () => Promise.resolve(),
      registerAgent: tracked,
    });
    return tracked;
  }

  it('getOrRestoreAgent returns the live handle when the agent already exists', async () => {
    const svc = ix.get(IAgentLifecycleService);
    await svc.create({ agentId: 'main' });

    const handle = await getOrRestoreAgent(sessionHandle(), 'main');

    expect(handle).toBe(svc.handleOf('main'));
  });

  it('getOrRestoreAgent returns undefined for an agent missing from session metadata', async () => {
    const svc = ix.get(IAgentLifecycleService);

    await expect(getOrRestoreAgent(sessionHandle(), 'agent-7')).resolves.toBeUndefined();
    expect(svc.get('agent-7')).toBeUndefined();
  });

  it('getOrRestoreAgent rebuilds a registered agent with its persisted identity', async () => {
    const agents: Record<string, AgentMeta> = {
      'agent-3': {
        homedir: '/tmp/kimi-agentLifecycle-home/agents/agent-3',
        type: 'sub',
        parentAgentId: 'main',
        forkedFrom: 'main',
        labels: { parentAgentId: 'main', btw: 'true' },
      },
    };
    const tracked = stubPersistedAgents(agents);
    const svc = ix.get(IAgentLifecycleService);

    const handle = await getOrRestoreAgent(sessionHandle(), 'agent-3');

    expect(handle).toBeDefined();
    expect(handle).toBe(svc.handleOf('agent-3'));
    expect(svc.handleOf('agent-3')!.accessor.get(IAgentScopeContext).forkedFrom).toBe('main');
    expect(tracked).toHaveBeenCalledWith(
      'agent-3',
      expect.objectContaining({
        forkedFrom: 'main',
        labels: { parentAgentId: 'main', btw: 'true' },
      }),
    );
  });

  it('getOrRestoreAgent returns one handle when rebuild calls start concurrently', async () => {
    const agents: Record<string, AgentMeta> = {
      'agent-4': { type: 'sub', parentAgentId: 'main', forkedFrom: 'main' },
    };
    const tracked = stubPersistedAgents(agents);
    const session = sessionHandle();

    const [first, second] = await Promise.all([
      getOrRestoreAgent(session, 'agent-4'),
      getOrRestoreAgent(session, 'agent-4'),
    ]);

    expect(first).toBeDefined();
    expect(first).toBe(second);
    expect(tracked).toHaveBeenCalledTimes(1);
  });

  it('getOrRestoreAgent restores the rebuilt agent context from the wire journal', async () => {
    const agents: Record<string, AgentMeta> = {};
    stubPersistedAgents(agents);
    const svc = ix.get(IAgentLifecycleService);
    await svc.create({ agentId: 'main' });
    const child = await svc.fork(agentContextOf(svc.handleOf('main')!), { agentId: 'agent-btw' });
    svc.handleOf(child.agentId)!.accessor.get(IAgentContextMemoryService).append({
      role: 'user',
      content: [{ type: 'text', text: 'persisted side question' }],
      toolCalls: [],
    });
    await svc.remove(svc.get(child.agentId)!);
    expect(svc.handleOf(child.agentId)).toBeUndefined();

    const rebuilt = await getOrRestoreAgent(sessionHandle(), child.agentId);

    expect(rebuilt).toBeDefined();
    const restored = rebuilt!.accessor.get(IAgentContextMemoryService).get();
    expect(
      restored.some(
        (m) =>
          m.role === 'user' &&
          m.content.some((p) => p.type === 'text' && p.text === 'persisted side question'),
      ),
    ).toBe(true);
  });

  it('rebuilds a btw agent with its reminder context and read-only veto', async () => {
    const agents: Record<string, AgentMeta> = {};
    stubPersistedAgents(agents);
    ix.stub(IAgentToolApprovalService, {
      _serviceBrand: undefined,
      formatDenyMessage: (message: string) => message,
    } as unknown as IAgentToolApprovalService);
    ix.set(ISessionBtwService, new SyncDescriptor(SessionBtwService));
    const svc = ix.get(IAgentLifecycleService);
    await svc.create({ agentId: 'main' });
    const beforePlain = beforeExecuteListeners;
    await svc.create({ agentId: 'plain' });
    const baseline = beforeExecuteListeners - beforePlain;

    const childId = await ix.get(ISessionBtwService).start();
    expect(agents[childId]?.labels?.['btw']).toBe('true');
    await svc.remove(svc.get(childId)!);

    const beforeRebuild = beforeExecuteListeners;
    const rebuilt = await getOrRestoreAgent(sessionHandle(), childId);

    expect(rebuilt).toBeDefined();
    expect(beforeExecuteListeners - beforeRebuild).toBe(baseline + 1);
    const restored = rebuilt!.accessor.get(IAgentContextMemoryService).get();
    expect(
      restored.some((m) =>
        m.content.some((p) => p.type === 'text' && p.text.includes(SIDE_QUESTION_SYSTEM_REMINDER)),
      ),
    ).toBe(true);
  });

  it('drops the handle when creation bootstrap fails so the next create starts clean', async () => {
    registerAgent.mockRejectedValueOnce(new Error('bootstrap boom'));
    const svc = ix.get(IAgentLifecycleService);

    await expect(svc.create({ agentId: 'main' })).rejects.toThrow('bootstrap boom');
    expect(svc.get('main')).toBeUndefined();
    expect(svc.handleOf('main')).toBeUndefined();

    const main = await svc.create({ agentId: 'main' });
    expect(main.agentId).toBe('main');
  });

  it('fork throws when the source agent does not exist', async () => {
    const svc = ix.get(IAgentLifecycleService);
    await expect(svc.fork(stubAgentContext('missing'))).rejects.toThrow(
      'Source agent "missing" does not exist',
    );
  });

  it('fork copies the bound profile snapshot without catalog resolution', async () => {
    const svc = ix.get(IAgentLifecycleService);
    const source = await svc.create({ agentId: 'main' });
    svc.handleOf('main')!.accessor.get(IAgentProfileService).applyBindingSnapshot({
      profileName: 'deleted-profile',
      thinkingLevel: 'high',
      systemPrompt: 'original prompt',
      activeToolNames: ['Read'],
      disallowedTools: ['Bash'],
      subagents: ['explore'],
    });

    const child = await svc.fork(source, { agentId: 'forked' });

    expect(svc.handleOf(child.agentId)!.accessor.get(IAgentProfileService).data()).toMatchObject({
      profileName: 'deleted-profile',
      thinkingLevel: 'high',
      systemPrompt: 'original prompt',
      activeToolNames: ['Read'],
      disallowedTools: ['Bash'],
      subagents: ['explore'],
    });
  });

  it('fork snapshots the source environment and remains independent', async () => {
    const svc = ix.get(IAgentLifecycleService);
    const source = await svc.create({ agentId: 'main' });
    const sourceEnvironment = svc.handleOf('main')!.accessor.get(IAgentEnvironmentBindingService);
    sourceEnvironment.bind('remote');

    const child = await svc.fork(source, { agentId: 'forked-environment' });
    const childEnvironment = svc.handleOf(child.agentId)!.accessor.get(IAgentEnvironmentBindingService);
    expect(childEnvironment.current.environmentId).toBe('remote');

    sourceEnvironment.bind('local');
    expect(childEnvironment.current.environmentId).toBe('remote');
    childEnvironment.bind('local');
    expect(sourceEnvironment.current.environmentId).toBe('local');
  });

  it('fork seeds the child context, closing the trailing open tool exchange', async () => {
    const svc = ix.get(IAgentLifecycleService);
    const source = await svc.create({ agentId: 'main' });
    const sourceHandle = svc.handleOf('main')!;
    const agentCall: ToolCall = {
      type: 'function',
      id: 'call_agent',
      name: 'Agent',
      arguments: '{}',
    };
    const history: ContextMessage[] = [
      { role: 'user', content: [{ type: 'text', text: 'analyze this repo' }], toolCalls: [] },
      { role: 'assistant', content: [], toolCalls: [agentCall], partial: true },
    ];
    sourceHandle.accessor.get(IAgentContextMemoryService).append(...history);

    const child = await svc.fork(agentContextOf(sourceHandle), { agentId: 'forked' });

    const seeded = loopInitializeHistory.mock.calls[0]?.[0] as readonly ContextMessage[];
    expect(seeded).toHaveLength(3);
    expect(seeded[0]).toMatchObject({ role: 'user' });
    expect(seeded[1]).toMatchObject({ role: 'assistant' });
    expect(seeded[1]?.partial).toBeUndefined();
    expect(seeded[2]).toMatchObject({
      role: 'tool',
      toolCallId: 'call_agent',
      content: [{ type: 'text', text: INHERITED_IN_FLIGHT_TOOL_OUTPUT }],
    });
    expect(svc.handleOf(child.agentId)).toBeDefined();
  });

  it('fork leaves the child context empty when the source history is empty', async () => {
    const svc = ix.get(IAgentLifecycleService);
    const source = await svc.create({ agentId: 'main' });

    const child = await svc.fork(agentContextOf(svc.handleOf(source.agentId)!), { agentId: 'forked' });

    expect(loopInitializeHistory).not.toHaveBeenCalled();
    expect(
      svc.handleOf(child.agentId)!.accessor.get(IAgentContextMemoryService).get(),
    ).toEqual([]);
  });

  it('fork copies toolSelect initial and runtime changes when inheriting the parent profile', async () => {
    const svc = ix.get(IAgentLifecycleService);
    const sub = svc.onDidCreateScope(({ handle }) => {
      ensureToolSelectKey(handle);
    });
    try {
      const source = await svc.create({ agentId: 'main' });
      const sourceHandle = svc.handleOf('main')!;
      const initialTool: ToolSelectTool = {
        name: 'Read',
        description: 'Read a file',
        parameters: { type: 'object', properties: {} },
        source: 'builtin',
        disclosure: 'inline',
        origin: 'initial',
      };
      const runtimeTool: ToolSelectTool = {
        name: 'mcp__srv__late',
        description: 'Late MCP tool',
        parameters: { type: 'object', properties: {} },
        source: 'mcp',
        disclosure: 'deferred',
        origin: 'runtime',
      };
      const dispatcher = sourceHandle.accessor.get(IEventDispatcher);
      await dispatcher.dispatch(new ToolSelectInitialized({ agentId: 'main', tools: [initialTool] }));
      await dispatcher.dispatch(
        new ToolSelectToolsChanged({ agentId: 'main', added: [runtimeTool], removed: [] }),
      );

      const child = await svc.fork(source, { agentId: 'forked-tool-select' });
      const childToolSelect = svc
        .handleOf(child.agentId)!
        .accessor.get(IAgentStateService)
        .get(toolSelectKey);

      expect(childToolSelect.initial).toEqual([initialTool]);
      expect(childToolSelect.changes).toEqual([{ added: [runtimeTool], removed: [] }]);
      expect(childToolSelect.current.map((tool) => tool.name)).toEqual(['mcp__srv__late', 'Read']);
    } finally {
      sub.dispose();
    }
  });

  it('fork passes labels through to the registered agent metadata', async () => {
    const svc = ix.get(IAgentLifecycleService);
    const source = await svc.create({ agentId: 'main' });

    await svc.fork(agentContextOf(svc.handleOf(source.agentId)!), {
      agentId: 'forked',
      labels: { parentAgentId: 'main' },
    });

    expect(registerAgent).toHaveBeenCalledWith(
      'forked',
      expect.objectContaining({ forkedFrom: 'main', labels: { parentAgentId: 'main' } }),
    );
  });

  it('records the bound profile in the subagent metadata at registration', async () => {
    const svc = ix.get(IAgentLifecycleService);

    await svc
      .create({
        agentId: 'child',
        binding: { profile: 'coder', model: 'kimi-test' },
        labels: { parentAgentId: 'main' },
      })
      .catch(() => {});

    expect(registerAgent).toHaveBeenCalledWith(
      'child',
      expect.objectContaining({
        type: 'sub',
        labels: { parentAgentId: 'main', profileName: 'coder' },
      }),
    );
  });

  it('fork records the inherited profile in the subagent metadata', async () => {
    const svc = ix.get(IAgentLifecycleService);
    const source = await svc.create({ agentId: 'main' });
    svc.handleOf('main')!.accessor.get(IAgentProfileService).applyBindingSnapshot({
      profileName: 'coder',
      thinkingLevel: 'off',
      systemPrompt: 'coder prompt',
      activeToolNames: ['Read'],
      disallowedTools: [],
      subagents: undefined,
    });

    await svc.fork(agentContextOf(svc.handleOf(source.agentId)!), {
      agentId: 'forked',
      labels: { parentAgentId: 'main' },
    });

    expect(registerAgent).toHaveBeenCalledWith(
      'forked',
      expect.objectContaining({
        forkedFrom: 'main',
        labels: { parentAgentId: 'main', profileName: 'coder' },
      }),
    );
    expect(registerAgent).toHaveBeenCalledWith(
      'main',
      expect.objectContaining({ type: 'main', labels: undefined }),
    );
  });

  it('run throws when the agent does not exist', () => {
    ix.set(ISessionSubagentService, new SyncDescriptor(SessionSubagentService));
    const svc = ix.get(ISessionSubagentService);
    expect(() =>
      svc.run(
        stubAgentContext('missing'),
        { kind: 'prompt', prompt: 'hi' },
        { signal: new AbortController().signal },
      ),
    ).toThrow('Agent "missing" does not exist');
  });

  it('fires onDidCreate on create and onDidClose on remove', async () => {
    const svc = ix.get(IAgentLifecycleService);
    const created: string[] = [];
    const closed: string[] = [];
    disposables.add(svc.onDidCreate((agent) => created.push(agent.agentId)));
    disposables.add(svc.onDidClose((agent) => closed.push(agent.agentId)));

    const a = await svc.create({});
    expect(created).toEqual([a.agentId]);

    await svc.remove(a);
    expect(closed).toEqual([a.agentId]);
  });

  it('registers agent metadata before firing onDidCreate', async () => {
    const svc = ix.get(IAgentLifecycleService);
    const order: string[] = [];
    registerAgent.mockImplementation(async () => { order.push('register'); });
    disposables.add(svc.onDidCreate(() => { order.push('create'); }));
    disposables.add(svc.onDidCreateScope(() => { order.push('createScope'); }));

    await svc.create({ agentId: 'main' });
    expect(order).toEqual(['register', 'create', 'createScope']);
  });

  it('assigns a new lifecycle generation when recreating the same agent id', async () => {
    const svc = ix.get(IAgentLifecycleService);
    const first = await svc.create({ agentId: 'main' });
    expect(svc.get('main')).toBe(first);

    await svc.remove(first);
    expect(svc.get('main')).toBeUndefined();
    const second = await svc.create({ agentId: 'main' });

    expect(second.agentId).toBe(first.agentId);
    expect(second.generation).toBeGreaterThan(first.generation);
    expect(second).not.toBe(first);
    expect(svc.get('main')).toBe(second);
  });

  it('rejects a stale context after the same agent id is recreated', async () => {
    contributeTodoService();
    const svc = ix.get(IAgentLifecycleService);
    const first = await svc.create({ agentId: 'agent-1' });
    const firstHandle = svc.handleOf('agent-1')!;
    await svc.remove(first);
    const second = await svc.create({ agentId: 'agent-1' });

    expect(svc.get('agent-1')).toBe(second);
    expect(() => firstHandle.accessor.get(IAgentTodoService)).toThrow('has been disposed');
    expect(svc.handleOf('agent-1')!.accessor.get(IAgentTodoService).get()).toEqual([]);
  });

  it('disposes the agent scope on remove', async () => {
    const order: string[] = [];
    contributeTodoService();
    const svc = ix.get(IAgentLifecycleService);
    const willClose: string[] = [];
    disposables.add(svc.onWillClose((agent) => willClose.push(agent.agentId)));
    const main = await svc.create({ agentId: 'main' });
    const handle = svc.handleOf('main')!;
    const originalDispose = handle.dispose.bind(handle);
    handle.dispose = () => {
      order.push('scope-disposed');
      return originalDispose();
    };
    handle.accessor.get(IAgentTodoService).get();

    await svc.remove(main);

    expect(willClose).toEqual(['main']);
    expect(order).toEqual(['scope-disposed']);
    expect(svc.handleOf('main')).toBeUndefined();
  });

  it('accepts a durable participant attached after restore completed', async () => {
    const svc = ix.get(IAgentLifecycleService);
    await svc.create({ agentId: 'main' });
    const dispatcher = svc.handleOf('main')!.accessor.get(IEventDispatcher);

    const attachment = dispatcher.attach({
      id: 'late-environment',
      events: [],
      undoable: false,
      transition: () => {},
      getState: () => ({}),
      commit: () => {},
    });
    expect(attachment).toBeDefined();
    attachment.dispose();
  });

  it('de-dupes concurrent create calls for the same agent id', async () => {
    let resolveRegistration!: () => void;
    const registration = new Promise<void>((resolve) => {
      resolveRegistration = resolve;
    });
    registerAgent.mockReturnValue(registration);
    const svc = ix.get(IAgentLifecycleService);

    const first = svc.create({ agentId: 'main' });
    const second = svc.create({ agentId: 'main' });

    resolveRegistration();
    const [a, b] = await Promise.all([first, second]);
    expect(a).toBe(b);
    expect(registerAgent).toHaveBeenCalledTimes(1);
  });

  it('create returns the existing agent on a sequential duplicate id', async () => {
    const svc = ix.get(IAgentLifecycleService);

    const first = await svc.create({ agentId: 'main' });
    const second = await svc.create({ agentId: 'main' });

    expect(second).toBe(first);
    expect(registerAgent).toHaveBeenCalledTimes(1);
  });

  it('cancelInteractionsForTurn and detachInteractionAgent stay within their session', () => {
    const own = interactions.enqueue({
      kind: 'approval',
      payload: {},
      tags: { agentId: 'main', sessionId: 'sess_test', turnId: 1 },
    });
    const other = interactions.enqueue({
      kind: 'approval',
      payload: {},
      tags: { agentId: 'main', sessionId: 'sess_other', turnId: 1 },
    });

    cancelInteractionsForTurn('main', 'sess_test', 1);
    expect(interactions.findOne({ id: own.id })).toMatchObject({
      resolved: true,
      response: { cancelled: true, reason: 'turn_ended' },
    });
    expect(interactions.findOne({ id: other.id, resolved: false })).toBeDefined();

    detachInteractionAgent('main', 'sess_test');
    expect(interactions.findOne({ id: other.id, resolved: false })).toBeDefined();

    interactions.respond(other.id, { decision: 'approved' });
    interactions.purgeSession('sess_test');
    interactions.purgeSession('sess_other');
  });
});
