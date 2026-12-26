import { isAbsolute, join, resolve } from 'node:path';

import type { TurnOutcome } from '@moonshot-ai/core/loop/contract/outcome';

import { ref, type LiveRef } from '#/_base/di/instantiation';
import { onUnexpectedError } from '#/_base/errors/unexpectedError';
import { Disposable, toDisposable } from '#/_base/di/lifecycle';
import { ScopeActivation, registerScopedService, type ISessionScopeHandle } from '#/_base/di/scope';
import { ILogService } from '#/_base/log/log';
import { userCancellationReason } from '#/_base/utils/abort';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import { IAgentLoopService, type LoopNotifyHandle } from '#/agent/loop/loop';
import { lastUserMessage, onCoreTurnLifecycle } from '#/agent/loop/coreLoopEvent';
import { IAgentModeMutexService } from '#/agent/modeMutex/modeMutex';
import { IAgentProfileService } from '#/agent/profile/profile';
import { WarningIssued } from '#/agent/profile/profileOps';
import { PromptSubmitted } from '#/agent/prompt/promptEvents';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { IAgentStateService } from '#/agent/state/agentState';
import { IAgentTaskService } from '#/features/task/agent/task';
import { TaskTerminatedNotice } from '#/features/task/agent/taskOps';
import type { AgentTaskInfo } from '#/features/task/agent/types';
import { IAgentToolApprovalService, denyToolExecution } from '#/agent/toolApproval/toolApproval';
import { IAgentToolExecutorService } from '#/agent/toolExecutor/toolExecutor';
import { toolExecutionMetadata } from '#/agent/toolExecutor/toolPrepared';
import { rejectToolCall } from '#/agent/toolExecutor/toolResult';
import { IAgentToolPolicyService } from '#/agent/toolPolicy/toolPolicy';
import { IAgentToolRegistryService } from '#/agent/toolRegistry/toolRegistry';
import { ToolsSettled } from '#/agent/loop/turnOps';
import { ToolSelectToolsChanged, toolSelectKey } from '#/features/toolSelect/toolSelectOps';
import { AgentStatusUpdated } from '#/features/usage/agent/usageEvents';
import { IBashParserService } from '#/app/bashParser/bashParser';
import { IConfigService } from '#/app/config/config';
import { IEventBus, ISessionEventBus } from '#/app/event/eventBus';
import { IFeatureManager } from '#/app/feature/featureManager';
import { IFlagService } from '#/app/flag/flag';
import { LifecycleScope } from '#/app/scopes';
import { ISessionManager } from '#/app/sessionManager/sessionManager';
import { ITelemetryService } from '#/app/telemetry/telemetry';
import { IAgentReminderService } from '#/features/reminder/reminderService';
import { IAgentTodoService } from '#/features/todo/todoService';
import { ContextUndone } from '#/agent/undo/undoService';
import { IAgentLifecycleService } from '#/session/agentLifecycle/agentLifecycle';
import { ISessionActivityView } from '#/session/sessionActivity/sessionActivity';
import { ISessionContext } from '#/session/sessionContext/sessionContext';
import { isUntitled } from '#/session/sessionMetadata/promptMetadata';
import { ISessionMetadata } from '#/session/sessionMetadata/sessionMetadata';
import { SubagentStarted } from '#/features/subagent/session/mirrorAgentRun';
import { ISessionPermissionModeCoordinator } from '#/session/permissionMode/sessionPermissionModeCoordinator';
import { ISessionWorkspaceContext } from '#/session/workspaceContext/workspaceContext';
import { IEventDispatcher } from '#/state/eventDispatcher';
import { isWithinDirectory } from '#/tool/path-access';
import type { ToolFileAccess } from '#/tool/toolContract';

import {
  analyzeTowerBashCommand,
  commandNeedsTowerGuard,
  TOWER_BASH_GUARD_PARSE_OPTIONS,
  towerWorkspaceOwned,
} from './bashGuard';
import { TowerModeInjection } from './injection/towerModeInjection';
import {
  BROADCAST_NAME,
  TOWER_NAME,
  TowerStore,
  WORKTREES_DIR,
  assertLocalBaseBranch,
  branchExists,
  checkoutNewLocalBranch,
  commitPaths,
  listBaseDirtyEntries,
  mapWithConcurrency,
  resolveTowerRepoRoot,
  TOWER_GIT_CONCURRENCY,
  TowerProtocolError,
} from './protocol/index';
import {
  collectTowerReconcileGaps,
  isTowerAgentStoppedByUser,
  TOWER_RECONCILE_ALERT_LIMIT,
  TOWER_RECONCILE_SENDER,
  TOWER_RECONCILE_TICK_MS,
  towerDeathWakeGap,
} from './reconcileWatch';
import { newTowerStore, runningTowerAgentIds } from './sandbox/ops/support';
import {
  hasPinnedPermissionMode,
  IAgentTowerService,
  REMOVED_TOWER_TOOL_API,
  TOWER_EXEC_TOOL_NAME,
  TOWER_FLAG_ID,
  TOWER_SANDBOX_OP_METADATA,
  TOWER_TOOL_NAMES,
  TOWER_WORKER_PROFILE,
  towerEnterFailureMessage,
  type TowerAutoWakeState,
  type TowerEnterResult,
  type TowerExitReason,
} from './tower';
import {
  isLegacyTowerToolName,
  migrateTowerToolNames,
  reconcileTowerBaselineTools,
  toTowerToolDescription,
} from './restoreToolsMigration';
import { isTowerFeatureAssembled } from './towerFeature';
import { TowerInboxSent, TowerModeEnter, TowerModeExit, towerKey, towerOwnerKey } from './towerOps';
import {
  readTowerWakeFailure,
  towerOverloadBackoffMs,
  towerQuotaBackoffMs,
  type TowerWakeFailureKind,
} from './wakeBackoff';

export const TOWER_MODE_TOOLS: readonly string[] = TOWER_TOOL_NAMES;
const TOWER_FLAG_VETO_TOOLS: ReadonlySet<string> = new Set(TOWER_TOOL_NAMES);

export const TOWER_INBOX_WAKE_VARIANT = 'tower_inbox';

export const TOWER_AUTO_WAKE_LIMIT = 8;
export const TOWER_AUTO_WAKE_COOLDOWN_MS = 5 * 60_000;

const WAKE_SUBJECT_PREVIEW_MAX = 120;
const WAKE_BATCH_LIMIT = 6;
const WAKE_DIGEST_LIMIT = 4;
const WAKE_TRACKED_KEY_LIMIT = 100;

interface InboxWakeItem {
  readonly key: string;
  readonly from: string;
  readonly subject: string;
  readonly messageId?: string;
  readonly file?: string;
  readonly sentAt?: string;
  readonly missionId?: string;
}

interface InboxWakeBatch {
  readonly items: readonly InboxWakeItem[];
  readonly omitted: number;
}

export class AgentTowerService extends Disposable implements IAgentTowerService {
  declare readonly _serviceBrand: undefined;

  constructor(
    @IEventDispatcher private readonly dispatcher: IEventDispatcher,
    @IAgentStateService private readonly agentState: IAgentStateService,
    @IAgentToolApprovalService private readonly toolApproval: IAgentToolApprovalService,
    @IAgentToolPolicyService private readonly toolPolicy: IAgentToolPolicyService,
    @IAgentToolRegistryService private readonly toolRegistry: IAgentToolRegistryService,
    @IAgentToolExecutorService private readonly toolExecutor: IAgentToolExecutorService,
    @IAgentProfileService private readonly profile: IAgentProfileService,
    @IAgentScopeContext private readonly agentCtx: IAgentScopeContext,
    @ISessionContext private readonly sessionCtx: ISessionContext,
    @IFlagService private readonly flags: IFlagService,
    @ISessionManager private readonly sessions: ISessionManager,
    @ITelemetryService private readonly telemetry: ITelemetryService,
    @IFeatureManager featureManager: IFeatureManager,
    @IConfigService config: IConfigService,
    @IAgentReminderService reminder: IAgentReminderService,
    @IAgentContextMemoryService context: IAgentContextMemoryService,
    @IEventBus eventBus: IEventBus,
    @ILogService private readonly log: ILogService,
    @IAgentLoopService private readonly loop: IAgentLoopService,
    @IAgentTaskService private readonly tasks: IAgentTaskService | undefined,
    @ISessionEventBus sessionBus: ISessionEventBus,
    @IBashParserService private readonly bashParser: IBashParserService,
    @ISessionWorkspaceContext private readonly workspaceCtx: ISessionWorkspaceContext | undefined,
    @ref(IAgentModeMutexService) private readonly modeMutex: LiveRef<IAgentModeMutexService>,
    @ISessionPermissionModeCoordinator
    permissionModeCoordinator: ISessionPermissionModeCoordinator | undefined,
    @IAgentLifecycleService private readonly agentLifecycle: IAgentLifecycleService | undefined,
    @IAgentTodoService private readonly todo: IAgentTodoService | undefined,
  ) {
    super();
    this.agentState.contributeState(towerKey);
    this.agentState.contributeState(towerOwnerKey);
    if (permissionModeCoordinator !== undefined) {
      this._register(
        permissionModeCoordinator.pin((member) => hasPinnedPermissionMode(member.profileName)),
      );
    }
    this._register(this.loop.beforeStart('tower.restore-tools', () => this.reconcileRestoredTools()));
    this._register(
      this.dispatcher.afterRestore('tower', async () => {
        this.migrateRestoredActiveTools();
        await this.reconcileForeignTower();
        this.restoreTowerTools();
        if (this.isActive) {
          await this.modeMutex.current?.beforeTowerEnter();
          await this.clearTodosForTowerSafely('restore');
        }
        this.reconcileTowerProjection();
      }),
    );
    if (featureManager !== undefined) {
      this._register(
        featureManager.onDidChangeUnits(() => {
          this.reconcileTowerProjection();
        }),
      );
    }
    if (config !== undefined) {
      this._register(
        config.onDidChangeConfiguration(() => {
          this.reconcileTowerProjection();
        }),
      );
    }
    this._register(new TowerModeInjection(reminder, this, context, this.flags));
    this._register(
      eventBus.subscribe(TaskTerminatedNotice, (event) => {
        if (this.agentCtx.agentId !== 'main') return;
        void this.recordTowerAgentDeath(event.info).catch(onUnexpectedError);
      }),
    );
    this._register(
      eventBus.subscribe(SubagentStarted, (event) => {
        if (this.agentCtx.agentId !== 'main') return;
        void this.clearTowerAgentDeath(event.subagentId).catch(onUnexpectedError);
      }),
    );
    this._register(
      eventBus.subscribe(ContextUndone, (event) => {
        if (this.agentCtx.agentId !== 'main' || event.agentId !== this.agentCtx.agentId) return;
        if (!this.isActive) return;
        void this.clearTodosForTowerSafely('undo');
      }),
    );
    if (sessionBus !== undefined) {
      this._register(
        sessionBus.subscribe(TowerInboxSent, (event) => {
          this.onTowerInboxSent(event);
        }),
      );
    }
    this._register(
      onCoreTurnLifecycle(
        eventBus,
        {
          onStarted: (turnId, envelope, started) => {
            if (this.agentCtx.agentId !== 'main') return;
            if (!this.isActive) return;
            if (envelope.agentId !== this.agentCtx.agentId) return;
            if (
              started.origin.kind !== 'injection' ||
              started.origin.variant !== TOWER_INBOX_WAKE_VARIANT
            ) {
              return;
            }
            this.wakeTurnId = turnId;
            this.wakeTurnBatch = this.inboxWakeLastNotified;
            this.consecutiveAutoWakes += 1;
          },
          onEnded: (event, envelope) => {
            if (this.agentCtx.agentId !== 'main') return;
            if (envelope.agentId !== this.agentCtx.agentId) return;
            if (event.turnId === this.wakeTurnId) {
              this.wakeTurnId = undefined;
              if (!this.wakeAbortedForUserPrompt) {
                this.wakeTurnBatch = undefined;
                this.settleWakeTurnOutcome(event.outcome);
              }
              return;
            }
            if (!this.wakeAbortedForUserPrompt) return;
            if (this.loop === undefined || this.loop.snapshot().queue.length > 0) return;
            this.wakeAbortedForUserPrompt = false;
            const batch = this.wakeTurnBatch;
            this.wakeTurnBatch = undefined;
            if (batch !== undefined) this.requeueInboxWake(batch);
            this.scheduleInboxWake();
          },
        },
        {
          fallbackMessage: () => {
            const loop = this.loop;
            return loop === undefined || typeof loop.rawHistory !== 'function'
              ? undefined
              : lastUserMessage(loop.rawHistory());
          },
        },
      ),
    );
    this._register(
      eventBus.subscribe(PromptSubmitted, (event) => {
        if (this.agentCtx.agentId !== 'main') return;
        if (!this.isActive) return;
        if (event.agentId !== this.agentCtx.agentId) return;
        const userInitiated =
          event.origin.kind === 'user' ||
          event.origin.kind === 'plugin_command' ||
          (event.origin.kind === 'skill_activation' && event.origin.trigger === 'user-slash');
        if (!userInitiated) return;
        this.consecutiveAutoWakes = 0;
        this.autoWakePaused = false;
        this.autoWakePausedAt = undefined;
        this.autoWakeCooldownRetries = 0;
        this.clearWakePause();
        if (this.inboxWakeItems.length > 0) this.scheduleInboxWake();
        const turnId = this.wakeTurnId;
        if (turnId === undefined) return;
        queueMicrotask(() => {
          if (this.wakeDisposed || !this.isActive || this.loop === undefined) return;
          if (this.loop.cancel({ turnId }, userCancellationReason())) {
            this.wakeAbortedForUserPrompt = true;
          }
        });
      }),
    );
    this._register(
      toDisposable(() => {
        this.wakeDisposed = true;
        this.stopReconcileWatch();
      }),
    );
    this._register(
      this.toolExecutor.registerHook({
        starting: async (context) => {
          const toolName = context.call.name;
          const args: unknown = context.args;
          const deny = (message: string) =>
            rejectToolCall(
              context,
              denyToolExecution(this.toolApproval.formatDenyMessage(message)),
            );
          const replacement = REMOVED_TOWER_TOOL_API[toolName];
          if (replacement !== undefined && context.context.metadata !== TOWER_SANDBOX_OP_METADATA) {
            return rejectToolCall(context, {
              output:
                `${toolName} is no longer a tool — tower orchestration now runs through TowerExec ` +
                `(${replacement} inside a script). Your existing .tower/ workspace is preserved; call TowerExec instead.`,
              isError: true,
            });
          }
          if (!this.flags.enabled(TOWER_FLAG_ID)) {
            if (TOWER_FLAG_VETO_TOOLS.has(toolName)) {
              return deny(
                'The tower experiment is disabled — tower tools are inert. Re-enable the experiment (a restart is required if it was just turned on) before driving the tower protocol.',
              );
            }
            return;
          }
          if (!this.isActive) return;
          if (toolName === 'TodoList') {
            return deny(
              'TodoList is not available while tower mode is active — mission state lives in the tower protocol (tower.plan / tower.mission / tower.status, MISSIONS.md), and todo semantics would serialize the fleet. Spawn every dependency-unblocked mission now, then end your turn: worker completions wake you.',
            );
          }
          if (toolName === 'AgentSwarm') {
            return deny(
              'AgentSwarm is not available while tower mode is active — swarm and tower modes are mutually exclusive, and the tower fleet runs through tower.spawn, one mission per worker in its own worktree. If the work genuinely needs a swarm instead, exit tower mode first.',
            );
          }
          if (toolName === 'CreateGoal') {
            return deny(
              'CreateGoal is not available while tower mode is active — tower mode and goals are mutually exclusive, and the previously active goal was paused when tower mode entered. If the work genuinely needs a goal instead, exit tower mode first.',
            );
          }
          if (toolName === 'UpdateGoal') {
            if (
              typeof args === 'object' &&
              args !== null &&
              (args as { readonly status?: unknown }).status === 'active'
            ) {
              return deny(
                'Resuming a goal is not available while tower mode is active — tower mode and goals are mutually exclusive. If the work genuinely needs the goal instead, exit tower mode first.',
              );
            }
          }
          if (toolName === 'Agent') {
            if (typeof args === 'object' && args !== null) {
              const resume = (args as { readonly resume?: unknown }).resume;
              if (typeof resume === 'string') {
                const resumeId = resume.trim();
                if (resumeId.length > 0) {
                  const store = newTowerStore(this.sessionCtx);
                  const resolved = await store.load().then(
                    (state) => {
                      const entry = store.resolveAgent(state, resumeId);
                      if (entry === undefined) return;
                      const branch =
                        entry.branch ??
                        entry.reviewTarget ??
                        state.missions.find((mission) => mission.id === entry.missionId)?.branch;
                      return { entry, branch };
                    },
                    () => { return; },
                  );
                  if (resolved !== undefined) {
                    if (
                      resolved.branch !== undefined &&
                      this.isBranchLeased(resolved.branch)
                    ) {
                      return deny(
                        `Cannot resume tower agent "${resolved.entry.name}" while branch "${resolved.branch}" is leased by a merge/rebase — no agent was started; retry after that operation finishes`,
                      );
                    }
                    if ((args as { readonly run_in_background?: unknown }).run_in_background !== true) {
                      return deny(
                        `Resuming tower agent "${resolved.entry.name}" in the foreground would freeze the tower until it finishes — pass run_in_background=true instead; its completion (and any inbox traffic) will wake you.`,
                      );
                    }
                  }
                }
              }
            }
          }
          if (
            this.profile.data().profileName === TOWER_WORKER_PROFILE &&
            (toolName === 'Write' || toolName === 'Edit')
          ) {
            const store = newTowerStore(this.sessionCtx);
            const entry = await store.load().then(
              (state) => store.resolveAgent(state, this.agentCtx.agentId),
              () => { return; },
            );
            const slot = entry?.worktree;
            if (slot === undefined) return;
            const worktree = store.abs(join(WORKTREES_DIR, slot));
            const execution = toolExecutionMetadata(context.prepared, toolName);
            const escapes = (execution?.accesses ?? [])
              .filter(
                (access): access is ToolFileAccess =>
                  access.kind === 'file' &&
                  (access.operation === 'write' || access.operation === 'readwrite'),
              )
              .filter((access) => !isWithinDirectory(access.path, worktree));
            if (escapes.length > 0) {
              return deny(
                `tower workers may only write inside their own worktree (${worktree}) — denied: ` +
                  `${escapes.map((access) => access.path).join(', ')}. ` +
                  'Out-of-scope changes are not yours to make: file them with tower.finding or ask the tower via tower.send.',
              );
            }
          }
          if (toolName === 'Bash') {
            if (typeof args !== 'object' || args === null) return;
            const command = (args as { readonly command?: unknown }).command;
            if (typeof command !== 'string' || !commandNeedsTowerGuard(command)) return;
            const mainCheckout = resolveTowerRepoRoot(this.sessionCtx.cwd);
            if (!(await towerWorkspaceOwned(new TowerStore(mainCheckout)))) return;
            const cwdArg = (args as { readonly cwd?: unknown }).cwd;
            const cwd =
              typeof cwdArg === 'string'
                ? this.resolveBashGuardCwd(cwdArg)
                : (this.workspaceCtx?.workDir ?? this.sessionCtx.cwd);
            const reason = analyzeTowerBashCommand({ command, cwd, mainCheckout }, (source) =>
              this.bashParser.parse(source, TOWER_BASH_GUARD_PARSE_OPTIONS),
            );
            if (reason !== undefined) return deny(reason);
          }
          return;
        },
      }),
    );
    this._register(
      this.toolExecutor.registerMissingToolDescriber((name) => {
        const replacement = REMOVED_TOWER_TOOL_API[name];
        if (replacement === undefined) return;
        return (
          `${name} is no longer a tool — tower orchestration now runs through TowerExec ` +
          `(${replacement} inside a script). Your existing .tower/ workspace is preserved; call TowerExec instead.`
        );
      }),
    );
  }

  private resolveBashGuardCwd(cwdArg: string): string {
    if (this.workspaceCtx !== undefined) return this.workspaceCtx.resolve(cwdArg);
    return isAbsolute(cwdArg) ? resolve(cwdArg) : resolve(this.sessionCtx.cwd, cwdArg);
  }

  async enter(base?: string): Promise<TowerEnterResult> {
    const result = await this.resolveEnter(base);
    this.telemetry.track2('tower_mode_enter', {
      outcome: result.entered ? 'entered' : 'rejected',
      reason: result.entered ? undefined : result.reason,
    });
    return result;
  }

  private async resolveEnter(base?: string): Promise<TowerEnterResult> {
    if (this.agentCtx.agentId !== 'main') return { entered: false, reason: 'not-main-agent' };
    if (!this.flags.enabled(TOWER_FLAG_ID)) return { entered: false, reason: 'experiment-off' };
    if (!isTowerFeatureAssembled(this.flags))
      return { entered: false, reason: 'feature-not-assembled' };
    if (!this.toolsAvailable) return { entered: false, reason: 'tools-disabled' };
    const owner = await this.resolveTowerOwner();
    if (owner !== undefined && owner !== this.sessionCtx.sessionId) {
      const ownerHandle = this.sessions.get(owner);
      if (ownerHandle !== undefined) {
        const activity = ownerHandle.accessor.get(ISessionActivityView).state();
        if (activity.busy || activity.pendingInteraction !== 'none') {
          const ownerTitle = await this.resolveOwnerTitle(ownerHandle);
          return { entered: false, reason: 'owned-by-live-session', owner, ownerTitle };
        }
        await ownerHandle.accessor
          .get(IAgentLifecycleService)
          .handleOf('main')
          ?.accessor.get(IAgentTowerService)
          .exit('takeover');
      }
    }
    if (base !== undefined) {
      await this.prepareUserBase(base);
    }
    if (this.isActive) {
      return { entered: true };
    }
    await this.adoptTowerRoster();
    await this.modeMutex.current?.beforeTowerEnter();
    await this.clearTodosForTower();
    this.lastPublished = true;
    this.dispatchEnter();
    return { entered: true };
  }

  private async clearTodosForTower(): Promise<void> {
    if (this.agentCtx.agentId !== 'main' || this.todo === undefined) return;
    if (this.todo.get().length === 0) return;
    await this.todo.clear();
  }

  private async clearTodosForTowerSafely(reason: 'restore' | 'undo'): Promise<void> {
    try {
      await this.clearTodosForTower();
    } catch (error) {
      this.log.warn(`tower: failed to clear todos after ${reason}`, { error });
    }
  }

  private async prepareUserBase(base: string): Promise<void> {
    const repoRoot = resolveTowerRepoRoot(this.sessionCtx.cwd);
    const store = newTowerStore(this.sessionCtx);
    await store.ensureRepository(base);
    if (await store.isInitialized()) {
      const state = await store.load();
      if (state.base === base) {
        await assertLocalBaseBranch(repoRoot, base);
        return;
      }
      if (!(await branchExists(repoRoot, base))) {
        await this.createBaseBranch(repoRoot, base);
      }
      await store.rebase(base);
      return;
    }
    if (await branchExists(repoRoot, base)) {
      await store.init(this.sessionCtx.sessionId, base);
      return;
    }
    await this.createBaseBranch(repoRoot, base);
    await store.init(this.sessionCtx.sessionId, base);
  }

  private async createBaseBranch(repoRoot: string, base: string): Promise<void> {
    const dirty = await listBaseDirtyEntries(repoRoot);
    if (dirty.some((entry) => entry.unmerged)) {
      throw new TowerProtocolError(
        'the checkout has unmerged paths (an in-progress merge, rebase, or cherry-pick) — finish or abort it before starting a tower on a new base',
      );
    }
    await checkoutNewLocalBranch(repoRoot, base);
    if (dirty.length === 0) return;
    try {
      await commitPaths(
        repoRoot,
        dirty.map((entry) => entry.path),
        `tower: snapshot of uncommitted base checkout changes (base ${base})`,
      );
    } catch (error) {
      throw new TowerProtocolError(
        `created and switched to "${base}", but committing the checkout's uncommitted changes onto it failed: ${error instanceof Error ? error.message : String(error)}. ` +
          `The changes are still uncommitted on "${base}" — commit or move them, then re-run /tower ${base}.`,
      );
    }
  }

  private dispatchEnter(): void {
    this.startReconcileWatch();
    void this.dispatcher
      .dispatch(
        new TowerModeEnter({
          agentId: this.agentCtx.agentId,
          sessionId: this.sessionCtx.sessionId,
        }),
      )
      .catch(onUnexpectedError);
  }

  async exit(reason: TowerExitReason = 'user'): Promise<void> {
    if (!this.agentState.get(towerKey)) return;
    this.lastPublished = false;
    this.dropInboxWake();
    void this.dispatcher
      .dispatch(new TowerModeExit({ agentId: this.agentCtx.agentId }))
      .catch(onUnexpectedError);
    this.telemetry.track2('tower_mode_exit', { reason });
    await this.releaseTowerOwnership();
  }

  private dropInboxWake(): void {
    this.inboxWakeGeneration += 1;
    this.inboxWakeDiscarding = true;
    try {
      this.inboxWakeHandle?.drop();
    } finally {
      this.inboxWakeDiscarding = false;
    }
    this.inboxWakeHandle = undefined;
    this.inboxWakePending = false;
    this.inboxWakeItems = [];
    this.inboxWakeOmitted = 0;
    this.inboxWakeRecentKeys.clear();
    this.inboxWakeLastNotified = undefined;
    this.wakeTurnBatch = undefined;
    this.wakeTurnId = undefined;
    this.wakeAbortedForUserPrompt = false;
    this.consecutiveAutoWakes = 0;
    this.autoWakePaused = false;
    this.autoWakePausedAt = undefined;
    this.autoWakeCooldownRetries = 0;
    this.stopReconcileWatch();
  }

  private async adoptTowerRoster(): Promise<void> {
    const store = newTowerStore(this.sessionCtx);
    try {
      await store.adopt(this.sessionCtx.sessionId);
    } catch (error) {
      throw new TowerProtocolError(
        `failed to adopt the tower workspace roster: ${error instanceof Error ? error.message : String(error)}`,
      );
    }
  }

  private async releaseTowerOwnership(): Promise<void> {
    const store = newTowerStore(this.sessionCtx);
    await store.release(this.sessionCtx.sessionId).then(
      () => {},
      (error: unknown) => {
        this.log.warn(
          `failed to release tower workspace ownership: ${error instanceof Error ? error.message : String(error)}`,
        );
      },
    );
  }

  get isActive(): boolean {
    return (
      this.agentCtx.agentId === 'main' &&
      this.flags.enabled(TOWER_FLAG_ID) &&
      isTowerFeatureAssembled(this.flags) &&
      this.agentState.get(towerKey)
    );
  }

  get toolsAvailable(): boolean {
    if (this.agentCtx.agentId !== 'main') return false;
    if (!this.flags.enabled(TOWER_FLAG_ID) || !isTowerFeatureAssembled(this.flags)) return false;
    const profile = this.loop?.data?.();
    const activeToolNames = profile?.activeToolNames === undefined
      ? undefined
      : [...new Set([...profile.activeToolNames, ...TOWER_FLAG_VETO_TOOLS])];
    return [...TOWER_FLAG_VETO_TOOLS].every((name) =>
      this.toolPolicy.isToolActiveForProfile(
        { tools: activeToolNames, disallowedTools: profile?.disallowedTools },
        name,
      ));
  }

  private readonly branchLeases = new Set<string>();

  isBranchLeased(branch: string): boolean {
    return this.branchLeases.has(branch);
  }

  async withBranchLease<T>(branch: string, execute: () => Promise<T>): Promise<T> {
    if (this.branchLeases.has(branch)) {
      throw new TowerProtocolError(
        `branch "${branch}" is leased by another tower merge/rebase — not waiting; retry after that operation finishes`,
      );
    }
    this.branchLeases.add(branch);
    try {
      return await execute();
    } finally {
      this.branchLeases.delete(branch);
    }
  }

  private async reconcileForeignTower(): Promise<void> {
    if (this.agentCtx.agentId !== 'main') return;
    if (!this.agentState.get(towerKey)) return;
    const owner = await this.resolveTowerOwner();
    if (owner === undefined || owner === this.sessionCtx.sessionId) return;
    if (this.sessions.get(owner) === undefined) {
      try {
        await this.adoptTowerRoster();
      } catch (error) {
        this.log.warn(
          `failed to adopt tower workspace roster on restore: ${error instanceof Error ? error.message : String(error)}`,
        );
        await this.exit('foreign-reconcile');
      }
      return;
    }
    void this.exit('foreign-reconcile').catch(onUnexpectedError);
  }

  private async resolveTowerOwner(): Promise<string | undefined> {
    const store = newTowerStore(this.sessionCtx);
    const storeOwner = await store.load().then(
      (state) => state.sessionId,
      () => {},
    );
    return storeOwner ?? this.agentState.get(towerOwnerKey);
  }

  private async resolveOwnerTitle(ownerHandle: ISessionScopeHandle): Promise<string | undefined> {
    try {
      const meta = await ownerHandle.accessor.get(ISessionMetadata).read();
      return isUntitled(meta.title) ? undefined : meta.title;
    } catch {
      return undefined;
    }
  }

  private async recordTowerAgentDeath(info: AgentTaskInfo): Promise<void> {
    if (info.kind !== 'agent') return;
    if (info.agentId === undefined) return;
    if (info.status === 'completed') return;
    if (!this.isActive) return;
    const store = newTowerStore(this.sessionCtx);
    const foreignOwner = await this.resolveForeignStoreOwner(store);
    if (foreignOwner !== undefined) {
      this.log.info(
        'tower: skipping roster agent death mark — tower store is owned by another session',
        {
          event: 'TaskTerminatedNotice',
          agentId: info.agentId,
          sessionId: this.sessionCtx.sessionId,
          owner: foreignOwner,
          pid: process.pid,
        },
      );
      return;
    }
    this.log.info('tower: marking roster agent died', {
      event: 'TaskTerminatedNotice',
      agentId: info.agentId,
      taskId: info.taskId,
      status: info.status,
      stopReason: info.stopReason,
      sessionId: this.sessionCtx.sessionId,
      pid: process.pid,
    });
    const entry = await store
      .markAgentDied(info.agentId, info.status, info.stopReason, this.sessionCtx.sessionId)
      .then(
        (recorded) => recorded,
        () => {},
      );
    if (entry === undefined || isTowerAgentStoppedByUser(entry)) return;
    if (this.wakeDisposed || !this.isActive) return;
    const missionId = entry.missionId ?? entry.reviewMissionId;
    const gap = towerDeathWakeGap(entry, missionId);
    if (gap === undefined) return;
    this.enqueueInboxWake({
      key: `reconcile:${gap.key}`,
      from: TOWER_RECONCILE_SENDER,
      subject: gap.subject,
      ...(gap.missionId === '' ? {} : { missionId: gap.missionId }),
    });
    this.scheduleInboxWake();
  }

  private async clearTowerAgentDeath(agentId: string): Promise<void> {
    if (!this.isActive) return;
    const store = newTowerStore(this.sessionCtx);
    const foreignOwner = await this.resolveForeignStoreOwner(store);
    if (foreignOwner !== undefined) {
      this.log.info(
        'tower: skipping roster agent death clear — tower store is owned by another session',
        {
          event: 'SubagentStarted',
          agentId,
          sessionId: this.sessionCtx.sessionId,
          owner: foreignOwner,
          pid: process.pid,
        },
      );
      return;
    }
    this.log.info('tower: clearing roster agent death mark', {
      event: 'SubagentStarted',
      agentId,
      sessionId: this.sessionCtx.sessionId,
      pid: process.pid,
    });
    await store.clearAgentDied(agentId, this.sessionCtx.sessionId).then(
      () => {},
      () => {},
    );
  }

  private async resolveForeignStoreOwner(store: TowerStore): Promise<string | undefined> {
    const owner = await store.load().then(
      (state) => state.sessionId,
      () => {},
    );
    return owner !== undefined && owner !== this.sessionCtx.sessionId ? owner : undefined;
  }

  private inboxWakeItems: InboxWakeItem[] = [];
  private inboxWakeOmitted = 0;
  private inboxWakeLegacySequence = 0;
  private inboxWakeGeneration = 0;
  private readonly inboxWakeRecentKeys = new Set<string>();
  private inboxWakeScheduled = false;
  private inboxWakePending = false;
  private inboxWakeHandle: LoopNotifyHandle | undefined;
  private inboxWakeLastNotified: InboxWakeBatch | undefined;
  private inboxWakeDiscarding = false;
  private wakeDisposed = false;
  private wakeTurnId: number | undefined;
  private wakeTurnBatch: InboxWakeBatch | undefined;
  private wakeAbortedForUserPrompt = false;
  private consecutiveAutoWakes = 0;
  private autoWakePaused = false;
  private autoWakePausedAt: number | undefined;
  private autoWakeCooldownRetries = 0;
  private overloadWakeFailures = 0;
  private quotaWakeFailures = 0;
  private wakePause: { readonly reason: TowerWakeFailureKind; readonly until: number } | undefined;
  private reconcileStalledInbox = false;

  autoWakeState(): TowerAutoWakeState {
    return {
      consecutive: this.consecutiveAutoWakes,
      limit: TOWER_AUTO_WAKE_LIMIT,
      paused: this.autoWakePaused,
      ...(this.autoWakePaused &&
      this.autoWakePausedAt !== undefined &&
      this.autoWakeCooldownRetries < 2
        ? { resumeAt: new Date(this.autoWakePausedAt + TOWER_AUTO_WAKE_COOLDOWN_MS).toISOString() }
        : {}),
    };
  }

  noteProgress(): void {
    if (this.agentCtx.agentId !== 'main') return;
    this.consecutiveAutoWakes = 0;
    this.autoWakeCooldownRetries = 0;
    const wasPaused = this.autoWakePaused || this.wakePause !== undefined;
    this.autoWakePaused = false;
    this.autoWakePausedAt = undefined;
    this.clearWakePause();
    if (wasPaused && this.inboxWakeItems.length > 0) this.scheduleInboxWake();
  }

  private clearWakePause(): void {
    this.overloadWakeFailures = 0;
    this.quotaWakeFailures = 0;
    this.wakePause = undefined;
  }

  private isProviderWakePaused(): boolean {
    return this.wakePause !== undefined && Date.now() < this.wakePause.until;
  }

  private settleWakeTurnOutcome(outcome: TurnOutcome): void {
    if (!this.isActive) return;
    if (outcome.type === 'done') {
      this.clearWakePause();
      return;
    }
    if (outcome.type !== 'failed') return;
    const failure = readTowerWakeFailure(outcome.error);
    if (failure === undefined) return;
    this.consecutiveAutoWakes = Math.max(0, this.consecutiveAutoWakes - 1);
    let backoffMs: number;
    let cause: string;
    if (failure.kind === 'quota_exhausted') {
      this.quotaWakeFailures += 1;
      backoffMs = towerQuotaBackoffMs(this.quotaWakeFailures, failure.retryAfterMs);
      cause = 'model quota exhaustion';
    } else {
      this.overloadWakeFailures += 1;
      backoffMs = towerOverloadBackoffMs(this.overloadWakeFailures, failure.retryAfterMs);
      cause = 'provider overload or transient error';
    }
    this.wakePause = { reason: failure.kind, until: Date.now() + backoffMs };
    this.log.warn(
      `tower: pausing automatic inbox wakes after ${cause}; will retry after ${String(Math.ceil(backoffMs / 1000))}s`,
    );
    if (!this.inboxWakePending) return;
    this.inboxWakeGeneration += 1;
    this.inboxWakePending = false;
    const pendingBatch = this.inboxWakeLastNotified;
    this.inboxWakeLastNotified = undefined;
    const handle = this.inboxWakeHandle;
    this.inboxWakeHandle = undefined;
    if (handle !== undefined) {
      handle.drop();
    } else if (pendingBatch !== undefined) {
      this.requeueInboxWake(pendingBatch);
      this.scheduleInboxWake();
    }
  }

  private reconcileTimer: ReturnType<typeof setInterval> | undefined;
  private reconcileScanning = false;
  private readonly reconcilePending = new Map<string, string>();
  private readonly reconcileAlerted = new Set<string>();

  private startReconcileWatch(): void {
    if (this.agentCtx.agentId !== 'main' || this.reconcileTimer !== undefined) return;
    this.reconcileTimer = setInterval(() => {
      void this.reconcileTick().catch((error: unknown) => {
        this.log.warn(
          `tower reconcile scan failed: ${error instanceof Error ? error.message : String(error)}`,
        );
      });
    }, TOWER_RECONCILE_TICK_MS);
    this.reconcileTimer.unref?.();
  }

  private stopReconcileWatch(): void {
    if (this.reconcileTimer !== undefined) clearInterval(this.reconcileTimer);
    this.reconcileTimer = undefined;
    this.reconcilePending.clear();
    this.reconcileAlerted.clear();
    this.reconcileStalledInbox = false;
  }

  private mainIdle(): boolean {
    if (this.wakeDisposed || !this.isActive || this.loop === undefined || this.inboxWakePending) {
      return false;
    }
    const snapshot = this.loop.snapshot();
    return snapshot.state === 'idle' && !snapshot.hasPendingRequests;
  }

  private async reconcileTick(): Promise<void> {
    if (
      this.reconcileScanning ||
      this.agentCtx.agentId !== 'main' ||
      this.agentLifecycle === undefined ||
      !this.mainIdle()
    ) {
      return;
    }
    this.reconcileScanning = true;
    try {
      const store = newTowerStore(this.sessionCtx);
      const state = await store.load().catch(() => {});
      if (state === undefined || !this.mainIdle()) {
        this.reconcilePending.clear();
        return;
      }
      if (state.sessionId !== undefined && state.sessionId !== this.sessionCtx.sessionId) {
        this.reconcilePending.clear();
        return;
      }
      const hasIncoming = await store.hasIncomingUnread();
      if (this.wakePause !== undefined) {
        if (this.isProviderWakePaused()) return;
        const reason = this.wakePause.reason;
        this.wakePause = undefined;
        this.reconcilePending.clear();
        this.log.info(`tower: retrying automatic inbox wake after ${reason} backoff`);
        if (this.inboxWakeItems.length > 0) {
          this.scheduleInboxWake();
          return;
        }
        if (hasIncoming) this.reconcileStalledInbox = true;
      }
      if (
        this.autoWakePaused &&
        this.autoWakePausedAt !== undefined &&
        this.autoWakeCooldownRetries < 2 &&
        Date.now() - this.autoWakePausedAt >= TOWER_AUTO_WAKE_COOLDOWN_MS &&
        (hasIncoming || this.inboxWakeItems.length > 0)
      ) {
        this.autoWakeCooldownRetries += 1;
        this.autoWakePaused = false;
        this.autoWakePausedAt = undefined;
        this.consecutiveAutoWakes = TOWER_AUTO_WAKE_LIMIT - 1;
        this.log.info('tower: retrying automatic inbox wake after cooldown');
        this.scheduleInboxWake();
        return;
      }
      if (this.autoWakePaused) {
        return;
      }
      if (hasIncoming) {
        this.reconcilePending.clear();
        if (!this.reconcileStalledInbox) {
          this.reconcileStalledInbox = true;
          return;
        }
        this.reconcileStalledInbox = false;
        this.enqueueInboxWake({
          key: `reconcile:unread-inbox:${new Date().toISOString()}`,
          from: TOWER_RECONCILE_SENDER,
          subject:
            'incoming tower inbox message(s) are still unread while the tower is idle — read and route with tower.inbox.list()/tower.inbox.ack() (via TowerExec)',
        });
        this.scheduleInboxWake();
        return;
      }
      this.reconcileStalledInbox = false;
      const reviewsByBranch = new Map(
        await mapWithConcurrency(
          state.missions.filter(
            (mission) => mission.kind === 'build' && mission.status === 'completed',
          ),
          TOWER_GIT_CONCURRENCY,
          async (mission) => [mission.branch, await store.reviewsFor(mission.branch)] as const,
        ),
      );
      if (!this.mainIdle()) {
        this.reconcilePending.clear();
        return;
      }
      const lifecycle = this.agentLifecycle;
      const gaps = collectTowerReconcileGaps({
        state,
        runningAgentIds: runningTowerAgentIds(this.toolExecutor),
        alerted: this.reconcileAlerted,
        hasReviewBy: (agent, branch) => {
          const spawnedAt = Date.parse(agent.spawnedAt);
          return (reviewsByBranch.get(branch) ?? []).some(
            (review) =>
              review.reviewer === agent.name &&
              (Number.isNaN(spawnedAt) || review.mtimeMs >= spawnedAt),
          );
        },
        loopView: (agentId) => {
          const handle = lifecycle.handleOf(agentId);
          if (handle === undefined) return { idle: true, fingerprint: 'cold' };
          const child = handle.accessor.get(IAgentLoopService);
          const snapshot = child.snapshot();
          return {
            idle:
              snapshot.state === 'idle' &&
              snapshot.queue.length === 0 &&
              !snapshot.hasPendingRequests,
            fingerprint: `${String(child.history().length)}:${String(child.historyRevision())}`,
          };
        },
      });
      const seen = new Set<string>();
      let enqueued = false;
      for (const gap of gaps) {
        seen.add(gap.agentId);
        if (this.reconcilePending.get(gap.agentId) !== gap.key) {
          this.reconcilePending.set(gap.agentId, gap.key);
          continue;
        }
        this.reconcilePending.delete(gap.agentId);
        this.reconcileAlerted.add(gap.key);
        if (this.reconcileAlerted.size > TOWER_RECONCILE_ALERT_LIMIT) {
          const oldest = this.reconcileAlerted.values().next().value;
          if (oldest !== undefined) this.reconcileAlerted.delete(oldest);
        }
        this.enqueueInboxWake({
          key: `reconcile:${gap.key}`,
          from: TOWER_RECONCILE_SENDER,
          subject: gap.subject,
          missionId: gap.missionId,
        });
        enqueued = true;
      }
      for (const agentId of this.reconcilePending.keys()) {
        if (!seen.has(agentId)) this.reconcilePending.delete(agentId);
      }
      if (enqueued) this.scheduleInboxWake();
    } finally {
      this.reconcileScanning = false;
    }
  }

  private onTowerInboxSent(event: TowerInboxSent): void {
    if (this.agentCtx.agentId !== 'main') return;
    if (!this.isActive) return;
    if (event.from === TOWER_NAME) return;
    if (event.to !== TOWER_NAME && event.to !== BROADCAST_NAME) return;
    let key: string;
    if (event.messageId !== undefined) {
      key = `id:${event.messageId}`;
    } else if (event.file !== undefined) {
      key = `file:${event.file}`;
    } else {
      this.inboxWakeLegacySequence += 1;
      key = `legacy:${String(this.inboxWakeLegacySequence)}`;
    }
    this.enqueueInboxWake({
      key,
      from: event.from,
      subject: event.subject,
      messageId: event.messageId,
      file: event.file,
      sentAt: event.sentAt,
      missionId: event.missionId,
    });
    this.scheduleInboxWake();
  }

  private enqueueInboxWake(item: InboxWakeItem, replay = false): void {
    if (this.inboxWakeItems.some((candidate) => candidate.key === item.key)) return;
    if (!replay && this.inboxWakeRecentKeys.has(item.key)) return;
    this.inboxWakeRecentKeys.add(item.key);
    if (this.inboxWakeRecentKeys.size > WAKE_TRACKED_KEY_LIMIT) {
      const oldest = this.inboxWakeRecentKeys.values().next().value;
      if (oldest !== undefined) this.inboxWakeRecentKeys.delete(oldest);
    }
    this.inboxWakeItems.push(item);
    if (this.inboxWakeItems.length > WAKE_BATCH_LIMIT) {
      this.inboxWakeItems.shift();
      this.inboxWakeOmitted += 1;
    }
  }

  private requeueInboxWake(batch: InboxWakeBatch): void {
    for (const item of batch.items) this.enqueueInboxWake(item, true);
    this.inboxWakeOmitted += batch.omitted;
  }

  private scheduleInboxWake(): void {
    if (this.inboxWakeScheduled || this.inboxWakePending || this.inboxWakeItems.length === 0) {
      return;
    }
    this.inboxWakeScheduled = true;
    queueMicrotask(() => {
      this.flushInboxWake().catch((error: unknown) => {
        this.inboxWakePending = false;
        onUnexpectedError(error);
      });
    });
  }

  private async flushInboxWake(): Promise<void> {
    this.inboxWakeScheduled = false;
    if (this.wakeDisposed || !this.isActive || this.loop === undefined) {
      this.inboxWakeItems = [];
      this.inboxWakeOmitted = 0;
      return;
    }
    if (this.inboxWakeItems.length === 0) return;
    if (this.isProviderWakePaused()) return;
    if (this.consecutiveAutoWakes >= TOWER_AUTO_WAKE_LIMIT) {
      if (!this.autoWakePaused) {
        this.log.warn(
          this.autoWakeCooldownRetries < 2
            ? `tower: pausing automatic inbox wakes after ${String(this.consecutiveAutoWakes)} wake turns without progress; will retry after cooldown`
            : `tower: stopping automatic inbox wakes after ${String(this.consecutiveAutoWakes)} wake turns without progress and exhausted cooldown retries`,
        );
      }
      this.autoWakePaused = true;
      this.autoWakePausedAt ??= Date.now();
      return;
    }
    const batch: InboxWakeBatch = {
      items: this.inboxWakeItems,
      omitted: this.inboxWakeOmitted,
    };
    this.inboxWakeItems = [];
    this.inboxWakeOmitted = 0;
    this.inboxWakeLastNotified = batch;
    this.inboxWakePending = true;
    const generation = this.inboxWakeGeneration;
    const text = await this.renderInboxWake(batch);
    if (
      generation !== this.inboxWakeGeneration ||
      this.wakeDisposed ||
      !this.isActive ||
      this.loop === undefined
    ) {
      if (generation === this.inboxWakeGeneration) this.inboxWakePending = false;
      return;
    }
    this.inboxWakeHandle = this.loop.notify({
      message: {
        role: 'user',
        content: [{ type: 'text', text }],
        toolCalls: [],
        origin: { kind: 'injection', variant: TOWER_INBOX_WAKE_VARIANT },
      },
      turnScoped: false,
      onConsume: () => {
        this.inboxWakeHandle = undefined;
        this.inboxWakePending = false;
        if (this.inboxWakeItems.length > 0) this.scheduleInboxWake();
      },
      onDrop: () => {
        this.inboxWakeHandle = undefined;
        this.inboxWakePending = false;
        if (this.inboxWakeDiscarding || this.wakeDisposed || !this.isActive) return;
        this.requeueInboxWake(batch);
        this.scheduleInboxWake();
      },
    });
  }

  private async renderInboxWake(batch: InboxWakeBatch): Promise<string> {
    const count = batch.items.length + batch.omitted;
    const countText =
      count === 1 ? '1 new tower inbox message' : `${String(count)} new tower inbox messages`;
    const lines = [
      `${countText} — ${String(batch.items.length)} reference(s), omitted=${String(batch.omitted)}. Read and route with tower.inbox.list()/tower.inbox.ack() (via TowerExec); this wake does not acknowledge them.`,
    ];
    for (const item of batch.items) {
      const subject =
        item.subject.length > WAKE_SUBJECT_PREVIEW_MAX
          ? `${item.subject.slice(0, WAKE_SUBJECT_PREVIEW_MAX)}…`
          : item.subject;
      const references = [
        item.messageId !== undefined ? `messageId=${item.messageId}` : undefined,
        item.file !== undefined ? `file=${item.file}` : undefined,
        item.sentAt !== undefined ? `sentAt=${item.sentAt}` : undefined,
        item.missionId !== undefined ? `mission=${item.missionId}` : undefined,
      ].filter((reference) => reference !== undefined);
      lines.push(
        `- ${item.from}: "${subject}"${references.length > 0 ? ` (${references.join(', ')})` : ''}`,
      );
    }
    lines.push(...(await this.renderInboxWakeDigests(batch.items)));
    return lines.join('\n');
  }

  private async renderInboxWakeDigests(items: readonly InboxWakeItem[]): Promise<string[]> {
    const missionIds = [...new Set(items.flatMap((item) => item.missionId ?? []))];
    const store = newTowerStore(this.sessionCtx);
    const state = await store.load().then(
      (loaded) => loaded,
      () => {},
    );
    const lines: string[] = [];
    if (state?.recoveredAt !== undefined) {
      lines.push(
        `⚠️ Tower state was recovered after a loss at ${state.recoveredAt} — missions, roster, and protocol history before that point are gone. Report the loss to the user instead of continuing silently.`,
      );
    }
    if (missionIds.length === 0) return lines;
    lines.push('Gate digest:');
    if (state === undefined) {
      for (const missionId of missionIds.slice(0, WAKE_DIGEST_LIMIT)) {
        lines.push(`- ${missionId}: gate=unavailable`);
      }
    } else {
      const activeAgentIds = this.activeAgentIds();
      const digestLines = await mapWithConcurrency(
        missionIds.slice(0, WAKE_DIGEST_LIMIT),
        TOWER_GIT_CONCURRENCY,
        async (missionId): Promise<string> => {
          const mission = state.missions.find((candidate) => candidate.id === missionId);
          if (mission === undefined) return `- ${missionId}: gate=mission-missing`;
          if (mission.status === 'merged' || mission.status === 'abandoned') {
            return `- ${missionId}: gate=${mission.status}`;
          }
          try {
            const gate = await store.missionGate(state, mission, { activeAgentIds });
            return gate.ready
              ? `- ${missionId}: gate=READY reasons=none${gate.reviewBinding === undefined ? '' : ` binding=${gate.reviewBinding}`}`
              : `- ${missionId}: gate=BLOCKED reasons=${gate.blocks.map((block) => block.reason).join(',')}`;
          } catch {
            return `- ${missionId}: gate=unavailable`;
          }
        },
      );
      lines.push(...digestLines);
    }
    if (missionIds.length > WAKE_DIGEST_LIMIT) {
      lines.push(`- digest-omitted=${String(missionIds.length - WAKE_DIGEST_LIMIT)}`);
    }
    return lines;
  }

  private activeAgentIds(): ReadonlySet<string> | undefined {
    const fromExecutor = runningTowerAgentIds(this.toolExecutor);
    if (fromExecutor.size > 0 || this.tasks === undefined) return fromExecutor;
    return new Set(
      this.tasks
        .list(true)
        .flatMap((task) =>
          task.kind === 'agent' && task.agentId !== undefined ? [task.agentId] : [],
        ),
    );
  }

  private canUseTowerExec(): boolean {
    return this.flags.enabled(TOWER_FLAG_ID) && isTowerFeatureAssembled(this.flags);
  }

  private migrateRestoredActiveTools(): void {
    if (this.agentCtx.agentId !== 'main' || !this.canUseTowerExec()) return;
    const migrated = migrateTowerToolNames(this.loop.getActiveToolNames());
    if (migrated !== undefined) this.loop.update({ activeToolNames: migrated });
  }

  private async reconcileRestoredTools(): Promise<void> {
    if (this.agentCtx.agentId !== 'main' || !this.canUseTowerExec()) return;
    this.migrateRestoredActiveTools();
    const info = this.toolPolicy.isToolActive(TOWER_EXEC_TOOL_NAME)
      ? this.toolRegistry.list().find((entry) => entry.name === TOWER_EXEC_TOOL_NAME)
      : undefined;
    if (info === undefined) {
      if (!this.isActive) return;
      this.log.warn('tower: TowerExec is unavailable in restored session; exiting tower mode');
      const message = towerEnterFailureMessage({ entered: false, reason: 'tool-unavailable' });
      await this.exit('tool-unavailable');
      await this.dispatcher.dispatch(
        new WarningIssued({ agentId: this.agentCtx.agentId, code: 'tower.tool_unavailable', message }),
      );
      return;
    }
    const execDescription = toTowerToolDescription(info);
    const reconciled = reconcileTowerBaselineTools(this.loop.settledTools?.(), execDescription);
    if (reconciled !== undefined) {
      this.loop.loop.seedProfile({ ...this.loop.loop.state.profile, tools: [...reconciled] });
      await this.dispatcher.dispatch(
        new ToolsSettled({ agentId: this.agentCtx.agentId, tools: reconciled }),
      );
    }
    const selectState = this.agentState.get(toolSelectKey);
    if (selectState.initial === undefined) return;
    const removed = selectState.current.filter((tool) => isLegacyTowerToolName(tool.name));
    const hasExec = selectState.current.some((tool) => tool.name === TOWER_EXEC_TOOL_NAME);
    if (removed.length === 0 && hasExec) return;
    await this.dispatcher.dispatch(
      new ToolSelectToolsChanged({
        agentId: this.agentCtx.agentId,
        added: hasExec ? [] : [{ ...execDescription, source: info.source, origin: 'initial' }],
        removed,
      }),
    );
  }

  private restoreTowerTools(): void {
    if (!this.isEffectivelyActive()) return;
    this.startReconcileWatch();
    this.lastPublished = true;
    void this.dispatcher
      .dispatch(new AgentStatusUpdated({ agentId: this.agentCtx.agentId, towerMode: true }))
      .catch(onUnexpectedError);
  }

  private lastPublished: boolean | undefined;

  private isEffectivelyActive(): boolean {
    return this.isActive && this.toolPolicy.isToolActive(TOWER_EXEC_TOOL_NAME);
  }

  private reconcileTowerProjection(): void {
    if (this.agentCtx.agentId !== 'main') return;
    if (!this.agentState.get(towerKey)) {
      this.lastPublished = false;
      return;
    }
    const effective = this.isEffectivelyActive();
    if (!effective) this.dropInboxWake();
    if (this.lastPublished === effective) return;
    this.lastPublished = effective;
    void this.dispatcher
      .dispatch(new AgentStatusUpdated({ agentId: this.agentCtx.agentId, towerMode: effective }))
      .catch(onUnexpectedError);
  }
}

registerScopedService(
  LifecycleScope.Agent,
  IAgentTowerService,
  AgentTowerService,
  ScopeActivation.OnScopeCreated,
  'tower',
);
