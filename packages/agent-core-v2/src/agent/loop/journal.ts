import { randomUUID } from 'node:crypto';
import { freeze } from 'immer';

import type { IDisposable } from '#/_base/di/lifecycle';
import { toKimiErrorPayload } from '#/errors';
import type { ToolInputDisplay } from '#/tool/toolInputDisplay';
import type { IWireService } from '#/wire/wire';
import { normalizeLegacyTurnSteerRecords } from '#/wire/human';
import { WireTurnClock } from '#/wire/turnClock';
import type { WireRecord } from '#/wire/record';
import { dehydrateLoopJournalRecord } from '#/wire/dehydrate';
import type { IEventDispatcher } from '#/state/eventDispatcher';
import type { IEventBus } from '#/app/event/eventBus';
import type { ISessionRequestAttributionService } from '#/session/requestAttribution/requestAttribution';
import {
  ContextAppendLoopEvent,
  ContextAppendMessage,
  ContextClear,
  ContextReplace,
} from '#/agent/contextMemory/contextEvents';
import type { ContextMessage, PromptOrigin } from '#/agent/contextMemory/types';
import type { ProfileBindingSnapshot } from '#/agent/profile/profile';
import {
  EMPTY_LOOP_PROFILE,
  reduceLoopConfigUpdate,
  reduceLoopProfileBind,
  reduceLoopActiveTools,
} from '#/agent/profile/profileOps';
import { applyContextCompactionRecord } from '#/agent/contextMemory/contextOps';
import { cutTurnUndo, wireLinesOf } from '#/agent/undo/turnUndo';
import {
  foldAppendMessage,
  foldLoopEvent,
  foldSettle,
  resetFold,
  type LoopRecordedEvent,
} from '#/agent/contextMemory/loopEventFold';
import type { KimiErrorPayload } from '#/_base/errors/serialize';
import type { AssistantMessage, Message, ToolDescription, UserMessage } from '@moonshot-ai/core/llm/message';
import { toPublicUsage } from '@moonshot-ai/core/llm/usage';
import type { LlmTiming } from '@moonshot-ai/core/llm/response';


import { CoreLoopEvent, isTurnStartingBlocked, turnOutcomeReason, turnStartingBlockedError } from './coreLoopEvent';
import { contextFromHistoryEntry, historyFromContextPreservingToolNotes } from './history';
import type { TurnResult } from './loop';
import { ToolsSettled, TurnCancel, TurnEnded, TurnPrompt, turnInterruptReason, type TurnReplyModel } from './turnOps';
import type {
  LoopEmitted,
  LoopInput,
  RemindMessage,
  StepOutcome,
  TurnOutcome,
} from '@moonshot-ai/core/loop/index';
import { onUnexpectedError } from '#/_base/errors/unexpectedError';

export interface LoopJournalSnapshot {
  readonly input: LoopInput;
  readonly profile?: ProfileBindingSnapshot;
  readonly profileBound: boolean;
}

export interface LoopJournalCommitOptions {
  readonly events: IEventBus;
  readonly attribution: ISessionRequestAttributionService;
}

export interface TurnEndedCommit {
  readonly event: Extract<LoopEmitted, { type: 'turn.ended' }>;
  readonly result: TurnResult;
  readonly durationMs: number;
  readonly requestId: string | undefined;
  readonly replyModel?: { readonly requestId?: string; readonly model: TurnReplyModel };
}

interface PendingTurn {
  readonly entry?: UserMessage;
  readonly trigger: 'normal' | 'notify' | 'continue';
  readonly consumedPromptIds: string[];
  prompted: boolean;
  recorded: boolean;
}

interface StepJournal {
  readonly uuid: string;
  readonly streamedBlocks: Map<number, { startedAt: number; endedAt: number }>;
  readonly writtenBlocks: Map<number, string>;
  started: boolean;
  assistant?: AssistantMessage;
  timing?: LlmTiming;
}

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function entryKey(entry: RemindMessage): string {
  return JSON.stringify([
    entry.role,
    entry.content,
    'toolCallId' in entry ? entry.toolCallId : undefined,
  ]);
}

function observeTurnRecord(clock: WireTurnClock, record: WireRecord): void {
  switch (record.type) {
    case 'turn.prompt': {
      const explicit = record['turnId'];
      clock.assignPrompt(typeof explicit === 'number' ? explicit : undefined);
      return;
    }
    case 'turn.ended': {
      const turnId = record['turnId'];
      if (typeof turnId === 'number' && Number.isInteger(turnId)) clock.observe(turnId);
      return;
    }
    case 'turn.cancel': {
      const turnId = record['turnId'];
      if (record['target'] === undefined || typeof turnId !== 'number') return;
      clock.cancelQueued(turnId);
      return;
    }
    case 'context.append_loop_event': {
      const event = record['event'];
      if (!isObject(event) || event['type'] === 'tool.result' || typeof event['turnId'] !== 'string') return;
      const turnId = Number.parseInt(event['turnId'], 10);
      if (Number.isInteger(turnId)) clock.observe(turnId);
      return;
    }
  }
}

export function restoreLoopJournal(records: readonly WireRecord[]): LoopJournalSnapshot {
  records = normalizeLegacyTurnSteerRecords(records);
  const clock = new WireTurnClock();
  for (const record of records) observeTurnRecord(clock, record);

  const contextRecords: WireRecord[] = [];
  for (const record of records) {
    if (record.type !== 'context.undo') {
      contextRecords.push(record);
      continue;
    }
    const count = record['count'];
    if (typeof count !== 'number') continue;
    const result = cutTurnUndo(wireLinesOf(contextRecords), new Set(), count);
    if (result.cut === undefined) continue;
    const removed = contextRecords.splice(result.cut.index);
    const survivingPromptIds = new Set(contextRecords.flatMap((entry) => {
      if ((entry.type !== 'turn.prompt' && entry.type !== 'turn.steer') || typeof entry['promptId'] !== 'string') return [];
      return [entry['promptId']];
    }));
    for (const entry of removed) {
      if (entry.type !== 'context.append_message') continue;
      const message = entry['message'] as ContextMessage;
      const origin = message.origin;
      if (origin?.kind !== 'injection') continue;
      if (origin.ownerPromptId === undefined || survivingPromptIds.has(origin.ownerPromptId)) contextRecords.push(entry);
    }
  }

  let context: readonly ContextMessage[] = [];
  let profile: ProfileBindingSnapshot | undefined;
  let profileBound = false;
  let settledTools: readonly ToolDescription[] | undefined;
  let requestingStep: LoopRecordedEvent | undefined;
  for (const record of contextRecords) {
    switch (record.type) {
      case 'profile.bind':
        profile = reduceLoopProfileBind(profile, record as never);
        profileBound = true;
        break;
      case 'config.update':
        profile = reduceLoopConfigUpdate(profile ?? EMPTY_LOOP_PROFILE, record as never);
        break;
      case 'tools.set_active_tools':
        profile = reduceLoopActiveTools(profile ?? EMPTY_LOOP_PROFILE, record['names'] as readonly string[]);
        break;
      case 'tools.reset_active_tools':
        profile = reduceLoopActiveTools(profile ?? EMPTY_LOOP_PROFILE, undefined);
        break;
      case 'tools.settled': {
        const parsed = ToolsSettled.schema.safeParse(record);
        if (parsed.success) settledTools = parsed.data.tools;
        break;
      }
      case 'context.append_message':
        context = foldAppendMessage(context, record['message'] as ContextMessage, true);
        break;
      case 'context.append_loop_event': {
        const event = record['event'] as LoopRecordedEvent;
        requestingStep = event.type === 'step.begin' ? event : undefined;
        context = foldLoopEvent(context, event, true);
        break;
      }
      case 'context.apply_compaction':
        context = applyContextCompactionRecord(
          context,
          record as unknown as Parameters<typeof applyContextCompactionRecord>[1],
        );
        if (requestingStep !== undefined) context = foldLoopEvent(context, requestingStep, true);
        break;
      case 'context.replace': {
        const start = record['start'];
        const deleteCount = record['deleteCount'];
        const messages = record['messages'];
        if (
          typeof start === 'number' &&
          Number.isInteger(start) &&
          start >= 0 &&
          typeof deleteCount === 'number' &&
          Number.isInteger(deleteCount) &&
          deleteCount >= 0 &&
          Array.isArray(messages)
        ) {
          context = resetFold([
            ...context.slice(0, start),
            ...(messages as ContextMessage[]),
            ...context.slice(start + deleteCount),
          ]);
        }
        break;
      }
      case 'context.clear':
        context = [];
        requestingStep = undefined;
        break;
    }
  }
  context = freeze(foldSettle(context), true);
  const tools = settledTools;
  const systemPrompt = profile?.systemPrompt;
  return {
    profile,
    profileBound,
    input: {
      profile:
        systemPrompt === undefined && tools === undefined
          ? undefined
          : {
              ...(systemPrompt === undefined ? {} : { systemPrompt }),
              ...(tools === undefined ? {} : { tools }),
            },
      messages: historyFromContextPreservingToolNotes(
        context.map((message) => message.llmTiming === undefined ? message : { ...message, llmTiming: undefined }),
      ),
      inbox: { normal: [], notify: [], remind: [] },
      nextTurnId: clock.nextTurnId,
    },
  };
}

function stepKey(turnId: number, step: number): string {
  return `${turnId}:${step}`;
}

function origin(entry: UserMessage): PromptOrigin {
  return (entry.attributes?.origin as PromptOrigin | undefined) ?? { kind: 'user' };
}

function standaloneTurnError(outcome: TurnOutcome): KimiErrorPayload | undefined {
  if (outcome.type === 'failed') return outcome.error === undefined ? undefined : toKimiErrorPayload(outcome.error);
  if (!isTurnStartingBlocked(outcome)) return undefined;
  return toKimiErrorPayload(turnStartingBlockedError(outcome.cause));
}

function normalizeFinishReason(reason: string): string {
  if (reason === 'tool_calls') return 'tool_use';
  if (reason === 'completed') return 'end_turn';
  if (reason === 'truncated') return 'max_tokens';
  return reason;
}

function stepFinishReason(outcome: StepOutcome, assistant: AssistantMessage | undefined): string {
  if (outcome.type === 'done' && outcome.cause?.reason === 'steered') return 'interrupted';
  if (outcome.type === 'continue' && outcome.cause?.reason === 'steered') return 'interrupted';
  switch (outcome.type) {
    case 'failed':
    case 'blocked':
      return 'error';
    case 'aborted':
      return 'interrupted';
    default: {
      const finish = assistant?.attributes?.finish?.finishReason;
      if (finish === 'tool_calls' && assistant?.toolCalls.length === 0) return 'other';
      if (finish !== undefined && finish !== null) return normalizeFinishReason(finish);
      return outcome.type === 'continue' ? 'tool_use' : 'end_turn';
    }
  }
}

function toolArguments(
  entry: AssistantMessage,
  toolCallId: string,
): { args: unknown; argsRaw?: string; argumentsError?: string } {
  const call = entry.toolCalls.find((candidate) => candidate.id === toolCallId);
  const args = call?.arguments;
  const errorPart = call?.argumentsError === undefined ? {} : { argumentsError: call.argumentsError };
  if (args === undefined || args === null) return { args: undefined, ...errorPart };
  try {
    return { args: JSON.parse(args) as unknown, argsRaw: args, ...errorPart };
  } catch {
    return { args, argsRaw: args, ...errorPart };
  }
}

function callIndexOf(entry: AssistantMessage, toolCallId: string): { callIndex?: number } {
  const callIndex = entry.toolCalls.findIndex((call) => call.id === toolCallId);
  return callIndex < 0 ? {} : { callIndex };
}

export class LoopJournal implements IDisposable {
  private readonly normal: UserMessage[] = [];
  private readonly notify: UserMessage[] = [];
  private readonly steps = new Map<string, StepJournal>();
  private readonly toolCallUuids = new Map<string, string>();
  private readonly turnEndedEvents = new Map<number, Extract<LoopEmitted, { type: 'turn.ended' }>>();
  private readonly commitSubscription: IDisposable | undefined;
  private turn: PendingTurn | undefined;
  private requestingStep: { readonly turnId: number; readonly step: number } | undefined;
  private settledToolsJson: string | undefined;
  private trackedMessages: readonly Message[] | undefined;

  constructor(
    private readonly wire: IWireService,
    private readonly agentId: string,
    private readonly dispatcher?: IEventDispatcher,
    private readonly commit?: LoopJournalCommitOptions,
  ) {
    if (dispatcher === undefined || commit === undefined) return;
    this.commitSubscription = dispatcher.onDidCommit(TurnEnded, (committed) => {
      const event = this.turnEndedEvents.get(committed.turnId);
      if (event === undefined) return;
      this.turnEndedEvents.delete(committed.turnId);
      commit.events.publish(new CoreLoopEvent({ agentId: this.agentId, event, committed }));
    });
  }

  dispose(): void {
    this.commitSubscription?.dispose();
    this.turnEndedEvents.clear();
  }

  commitTurnEnded({ event, result, durationMs, requestId, replyModel }: TurnEndedCommit): Promise<void> {
    if (!isTurnStartingBlocked(event.outcome)) this.writeTurnPrompt();
    const promptIds = this.unrecordedPromptIds(event);
    this.turn = undefined;
    const dispatcher = this.dispatcher;
    if (dispatcher === undefined) {
      this.writeStandaloneTurnEnded(event, promptIds);
      return Promise.resolve();
    }
    const modelSteps = this.commit?.attribution.finishModelSteps(this.agentId, event.turnId);
    this.turnEndedEvents.set(event.turnId, event);
    let dispatched: Promise<void>;
    try {
      dispatched = dispatcher.dispatch(new TurnEnded({
        agentId: this.agentId,
        turnId: event.turnId,
        reason: result.type,
        error: result.type === 'failed' || result.type === 'blocked'
          ? toKimiErrorPayload(result.error)
          : undefined,
        durationMs,
        interruptReason: result.type === 'completed' ? undefined : turnInterruptReason(result),
        stopReason: result.type === 'completed' ? result.stopReason : undefined,
        traceId: requestId,
        requestId,
        replyModel: modelSteps !== undefined && replyModel?.requestId === requestId ? replyModel?.model : undefined,
        modelSteps,
        continuation: event.continuation,
        ...(promptIds === undefined ? {} : { promptIds }),
      }));
    } catch (error) {
      this.turnEndedEvents.delete(event.turnId);
      throw error;
    }
    void dispatched.catch(() => {
      this.turnEndedEvents.delete(event.turnId);
    });
    return dispatched;
  }

  settleTools(tools: readonly ToolDescription[]): void {
    const normalized = tools.map((tool) => ({
      name: tool.name,
      description: tool.description,
      parameters: tool.parameters,
      ...(tool.deferred === true ? { deferred: true as const } : {}),
    }));
    const serialized = JSON.stringify(normalized);
    if (this.settledToolsJson === serialized) return;
    this.settledToolsJson = serialized;
    const payload = { agentId: this.agentId, tools: normalized };
    if (this.dispatcher === undefined) {
      this.write({ type: 'tools.settled', ...payload });
      return;
    }
    void this.dispatcher.dispatch(new ToolsSettled(payload)).catch(onUnexpectedError);
  }

  recordStreamPart(turnId: number, step: number, block: number): void {
    const journal = this.steps.get(stepKey(turnId, step));
    if (journal === undefined) return;
    const now = Date.now();
    const streamed = journal.streamedBlocks.get(block);
    if (streamed === undefined) {
      journal.streamedBlocks.set(block, { startedAt: now, endedAt: now });
    } else {
      streamed.endedAt = now;
    }
  }

  append(event: LoopEmitted): void {
    if (event.type === 'message.appended' && event.message !== undefined) {
      this.trackedMessages = [...this.currentMessages(), event.message];
    }
    switch (event.type) {
      case 'prompt.submitted':
        this.normal.push(event.message);
        return;
      case 'prompt.notified':
        this.notify.push(event.message);
        return;
      case 'prompt.canceled':
        if (event.canceled) {
          const index = this.normal.findIndex((entry) => entry.attributes?.promptId === event.promptId);
          if (index >= 0) this.normal.splice(index, 1);
          if (event.startingTurnId !== undefined) {
            const cancellation = {
              agentId: this.agentId,
              turnId: event.startingTurnId,
              target: 'queued' as const,
            };
            if (this.dispatcher === undefined) this.write({ type: 'turn.cancel', ...cancellation });
            else void this.dispatcher.dispatch(new TurnCancel(cancellation)).catch(onUnexpectedError);
          }
        }
        return;
      case 'prompt.steered': {
        const entries = event.messages ?? [];
        if (entries.length === 0) return;
        const ids = new Set(event.promptIds);
        for (let index = this.normal.length - 1; index >= 0; index -= 1) {
          if (ids.has(this.normal[index]!.attributes?.promptId ?? '')) this.normal.splice(index, 1);
        }
        this.notify.push(...entries);
        return;
      }
      case 'turn.started':
        this.turnId = event.turnId;
        if (event.trigger === 'normal') this.normal.shift();
        this.turn = {
          entry: event.message,
          trigger: event.trigger,
          consumedPromptIds: [],
          prompted: false,
          recorded: false,
        };
        return;
      case 'step.started': {
        this.writeTurnPrompt();
        this.steps.set(stepKey(event.turnId, event.step), {
          uuid: event.stepId,
          streamedBlocks: new Map(), writtenBlocks: new Map(),
          started: false,
        });
        this.requestingStep = { turnId: event.turnId, step: event.step };
        return;
      }
      case 'llm.started': {
        const requesting = this.requestingStep;
        if (requesting === undefined) return;
        const step = this.steps.get(stepKey(requesting.turnId, requesting.step));
        if (step !== undefined) this.ensureStepStarted(requesting.turnId, requesting.step, step);
        return;
      }
      case 'llm.ended': {
        const step = this.steps.get(stepKey(event.turnId, event.step));
        if (step !== undefined) step.timing = event.outcome.timing;
        return;
      }
      case 'llm.retry': {
        const requesting = this.requestingStep;
        if (requesting === undefined) return;
        this.steps.get(stepKey(requesting.turnId, requesting.step))?.streamedBlocks.clear();
        return;
      }
      case 'llm.requested': {
        const requesting = this.requestingStep;
        if (requesting === undefined) return;
        const key = stepKey(requesting.turnId, requesting.step);
        let step = this.steps.get(key);
        if (step === undefined) {
          step = { uuid: randomUUID(), streamedBlocks: new Map(), writtenBlocks: new Map(), started: false };
          this.steps.set(key, step);
        }
        this.ensureStepStarted(requesting.turnId, requesting.step, step);
        return;
      }
      case 'message.appended':
        this.appendMessage(event);
        return;
      case 'tool.started': {
        const step = this.steps.get(stepKey(event.turnId, event.step));
        const assistant = step?.assistant;
        if (step === undefined || assistant === undefined) return;
        this.ensureStepStarted(event.turnId, event.step, step);
        const uuid = randomUUID();
        this.toolCallUuids.set(event.toolCall.id, uuid);
        this.writeLoopEvent({
          type: 'tool.call',
          uuid,
          turnId: String(event.turnId),
          step: event.step,
          stepUuid: step.uuid,
          toolCallId: event.toolCall.id,
          ...callIndexOf(assistant, event.toolCall.id),
          rawId: event.toolCall.rawId,
          name: event.toolCall.name,
          ...toolArguments(assistant, event.toolCall.id),
          extras: event.toolCall.extras,
          blockIndex: event.toolCall.blockIndex,
          ...(event.toolCall.passthrough === undefined ? {} : { passthrough: event.toolCall.passthrough }),
          display: event.display as ToolInputDisplay | undefined,
        });
        return;
      }
      case 'tool.ended': {
        if (!this.toolCallUuids.has(event.toolCallId)) return;
        const { output, isError, note, durationMs, stopTurn, stopTurnReason } = event.outcome;
        this.writeLoopEvent({
          type: 'tool.result',
          parentUuid: this.toolCallUuids.get(event.toolCallId) ?? randomUUID(),
          toolCallId: event.toolCallId,
          result: normalizeRecordedToolResult({
            output,
            isError,
            note,
            durationMs,
            stopTurn,
            stopTurnReason,
          }) as Extract<LoopRecordedEvent, { type: 'tool.result' }>['result'],
        });
        return;
      }
      case 'step.ended': {
        this.writeTurnPrompt();
        const key = stepKey(event.turnId, event.step);
        const step = this.steps.get(key);
        this.requestingStep = undefined;
        if (step === undefined) return;
        const assistant = step.assistant;
        const timing = step.timing;
        const modelStep = this.commit?.attribution.modelStep(this.agentId, event.turnId, event.step);
        this.ensureStepStarted(event.turnId, event.step, step);
        this.steps.delete(key);
        this.writeLoopEvent({
          type: 'step.end',
          uuid: step.uuid,
          turnId: String(event.turnId),
          step: event.step,
          finishReason: stepFinishReason(event.outcome, assistant),
          usage: assistant?.attributes?.usage === undefined ? undefined : toPublicUsage(assistant.attributes.usage),
          llmFirstTokenLatencyMs: timing?.firstTokenLatencyMs,
          llmStreamDurationMs: timing?.streamDurationMs,
          llmRequestBuildMs: timing?.requestBuildMs,
          llmServerFirstTokenMs: timing?.serverFirstTokenMs,
          llmServerDecodeMs: timing?.serverDecodeMs,
          llmClientConsumeMs: timing?.clientConsumeMs,
          llmClientBlockedMs: timing?.clientBlockedMs,
          messageId: assistant?.attributes?.messageId,
          responseModel: assistant?.attributes?.responseModel,
          providerFinishReason: assistant?.attributes?.finish?.finishReason ?? undefined,
          rawFinishReason: assistant?.attributes?.finish?.rawFinishReason ?? undefined,
          provider: modelStep?.provider,
          model: modelStep?.model,
          requestId: modelStep?.requestId,
        });
        return;
      }
      case 'turn.ended': {
        if (!isTurnStartingBlocked(event.outcome)) this.writeTurnPrompt();
        const promptIds = this.unrecordedPromptIds(event);
        this.turn = undefined;
        if (this.dispatcher !== undefined) return;
        this.writeStandaloneTurnEnded(event, promptIds);
        return;
      }
      case 'context.settled':
        this.settleContext(event.messages, event.reason);
        return;
      case 'tools.settled':
        this.settleTools(event.tools);
        return;
      default:
        return;
    }
  }

  snapshot(): LoopJournalSnapshot {
    const snapshot = restoreLoopJournal(this.wire.readLoopChain().map(({ record }) => record));
    const tools = snapshot.input.profile?.tools;
    this.settledToolsJson = tools === undefined ? undefined : JSON.stringify(tools);
    return snapshot;
  }

  resetTrackedMessages(): void {
    this.trackedMessages = undefined;
  }

  settled(): Promise<void> {
    return this.wire.settled();
  }

  private appendMessage(event: Extract<LoopEmitted, { type: 'message.appended' }>): void {
    const input = event.source === 'normal' || event.source === 'notify';
    if (input && this.turn !== undefined && event.promptId !== undefined) {
      this.turn.consumedPromptIds.push(event.promptId);
    }
    const message = event.message;
    if (message === undefined) {
      if (input && this.turn !== undefined) this.turn.prompted = true;
      return;
    }
    if (input) {
      this.writeTurnPrompt(message as UserMessage);
    } else {
      this.writeTurnPrompt();
    }
    if (event.source === 'llm' || event.source === 'partial') {
      const assistant = message as AssistantMessage;
      const stepNumber = event.step;
      const step = stepNumber === undefined ? undefined : this.steps.get(stepKey(event.turnId, stepNumber));
      if (step === undefined || stepNumber === undefined) return;
      this.ensureStepStarted(event.turnId, stepNumber, step);
      step.assistant = assistant;
      for (const [block, part] of assistant.content.entries()) {
        const signature = JSON.stringify(part);
        if (step.writtenBlocks.get(block) === signature) continue;
        step.writtenBlocks.set(block, signature);
        const streamed = step.streamedBlocks.get(block);
        this.writeLoopEvent({
          type: 'content.part',
          uuid: randomUUID(),
          turnId: String(event.turnId),
          step: stepNumber,
          stepUuid: step.uuid,
          block,
          part,
          startedAt: streamed?.startedAt,
          durationMs: streamed === undefined ? undefined : streamed.endedAt - streamed.startedAt,
        });
      }
      return;
    }
    if (event.source === 'tool') {
      const entry = message;
      if (entry.role !== 'tool') return;
      const toolCallId = entry.toolCallId;
      if (this.toolCallUuids.has(toolCallId)) return;
      const stepNumber = event.step;
      const step = stepNumber === undefined ? undefined : this.steps.get(stepKey(event.turnId, stepNumber));
      const assistant = step?.assistant;
      if (step !== undefined && stepNumber !== undefined && assistant !== undefined) {
        this.ensureStepStarted(event.turnId, stepNumber, step);
        const uuid = randomUUID();
        this.toolCallUuids.set(toolCallId, uuid);
        const toolCall = assistant.toolCalls.find((call) => call.id === toolCallId);
        this.writeLoopEvent({
          type: 'tool.call',
          uuid,
          turnId: String(event.turnId),
          step: stepNumber,
          stepUuid: step.uuid,
          toolCallId,
          ...callIndexOf(assistant, toolCallId),
          rawId: toolCall?.rawId,
          name: toolCall?.name ?? toolCallId,
          ...toolArguments(assistant, toolCallId),
          extras: toolCall?.extras,
          blockIndex: toolCall?.blockIndex,
          ...(toolCall?.passthrough === undefined ? {} : { passthrough: toolCall.passthrough }),
        });
      }
      this.appendContextMessage(entry);
      return;
    }
    this.appendContextMessage(message);
    if (event.source !== 'notify') return;
    const notifyIndex = this.notify.findIndex((entry) => entryKey(entry) === entryKey(message));
    if (notifyIndex >= 0) this.notify.splice(notifyIndex, 1);
  }

  private ensureStepStarted(turnId: number, stepNumber: number, step: StepJournal): void {
    if (step.started) return;
    step.started = true;
    this.writeLoopEvent({
      type: 'step.begin',
      uuid: step.uuid,
      turnId: String(turnId),
      step: stepNumber,
    });
  }

  private appendContextMessage(entry: Message): void {
    this.writeContextMessage(contextFromHistoryEntry(entry));
  }

  private writeContextMessage(message: ContextMessage): void {
    this.write({
      type: 'context.append_message',
      agentId: this.agentId,
      message,
    });
  }

  private writeTurnPrompt(entry?: UserMessage): void {
    const turn = this.turn;
    if (turn === undefined || turn.prompted) return;
    const prompt = entry ?? turn.entry;
    const input = prompt?.content ?? [];
    const promptOrigin: PromptOrigin = prompt === undefined ? { kind: 'user' } : origin(prompt);
    if (this.dispatcher === undefined) {
      this.write({
        type: 'turn.prompt',
        agentId: this.agentId,
        input,
        origin: promptOrigin,
        promptId: prompt?.attributes?.promptId,
        turnId: this.turnId,
        trigger: turn.trigger,
      });
    } else {
      void this.dispatcher.dispatch(new TurnPrompt({
        agentId: this.agentId,
        input,
        origin: promptOrigin,
        promptId: prompt?.attributes?.promptId,
        turnId: this.turnId,
        trigger: turn.trigger,
      })).catch(onUnexpectedError);
    }
    turn.prompted = true;
    turn.recorded = true;
  }

  private unrecordedPromptIds(event: Extract<LoopEmitted, { type: 'turn.ended' }>): readonly string[] | undefined {
    const turn = this.turn;
    if (turn === undefined || turn.recorded || !isTurnStartingBlocked(event.outcome)) return undefined;
    return [...turn.consumedPromptIds];
  }

  private turnId = 0;

  private writeStandaloneTurnEnded(
    event: Extract<LoopEmitted, { type: 'turn.ended' }>,
    promptIds: readonly string[] | undefined,
  ): void {
    const record: WireRecord = {
      type: 'turn.ended',
      agentId: this.agentId,
      turnId: event.turnId,
      reason: isTurnStartingBlocked(event.outcome) && event.outcome.cause.reason !== 'blocked'
        ? 'failed'
        : turnOutcomeReason(event.outcome),
      error: standaloneTurnError(event.outcome),
      durationMs: event.durationMs,
      stopReason: event.stopReason,
      requestId: event.requestId,
      continuation: event.continuation,
      ...(promptIds === undefined ? {} : { promptIds }),
    };
    this.write(record['requestId'] === undefined
      ? Object.fromEntries(Object.entries(record).filter(([key]) => key !== 'requestId')) as WireRecord
      : record);
  }

  private currentMessages(): readonly Message[] {
    if (this.trackedMessages === undefined) {
      this.trackedMessages =
        restoreLoopJournal(this.wire.readLoopChain().map(({ record }) => record)).input.messages ?? [];
    }
    return this.trackedMessages;
  }

  private settleContext(messages: readonly Message[], reason: string | undefined): void {
    const previous = this.currentMessages();
    if (reason === 'compaction' || reason === 'append') {
      this.trackedMessages = [...messages];
      return;
    }
    if (reason === 'clear' || reason === 'context.clear') {
      this.write({ type: 'context.clear', agentId: this.agentId });
      this.trackedMessages = [...messages];
      return;
    }
    if (reason === 'fork') {
      for (const entry of messages) {
        this.write({
          type: 'context.append_message',
          agentId: this.agentId,
          message: contextFromHistoryEntry(entry),
        });
      }
      this.trackedMessages = [...messages];
      return;
    }
    const patch = diffMessages(previous, messages);
    this.trackedMessages = [...messages];
    if (patch === undefined) return;
    this.write({
      type: 'context.replace',
      agentId: this.agentId,
      start: patch.start,
      deleteCount: patch.deleteCount,
      messages: patch.messages.map((entry) => contextFromHistoryEntry(entry)),
    });
  }

  private writeLoopEvent(event: LoopRecordedEvent): void {
    this.write({ type: 'context.append_loop_event', agentId: this.agentId, event });
  }

  private write(record: WireRecord): void {
    const timed = { ...record, time: record['time'] ?? Date.now() };
    if (timed.type === 'context.append_message' && this.dispatcher !== undefined) {
      void this.dispatcher.dispatch(new ContextAppendMessage({
        agentId: this.agentId,
        message: record['message'] as ContextMessage,
      }, timed.time)).catch(onUnexpectedError);
      return;
    }
    if (timed.type === 'context.clear' && this.dispatcher !== undefined) {
      void this.dispatcher.dispatch(new ContextClear({ agentId: this.agentId }, timed.time)).catch(onUnexpectedError);
      return;
    }
    if (timed.type === 'context.replace' && this.dispatcher !== undefined) {
      void this.dispatcher.dispatch(new ContextReplace({
        agentId: this.agentId,
        start: record['start'] as number,
        deleteCount: record['deleteCount'] as number,
        messages: record['messages'] as ContextMessage[],
      }, timed.time)).catch(onUnexpectedError);
      return;
    }
    if (timed.type === 'context.append_loop_event' && this.dispatcher !== undefined) {
      void this.dispatcher.dispatch(new ContextAppendLoopEvent({
        agentId: this.agentId,
        event: record['event'] as LoopRecordedEvent,
      }, timed.time)).catch(onUnexpectedError);
      return;
    }
    this.wire.append(timed, dehydrateLoopJournalRecord);
  }
}

function sameMessage(left: Message, right: Message): boolean {
  if (left === right) return true;
  try {
    return JSON.stringify(left) === JSON.stringify(right);
  } catch {
    return false;
  }
}

function diffMessages(
  previous: readonly Message[],
  next: readonly Message[],
): { readonly start: number; readonly deleteCount: number; readonly messages: readonly Message[] } | undefined {
  const shared = Math.min(previous.length, next.length);
  let start = 0;
  while (start < shared && sameMessage(previous[start]!, next[start]!)) start += 1;
  let suffix = 0;
  while (
    suffix < shared - start &&
    sameMessage(previous[previous.length - 1 - suffix]!, next[next.length - 1 - suffix]!)
  ) {
    suffix += 1;
  }
  const deleteCount = previous.length - start - suffix;
  const messages = next.slice(start, next.length - suffix);
  if (deleteCount === 0 && messages.length === 0) return undefined;
  return { start, deleteCount, messages };
}

function normalizeRecordedToolResult(result: Record<string, unknown>): Record<string, unknown> {
  const { durationMs, output, ...rest } = result;
  const normalizedOutput =
    Array.isArray(output) && output.every((part) => isObject(part) && part['type'] === 'text')
      ? output.map((part) => (part as { readonly text?: string }).text ?? '').join('')
      : output;
  return Object.fromEntries(
    Object.entries({
      ...rest,
      output: normalizedOutput,
      ...(durationMs === undefined ? {} : { durationMs }),
    }).filter(([, value]) => value !== undefined),
  );
}
