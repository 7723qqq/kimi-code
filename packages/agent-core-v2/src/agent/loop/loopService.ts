import { randomUUID } from 'node:crypto';

import { createLoopHookRegistry } from '@moonshot-ai/core/hook/loop/registry';
import {
  createUserMessage,
  isVacuousContentPart,
  type ContentPart,
  type Message,
  type SystemMessage,
  type ToolDescription as Tool,
  type UserMessage,
} from '@moonshot-ai/core/llm/message';
import { credentialRecovery } from '@moonshot-ai/core/llm/policy/credentials';
import { createLlmRequesterExecution } from '@moonshot-ai/core/llm/policy/policy';
import { createPolicyRegistry, type PolicyRegistry } from '@moonshot-ai/core/llm/policy/registry';
import {
  createStructureRecovery,
  createStructureResolver,
  type StructurePolicyOptions,
} from '@moonshot-ai/core/llm/policy/structure';
import { transportRecovery } from '@moonshot-ai/core/llm/policy/transport';
import type { LlmRequest, LlmRequestModel, ThinkingEffort } from '@moonshot-ai/core/llm/request';
import {
  requesterContents,
  type InitializedLlmRequester,
  type InitializedLlmRequestPart,
  type LlmRequestPart,
} from '@moonshot-ai/core/llm/requester';
import type { LlmNoticeInput, LlmOutcome } from '@moonshot-ai/core/llm/response';
import { emptyUsage } from '@moonshot-ai/core/llm/usage';
import {
  createLoop,
  createMaxStepsHook,
  normalizeLlmOutcome,
  outcomeForError,
  pairedRequestMessages,
  type Loop,
  type LoopEmitted,
  type LoopGate,
  type LoopHold,
  type LoopHoldKind,
  type QuiesceAndCloseOptions,
  type FullLoopLlmRequester,
  type LoopHooks,
  type MessageAppendingEvent,
  type TurnStartingEvent,
} from '@moonshot-ai/core/loop/index';
import {
  completionMessage as coreCompletionMessage,
  type ToolCompletionInput,
} from '@moonshot-ai/core/loop/tool/outcome';

import { IInstantiationService, ref, type LiveRef } from '#/_base/di/instantiation';
import { Disposable, toDisposable, type IDisposable } from '#/_base/di/lifecycle';
import { ScopeActivation, registerScopedService } from '#/_base/di/scope';
import { toErrorMessage } from '#/_base/errors/errorMessage';
import { onUnexpectedError } from '#/_base/errors/unexpectedError';
import { ILogService } from '#/_base/log/log';
import { abortError, isUserCancellation, userCancellationReason } from '#/_base/utils/abort';
import { parseBooleanEnv } from '#/_base/utils/env';
import { AgentSpaceImpl } from '#/agent/agentContext/agentSpace';
import { ContextSpliced } from '#/agent/contextMemory/contextEvents';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import { newMessageId } from '#/agent/contextMemory/messageId';
import { shouldRenderWallTime } from '#/agent/contextMemory/toolResultRender';
import { type ContextMessage, type PromptOrigin } from '#/agent/contextMemory/types';
import { gateImageFormatParts } from '#/agent/media/image-compress';
import { daemonFileRefFromPart } from '#/agent/media/mediaRef';
import { IAgentMediaResolverService } from '#/agent/media/mediaResolver';
import { materializePromptDaemonRefs } from '#/agent/media/promptMediaIntake';
import { ISessionMediaStore } from '#/agent/media/sessionMediaStore';
import { IAgentMicroCompactionService } from '#/agent/microCompaction/microCompaction';
import {
  IAgentProfileService,
  type ApplyProfileOptions,
  type BindAgentInput,
  type ProfileBindingSnapshot,
  type ProfileData,
  type ProfileModelContext,
  type ProfileSetModelResult,
  type ProfileUpdateData,
  type ResolvedAgentProfile,
  type SystemPromptContext,
} from '#/agent/profile/profile';
import { PromptAborted, PromptCompleted, PromptStarted } from '#/agent/prompt/promptEvents';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { IAgentStateService } from '#/agent/state/agentState';
import { restoreTaskCompletions } from '#/features/task/agent/completionRestore';
import { agentTaskInfo } from '#/features/task/agent/handler';
import { IAgentTaskService } from '#/features/task/agent/task';
import { TaskStarted, TaskTerminated } from '#/features/task/agent/taskOps';
import { IAgentTaskOutputService, taskNotificationId } from '#/features/task/agent/taskOutput';
import { TERMINAL_STATUSES } from '#/features/task/agent/types';
import { IAgentToolActivationService } from '#/agent/toolActivation/toolActivation';
import { IAgentToolExecutorService } from '#/agent/toolExecutor/toolExecutor';
import { ToolCallStarted, ToolResultEvent } from '#/agent/toolExecutor/toolExecutorEvents';
import { IBootstrapService } from '#/app/bootstrap/bootstrap';
import { visibilityClientKind } from '#/app/clientKind/clientKind';
import { IConfigService } from '#/app/config/config';
import { IEventService } from '#/app/event/event';
import { IEventBus, ISessionEventBus } from '#/app/event/eventBus';
import { IFileService } from '#/app/file/fileService';
import { IFlagService } from '#/app/flag/flag';
import { IManagedPolicyService, withManagedInstructions } from '#/app/managedPolicy/managedPolicy';
import { IPluginService } from '#/features/plugin/app/plugin';
import { LifecycleScope } from '#/app/scopes';
import { ITelemetryService } from '#/app/telemetry/telemetry';
import { BugIndicatingError, ErrorCodes, Error2, isError2 } from '#/errors';
import { ICompletionGuardService } from '#/features/completionGuard/completionGuard';
import { GoalUpdated } from '#/features/goal/goalOps';
import { IAgentGoalService } from '#/features/goal/goalService';
import type { ModelCapability } from '#/features/providerCatalog/catalog/capability';
import { resolveMaxOutputTokens } from '#/features/providerCatalog/catalog/model/completion-budget';
import type { ModelOverrides } from '#/features/providerCatalog/catalog/model/model.types';
import { getProviderDefinition } from '#/features/providerCatalog/catalog/provider/provider-definition';
import { IProviderCatalogService } from '#/features/providerCatalog/catalog/providerCatalogService';
import { requestModelOf } from '#/features/providerCatalog/catalog/requester';
import { sessionHeaderEntries } from '#/features/providerCatalog/catalog/session-header';
import { THINKING_SECTION } from '#/features/providerCatalog/config/configSection';
import { IProviderDiscoveryService } from '#/features/providerCatalog/config/discovery';
import { wrapSystemReminder } from '#/features/reminder/systemReminder';
import { IAgentToolSelectService } from '#/features/toolSelect/toolSelect';
import { IAgentCacheBreakService } from '#/features/usage/agent/cacheBreak';
import { OrderedHookSlot } from '#/hooks';
import { toCorePart } from '#/llm-adapter/contract/message';
import { MAIN_AGENT_ID } from '#/session/agentLifecycle/agentLifecycle';
import { ISessionRequestAttributionService } from '#/session/requestAttribution/requestAttribution';
import { ISessionRunGate } from '#/session/sessionActivity/sessionRunGate';
import { ISessionAgentProfileCatalog } from '#/session/sessionAgentProfileCatalog/sessionAgentProfileCatalog';
import { ISessionContext } from '#/session/sessionContext/sessionContext';
import { recordPromptVisibility } from '#/session/sessionMetadata/promptMetadata';
import { ISessionMetadata } from '#/session/sessionMetadata/sessionMetadata';
import { IEventDispatcher } from '#/state/eventDispatcher';
import { defineState } from '#/state/state';
import { IWireService } from '#/wire/wire';

import { LOOP_CONTROL_SECTION } from './configSection';
import { CoreLoopEvent } from './coreLoopEvent';
import {
  EMPTY_LOOP_PROMPT,
  contextFromHistoryEntry,
  historyFromContext,
  historyFromContextPreservingToolNotes,
} from './history';
import { LoopJournal } from './journal';
import {
  IAgentLoopSeed,
  IAgentLoopService,
  type LoopCancelOptions,
  type LoopCancelTarget,
  type LoopDetachedTask,
  type LoopErrorHandler,
  type LoopErrorHandlerRegistrationOptions,
  type LoopNotify,
  type LoopNotifyMessage,
  type LoopNotifyHandle,
  type LoopRequestContent,
  type LoopSnapshot,
  type LoopSubmitOptions,
  type LoopSubmitResult,
  type PromptAdmission,
  type PromptCompletion,
  type PromptHandle,
  type PromptLaunchOutcome,
  type PromptLaunchResult,
  type PromptPayload,
  type PromptSnapshot,
  type PromptSubmitContext,
  type PromptWaitMode,
  type PromptWaitOptions,
  type SteerResult,
  type Turn,
  type TurnResult,
} from './loop';
import type { LoopControl } from './loopControlConfig';
import { createManagedInstructionsResolver } from './managedInstructionsPolicy';
import {
  MediaReadCallsHidden,
  loopHiddenReadMediaCallIdsKey,
  registerAgentMediaPolicy,
  registerAgentMediaTools,
} from './mediaPolicy';
import { AgentNotificationProjection } from './notificationProjection';
import { AgentLoopProfileAdapter } from './profileAdapter';
import { AgentPromptProjection } from './promptProjection';
import { createRequestBudgetResolver } from './requestBudget';
import type { RequestConfigSnapshot } from './requesterContract';
import { RequestMetadataTracker, createRequestMetadataResolver } from './requestMetadata';
import { AgentLoopRequestObserver } from './requestObservation';
import { createToolSelectResolver } from '#/features/toolSelect/toolSelectPolicy';
import { TurnCancel, turnKey } from './turnOps';
import { AgentTurnProjection, loopLastRequestIdKey } from './turnProjection';

export type LoopInterruptReason = 'aborted' | 'max_steps' | 'error' | 'steered';

interface ClientPromptAdmission {
  readonly promptId?: string;
  cancellation?: unknown;
}

const KIMI_CODE_INFINITE_RETRY_ENV = 'KIMI_CODE_INFINITE_RETRY';
const REQUEST_CONFIG_SECTIONS: ReadonlySet<string> = new Set([
  LOOP_CONTROL_SECTION,
  THINKING_SECTION,
  'modelOverrides',
]);

export { loopLastRequestIdKey } from './turnProjection';
export const loopDisposingKey = defineState<boolean>('loop.disposing', () => false);

export class AgentLoopService extends Disposable implements IAgentLoopService {
  declare readonly _serviceBrand: undefined;

  private readonly requesterExecution = createLlmRequesterExecution();
  private readonly operationPolicyRegistry = createPolicyRegistry();
  private readonly observer: AgentLoopRequestObserver;
  private readonly requestMetadata: RequestMetadataTracker;
  readonly hooks: IAgentLoopService['hooks'] = {
    onWillBeginStep: new OrderedHookSlot(),
    onDidFinishStep: new OrderedHookSlot(),
    onBeforeSubmitPrompt: new OrderedHookSlot(),
  };

  private readonly errorHandlers: LoopErrorHandler[] = [];
  private readonly clientPromptAdmissions: ClientPromptAdmission[] = [];
  private readonly suppressedTaskNotifications = new Set<string>();
  private readonly promptWaitListeners = new Set<() => void>();
  private taskReconciliation: Promise<void> | undefined;
  readonly loop: Loop;
  private startupGate: LoopGate | undefined;
  private requesterBound = false;
  private released = false;
  private activeGoal = false;
  private readonly beforeStartTasks = new Map<string, () => Promise<void> | void>();
  private beforeStartClosed = false;
  private pendingHistory: readonly Message[] | undefined;
  private replacedHistory: readonly Message[] | undefined;
  private ownSpliceEvent: ContextSpliced | undefined;
  private readyPromise: Promise<void> | undefined;
  private closePromise: Promise<void> | undefined;
  private quiesceClosePromise: Promise<void> | undefined;
  private readonly loopHooks = createLoopHookRegistry({
    readMessages: () => this.loop?.state.messages,
  });
  private readonly journal: LoopJournal;
  private readonly prompts: AgentPromptProjection;
  private readonly turns: AgentTurnProjection;
  private readonly notifications = new AgentNotificationProjection();
  private readonly profileAdapter: AgentLoopProfileAdapter;

  constructor(
    @IAgentContextMemoryService private readonly context: IAgentContextMemoryService,
    @IAgentToolExecutorService private readonly toolExecutor: IAgentToolExecutorService,
    @ref(IAgentLoopSeed) private readonly seed: LiveRef<IAgentLoopSeed>,
    @IConfigService private readonly config: IConfigService,
    @IEventDispatcher private readonly dispatcher: IEventDispatcher,
    @IEventBus private readonly events: IEventBus,
    @ISessionEventBus private readonly sessionBus: ISessionEventBus,
    @IAgentScopeContext private readonly scopeContext: IAgentScopeContext,
    @ITelemetryService private readonly telemetry: ITelemetryService,
    @ISessionMetadata private readonly metadata: ISessionMetadata,
    @IEventService private readonly eventService: IEventService,
    @ISessionContext private readonly sessionContext: ISessionContext,
    @IAgentStateService private readonly states: IAgentStateService,
    @IWireService private readonly wire: IWireService,
    @IInstantiationService private readonly instantiation: IInstantiationService,
    @IProviderCatalogService private readonly providerCatalog: IProviderCatalogService,
    @IBootstrapService private readonly bootstrap: IBootstrapService,
    @ISessionRequestAttributionService attribution: ISessionRequestAttributionService,
    @IAgentProfileService private readonly profile: IAgentProfileService,
    @ISessionAgentProfileCatalog private readonly catalog: ISessionAgentProfileCatalog,
    @IProviderDiscoveryService private readonly discovery: IProviderDiscoveryService,
    @IPluginService private readonly plugins: IPluginService,
    @ISessionRunGate private readonly runGate: ISessionRunGate,
    @ILogService private readonly logger: ILogService,
    @IAgentMediaResolverService private readonly mediaResolver: IAgentMediaResolverService,
    @IAgentTaskOutputService private readonly taskOutputs: IAgentTaskOutputService,
    @IAgentCacheBreakService private readonly cacheBreak: IAgentCacheBreakService,
    @IManagedPolicyService private readonly managedPolicy: IManagedPolicyService,
    @ref(IAgentGoalService) private readonly goal?: LiveRef<IAgentGoalService>,
    @ref(ICompletionGuardService) private readonly completionGuard?: LiveRef<ICompletionGuardService>,
    @ref(IAgentTaskService) private readonly taskService?: LiveRef<IAgentTaskService>,
  ) {
    super();
    this.activeGoal = this.isActiveGoal();
    const space = this.scopeContext.agentContext.space;
    if (space instanceof AgentSpaceImpl) this._register(space._setHistoryProvider(() => historyFromContext(this.history())));
    this.observer = instantiation.createInstance(AgentLoopRequestObserver);
    this.observer.bindLoop(() => ({
      historyRevision: this.historyRevision(),
      infiniteRetry: this.infiniteRetryEnabled,
      toolSelectEnabled: () => this.toolSelect.enabled(),
      profileSystemPrompt: () => this.profile.data().systemPrompt,
    }));
    this.requestMetadata = new RequestMetadataTracker(
      scopeContext,
      dispatcher,
      this.events,
      this.bootstrap.args.nonInteractive === true ? 'non_interactive' : 'interactive',
      attribution,
    );
    this._register(this.requestMetadata);
    this.registerLoopPolicies(this.operationPolicyRegistry);
    this._register(this.config.onDidSectionChange(({ domain }) => {
      if (REQUEST_CONFIG_SECTIONS.has(domain)) this.syncRequester();
    }));
    this._register(this.providerCatalog.onChanged(() => this.syncRequester()));
    this._register(this.events.subscribe(GoalUpdated, (event) => {
      if (event.agentId !== this.scopeContext.agentId) return;
      const active = event.snapshot?.status === 'active';
      if (active === this.activeGoal) return;
      this.activeGoal = active;
      this.syncRequester();
    }));
    const flags = this.instantiation.invokeFunction((accessor) => accessor.get(IFlagService));
    this._register(flags.onDidChangeFlags(() => this.syncRequester()));
    this.journal = new LoopJournal(wire, scopeContext.agentId, dispatcher, { events: this.events, attribution });
    this._register(this.journal);
    this.prompts = new AgentPromptProjection(
      dispatcher,
      scopeContext.agentId,
      (includeCurrent) => this.snapshot().queue.length + (includeCurrent ? 1 : 0),
    );
    this.turns = new AgentTurnProjection({
      commitTurnEnded: (commit) => this.journal.commitTurnEnded(commit),
      dispatcher,
      scopeContext,
      telemetry,
      plugins,
      states,
      logger,
      prompts: this.prompts,
      hooks: this.hooks,
      errorHandlers: this.errorHandlers,
      cancel: (turnId, reason) => this.cancel({ turnId }, reason),
      recordStreamPart: (turnId, step, block) => this.journal.recordStreamPart(turnId, step, block),
    });
    this.loopHooks.addLoopHook(createMaxStepsHook(
      () => this.config.get<LoopControl>(LOOP_CONTROL_SECTION)?.maxStepsPerTurn,
      (event) =>
        this.loop?.state.turn?.bypassMaxSteps === true &&
        (event.step === 1 || event.step === this.loop?.state.turn?.bypassStep),
    ));
    this.loopHooks.addLoopHook({
      point: 'turn.starting',
      hook: (event, signal) => this.turnStarting(event, signal),
    });
    this.loopHooks.addLoopHook({
      point: 'message.appending',
      hook: (event, signal) => this.messageAppending(event, signal),
    });
    this.loopHooks.addLoopHook({
      point: 'step.starting',
      hook: (event) => this.turns.stepStarting(event),
    });
    this.loopHooks.addLoopHook({
      point: 'step.starting',
      hook: (event) => this.completionGuard?.current?.onStepStarting(event),
    });
    this.loopHooks.addLoopHook({
      point: 'step.stopping',
      hook: (event) => this.turns.stepStopping(event),
    });
    this.loopHooks.addLoopHook({
      point: 'step.stopping',
      hook: (event, signal) => this.completionGuard?.current?.onStepStopping(event, signal),
    });
    this.profileAdapter = new AgentLoopProfileAdapter(
      profile,
      dispatcher,
      scopeContext,
      discovery,
      catalog,
      telemetry,
      (value) => {
        const loop = this.loop;
        if (loop === undefined) return;
        if (!this.released) {
          loop.seedProfile({ ...loop.state.profile, systemPrompt: value });
          return;
        }
        loop.setSystemPrompt(value);
      },
      () => this.syncRequester(),
    );
    const snapshot = this.journal.snapshot();
    this.profileAdapter.restore(snapshot);
    const seeded = this.replacedHistory ?? this.pendingHistory;
    const loop = createLoop({
      llmObserver: this.observer,
      shouldQueueTaskNotification: (taskId) => !this.suppressedTaskNotifications.has(taskId),
      hasRunningBackgroundTasks: () => this.hasRunningBackgroundTasks(),
      completionMessage: (input: ToolCompletionInput) => {
        const handler = this.toolExecutor.handlerForCall(input.toolCall.id);
        if (handler?.snapshot().fields.task === undefined) {
          return coreCompletionMessage(input.toolCall, input.outcome, input.result);
        }
        return this.taskOutputs.createCompletion(agentTaskInfo(handler), input.toolCall.id);
      },
      executor: this.toolExecutor.executor,
      onListenerError: (error, event) => {
        this.logger.warn('agent loop listener failed', { error, eventType: event?.type });
      },
      toolContext: () => {
        const context = {
          steerSignal: this.turns.steerSignal,
          requestId: this.turns.requestTrace?.requestId,
          trace: this.turns.requestTrace,
          remind: (message: SystemMessage | UserMessage) => this.remind(message),
        };
        return context;
      },
      input: {
        ...snapshot.input,
        profile: {
          ...snapshot.input.profile,
          systemPrompt: this.getSystemPrompt(),
          ...(snapshot.input.profile?.tools === undefined ? {} : { tools: [...snapshot.input.profile.tools] }),
        },
        messages: seeded === undefined ? snapshot.input.messages : [...seeded],
      },
      hook: this.loopHooks.hook,
    });
    this.loop = loop;
    this.pendingHistory = undefined;
    this.registerLoopPolicies(loop.policy);
    loop.policy.addResolver(
      createManagedInstructionsResolver(() => this.managedPolicy?.instructions ?? ''),
    );
    this.startupGate = loop.acquireGate();
    this.requesterBound = false;
    loop.subscribe((event) => {
      if (event.type === 'tool.started' && event.taskId === undefined) {
        void this.dispatcher.dispatch(new ToolCallStarted({
          agentId: this.scopeContext.agentId,
          origin: 'loop',
          turnId: event.turnId,
          toolCallId: event.toolCall.id,
          name: event.toolCall.name,
          args: event.args,
          display: event.display as never,
        })).catch(onUnexpectedError);
      }
      if (event.type === 'tool.ended' && event.taskId === undefined) {
        const content = event.outcome.message.content;
        const output = content.every((part) => part.type === 'text')
          ? content.map((part) => (part.type === 'text' ? part.text : '')).join('')
          : content;
        void this.dispatcher.dispatch(new ToolResultEvent({
          agentId: this.scopeContext.agentId,
          origin: 'loop',
          turnId: this.loop?.state.turn?.id ?? 0,
          toolCallId: event.toolCallId,
          output,
          isError: event.outcome.type === 'succeeded' ? undefined : true,
        })).catch(onUnexpectedError);
      }
      const enriched = this.turns.enrich(event, this.toolExecutor);
      if (enriched.type !== 'turn.ended' || !this.turns.isActive(enriched.turnId)) {
        this.publishCoreEvent(enriched);
      }
      this.notifications.project(event);
      this.turns.project(enriched, loop);
      this.projectTaskEvent(enriched);
      this.journal.append(enriched);
      this.prompts.project(enriched);
      if (enriched.type === 'turn.ended') {
        this.completionGuard?.current?.clearTurn(enriched.turnId);
      }
      if ((event.type === 'tool.async_ended' || (event.type === 'tool.ended' && !event.detached)) && event.taskId !== undefined) {
        this.toolExecutor.release(event.taskId);
      }
    });
    this._register(this.events.subscribe(ContextSpliced, (event) => {
      if (event.agentId !== this.scopeContext.agentId) return;
      if (event === this.ownSpliceEvent) return;
      this.adoptExternalContext();
    }));
    if (this.profile.onDidDispatchChange !== undefined) {
      this._register(this.profile.onDidDispatchChange((event) => {
        this.profileAdapter.applyExternalEvent(event);
      }));
    }
    this._register(
      this.toolExecutor.registerHook({
        afterExecute: (context) => {
          const delivery = context.fields['delivery'] as
            | {
                readonly kind: string;
                readonly message: {
                  readonly content: readonly unknown[];
                  readonly origin?: unknown;
                };
              }
            | undefined;
          if (delivery === undefined) return;
          context.set({ delivery: undefined });
          if (delivery.kind === 'steer') {
            this.submit(
              {
                role: 'user',
                content: delivery.message.content.map((part) => toCorePart(part as never)),
                attributes: { origin: delivery.message.origin as PromptOrigin | undefined },
              },
              { steerIfActive: true },
            );
          }
        },
      }),
    );
    this.states.contributeState(turnKey);
    this.states.contributeState(loopLastRequestIdKey);
    this.states.contributeState(loopDisposingKey);
    this.states.contributeState(loopHiddenReadMediaCallIdsKey);
    this._register(this.dispatcher.afterRestore('loop.profile', async () => {
      this.profileAdapter.restore(this.journal.snapshot());
      await this.profileAdapter.afterRestore();
      const active = this.isActiveGoal();
      if (active !== this.activeGoal) {
        this.activeGoal = active;
        this.syncRequester();
      }
    }));
    this._register(this.catalog.onDidChange(() => {
      void this.profileAdapter.refreshBoundSubagentAllowlist().catch(() => {});
    }));
    this._register(this.discovery.onDidRetireModel(({ from, to }) => {
      if (this.profileAdapter.snapshot().modelAlias === from) void this.profileAdapter.setModel(to).catch(() => {});
    }));
    this._register(toDisposable(() => this.turns.close(abortError('Agent loop disposed'))));
  }

  get requester(): FullLoopLlmRequester {
    return this.createDynamicRequester();
  }

  private createDynamicRequester(parts: readonly LlmRequestPart[] = []): FullLoopLlmRequester {
    const resolveBase = (): FullLoopLlmRequester => {
      const loop = this.loop;
      if (loop !== undefined && this.released) return loop.requester;
      try {
        return this.bindRequester(this.requestConfigSnapshot())
          .with({ policy: this.operationPolicyRegistry.asPolicy() }) as FullLoopLlmRequester;
      } catch (error) {
        return createThrowingRequester(error);
      }
    };
    const prepare = (base: FullLoopLlmRequester, rest: LlmRequestPart): FullLoopLlmRequester => {
      let current = base;
      for (const part of parts) current = current.with(part as never);
      return current.with(rest as never) as FullLoopLlmRequester;
    };
    return {
      [requesterContents]: {},
      with: ((part: LlmRequestPart) =>
        this.createDynamicRequester([...parts, part])) as FullLoopLlmRequester['with'],
      request: (rest) => prepare(resolveBase(), rest).request({}),
      generate: async (rest, control) => {
        const prepared = prepare(resolveBase(), rest);
        const builtRequest = prepared.request({});
        const observation = this.observer.start(builtRequest);
        let outcome: LlmOutcome;
        try {
          outcome = normalizeLlmOutcome(
            await prepared.generate(
              {},
              {
                ...control,
                onAttempt: (attemptRequest, info) => {
                  observation.attempt(attemptRequest, info);
                  control.onAttempt?.(attemptRequest, info);
                },
                onEvent: (event) => {
                  observation.event(event);
                  control.onEvent?.(event);
                },
              },
            ),
          );
        } catch (error) {
          outcome = outcomeForError(control.signal, error);
        }
        observation.settle(outcome, control.signal);
        return outcome;
      },
    };
  }

  private get disposing(): boolean {
    return this.states.get(loopDisposingKey);
  }

  private beginClose(): void {
    if (this.disposing) return;
    this.states.set(loopDisposingKey, true);
    this.wire.beginClose?.();
  }

  get hasPersistedState(): boolean {
    const snapshot = this.journal.snapshot();
    const inbox = snapshot.input.inbox;
    return (
      snapshot.profileBound ||
      (snapshot.input.messages?.length ?? 0) > 0 ||
      (inbox?.normal?.length ?? 0) > 0 ||
      (inbox?.notify?.length ?? 0) > 0 ||
      (inbox?.remind?.length ?? 0) > 0 ||
      (snapshot.input.nextTurnId ?? 0) > 0 ||
      snapshot.input.unfinished !== undefined
    );
  }

  beforeStart(id: string, task: () => Promise<void> | void): IDisposable {
    if (this.beforeStartClosed) {
      throw new BugIndicatingError(`beforeStart("${id}") must be registered before loop start`);
    }
    if (this.beforeStartTasks.has(id)) {
      throw new BugIndicatingError(`duplicate beforeStart registration "${id}"`);
    }
    this.beforeStartTasks.set(id, task);
    return toDisposable(() => {
      if (!this.beforeStartClosed) this.beforeStartTasks.delete(id);
    });
  }

  ready(): Promise<void> {
    if (this.released) return Promise.resolve();
    this.readyPromise ??= this.startLoop();
    return this.readyPromise;
  }

  baselineTools(): readonly Tool[] {
    return this.loop?.state.profile.tools ?? this.activeToolDescriptions();
  }

  settledTools(): readonly Tool[] | undefined {
    return this.loop?.state.profile.tools;
  }

  private activeToolDescriptions(): readonly Tool[] {
    return this.instantiation.invokeFunction((accessor) => accessor.get(IAgentToolActivationService).activeToolDescriptions());
  }

  private get toolSelect(): IAgentToolSelectService {
    return this.instantiation.invokeFunction((accessor) => accessor.get(IAgentToolSelectService));
  }

  private get microCompaction(): IAgentMicroCompactionService {
    return this.instantiation.invokeFunction((accessor) =>
      accessor.get(IAgentMicroCompactionService),
    );
  }

  data(): ProfileData {
    return this.profileAdapter.data();
  }

  getSystemPrompt(): string {
    return this.profileAdapter.getSystemPrompt();
  }

  getAgentsMdWarning(): string | undefined {
    return this.profileAdapter.getAgentsMdWarning();
  }

  getManagedFallbackWarnings(): readonly string[] {
    return this.profileAdapter.getManagedFallbackWarnings();
  }

  getModel(): string {
    return this.profileAdapter.getModel();
  }

  getEffectiveThinkingLevel(): ThinkingEffort {
    return this.profileAdapter.getEffectiveThinkingLevel();
  }

  resolveModelContext(): ProfileModelContext {
    return this.profileAdapter.resolveModelContext();
  }

  resolveRequestParams(): InitializedLlmRequestPart {
    return this.profileAdapter.resolveRequestParams();
  }

  getModelCapabilities(): ModelCapability {
    return this.profileAdapter.getModelCapabilities();
  }

  getModelProviderType(alias?: string): string | undefined {
    return this.profileAdapter.getModelProviderType(alias);
  }

  getMaxOutputSize(): number | undefined {
    return this.profileAdapter.getMaxOutputSize();
  }

  resolveMaxOutputTokens(maxOutputSize?: number): LlmRequestModel['maxOutputTokens'] {
    return resolveMaxOutputTokens({
      maxOutputSize: maxOutputSize ?? this.getMaxOutputSize(),
      maxCompletionTokensCap: this.config.get<ModelOverrides>('modelOverrides')?.maxCompletionTokens,
    });
  }

  private isActiveGoal(): boolean {
    return (
      this.scopeContext.agentId === MAIN_AGENT_ID &&
      this.goal?.current?.getGoal().goal?.status === 'active'
    );
  }

  requestConfigSnapshot(profile = this.profileAdapter.snapshot()): RequestConfigSnapshot {
    const requestParams = this.profile.resolveRequestParams(profile);
    const params =
      this.activeGoal &&
      requestParams.model !== undefined &&
      requestParams.model.thinking !== undefined
        ? {
            ...requestParams,
            model: {
              ...requestParams.model,
              thinking: {
                ...requestParams.model.thinking,
                persistent: true,
              },
            },
          }
        : requestParams;
    return {
      resolved: this.profile.resolveModelContext(profile),
      params,
      systemPrompt: this.profile.getSystemPrompt(profile),
      maxCompletionTokensCap: this.config.get<ModelOverrides>('modelOverrides')?.maxCompletionTokens,
    };
  }

  private bindRequester(config: RequestConfigSnapshot): InitializedLlmRequester {
    const resolved = config.resolved;
    const model = this.providerCatalog.get(resolved.modelAlias);
    const maxOutputTokens = this.resolveMaxOutputTokens(resolved.maxOutputSize);
    const spec = {
      ...model.spec,
      maxContextSize: resolved.model.maxContextSize,
      maxInputSize: resolved.model.maxInputSize,
    };
    const sessionHeaders = sessionHeaderEntries(
      { ...model.endpoint.headers, ...config.params.endpoint?.headers },
      this.sessionContext.sessionId,
    );
    const params: InitializedLlmRequestPart = {
      ...config.params,
      model: {
        ...config.params.model,
        spec,
        ...(maxOutputTokens === undefined ? {} : { maxOutputTokens }),
      },
      endpoint: {
        ...config.params.endpoint,
        headers: { ...config.params.endpoint?.headers, ...sessionHeaders },
      },
    };
    return this.providerCatalog.createRequester(
      model,
      params,
      this.requesterExecution,
    ).with({
      content: { messages: [] },
      profile: { systemPrompt: config.systemPrompt },
      ...(config.maxCompletionTokensCap !== undefined && config.maxCompletionTokensCap <= 0
        ? { protocol: { options: { maxCompletionTokensCap: config.maxCompletionTokensCap } } }
        : {}),
      attributes: {
        modelAlias: resolved.modelAlias,
        providerType: model.providerType,
      },
      policy: {
        retry: {
          maxAttemptsPerStep: this.config.get<LoopControl>(LOOP_CONTROL_SECTION)?.maxAttemptsPerStep,
          infiniteRetry: this.infiniteRetryEnabled,
        },
      },
    });
  }

  private structurePolicy(): StructurePolicyOptions {
    return {
      renderWallTime: shouldRenderWallTime,
      onRepair: (notices: readonly LlmNoticeInput[]) => this.observer.reportProjectionRepairs(notices),
      compact: (messages) =>
        this.microCompaction.compact(messages as readonly ContextMessage[]) as readonly Message[],
    };
  }

  private registerLoopPolicies(policy: PolicyRegistry): void {
    const structurePolicy = this.structurePolicy();
    policy.addRecovery(credentialRecovery);
    policy.addRecovery(transportRecovery);
    policy.addRecovery(createStructureRecovery(structurePolicy));
    policy.addResolver(createToolSelectResolver(() => this.toolSelect));
    registerAgentMediaTools(policy, undefined, {
      getHiddenCallIds: () => new Set(this.states.get(loopHiddenReadMediaCallIdsKey)),
      onHide: (callIds) => {
        void this.dispatcher
          .dispatch(
            new MediaReadCallsHidden({
              agentId: this.scopeContext.agentId,
              callIds,
            }),
          )
          .catch(onUnexpectedError);
      },
    });
    policy.addResolver(createStructureResolver(structurePolicy));
    registerAgentMediaPolicy(policy, this.mediaResolver);
    policy.addResolver(createRequestBudgetResolver({ config: this.config, logger: this.logger }));
    policy.addResolver(createRequestMetadataResolver(
      this.requestMetadata,
      (request) => this.wantsRequestMetadata(request),
    ));
  }

  private wantsRequestMetadata(request: LlmRequest): boolean {
    const providerType = request.attributes?.providerType;
    if (providerType === undefined) return false;
    return (
      getProviderDefinition(providerType, requestModelOf(request).protocol)?.requestMetadata ===
      true
    );
  }

  private syncRequester(): void {
    if (!this.released) return;
    const loop = this.loop;
    if (loop === undefined) return;
    let requester: FullLoopLlmRequester | undefined;
    let failure: unknown;
    try {
      const config = this.requestConfigSnapshot();
      this.turns.thinkingEffort = config.resolved.thinkingLevel;
      requester = this.bindRequester(config) as FullLoopLlmRequester;
    } catch (error) {
      failure = error;
      this.logger.error('agent loop requester sync failed', { error });
    }
    if (requester !== undefined) {
      this.requesterBound = true;
      loop.setRequester(requester);
      return;
    }
    if (!this.requesterBound) loop.setRequester(createThrowingRequester(failure));
  }

  hasModel(): boolean {
    return this.profileAdapter.hasModel();
  }

  isRunnable(): boolean {
    return this.profileAdapter.isRunnable();
  }

  hasProvider(): boolean {
    return this.profileAdapter.hasProvider();
  }

  getActiveToolNames(): readonly string[] | undefined {
    return this.profileAdapter.getActiveToolNames();
  }

  bindingSnapshot(): ProfileBindingSnapshot {
    return this.profileAdapter.snapshot();
  }

  setProfile(profile: ProfileBindingSnapshot): Promise<void> {
    return this.profileAdapter.setProfile(profile);
  }

  bindProfile(input: BindAgentInput): Promise<void> {
    return this.profileAdapter.bindProfile(input);
  }

  applyBindingSnapshot(profile: ProfileBindingSnapshot): Promise<void> {
    return this.profileAdapter.applyBindingSnapshot(profile);
  }

  useProfile(profile: ResolvedAgentProfile, context: SystemPromptContext): void {
    this.profileAdapter.useProfile(profile, context);
  }

  applyProfile(profile: ResolvedAgentProfile, options?: ApplyProfileOptions): Promise<void> {
    return this.profileAdapter.applyProfile(profile, options);
  }

  update(changed: ProfileUpdateData): void {
    this.profileAdapter.update(changed);
  }

  setModel(alias: string): Promise<ProfileSetModelResult> {
    this.runGate.begin();
    return this.profileAdapter.setModel(alias);
  }

  setThinking(level: string): void {
    this.runGate.begin();
    this.profileAdapter.setThinking(level);
  }

  republishStatus(): void {
    this.profileAdapter.republishStatus();
  }

  addActiveTool(name: string): void {
    this.profileAdapter.addActiveTool(name);
  }

  removeActiveTool(name: string): void {
    this.profileAdapter.removeActiveTool(name);
  }

  history(): readonly ContextMessage[] {
    return this.turns.history(this.rawHistory(), this.loop?.state.danglingToolCallIds);
  }

  rawHistory(): readonly Message[] {
    if (this.replacedHistory !== undefined) return this.replacedHistory;
    if (this.pendingHistory !== undefined) return this.pendingHistory;
    const source = this.loop.state.messages;
    if (source.length > 0) return source;
    const context = this.instantiation.invokeFunction((accessor) =>
      accessor.get(IAgentContextMemoryService),
    ).get();
    return context.length === 0 ? [] : historyFromContext(context);
  }

  previewRequestContent(): LoopRequestContent {
    return {
      systemPrompt: withManagedInstructions(
        this.loop?.state.profile.systemPrompt || this.getSystemPrompt(),
        this.managedPolicy?.instructions ?? '',
      ),
      tools: this.baselineTools(),
      messages: pairedRequestMessages(this.rawHistory(), this.loop?.state.danglingToolCallIds),
    };
  }

  historyRevision(): number {
    return this.loop.historyRevision;
  }

  private adoptExternalContext(): void {
    const loop = this.loop;
    if (loop === undefined || loop.state.resetting) return;
    const context = this.instantiation
      .invokeFunction((accessor) => accessor.get(IAgentContextMemoryService))
      .get();
    const messages = loop.state.messages;
    const normalized = historyFromContextPreservingToolNotes(context).filter(
      (message) => !isVacuousPartialAssistant(message),
    );
    const merged: Message[] = [];
    const deferredMidHistory: Message[] = [];
    const hasAssistantReply = messages.some((message) => message.role === 'assistant');
    let cursor = 0;
    let subsequence = true;
    for (const message of messages) {
      while (cursor < normalized.length) {
        const candidate = normalized[cursor];
        if (candidate !== undefined && sameContextMessage(message, candidate)) break;
        if (candidate !== undefined) {
          if (hasAssistantReply) deferredMidHistory.push(candidate);
          else merged.push(candidate);
        }
        cursor += 1;
      }
      if (cursor === normalized.length) {
        subsequence = false;
        break;
      }
      merged.push(message);
      cursor += 1;
    }
    if (subsequence) {
      while (cursor < normalized.length) {
        const candidate = normalized[cursor];
        if (candidate !== undefined) merged.push(candidate);
        cursor += 1;
      }
      merged.push(...deferredMidHistory);
      if (merged.length !== messages.length) {
        const ack = loop.setContext(merged, 'append');
        if (ack?.type === 'context.settled') this.replacedHistory = undefined;
      }
      return;
    }
    if (loop.state.turn !== undefined) return;
    const known = new Set(messages.map(messageSignature));
    const missing = normalized.filter((message) => !known.has(messageSignature(message)));
    if (missing.length === 0) return;
    this.replacedHistory = undefined;
    loop.setContext([...messages, ...missing], 'compaction');
  }

  replaceHistory(messages: readonly Message[], reason?: string, onAccepted?: () => void): boolean {
    const previous = this.history();
    this.replacedHistory = [...messages];
    if (!this.released) {
      this.replacedHistory = [...messages];
      const splice = new ContextSpliced({
        agentId: this.scopeContext.agentId,
        start: 0,
        deleteCount: previous.length,
        messages: messages.map((message) => contextFromHistoryEntry(message)),
      });
      this.ownSpliceEvent = splice;
      void this.dispatcher.dispatch(splice).finally(() => {
        if (this.ownSpliceEvent === splice) this.ownSpliceEvent = undefined;
      }).catch(onUnexpectedError);
      onAccepted?.();
      return this.loop?.setContext([...messages], reason)?.type === 'context.settled';
    }
    const ack = this.loop?.setContext([...messages], reason);
    if (ack?.type !== 'context.settled') return false;
    onAccepted?.();
    if (reason !== 'compaction') {
      const splice = new ContextSpliced({
        agentId: this.scopeContext.agentId,
        start: 0,
        deleteCount: previous.length,
        messages: this.history(),
      });
      this.ownSpliceEvent = splice;
      void this.dispatcher.dispatch(splice).finally(() => {
        if (this.ownSpliceEvent === splice) this.ownSpliceEvent = undefined;
      }).catch(onUnexpectedError);
    }
    return true;
  }

  private async startLoop(): Promise<void> {
    if (this.released || this.disposing) return;
    const lease = this.runGate.tryAcquire();
    this.beforeStartClosed = true;
    const tasks = [...this.beforeStartTasks.values()];
    this.beforeStartTasks.clear();
    let completions: readonly UserMessage[] = [];
    if (lease !== undefined) {
      tasks.push(async () => {
        completions = await this.restorePendingTaskCompletions();
      });
    }
    try {
      const runBarrierTask = (task: () => Promise<void> | void): Promise<void> => {
        try {
          return Promise.resolve(task());
        } catch (error) {
          return Promise.reject(error instanceof Error ? error : new Error(String(error)));
        }
      };
      const settled = await Promise.allSettled(tasks.map(runBarrierTask));
      for (const result of settled) {
        if (result.status === 'rejected') throw result.reason;
      }
      if (this.disposing) return;
      const loop = this.loop;
      const initialTools = this.seed.current?.initialTools;
      const tools = initialTools ?? loop.state.profile.tools ?? this.activeToolDescriptions();
      if (this.disposing) return;
      this.released = true;
      this.syncRequester();
      loop.seedProfile({
        systemPrompt: this.getSystemPrompt(),
        tools: [...tools],
      });
      this.startupGate?.dispose();
      this.startupGate = undefined;
      for (const completion of completions) loop.recordNotification(completion);
      if (loop.state.status === 'interrupted') loop.resume();
      else if (loop.state.inbox.normal.length > 0 || loop.state.inbox.notify.length > 0) loop.start();
      if (initialTools !== undefined) this.journal.settleTools(tools);
      await this.taskReconciliation;
    } finally {
      lease?.release();
    }
  }

  private restorePendingTaskCompletions(seededMessages?: readonly Message[]): Promise<readonly UserMessage[]> {
    const loop = this.loop;
    const inbox = loop.state.inbox;
    return restoreTaskCompletions({
      wire: this.wire,
      agentId: this.scopeContext.agentId,
      taskOutputs: this.taskOutputs,
      messages: seededMessages ?? loop.state.messages,
      pending: [...inbox.notify, ...inbox.remind],
      isLive: (taskId) => this.toolExecutor.handler(taskId)?.snapshot().status === 'running',
    });
  }

  private scheduleTaskReconciliation(seededMessages?: readonly Message[]): void {
    const previous = this.taskReconciliation ?? Promise.resolve();
    this.taskReconciliation = previous
      .then(() => this.reconcileTasks(seededMessages))
      .catch((error: unknown) => {
        this.logger.error('background task reconciliation failed', { error });
      });
  }

  private async reconcileTasks(seededMessages?: readonly Message[]): Promise<void> {
    const loop = this.loop;
    let completions: readonly UserMessage[] = [];
    for (let attempt = 0; ; attempt += 1) {
      try {
        const snapshot = this.journal.snapshot();
        this.profileAdapter.restore(snapshot);
        const taskHistory = this.instantiation.invokeFunction((accessor) => accessor.get(IAgentTaskService));
        await taskHistory.reconcile();
        completions = await this.restorePendingTaskCompletions(seededMessages);
        break;
      } catch (error) {
        if (!isError2(error) || error.code !== ErrorCodes.RECORDS_WRITE_FAILED || attempt >= 2) throw error;
        await this.wire.settled();
      }
    }
    for (const completion of completions) loop.recordNotification(completion);
    if (loop.state.inbox.normal.length > 0 || loop.state.inbox.notify.length > 0) loop.start();
  }

  private get infiniteRetryEnabled(): boolean {
    return parseBooleanEnv(this.bootstrap.getEnv(KIMI_CODE_INFINITE_RETRY_ENV)) === true;
  }

  private hasRunningBackgroundTasks(): boolean {
    const taskService = this.taskService?.current;
    if (taskService === undefined) return false;
    return taskService.list(true).some((task) => task.detached === true);
  }

  private projectTaskEvent(event: LoopEmitted): void {
    if (event.type === 'tool.ended' && event.detached && event.taskId !== undefined) {
      const handler = this.toolExecutor.handler(event.taskId);
      if (handler?.snapshot().fields.task !== undefined) {
        const info = agentTaskInfo(handler);
        void this.dispatcher.dispatch(new TaskStarted({
          agentId: this.scopeContext.agentId,
          info: { ...info, status: 'running', endedAt: null },
        })).catch(onUnexpectedError);
      }
      return;
    }
    if (event.type !== 'tool.async_ended' || event.taskId === undefined) return;
    const handler = this.toolExecutor.handler(event.taskId);
    if (handler?.snapshot().fields.task === undefined) {
      if (this.suppressedTaskNotifications.delete(event.taskId)) this.dropTaskNotification(event.taskId);
      return;
    }
    const current = agentTaskInfo(handler);
    const info = event.outcome.type === 'aborted'
      ? { ...current, status: 'killed' as const }
      : event.outcome.type === 'failed' && current.status !== 'timed_out'
        ? { ...current, status: 'failed' as const }
        : current;
    void this.dispatcher.dispatch(new TaskTerminated({ agentId: this.scopeContext.agentId, info })).catch(onUnexpectedError);
    if (this.suppressedTaskNotifications.delete(info.taskId)) this.dropTaskNotification(info.taskId);
  }

  private publishCoreEvent(enriched: LoopEmitted): void {
    let cache: CoreLoopEvent['cache'];
    let cacheBreak: CoreLoopEvent['cacheBreak'];
    if (enriched.type === 'llm.ended' && enriched.outcome.type === 'done') {
      cache = this.observer.lastTurnCache();
      const usage = enriched.outcome.usage ?? emptyUsage();
      cacheBreak = this.cacheBreak.observe({
        usage,
        cache,
        turnId: enriched.turnId,
        step: enriched.step,
      });
    }
    if (!this.sessionBus.isAgentActive(this.scopeContext.agentContext)) return;
    this.events.publish(
      new CoreLoopEvent({
        agentId: this.scopeContext.agentId,
        event: enriched,
        ...(cache === undefined ? {} : { cache }),
        ...(cacheBreak === undefined ? {} : { cacheBreak }),
      }),
    );
  }

  private dropTaskNotification(taskId: string): void {
    for (const status of TERMINAL_STATUSES) this.dropNotification(taskNotificationId(taskId, status));
  }

  async initializeHistory(messages: readonly Message[]): Promise<void> {
    if (this.history().length > 0 || this.hasPendingRequests()) {
      throw new BugIndicatingError('Loop history initialization requires an empty quiescent loop');
    }
    await this.resetLoop(messages);
    if (!this.replaceHistory(messages, 'fork')) {
      throw new BugIndicatingError('Loop history initialization was rejected');
    }
  }

  async resetLoop(seededMessages?: readonly Message[]): Promise<void> {
    if (this.disposing) return;
    const loop = this.loop;
    if (loop === undefined) return;
    if (!this.released) {
      const snapshot = this.journal.snapshot();
      this.profileAdapter.restore(snapshot);
      await loop.reset(() => Promise.resolve({
        ...snapshot.input,
        profile: {
          systemPrompt: this.getSystemPrompt(),
          ...(snapshot.input.profile?.tools === undefined ? {} : { tools: [...snapshot.input.profile.tools] }),
        },
        messages: seededMessages === undefined ? snapshot.input.messages : [...seededMessages],
      }));
      this.journal.resetTrackedMessages();
      await this.ready();
      this.requesterExecution.recoveries.clear();
      return;
    }
    if (loop.state.turn !== undefined || loop.state.resetting) {
      throw new BugIndicatingError('Loop reset requires a quiescent loop');
    }
    const minimumNextTurnId = loop.state.nextTurnId;
    const historyRevision = loop.historyRevision + 1;
    const baselineTools = loop.state.profile.tools ?? [];
    await this.taskReconciliation;
    const lease = this.runGate.acquire();
    try {
      await loop.reset(() => {
        const snapshot = this.journal.snapshot();
        this.profileAdapter.restore(snapshot);
        return Promise.resolve({
          ...snapshot.input,
          profile: { systemPrompt: this.getSystemPrompt(), tools: baselineTools },
          messages: seededMessages === undefined ? snapshot.input.messages : [...seededMessages],
          nextTurnId: Math.max(snapshot.input.nextTurnId ?? 0, minimumNextTurnId),
          historyRevision,
        });
      });
      this.journal.resetTrackedMessages();
      this.requesterExecution.recoveries.clear();
      this.syncRequester();
      this.turns.invalidateHistory();
      this.scheduleTaskReconciliation(seededMessages);
      await this.taskReconciliation;
    } finally {
      lease.release();
    }
  }

  close(): Promise<void> {
    if (this.closePromise !== undefined) return this.closePromise;
    this.beginClose();
    const reason = abortError('Agent loop disposed');
    this.prompts.close();
    for (const listener of this.promptWaitListeners) listener();
    this.notifications.close();
    this.turns.close(reason);
    this.closePromise = (async () => {
      try {
        try {
          await this.readyPromise?.catch(() => {
            return;
          });
          await this.taskReconciliation;
        } finally {
          this.loop.flushReminders();
          await this.loop.close();
          await this.turns.drain();
          await this.journal.settled();
          await this.wire.drainPersisted();
          await this.wire.flush();
        }
      } finally {
        this.loop.flushReminders();
        await this.loop.close();
        await this.turns.drain();
        await this.journal.settled();
        await this.wire.flush();
      }
    })();
    return this.closePromise;
  }

  override dispose(): void {
    void this.close().catch((error: unknown) => {
      this.logger.error('agent loop close failed', { error });
    });
    super.dispose();
  }

  submit(payload: PromptPayload): Promise<PromptLaunchResult | undefined>;
  submit(input: UserMessage, options?: LoopSubmitOptions): LoopSubmitResult;
  submit(
    input: UserMessage | PromptPayload,
    options?: LoopSubmitOptions,
  ): LoopSubmitResult | Promise<PromptLaunchResult | undefined> {
    if ('input' in input) return this.submitClient(input);
    const origin = input.attributes?.origin as PromptOrigin | undefined;
    const tracked = (input.attributes as { readonly tracked?: boolean } | undefined)?.tracked;
    if (
      origin !== undefined &&
      origin.kind !== 'user' &&
      tracked !== true &&
      (options?.steerIfActive === true || origin.kind === 'injection')
    ) {
      const { id, entry } = this.admit(input);
      if (options?.steerIfActive === true) this.loop.sendNow(entry);
      else this.loop.notify(entry);
      return { id };
    }
    const { id, entry } = this.admit(input);
    this.loop.submit(entry);
    if (options?.steerIfActive === true && this.released && this.loop.state.turn !== undefined) {
      const turn = this.loop.state.turn;
      const pendingEntry = this.loop.state.inbox.normal.find(
        (item) => item.attributes?.promptId === id,
      );
      const merged = pendingEntry === undefined
        ? undefined
        : this.prompts.steer([pendingEntry], turn.id);
      if (merged !== undefined) this.loop.steer([id], merged);
    }
    return { id };
  }

  private async submitClient(payload: PromptPayload): Promise<PromptLaunchResult | undefined> {
    const rejectIfBusy = payload.rejectIfBusy === true;
    const admission = this.beginPromptAdmission(payload.promptId);
    let id: string;
    let wouldQueue: boolean;
    try {
      if (!this.released) await this.ready();
      const status = this.snapshot();
      wouldQueue = status.state === 'running' || status.paused || status.queue.length > 0;
      if (rejectIfBusy && wouldQueue) {
        throw new Error2(ErrorCodes.TURN_AGENT_BUSY, 'another turn is already in progress');
      }
      ({ id } = this.submit({
        role: 'user',
        content: [...payload.input],
        attributes: { promptId: payload.promptId, origin: { kind: 'user' } },
      }));
    } finally {
      admission.dispose();
    }
    if (admission.cancellation !== undefined) {
      this.cancel({ promptId: id }, admission.cancellation);
    }
    this.recordPromptVisibility();
    if (wouldQueue) return undefined;
    return this.launchResult(id);
  }

  async notifyClient(input: LoopNotifyMessage): Promise<SteerResult> {
    this.telemetry.track2('input_steer', { parts: input.content.length });
    if (!this.released) await this.ready();
    const status = this.snapshot();
    const steerable = status.state === 'running';
    const queued = status.state === 'running' || status.paused || status.queue.length > 0;
    const { id } = steerable ? this.sendNow(input) : this.submit(input);
    this.recordPromptVisibility();
    const initial = this.promptSnapshot(id)!;
    if (!steerable && queued) {
      return { prompt_id: id, created_at: initial.createdAt, state: 'queued', steered: false };
    }
    const { snapshot, turn } = await this.waitPrompt(id, 'launched-or-completed');
    if (turn === undefined) {
      if (snapshot.state === 'blocked') {
        return { prompt_id: id, created_at: snapshot.createdAt, state: 'blocked', steered: false };
      }
      if (snapshot.state === 'cancelled') {
        return { prompt_id: id, created_at: snapshot.createdAt, state: 'queued', steered: false };
      }
      throw new Error2(ErrorCodes.INTERNAL, 'Steer failed to launch a turn');
    }
    await turn.ready.catch(() => undefined);
    return {
      turn_id: turn.id,
      prompt_id: id,
      created_at: snapshot.createdAt,
      state: 'running',
      steered: steerable,
    };
  }

  private recordPromptVisibility(): void {
    if (this.scopeContext.agentId !== MAIN_AGENT_ID) return;
    void recordPromptVisibility({
      metadata: this.metadata,
      eventService: this.eventService,
      sessionId: this.sessionContext.sessionId,
      clientKind: visibilityClientKind(this.bootstrap.clientKind),
    });
  }

  private async launchResult(id: string): Promise<PromptLaunchResult | undefined> {
    const turn = await this.waitPrompt(id, 'launched');
    if (turn === undefined) return undefined;
    await turn.ready.catch(() => undefined);
    return turn.id === undefined ? undefined : { turn_id: turn.id };
  }

  private admit(input: UserMessage): { readonly id: string; readonly entry: UserMessage } {
    if (this.disposing) throw abortError('Agent loop disposed');
    if (this.dispatcher.restorePhase === 'ready') {
      void this.ready().catch((error: unknown) => {
        this.logger.error('agent loop start failed', { error });
        this.prompts.failUnsettled();
        return this.close().catch((closeError: unknown) => {
          this.logger.error('agent loop close after a failed start failed', { error: closeError });
        });
      });
    }
    this.runGate.begin();
    const snapshot = this.snapshot();
    return this.prompts.admit(input, snapshot.state === 'running' || snapshot.paused || snapshot.queue.length > 0);
  }

  async steer(promptIds: readonly string[]): Promise<void> {
    if (this.disposing) throw abortError('Agent loop disposed');
    if (promptIds.length === 0) throw new Error2(ErrorCodes.REQUEST_INVALID, 'prompt_ids must not be empty');
    const loop = this.loop;
    if (loop?.state.turn === undefined) throw new Error2(ErrorCodes.PROMPT_NOT_FOUND, 'no active prompt to steer into');
    const activeTurnId = loop.state.turn.id;
    const queued = new Map(loop.state.inbox.normal.map((entry) => [entry.attributes?.promptId, entry] as const));
    const ids = new Set(promptIds);
    if (ids.size !== promptIds.length || ![...ids].every((id) => queued.has(id))) {
      throw new Error2(ErrorCodes.PROMPT_NOT_FOUND, 'one or more prompts are not pending');
    }
    const entries = loop.state.inbox.normal.filter(
      (entry) => entry.attributes?.promptId !== undefined && ids.has(entry.attributes.promptId),
    );
    for (const entry of entries) await this.materializeDaemonRefs(entry);
    const pendingEntries = loop.state.inbox.normal.filter(
      (entry) => entry.attributes?.promptId !== undefined && ids.has(entry.attributes.promptId),
    );
    if (loop.state.turn?.id !== activeTurnId || pendingEntries.length !== ids.size) {
      throw new Error2(ErrorCodes.PROMPT_NOT_FOUND, 'one or more prompts are no longer pending');
    }
    const fifoIds = pendingEntries.flatMap((entry) => {
      const promptId = entry.attributes?.promptId;
      return promptId === undefined ? [] : [promptId];
    });
    const merged = this.prompts.steer(pendingEntries, activeTurnId);
    loop.steer(fifoIds, merged);
  }

  promptSnapshot(id: string): PromptSnapshot | undefined {
    return this.prompts.snapshot(id);
  }

  waitPrompt(id: string, mode: 'launched', options?: PromptWaitOptions): Promise<Turn | undefined>;
  waitPrompt(id: string, mode: 'completed' | 'settled', options?: PromptWaitOptions): Promise<PromptCompletion>;
  waitPrompt(id: string, mode: 'launched-or-completed', options?: PromptWaitOptions): Promise<PromptLaunchOutcome>;
  async waitPrompt(
    id: string,
    mode: PromptWaitMode,
    options: PromptWaitOptions = {},
  ): Promise<Turn | PromptCompletion | PromptLaunchOutcome | undefined> {
    if (this.prompts.snapshot(id) === undefined) {
      throw new Error2(ErrorCodes.PROMPT_NOT_FOUND, `prompt ${id} not found`);
    }
    const signal = options.signal;
    const outcome = await new Promise<PromptLaunchOutcome>((resolve, reject) => {
      let active = true;
      const subscriptions: IDisposable[] = [];
      const dispose = (): void => {
        active = false;
        this.promptWaitListeners.delete(check);
        signal?.removeEventListener('abort', onAbort);
        for (const subscription of subscriptions) subscription.dispose();
      };
      const check = (): void => {
        if (!active) return;
        const snapshot = this.prompts.snapshot(id);
        if (snapshot === undefined) return;
        const turn = this.prompts.launchedTurn(id);
        const completed = this.prompts.completion(id) !== undefined;
        const waitsForCompletion = mode === 'completed' || mode === 'settled';
        if (!completed && (waitsForCompletion || turn === undefined)) return;
        dispose();
        resolve(turn === undefined ? { snapshot } : { snapshot, turn });
      };
      const onAbort = (): void => {
        if (!active) return;
        dispose();
        reject(abortError());
      };
      subscriptions.push(
        this.events.subscribe(CoreLoopEvent, (envelope) => {
          const type = envelope.event.type;
          if (type === 'turn.started' || type === 'turn.ended' || type === 'prompt.canceled') check();
        }),
        this.events.subscribe(PromptStarted, (event) => {
          if (event.promptId === id) check();
        }),
        this.events.subscribe(PromptCompleted, (event) => {
          if (event.promptId === id) check();
        }),
        this.events.subscribe(PromptAborted, (event) => {
          if (event.promptId === id) check();
        }),
      );
      if (signal?.aborted) {
        onAbort();
        return;
      }
      signal?.addEventListener('abort', onAbort, { once: true });
      this.promptWaitListeners.add(check);
      check();
    });
    if (mode === 'launched') return outcome.turn;
    if (mode === 'launched-or-completed') return outcome;
    if (mode === 'settled') {
      await this.turns.drain();
      await this.dispatcher.flush();
      await this.wire.flush();
      if (signal?.aborted) throw abortError();
    }
    return this.prompts.completion(id)!;
  }

  promptHandle(id: string): PromptHandle | undefined {
    return this.prompts.handle(id);
  }

  notify(input: LoopNotifyMessage): LoopSubmitResult;
  notify(note?: LoopNotify): LoopNotifyHandle;
  notify(note: LoopNotify | LoopNotifyMessage = {}): LoopSubmitResult | LoopNotifyHandle {
    if ('role' in note) {
      const { id, entry } = this.admit(note);
      this.loop.notify(entry);
      return { id };
    }
    if (this.disposing) throw abortError('Agent loop disposed');
    const id = note.message?.id ?? newMessageId();
    const entry = createUserMessage(machineUserMessage(note.message).content, {
      promptId: id,
      origin: note.message?.origin,
      bypassMaxSteps: note.bypassMaxSteps === true,
    });
    const admitted = this.admit(entry);
    this.notifications.register(id, note);
    this.loop.notify(admitted.entry);
    const notifications = this.notifications;
    return {
      get dropped() {
        return notifications.isDropped(id);
      },
      drop: () => this.dropNotification(id),
    };
  }

  sendNow(input: LoopNotifyMessage): LoopSubmitResult;
  sendNow(promptIds: readonly string[]): Promise<void>;
  sendNow(input: LoopNotifyMessage | readonly string[]): LoopSubmitResult | Promise<void> {
    if (Array.isArray(input)) return this.sendNowEntries(input);
    const entry = input as LoopNotifyMessage;
    const { id, entry: admitted } = this.admit(entry);
    this.loop.sendNow(admitted);
    return { id };
  }

  private async sendNowEntries(promptIds: readonly string[]): Promise<void> {
    if (this.disposing) throw abortError('Agent loop disposed');
    if (promptIds.length === 0) throw new Error2(ErrorCodes.REQUEST_INVALID, 'prompt_ids must not be empty');
    const loop = this.loop;
    if (loop?.state.turn === undefined) throw new Error2(ErrorCodes.PROMPT_NOT_FOUND, 'no active prompt to send now');
    const activeTurnId = loop.state.turn.id;
    const normal = new Map(loop.state.inbox.normal.map((entry) => [entry.attributes?.promptId, entry] as const));
    const notify = new Set(loop.state.inbox.notify.map((entry) => entry.attributes?.promptId));
    const ids = new Set(promptIds);
    if (ids.size !== promptIds.length || ![...ids].every((id) => normal.has(id) || notify.has(id))) {
      throw new Error2(ErrorCodes.PROMPT_NOT_FOUND, 'one or more prompts are not pending');
    }
    for (const id of ids) {
      const entry = normal.get(id);
      if (entry !== undefined) await this.materializeDaemonRefs(entry);
    }
    const pendingNormal = new Set(loop.state.inbox.normal.map((entry) => entry.attributes?.promptId));
    const pendingNotify = new Set(loop.state.inbox.notify.map((entry) => entry.attributes?.promptId));
    if (loop.state.turn?.id !== activeTurnId || ![...ids].every((id) => pendingNormal.has(id) || pendingNotify.has(id))) {
      throw new Error2(ErrorCodes.PROMPT_NOT_FOUND, 'one or more prompts are no longer pending');
    }
    loop.sendNowQueued(promptIds);
  }

  remind(...messages: readonly Message[]): void {
    if (this.disposing) throw abortError('Agent loop disposed');
    this.loop.remind(...messages);
  }

  flushReminders(): void {
    if (!this.released) return;
    this.loop.flushReminders();
  }

  private dropNotification(id: string): void {
    if (this.notifications.isMaterialized(id) || this.notifications.isDropped(id)) return;
    this.loop.cancel(id);
    this.notifications.drop(id);
  }

  snapshot(): LoopSnapshot {
    const loop = this.loop;
    const machineQueue = loop.state.inbox.normal;
    const inFlight = this.prompts.pendingEntries().filter(
      (entry) => !machineQueue.some((item) => item.attributes?.promptId === entry.attributes?.promptId),
    );
    const queue = [...machineQueue, ...inFlight];
    const notificationCount = loop.state.inbox.notify.length + loop.state.inbox.remind.length;
    const paused = loop.state.hold === 'quiescence' || loop.state.quiescing;
    const snapshot = this.turns.snapshot(loop, queue, notificationCount, paused, this.hasPendingRequests());
    return { ...snapshot, activePromptId: this.prompts.activePrompt()?.id };
  }

  private async materializeDaemonRefs(
    message: { readonly content: readonly ContentPart[] },
    signal?: AbortSignal,
  ): Promise<void> {
    if (!message.content.some((part) => daemonFileRefFromPart(part) !== undefined)) return;
    const files = this.instantiation.invokeFunction((accessor) => accessor.get(IFileService));
    const mediaStore = this.instantiation.invokeFunction((accessor) => accessor.get(ISessionMediaStore));
    await materializePromptDaemonRefs(message.content, { files, mediaStore, signal });
  }

  private async turnStarting(event: TurnStartingEvent, signal: AbortSignal) {
    this.replacedHistory = undefined;
    const pending = this.prompts.prepareTurn(event);
    if (pending === undefined) return undefined;
    const promptMessage: ContextMessage = {
      role: 'user',
      content: [...pending.entry.content],
      toolCalls: [],
      id: pending.entry.attributes?.promptId,
      origin: pending.entry.attributes?.origin as PromptOrigin | undefined,
    };
    const ctx: PromptSubmitContext = {
      promptMessage,
      isSteer: false,
      hookParts: [],
      signal,
      block: false,
    };
    try {
      await this.hooks.onBeforeSubmitPrompt.run(ctx);
      if (ctx.block) {
        this.materializeBlockedPrompt(pending);
        return { type: 'blocked' as const, cause: { by: 'prompt', reason: 'blocked' } };
      }
      await this.materializeDaemonRefs(promptMessage, signal);
      const dynamicContext = this.profile.consumePendingDynamicContext?.();
      const dynamicParts: ContentPart[] =
        dynamicContext !== undefined && dynamicContext.length > 0
          ? [{ type: 'text', text: wrapSystemReminder(dynamicContext) }]
          : [];
      pending.message = {
        ...pending.entry,
        content: [
          ...dynamicParts,
          ...ctx.hookParts,
          ...gateImageFormatParts(promptMessage.content, this.getModelProviderType()),
        ],
      };
      return undefined;
    } catch (error) {
      if (signal.aborted) return { type: 'blocked' as const, cause: { by: 'prompt', reason: 'aborted', message: toErrorMessage(error) } };
      return { type: 'blocked' as const, cause: { by: 'prompt', reason: 'gate_failed', message: toErrorMessage(error) } };
    }
  }

  private materializeBlockedPrompt(pending: { readonly entry: UserMessage }): void {
    const entry = pending.entry;
    if (entry.content.length === 0) return;
    this.context.append({
      role: 'user',
      content: [...entry.content],
      id: entry.attributes?.promptId,
      toolCalls: [],
      origin: entry.attributes?.origin as PromptOrigin | undefined,
    });
  }

  private async messageAppending(event: MessageAppendingEvent, signal: AbortSignal) {
    if (event.item.kind === 'normal') {
      const pending = this.prompts.pending(event.turnId);
      if (pending !== undefined) return { message: { ...event.item.message, content: pending.message.content } };
      return undefined;
    }
    if (event.item.kind === 'notify') {
      await this.materializeDaemonRefs(event.item.message, signal);
      return {
        message: {
          ...event.item.message,
          content: gateImageFormatParts(event.item.message.content, this.getModelProviderType()),
        },
      };
    }
    return undefined;
  }

  beginPromptAdmission(promptId?: string): PromptAdmission {
    const record: ClientPromptAdmission = promptId === undefined ? {} : { promptId };
    this.clientPromptAdmissions.push(record);
    return {
      get cancellation() {
        return record.cancellation;
      },
      dispose: () => {
        const index = this.clientPromptAdmissions.indexOf(record);
        if (index >= 0) this.clientPromptAdmissions.splice(index, 1);
      },
    };
  }

  cancel(target?: LoopCancelTarget, reason?: unknown, options?: LoopCancelOptions): boolean {
    const cancellation = reason ?? userCancellationReason();
    if (target?.promptId === undefined) {
      if (target?.turnId !== undefined) return this.cancelActiveTurn(target.turnId, cancellation, options);
      const awaitingPromptId = this.promptAwaitingItsTurn();
      if (awaitingPromptId !== undefined) return this.cancel({ promptId: awaitingPromptId }, cancellation, options);
      if (this.cancelActiveTurn(undefined, cancellation, options)) return true;
      const admission = this.clientPromptAdmissions.find((candidate) => candidate.cancellation === undefined);
      if (admission === undefined) return false;
      admission.cancellation = cancellation;
      return true;
    }
    const { promptId } = target;
    if (this.prompts.isActive(promptId)) return this.cancelActiveTurn(undefined, cancellation, options);
    const promptSnapshot = this.promptSnapshot(promptId);
    if (promptSnapshot === undefined) {
      const admission = this.clientPromptAdmissions.find((candidate) => candidate.promptId === promptId);
      if (admission !== undefined) {
        admission.cancellation ??= cancellation;
        return true;
      }
    }
    if (
      promptSnapshot === undefined ||
      promptSnapshot.state === 'completed' ||
      promptSnapshot.state === 'failed' ||
      promptSnapshot.state === 'cancelled' ||
      promptSnapshot.state === 'blocked'
    ) {
      throw new Error2(ErrorCodes.PROMPT_NOT_FOUND, `prompt ${promptId} not found`);
    }
    const ack = this.loop.cancel(promptId, { includeStarting: true });
    if (ack?.canceled === true) return true;
    const activeTurnId = this.loop.state.turn?.id;
    if (
      activeTurnId !== undefined &&
      (this.prompts.pending(activeTurnId)?.entry.attributes?.promptId === promptId ||
        this.prompts.entryForTurn(activeTurnId)?.attributes?.promptId === promptId)
    ) {
      return this.cancelActiveTurn(activeTurnId, cancellation, options);
    }
    throw new Error2(ErrorCodes.PROMPT_NOT_FOUND, `prompt ${promptId} not found`);
  }

  detachTool(task: LoopDetachedTask, text?: string): void {
    if (this.disposing) return;
    const completion: LoopDetachedTask['completion'] = (input) => task.completion(input);
    completion.onRejected = async (error) => {
      const current = task.info();
      const info = TERMINAL_STATUSES.has(current.status) ? current : {
        ...current,
        status: 'failed' as const,
        endedAt: Date.now(),
        stopReason: toErrorMessage(error),
      };
      return this.taskOutputs.createCompletion(info, task.toolCallId);
    };
    this.loop?.detachTool(task.toolCallId, text ?? `background task_id=${task.taskId}`, completion);
  }

  abortTool(toolCallId: string, reason?: unknown): void {
    if (this.disposing) return;
    this.loop?.abortTool(toolCallId, reason);
  }

  suppressTaskNotifications(taskIds: readonly string[]): void {
    for (const taskId of taskIds) {
      this.suppressedTaskNotifications.add(taskId);
      this.dropTaskNotification(taskId);
    }
  }

  registerToolBatchStarting(hook: LoopHooks['tool.batch-starting']): IDisposable {
    const id = randomUUID();
    this.loopHooks.addLoopHook({ point: 'tool.batch-starting', hook, id });
    return toDisposable(() => {
      this.loopHooks.remove(id);
    });
  }

  tryAcquireHold(kind: LoopHoldKind): LoopHold | undefined {
    if (this.disposing) throw abortError('Agent loop disposed');
    return this.loop.tryAcquireHold(kind);
  }

  quiesceAndClose(options: QuiesceAndCloseOptions = {}): Promise<void> {
    if (this.quiesceClosePromise !== undefined) return this.quiesceClosePromise;
    if (this.closePromise !== undefined) return this.closePromise;
    this.states.set(loopDisposingKey, true);
    const reason = options.reason ?? abortError('Agent loop disposed');
    const activeTurnId = this.loop.state.turn?.id;
    if (activeTurnId !== undefined) {
      if (this.snapshot().turn?.ending !== true) {
        void this.dispatcher.dispatch(new TurnCancel({
          agentId: this.scopeContext.agentId,
          turnId: activeTurnId,
          target: 'active',
          reason: isUserCancellation(reason) ? 'user_cancelled' : 'aborted',
        })).catch(onUnexpectedError);
      }
      this.turns.abort(activeTurnId, reason);
    }
    const closing = this.loop.quiesceAndClose({ ...options, reason });
    this.quiesceClosePromise = (async () => {
      try {
        await closing;
      } finally {
        await this.close();
      }
    })();
    return this.quiesceClosePromise;
  }

  private promptAwaitingItsTurn(): string | undefined {
    const state = this.loop.state;
    const turnId = state.turn?.id;
    if (turnId !== undefined) return this.prompts.pending(turnId)?.entry.attributes?.promptId;
    for (const entry of state.inbox.normal) {
      const promptId = entry.attributes?.promptId;
      if (promptId !== undefined) return promptId;
    }
    return undefined;
  }

  private cancelActiveTurn(turnId: number | undefined, cancellation: unknown, options?: LoopCancelOptions): boolean {
    const loop = this.loop;
    const activeTurnId = loop.state.turn?.id;
    if (activeTurnId === undefined || (turnId !== undefined && activeTurnId !== turnId)) return false;
    const ending = this.snapshot().turn?.ending === true;
    if (!ending) {
      void this.dispatcher.dispatch(new TurnCancel({
        agentId: this.scopeContext.agentId,
        turnId: activeTurnId,
        target: 'active',
        reason: isUserCancellation(cancellation) ? 'user_cancelled' : 'aborted',
      })).catch(onUnexpectedError);
    }
    this.turns.abort(activeTurnId, cancellation);
    const hasUserContinuation =
      loop.state.inbox.normal.some((entry) => entry.attributes?.origin?.kind === 'user') ||
      loop.state.inbox.notify.some((entry) => entry.attributes?.origin?.kind === 'user');
    loop.abort(cancellation, {
      continue: options?.continue ?? (!isUserCancellation(cancellation) || hasUserContinuation),
    });
    return true;
  }

  private hasPendingRequests(): boolean {
    if (this.disposing) return false;
    return this.loop.state.hasPendingWork;
  }

  async settled(): Promise<TurnResult | undefined> {
    await this.readyPromise;
    await this.taskReconciliation;
    await this.loop.waitForIdle();
    await this.turns.drain();
    await this.wire.flush();
    return this.turns.lastResult;
  }

  continueTurn(reminders: readonly Message[] = []): void {
    if (this.disposing) throw abortError('Agent loop disposed');
    if (
      this.loop.state.hold !== undefined ||
      this.hasPendingRequests() ||
      this.snapshot().paused
    ) {
      throw new Error2(ErrorCodes.SESSION_BUSY, 'Agent loop is currently busy');
    }
    this.runGate.begin();
    const loop = this.loop;
    if (!this.released) return;
    if (reminders.length > 0) loop.remind(...reminders);
    loop.continue({ force: true });
  }

  async retry(): Promise<TurnResult | undefined> {
    if (!this.released) return undefined;
    const previous = this.turns.lastResult;
    this.loop.continue({ force: true });
    await this.settled();
    const result = this.turns.lastResult;
    return result === previous ? undefined : result;
  }

  registerLoopErrorHandler(handler: LoopErrorHandler, options: LoopErrorHandlerRegistrationOptions = {}): IDisposable {
    if (options.before !== undefined && options.after !== undefined) {
      throw new BugIndicatingError('Loop error handler registration cannot specify both before and after');
    }
    this.deleteErrorHandler(handler.id);
    const target = options.before ?? options.after;
    if (target === undefined) {
      this.errorHandlers.push(handler);
    } else {
      const targetIndex = this.errorHandlers.findIndex((entry) => entry.id === target);
      if (targetIndex < 0) throw new BugIndicatingError(`Loop error handler target "${target}" is not registered`);
      const insertAt = options.before !== undefined ? targetIndex : targetIndex + 1;
      this.errorHandlers.splice(insertAt, 0, handler);
    }
    return toDisposable(() => {
      this.deleteErrorHandler(handler.id);
    });
  }

  private deleteErrorHandler(id: string): boolean {
    const index = this.errorHandlers.findIndex((entry) => entry.id === id);
    if (index < 0) return false;
    this.errorHandlers.splice(index, 1);
    return true;
  }
}

function machineUserMessage(message: ContextMessage | undefined): UserMessage {
  if (message === undefined) return EMPTY_LOOP_PROMPT;
  return { role: 'user', content: [...message.content] };
}

registerScopedService(
  LifecycleScope.Agent,
  IAgentLoopService,
  AgentLoopService,
  ScopeActivation.OnScopeCreated,
  'loop',
);

function createThrowingRequester(error: unknown): FullLoopLlmRequester {
  const requester: FullLoopLlmRequester = {
    [requesterContents]: {},
    with: (() => requester) as FullLoopLlmRequester['with'],
    request: () => {
      throw error;
    },
    generate: async () => {
      throw error;
    },
  };
  return requester;
}

function isVacuousPartialAssistant(message: Message): boolean {
  return (
    message.role === 'assistant' &&
    message.attributes?.partial === true &&
    message.toolCalls.length === 0 &&
    message.content.every(isVacuousContentPart)
  );
}

function sameContextMessage(
  left: Message,
  right: {
    readonly role?: string;
    readonly content?: unknown;
    readonly toolCalls?: unknown;
    readonly toolCallId?: string;
  },
): boolean {
  if (left === right) return true;
  return messageSignature(left) === messageSignature(right);
}

function messageSignature(message: {
  readonly role?: string;
  readonly content?: unknown;
  readonly toolCalls?: unknown;
  readonly toolCallId?: string;
}): string {
  return stableJson([message.role, message.content, message.toolCalls ?? [], message.toolCallId]);
}

function stableJson(value: unknown): string {
  return JSON.stringify(value, (_key, item: unknown) => {
    if (item === null || typeof item !== 'object' || Array.isArray(item)) return item;
    return Object.fromEntries(
      Object.entries(item)
        .filter(([, entry]) => entry !== undefined)
        .toSorted(([left], [right]) => left.localeCompare(right)),
    );
  });
}
