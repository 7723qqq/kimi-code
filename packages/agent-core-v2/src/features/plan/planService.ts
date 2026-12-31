import { createHash } from 'node:crypto';
import { randomUUID } from 'node:crypto';
import * as posixPath from 'node:path/posix';
import * as win32Path from 'node:path/win32';

import { IInstantiationService } from '#/_base/di/instantiation';
import { type IDisposable } from '#/_base/di/lifecycle';
import { Service } from '#/_base/di/service';
import { onUnexpectedError } from '#/_base/errors/unexpectedError';
import { generateHeroSlug } from '#/_base/utils/hero-slug';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { IAgentStateService } from '#/agent/state/agentState';
import {
  IAgentPermissionGate,
  type ToolAuthorizationDecision,
} from '#/agent/permissionGate/permissionGate';
import { toPermissionPolicyContext } from '#/agent/permissionPolicy/context';
import { IAgentToolApprovalService, denyToolExecution } from '#/agent/toolApproval/toolApproval';
import { IAgentToolExecutorService, type AgentToolDecisionContext } from '#/agent/toolExecutor/toolExecutor';
import { rejectToolCall } from '#/agent/toolExecutor/toolResult';
import { toolExecutionMetadata } from '#/agent/toolExecutor/toolPrepared';
import { IAgentToolPolicyService } from '#/agent/toolPolicy/toolPolicy';
import { ContextUndone } from '#/agent/undo/undoService';
import { IEventBus } from '#/app/event/eventBus';
import { ITelemetryService } from '#/app/telemetry/telemetry';
import { realpathExistingPrefix } from '#/environment/environment';
import { Error2, ErrorCodes } from '#/errors';
import { PlanModeInjection } from '#/features/plan/injection/planModeInjection';
import { specKey } from '#/features/spec/specOps';
import { IAgentReminderService } from '#/features/reminder/reminderService';
import { IAgentTodoService } from '#/features/todo/todoService';
import { AgentStatusUpdated } from '#/features/usage/agent/usageEvents';
import { IHostEnvironment } from '#/os/interface/hostEnvironment';
import { IHostFileSystem } from '#/os/interface/hostFileSystem';
import { isHostFsNotFound } from '#/os/interface/hostFsErrors';
import { IBlobStore } from '#/persistence/interface/blobStore';
import { MAIN_AGENT_ID } from '#/session/agentLifecycle/agentLifecycle';
import { ISessionContext } from '#/session/sessionContext/sessionContext';
import { IEventDispatcher } from '#/state/eventDispatcher';
import type { ToolStartingDecision } from '@moonshot-ai/core/tool/types';
import type { ToolFileAccess } from '#/tool/toolContract';

import { ExitPlanModeReview } from './exitPlanModeReview';
import { IAgentPlanService, type PlanData, type PlanFileTarget } from './plan';
import { PlanModeCancel, PlanModeEnter, PlanModeExit, planKey, PlanRevision } from './planOps';
import { tryConvertPlanToTodos } from './planToTodoConverter';

const PLAN_READ_ONLY_PROFILES: ReadonlySet<string> = new Set([
  'explore',
  'plan',
  'spec-verifier',
  'draft-reviewer',
]);

export class AgentPlanService extends Service implements IAgentPlanService {
  declare readonly _serviceBrand: undefined;

  private readonly review: ExitPlanModeReview;
  private enterChain: Promise<void> = Promise.resolve();
  private revisionChain: Promise<void> = Promise.resolve();

  constructor(
    @IAgentContextMemoryService private readonly context: IAgentContextMemoryService,
    @IHostEnvironment private readonly hostEnvironment: IHostEnvironment,
    @IHostFileSystem private readonly hostFs: IHostFileSystem,
    @IBlobStore private readonly blobs: IBlobStore,
    @IAgentReminderService reminder: IAgentReminderService,
    @IEventBus eventBus: IEventBus,
    @IEventDispatcher private readonly dispatcher: IEventDispatcher,
    @IAgentScopeContext private readonly agentCtx: IAgentScopeContext,
    @ISessionContext private readonly sessionCtx: ISessionContext,
    @IAgentToolExecutorService toolExecutor: IAgentToolExecutorService,
    @IAgentPermissionGate permissionGate: IAgentPermissionGate,
    @IAgentToolApprovalService private readonly toolApproval: IAgentToolApprovalService,
    @IInstantiationService private readonly instantiation: IInstantiationService,
    @ITelemetryService private readonly telemetry: ITelemetryService,
    @IAgentStateService private readonly agentState: IAgentStateService,
    @IAgentTodoService private readonly todo: IAgentTodoService,
  ) {
    super();
    this.agentState.contributeState(planKey);

    this.review = new ExitPlanModeReview(this, this.toolApproval, telemetry);

    this._register(
      this.dispatcher.afterRestore('plan', () => {
        this.restoreTelemetryMode();
      }),
    );
    this._register(
      eventBus.subscribe(ContextUndone, () => {
        this.restoreTelemetryMode();
        void this.dispatcher
          .dispatch(
            new AgentStatusUpdated({ agentId: this.agentCtx.agentId, planMode: this.isActive }),
          )
          .catch(onUnexpectedError);
      }),
    );

    this._register(new PlanModeInjection(reminder, this, this.context, agentState));
    this._register(this.registerPlanGuard(toolExecutor));
    this._register(
      permissionGate.registerAuthorization((decisionContext) =>
        this.authorizeToolExecution(decisionContext),
      ),
    );
  }

  private registerPlanGuard(toolExecutor: IAgentToolExecutorService): IDisposable {
    return toolExecutor.registerHook({
      starting: (context) => this.guardToolExecution(context),
    });
  }

  private async guardToolExecution(
    context: AgentToolDecisionContext,
  ): Promise<ToolStartingDecision | void> {
    const toolName = context.call.name;
    let plan: PlanData;
    try {
      plan = await this.status();
    } catch (error) {
      onUnexpectedError(error);
      return rejectToolCall(
        context,
        denyToolExecution(
          this.toolApproval.formatDenyMessage(
            'Plan mode status could not be read; tool execution denied.',
          ),
        ),
      );
    }

    if (plan === null) return undefined;

    if (toolName === 'Agent' || toolName === 'AgentSwarm') {
      const denial = delegatedProfileDenial(context.args, PLAN_READ_ONLY_PROFILES);
      if (denial !== undefined) {
        return rejectToolCall(
          context,
          denyToolExecution(this.toolApproval.formatDenyMessage(denial)),
        );
      }
      return undefined;
    }

    if (toolName === 'Write' || toolName === 'Edit') {
      const target = this.planFileTarget(plan.id);
      if (target !== undefined && (await this.writesOnlyPlanFile(context, target))) {
        return undefined;
      }
      return rejectToolCall(
        context,
        denyToolExecution(
          this.toolApproval.formatDenyMessage(planModeWriteDeniedMessage(plan.path)),
        ),
      );
    }

    if (toolName === 'TaskStop') {
      return rejectToolCall(
        context,
        denyToolExecution(
          this.toolApproval.formatDenyMessage(
            'TaskStop is not available in plan mode. Call ExitPlanMode to exit plan mode before stopping a background task.',
          ),
        ),
      );
    }

    if (toolName === 'CronCreate' || toolName === 'CronDelete') {
      return rejectToolCall(
        context,
        denyToolExecution(
          this.toolApproval.formatDenyMessage(
            `${toolName} is not available in plan mode because it would mutate scheduled work that runs after plan exit. Call ExitPlanMode first.`,
          ),
        ),
      );
    }

    return undefined;
  }

  private async authorizeToolExecution(
    context: AgentToolDecisionContext,
  ): Promise<ToolAuthorizationDecision | void> {
    const plan = await this.status();
    if (plan === null) return undefined;
    const toolName = context.call.name;

    if (toolName === 'ExitPlanMode') {
      const decision = await this.review.requestApproval(toPermissionPolicyContext(context));
      if (decision?.kind === 'deny') return decision;
      if (decision?.executionMetadata !== undefined) {
        return { kind: 'approve', final: true, executionMetadata: decision.executionMetadata };
      }
      return undefined;
    }

    if (toolName !== 'Write' && toolName !== 'Edit') return undefined;
    const target = this.planFileTarget(plan.id);
    if (target !== undefined && (await this.writesOnlyPlanFile(context, target))) {
      return { kind: 'approve', final: true };
    }
    return undefined;
  }

  private get isActive(): boolean {
    return this.agentState.get(planKey).active;
  }

  private restoreTelemetryMode(): void {
    const mode = this.isActive
      ? 'plan'
      : this.agentState.has(specKey) && this.agentState.get(specKey).active
        ? 'spec'
        : 'agent';
    this.telemetry.setContext({ mode });
  }

  private createPlanId(): string {
    return generateHeroSlug(randomUUID(), new Set());
  }

  enter(id = this.createPlanId(), createFile = false): Promise<void> {
    const run = this.enterChain.then(() => this.enterOnce(id, createFile));
    this.enterChain = run.catch(onUnexpectedError);
    return run;
  }

  private async enterOnce(id = this.createPlanId(), createFile = false): Promise<void> {
    if (this.agentCtx.agentId !== MAIN_AGENT_ID) {
      throw new Error2(
        ErrorCodes.SESSION_PLAN_MODE_INVALID,
        'Plan mode is only available to the main agent',
      );
    }
    if (this.isActive) {
      throw new Error2(ErrorCodes.SESSION_PLAN_MODE_INVALID, 'Already in plan mode');
    }
    const exitPlanModeActive = this.instantiation.invokeFunction((accessor) =>
      accessor.get(IAgentToolPolicyService).isToolActive('ExitPlanMode'),
    );
    if (!exitPlanModeActive) {
      throw new Error2(
        ErrorCodes.SESSION_PLAN_MODE_INVALID,
        'Plan mode requires the ExitPlanMode tool; enable it before entering plan mode',
      );
    }

    const target = this.planFileTarget(id);
    let enterRecorded = false;
    try {
      if (target !== undefined) {
        await this.ensurePlanDirectory(target);
      }
      await this.dispatcher.dispatch(new PlanModeEnter({ agentId: this.agentCtx.agentId, id }));
      this.telemetry.setContext({ mode: 'plan' });
      enterRecorded = true;
      if (createFile && target !== undefined) {
        await this.writeEmptyPlanFile(target);
      }
    } catch (error) {
      if (enterRecorded) {
        this.cancel(id);
      }
      throw error;
    }
  }

  cancel(id?: string): void {
    void this.dispatcher
      .dispatch(new PlanModeCancel({ agentId: this.agentCtx.agentId, id }))
      .catch(onUnexpectedError);
    this.restoreTelemetryMode();
  }

  async clear(): Promise<void> {
    const state = this.agentState.get(planKey);
    if (!state.active || state.id === undefined) return;
    const target = this.planFileTarget(state.id);
    if (target === undefined) return;
    await this.writeEmptyPlanFile(target);
  }

  async exit(id?: string, approved = false): Promise<void> {
    try {
      if (approved) {
        const snapshot = await this.status().catch((error: unknown) => {
          onUnexpectedError(error);
          return null;
        });
        if (snapshot !== null) {
          await this.seedTodos(snapshot).catch(onUnexpectedError);
        }
      }
      await this.dispatcher.dispatch(new PlanModeExit({ agentId: this.agentCtx.agentId, id }));
    } finally {
      this.restoreTelemetryMode();
    }
  }

  private async seedTodos(planData: PlanData): Promise<void> {
    const outcome = await tryConvertPlanToTodos(planData, this.todo, this.agentCtx.agentContext);
    if (outcome.kind === 'converted') {
      this.telemetry.track2('plan_to_todo_converted', {
        item_count: outcome.count,
      });
    }
  }

  recordRevision(): Promise<void> {
    const run = this.revisionChain.then(() => this.recordRevisionOnce());
    this.revisionChain = run.catch(onUnexpectedError);
    return run;
  }

  private async recordRevisionOnce(): Promise<void> {
    const state = this.agentState.get(planKey);
    if (!state.active || state.id === undefined) return;
    const id = state.id;
    const target = this.planFileTarget(id);
    if (target === undefined) return;
    const content = await target.fs.readText(target.path);
    const bytes = Buffer.from(content, 'utf8');
    const version = (state.revisionCount?.[id] ?? 0) + 1;
    const scope = this.agentCtx.scope();
    const key = `plan/${id}/v${version}.md`;
    await this.blobs.put(scope, key, bytes);
    await this.dispatcher.dispatch(
      new PlanRevision({
        agentId: this.agentCtx.agentId,
        id,
        version,
        key,
        sha256: createHash('sha256').update(bytes).digest('hex'),
        bytes: bytes.byteLength,
      }),
    );
  }

  async status(): Promise<PlanData> {
    const state = this.agentState.get(planKey);
    if (!state.active || state.id === undefined) return null;
    const target = this.planFileTarget(state.id);
    if (target === undefined) {
      return { id: state.id, content: '', path: null };
    }
    let content = '';
    try {
      content = await target.fs.readText(target.path);
    } catch (error) {
      if (!isHostFsNotFound(error)) throw error;
    }
    return {
      id: state.id,
      content,
      path: target.path,
    };
  }

  async resolveFile(
    path: string,
    operation: 'read' | 'write' = 'write',
  ): Promise<PlanFileTarget | undefined> {
    if (path.includes('\0')) return undefined;
    const state = this.agentState.get(planKey);
    if (state.active && state.id !== undefined) {
      const target = this.planFileTarget(state.id);
      if (target.environmentPath.isAbsolute(path) && (await this.isPlanFilePath(target, path)))
        return target;
    }
    if (operation !== 'read') return undefined;
    const target = this.planFileTarget('');
    if (!target.environmentPath.isAbsolute(path)) return undefined;
    const name = target.environmentPath.relative(target.environmentPath.dirname(target.path), path);
    if (!/^[a-z0-9]+(?:-[a-z0-9]+)*\.md$/i.test(name)) return undefined;
    return this.planFileTarget(name.slice(0, -3));
  }

  private planFileTarget(id: string): PlanFileTarget {
    const environmentPath = this.hostEnvironment.pathClass === 'win32' ? win32Path : posixPath;
    const directory = environmentPath.join(
      this.sessionCtx.sessionDir,
      'agents',
      this.agentCtx.agentId,
      'plans',
    );
    return {
      fs: this.hostFs,
      environmentPath: {
        ...environmentPath,
        separator: environmentPath.sep,
        delimiter: environmentPath.delimiter,
      },
      pathClass: this.hostEnvironment.pathClass,
      path: environmentPath.join(directory, `${id}.md`),
    };
  }

  private async writesOnlyPlanFile(
    context: AgentToolDecisionContext,
    target: PlanFileTarget,
  ): Promise<boolean> {
    const execution = toolExecutionMetadata(context.prepared, context.call.name);
    if (execution === undefined) return false;
    const writeAccesses = (execution.accesses ?? []).filter(
      (access): access is ToolFileAccess =>
        access.kind === 'file' &&
        (access.operation === 'write' || access.operation === 'readwrite'),
    );
    if (writeAccesses.length === 0) return false;
    for (const access of writeAccesses) {
      if (await this.isPlanFilePath(target, access.path)) continue;
      return false;
    }
    return true;
  }

  private async isPlanFilePath(target: PlanFileTarget, path: string): Promise<boolean> {
    const normalize = (value: string): string => {
      const normalized = (target.pathClass === 'win32' ? win32Path : posixPath).normalize(value);
      return target.pathClass === 'win32' ? normalized.toLowerCase() : normalized;
    };
    if (normalize(path) === normalize(target.path)) return true;
    const [accessReal, planReal] = await Promise.all([
      canonicalizeExistingPrefix(target, path),
      canonicalizeExistingPrefix(target, target.path),
    ]);
    return normalize(accessReal) === normalize(planReal);
  }

  private async writeEmptyPlanFile(target: PlanFileTarget): Promise<void> {
    await this.ensurePlanDirectory(target);
    await target.fs.writeText(target.path, '');
  }

  private async ensurePlanDirectory(target: PlanFileTarget): Promise<void> {
    await target.fs.mkdir(target.environmentPath.dirname(target.path), { recursive: true });
  }
}

function delegatedProfileDenial(args: unknown, allowed: ReadonlySet<string>): string | undefined {
  if (typeof args !== 'object' || args === null) {
    return 'Delegation in plan mode requires a read-only subagent profile (explore, plan, spec-verifier, or draft-reviewer).';
  }
  const record = args as Record<string, unknown>;
  if (record['resume'] !== undefined || record['resume_agent_ids'] !== undefined) {
    return 'Resuming a subagent is not available in plan mode because its profile may write files. Start a read-only explore or plan subagent instead.';
  }
  const profile = record['subagent_type'];
  if (typeof profile !== 'string' || !allowed.has(profile)) {
    const names = [...allowed].join(', ');
    return `Delegation in plan mode is limited to read-only profiles (${names}). Use subagent_type set to one of those profiles.`;
  }
  return undefined;
}

async function canonicalizeExistingPrefix(target: PlanFileTarget, path: string): Promise<string> {
  try {
    return await realpathExistingPrefix(target.fs, target.environmentPath, path, isHostFsNotFound);
  } catch {
    return path;
  }
}

function planModeWriteDeniedMessage(planFilePath: string | null): string {
  const target =
    planFilePath === null || planFilePath.length === 0
      ? '(no plan file selected yet)'
      : planFilePath;
  return (
    `Plan mode is active. You may only write to the current plan file: ${target}. ` +
    'Call ExitPlanMode to exit plan mode before editing other files.'
  );
}

export { AgentPlanService as Plan };
