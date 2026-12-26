import { createHash } from 'node:crypto';
import { ScopeActivation, registerScopedService } from '#/_base/di/scope';
import { Service } from '#/_base/di/service';
import { canonicalTelemetryArgs } from '#/_base/utils/canonical-args';
import { parseBooleanEnv } from '#/_base/utils/env';
import { IAgentLoopService } from '#/agent/loop/loop';
import { onCoreTurnLifecycle } from '#/agent/loop/coreLoopEvent';
import { IAgentStateService } from '#/agent/state/agentState';
import { IAgentToolExecutorService, type AgentToolDecisionContext, type ToolCallDupType } from '#/agent/toolExecutor/toolExecutor';
import { toolResultToReturn, writeSettledOpenFields } from '#/agent/toolExecutor/toolPrepared';
import {
  openFieldsFromResultData,
  toolResultDataToToolResult,
  toolResultDataOf,
  type AgentToolResultData,
} from '#/agent/toolExecutor/toolResult';
import type { ToolCallRejection } from '@moonshot-ai/core/tool/types';
import { IBootstrapService } from '#/app/bootstrap/bootstrap';
import { IEventBus } from '#/app/event/eventBus';
import { LifecycleScope } from '#/app/scopes';
import type {
  ToolCallDedupDetectedEvent,
  ToolCallRepeatEvent,
  ToolCallRepeatHandoffEvent,
  ToolCallTurnRepeatEvent,
} from '#/app/telemetry/events';
import { ITelemetryService } from '#/app/telemetry/telemetry';
import { wrapSystemReminder } from '#/features/reminder/systemReminder';
import type { LLMRequestTrace } from '#/llm-adapter/contract/request-trace';
import { defineState } from '#/state/state';
import { parseToolCallArguments } from '#/tool/tool-args-parse';
import type { ContentPart } from '#human/llm/message';

import {
  IAgentToolDedupeService,
  REPEAT_BREAKER_STOP_REASON,
  type ToolDedupeResult,
} from './toolDedupe';
import {
  INITIAL_ABAB_STATE,
  evaluateAbabOscillation,
  stepBatchSignature,
  type AbabOscillationState,
} from './runawayPattern';

export const REPEAT_BREAKER_ENV = 'KIMI_CODE_REPEAT_BREAKER';

const REMINDER_TEXT_1 =
  '\n\n' +
  wrapSystemReminder(
    'The same tool call has been repeated several times in a row, and repeating it is not progress. ' +
      'Before making your next call, state what new information you expect this call to produce. ' +
      'If the result already gives you that information, act on it and continue the task with a different step; otherwise choose the action that best provides it. ' +
      'Do not repeat the identical call again.',
  );

function makeReminderText2(repeatCount: number): string {
  return (
    '\n\n' +
    wrapSystemReminder(
      `The same tool call has now been issued ${String(repeatCount)} times in a row, and repeating it further is not progress. ` +
        'Choose exactly one of the following and state your choice before acting:\n' +
        '(1) Falsification check: run the cheapest test that could conclusively disprove your current approach, if such a test exists.\n' +
        '(2) Missing input: tell the user precisely what information or decision you need to proceed, and ask for it.\n' +
        '(3) Change approach: stop repeating this call, act on the evidence you already have, and continue the remaining work by a different route. Do not report the request complete while any requirement remains unfinished or unverified.',
    )
  );
}

const REMINDER_TEXT_3 =
  '\n\n' +
  wrapSystemReminder(
    'Write your final response now, without any further tool calls. ' +
      'State the concrete blocker, each approach you have tried and what it established, and what remains unfinished or unverified; do not claim the request is complete or present partial work as done. ' +
      'Text only.',
  );

const REPEAT_REMINDER_1_START = 3;
const REPEAT_REMINDER_2_START = 5;
const REPEAT_REMINDER_3_START = 8;
const REPEAT_FORCE_STOP_STREAK = 12;
const ABAB_REMINDER_1_START = 2;
const ABAB_REMINDER_2_START = 4;
const ABAB_FORCE_STOP_CYCLES = 6;

const ABAB_REMINDER_TEXT_1 =
  '\n\n' +
  wrapSystemReminder(
    'An alternating A/B tool-call cycle has been repeated across steps without breaking the loop. ' +
      'Repeating these calls is not progress. Stop alternating between these two actions: identify what assumption keeps failing, inspect a different source, or pivot to a falsification check before calling tools again.',
  );

function makeAbabReminderText2(cycleCount: number): string {
  return (
    '\n\n' +
    wrapSystemReminder(
      `The same alternating A/B tool-call cycle has now persisted for ${String(cycleCount)} checks in a row. ` +
        'Do not repeat either action again. Diagnose what keeps failing, switch approach or source, and continue the remaining work; only ask the user for input that is genuinely missing, and never report the request complete while requirements remain unfinished or unverified.',
    )
  );
}

function makeAbabForceStopText(cycleCount: number): string {
  return (
    '\n\n' +
    wrapSystemReminder(
      `The same alternating A/B tool-call cycle persisted for ${String(cycleCount)} checks in a row, so this turn is being ended now. ` +
        'Write your response in text only with the current blocker, what you tried, and what remains unfinished or unverified; do not claim the request is complete.',
    )
  );
}

const HANDOFF_VETO_TEXT =
  'This turn was ended by the repeat breaker after repeating tool calls without breaking the loop. ' +
  'This step accepts a text response only, so the tool call was not executed. Reply in text with the ' +
  'current blocker, what you tried, and what remains unfinished or unverified; do not claim the request is complete.';

const HANDOFF_VETO_RESULT: ToolDedupeResult = {
  output: HANDOFF_VETO_TEXT,
  isError: true,
  stopTurn: true,
  stopTurnReason: REPEAT_BREAKER_STOP_REASON,
};

type HandoffPhase = 'idle' | 'pending' | 'active' | 'done';

interface Deferred<T> {
  readonly promise: Promise<T>;
  resolve(value: T): void;
}

function makeDeferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((r) => {
    resolve = r;
  });
  return { promise, resolve };
}

function makeKey(toolName: string, args: unknown): string {
  return `${toolName} ${canonicalTelemetryArgs(args)}`;
}

function argsHash(args: unknown): string {
  return createHash('sha256')
    .update(canonicalTelemetryArgs(args))
    .digest('hex')
    .slice(0, 8);
}

function callSignature(key: string): string {
  return createHash('sha256').update(key).digest('hex');
}

interface CheckedToolCall {
  readonly syntheticResult: ToolDedupeResult | null;
}

interface TurnCallRecord {
  count: number;
  lastStep: number;
}

function appendReminder(result: ToolDedupeResult, reminderText: string): ToolDedupeResult {
  const output = result.output;
  let newOutput: string | ContentPart[];
  if (typeof output === 'string') {
    newOutput = output + reminderText;
  } else {
    const arr: ContentPart[] = [...output];
    const last = arr.at(-1);
    if (last !== undefined && last.type === 'text') {
      arr[arr.length - 1] = { type: 'text', text: last.text + reminderText };
    } else {
      arr.push({ type: 'text', text: reminderText });
    }
    newOutput = arr;
  }
  const spill =
    result.spill !== undefined
      ? { ...result.spill, suffix: (result.spill.suffix ?? '') + reminderText }
      : undefined;
  return result.isError === true
    ? { ...result, output: newOutput, isError: true, spill }
    : { ...result, output: newOutput, spill };
}

function forceStopResult(result: ToolDedupeResult, reminderText: string): ToolDedupeResult {
  const withReminder = appendReminder(result, reminderText);
  return { ...withReminder, stopTurn: true, stopTurnReason: REPEAT_BREAKER_STOP_REASON };
}

const DEDUPE_PLACEHOLDER_RESULT: ToolDedupeResult = { output: '' };

export const toolDedupeStepCallsKey = defineState<string[]>('toolDedupe.stepCalls', () => []);
export const toolDedupeOriginalCallIndexKey = defineState<Map<string, number>>(
  'toolDedupe.originalCallIndex',
  () => new Map(),
);
export const toolDedupeSyntheticCallIdsKey = defineState<Set<string>>(
  'toolDedupe.syntheticCallIds',
  () => new Set(),
);
export const toolDedupeCallKeyByCallIdKey = defineState<Map<string, string>>(
  'toolDedupe.callKeyByCallId',
  () => new Map(),
);
export const toolDedupeConsecutiveKeyKey = defineState<string | null>(
  'toolDedupe.consecutiveKey',
  () => null,
);
export const toolDedupeConsecutiveCountKey = defineState<number>(
  'toolDedupe.consecutiveCount',
  () => 0,
);
export const toolDedupeActiveTurnIdKey = defineState<number | undefined>(
  'toolDedupe.activeTurnId',
  () => undefined as number | undefined,
);
export const toolDedupeActiveStepKey = defineState<number>('toolDedupe.activeStep', () => 0);
export const toolDedupeTurnCallRecordsKey = defineState<Map<string, TurnCallRecord>>(
  'toolDedupe.turnCallRecords',
  () => new Map(),
);
export const toolDedupeTurnRepeatCountKey = defineState<number>(
  'toolDedupe.turnRepeatCount',
  () => 0,
);
export const toolDedupeHandoffPhaseKey = defineState<HandoffPhase>(
  'toolDedupe.handoffPhase',
  () => 'idle' as HandoffPhase,
);
export const toolDedupeAbabStateKey = defineState<AbabOscillationState>(
  'toolDedupe.ababState',
  () => INITIAL_ABAB_STATE,
);

export class AgentToolDedupeService extends Service implements IAgentToolDedupeService {
  declare readonly _serviceBrand: undefined;
  private readonly stepDeferreds = new Map<string, Deferred<ToolDedupeResult>>();
  private readonly settledResults = new Map<string, Promise<ToolDedupeResult>>();
  private readonly handoffVetoedCallIds = new Set<string>();
  private resultPipelineActive = false;
  private forceStoppedInStep = false;
  private ababRemindedInStep = false;
  private readonly repeatBreakerEnabled: boolean;

  constructor(
    @ITelemetryService private readonly telemetry: ITelemetryService,
    @IAgentLoopService private readonly loop: IAgentLoopService,
    @IAgentToolExecutorService private readonly toolExecutor: IAgentToolExecutorService,
    @IAgentStateService private readonly states: IAgentStateService,
    @IBootstrapService bootstrap: IBootstrapService,
    @IEventBus eventBus: IEventBus,
  ) {
    super();
    this.repeatBreakerEnabled = parseBooleanEnv(bootstrap.getEnv(REPEAT_BREAKER_ENV)) === true;
    this.states.contributeState(toolDedupeStepCallsKey);
    this.states.contributeState(toolDedupeOriginalCallIndexKey);
    this.states.contributeState(toolDedupeSyntheticCallIdsKey);
    this.states.contributeState(toolDedupeCallKeyByCallIdKey);
    this.states.contributeState(toolDedupeConsecutiveKeyKey);
    this.states.contributeState(toolDedupeConsecutiveCountKey);
    this.states.contributeState(toolDedupeActiveTurnIdKey);
    this.states.contributeState(toolDedupeActiveStepKey);
    this.states.contributeState(toolDedupeTurnCallRecordsKey);
    this.states.contributeState(toolDedupeTurnRepeatCountKey);
    this.states.contributeState(toolDedupeHandoffPhaseKey);
    this.states.contributeState(toolDedupeAbabStateKey);
    this._register(onCoreTurnLifecycle(eventBus, { onEnded: () =>{  this.clearTurnRecords(); } }));
    loop.hooks.onWillBeginStep.register('toolDedupe', async (ctx, next) => {
      this.beginStep(ctx.turnId, ctx.step);
      await next();
    });
    loop.hooks.onDidFinishStep.register('toolDedupe', async (ctx, next) => {
      this.endStep();
      this.settleHandoff(ctx.turnId);
      await next();
    });
    toolExecutor.registerHook({
      starting: (context) => {
        if (this.handoffPhase === 'active') {
          this.handoffVetoedCallIds.add(context.call.id);
          return rejectToolDedupeResult(context, HANDOFF_VETO_RESULT);
        }
        const checked = this.checkToolCall(
          context.call.id,
          context.call.name,
          context.args,
          context.context.trace,
        );
        if (checked.syntheticResult !== null) {
          return rejectToolDedupeResult(context, checked.syntheticResult);
        }
        return;
      },
    });
    toolExecutor.registerHook({
      afterExecute: async (context) => {
        if (this.handoffPhase === 'active') {
          this.handoffVetoedCallIds.add(context.call.id);
          return toolResultDataToToolResult(context, toolDedupeResultData(HANDOFF_VETO_RESULT));
        }
        if (this.resultPipelineActive) return;
        const result = await this.settleOnce(context.call.id, () => {
          this.registerSkipped(
            context.call.id,
            context.call.name,
            context.args,
            context.call.arguments,
            context.context.trace,
          );
          const current = toolResultDataOf(context, true) as ToolDedupeResult;
          return this.finalizeResult(
            context.call.id,
            context.call.name,
            context.args,
            current,
            context.context.trace,
          );
        });
        const fieldData = toolDedupeResultData(result);
        writeSettledOpenFields(context, openFieldsFromResultData(fieldData));
        return toolResultDataToToolResult(context, fieldData);
      },
    });
  }

  private get stepCalls(): string[] {
    return this.states.get(toolDedupeStepCallsKey);
  }

  private set stepCalls(value: string[]) {
    this.states.set(toolDedupeStepCallsKey, value);
  }

  private get originalCallIndex(): Map<string, number> {
    return this.states.get(toolDedupeOriginalCallIndexKey);
  }

  private get syntheticCallIds(): Set<string> {
    return this.states.get(toolDedupeSyntheticCallIdsKey);
  }

  private get callKeyByCallId(): Map<string, string> {
    return this.states.get(toolDedupeCallKeyByCallIdKey);
  }

  private get consecutiveKey(): string | null {
    return this.states.get(toolDedupeConsecutiveKeyKey);
  }

  private set consecutiveKey(value: string | null) {
    this.states.set(toolDedupeConsecutiveKeyKey, value);
  }

  private get consecutiveCount(): number {
    return this.states.get(toolDedupeConsecutiveCountKey);
  }

  private set consecutiveCount(value: number) {
    this.states.set(toolDedupeConsecutiveCountKey, value);
  }

  private get activeTurnId(): number | undefined {
    return this.states.get(toolDedupeActiveTurnIdKey);
  }

  private set activeTurnId(value: number | undefined) {
    this.states.set(toolDedupeActiveTurnIdKey, value);
  }

  private get activeStep(): number {
    return this.states.get(toolDedupeActiveStepKey);
  }

  private set activeStep(value: number) {
    this.states.set(toolDedupeActiveStepKey, value);
  }

  private get turnCallRecords(): Map<string, TurnCallRecord> {
    return this.states.get(toolDedupeTurnCallRecordsKey);
  }

  private get turnRepeatCount(): number {
    return this.states.get(toolDedupeTurnRepeatCountKey);
  }

  private set turnRepeatCount(value: number) {
    this.states.set(toolDedupeTurnRepeatCountKey, value);
  }

  private get handoffPhase(): HandoffPhase {
    return this.states.get(toolDedupeHandoffPhaseKey);
  }

  private set handoffPhase(value: HandoffPhase) {
    this.states.set(toolDedupeHandoffPhaseKey, value);
  }

  private get ababState(): AbabOscillationState {
    return this.states.get(toolDedupeAbabStateKey);
  }

  private set ababState(value: AbabOscillationState) {
    this.states.set(toolDedupeAbabStateKey, value);
  }

  private clearTurnRecords(): void {
    this.turnCallRecords.clear();
    this.turnRepeatCount = 0;
  }

  private beginStep(turnId?: number, step?: number): void {
    if (turnId !== undefined && turnId !== this.activeTurnId) {
      this.activeTurnId = turnId;
      this.consecutiveKey = null;
      this.consecutiveCount = 0;
      this.handoffPhase = 'idle';
      this.ababState = INITIAL_ABAB_STATE;
      this.clearTurnRecords();
    }
    if (step !== undefined) {
      this.activeStep = step;
    }
    this.forceStoppedInStep = false;
    this.ababRemindedInStep = false;
    this.handoffVetoedCallIds.clear();

    for (const deferred of this.stepDeferreds.values()) {
      deferred.resolve({
        output: 'Tool call deduplicated but original result was lost',
        isError: true,
      });
    }
    this.stepDeferreds.clear();
    this.settledResults.clear();
    this.stepCalls = [];
    this.originalCallIndex.clear();
    this.syntheticCallIds.clear();
    this.callKeyByCallId.clear();
  }

  private endStep(): void {
    for (const key of this.stepCalls) {
      if (key === this.consecutiveKey) {
        this.consecutiveCount += 1;
      } else {
        this.consecutiveKey = key;
        this.consecutiveCount = 1;
      }
    }
    this.ababState = evaluateAbabOscillation(
      this.ababState,
      stepBatchSignature(this.stepCalls),
    ).nextState;
  }

  private settleHandoff(turnId: number): void {
    const phase = this.handoffPhase;
    if (phase === 'active') {
      this.handoffPhase = 'done';
      const properties: ToolCallRepeatHandoffEvent = {
        turn_id: turnId,
        outcome: this.handoffVetoedCallIds.size > 0 ? 'vetoed' : 'text',
      };
      this.telemetry.track2('tool_call_repeat_handoff', properties);
      return;
    }
    if (phase !== 'idle' || !this.forceStoppedInStep) return;
    this.handoffPhase = 'pending';
    this.loop.notify({
      bypassMaxSteps: true,
      onConsume: () => {
        this.handoffPhase = 'active';
      },
      onDrop: () => {
        this.handoffPhase = 'done';
      },
    });
  }

  private recordTurnRepeat(
    toolCallId: string,
    toolName: string,
    args: unknown,
    key: string,
    trace: LLMRequestTrace | undefined,
  ): void {
    const signature = callSignature(key);
    const record = this.turnCallRecords.get(signature);
    if (record === undefined) {
      this.turnCallRecords.set(signature, { count: 0, lastStep: this.activeStep });
      return;
    }
    if (record.lastStep === this.activeStep) return;

    record.count += 1;
    record.lastStep = this.activeStep;
    this.turnRepeatCount += 1;
    const properties: ToolCallTurnRepeatEvent = {
      turn_id: this.activeTurnId,
      step_no: this.activeStep,
      tool_call_id: toolCallId,
      tool_name: toolName,
      turn_repeat_count: this.turnRepeatCount,
      args_hash: argsHash(args),
      trace_id: trace?.requestId,
    };
    this.telemetry.track2('tool_call_turn_repeat', properties);
  }

  private checkToolCall(
    toolCallId: string,
    toolName: string,
    args: unknown,
    trace: LLMRequestTrace | undefined,
  ): CheckedToolCall {
    const key = makeKey(toolName, args);
    const index = this.stepCalls.length;
    this.stepCalls.push(key);
    this.callKeyByCallId.set(toolCallId, key);

    const existing = this.stepDeferreds.get(key);
    if (existing !== undefined) {
      this.syntheticCallIds.add(toolCallId);
      this.recordDupType(toolCallId, toolName, args, 'same_step', trace);
      return { syntheticResult: DEDUPE_PLACEHOLDER_RESULT };
    }
    this.recordTurnRepeat(toolCallId, toolName, args, key, trace);
    this.stepDeferreds.set(key, makeDeferred<ToolDedupeResult>());
    this.originalCallIndex.set(toolCallId, index);
    if (this.consecutiveKey === key && this.consecutiveCount > 0) {
      this.recordDupType(toolCallId, toolName, args, 'cross_step', trace);
      return { syntheticResult: null };
    }
    return { syntheticResult: null };
  }

  private registerSkipped(
    toolCallId: string,
    toolName: string,
    args: unknown,
    rawArguments: unknown,
    trace: LLMRequestTrace | undefined,
  ): void {
    if (this.callKeyByCallId.has(toolCallId)) return;
    const keyArgs =
      rawArguments !== undefined &&
      rawArguments !== null &&
      parseToolCallArguments(rawArguments).parseFailed
        ? rawArguments
        : args;
    this.checkToolCall(toolCallId, toolName, keyArgs, trace);
  }

  private recordDupType(
    toolCallId: string,
    toolName: string,
    args: unknown,
    dupType: ToolCallDupType,
    trace: LLMRequestTrace | undefined,
  ): void {
    this.toolExecutor.recordDupType(toolCallId, dupType);
    const properties: ToolCallDedupDetectedEvent = {
      turn_id: this.activeTurnId,
      step_no: this.activeStep,
      tool_call_id: toolCallId,
      tool_name: toolName,
      dup_type: dupType,
      args_hash: argsHash(args),
      trace_id: trace?.requestId,
    };
    this.telemetry.track2('tool_call_dedup_detected', properties);
  }

  markResultPipelineActive(): void {
    this.resultPipelineActive = true;
  }

  settleResult(
    toolCallId: string,
    toolName: string,
    args: unknown,
    result: ToolDedupeResult,
    trace: LLMRequestTrace | undefined,
  ): Promise<ToolDedupeResult> {
    if (this.handoffVetoedCallIds.has(toolCallId)) return Promise.resolve(result);
    return this.settleOnce(toolCallId, () => {
      this.registerSkipped(toolCallId, toolName, args, undefined, trace);
      return this.finalizeResult(toolCallId, toolName, args, result, trace);
    });
  }

  private settleOnce(
    toolCallId: string,
    run: () => Promise<ToolDedupeResult>,
  ): Promise<ToolDedupeResult> {
    const existing = this.settledResults.get(toolCallId);
    if (existing !== undefined) return existing;
    const pending = run();
    this.settledResults.set(toolCallId, pending);
    return pending;
  }

  private finalizeResult(
    toolCallId: string,
    toolName: string,
    args: unknown,
    result: ToolDedupeResult,
    trace: LLMRequestTrace | undefined,
  ): Promise<ToolDedupeResult> {
    const key = this.callKeyByCallId.get(toolCallId);
    if (key === undefined) return Promise.resolve(result);
    this.callKeyByCallId.delete(toolCallId);

    if (this.syntheticCallIds.delete(toolCallId)) {
      const deferred = this.stepDeferreds.get(key);
      if (deferred === undefined) return Promise.resolve(result);
      return deferred.promise;
    }
    const index = this.originalCallIndex.get(toolCallId);
    if (index === undefined) return Promise.resolve(result);
    this.originalCallIndex.delete(toolCallId);

    let lastKey = this.consecutiveKey;
    let streak = this.consecutiveCount;
    for (let i = 0; i <= index; i += 1) {
      const k = this.stepCalls[i]!;
      if (k === lastKey) {
        streak += 1;
      } else {
        lastKey = k;
        streak = 1;
      }
    }

    let finalResult = result;
    let action: 'none' | 'r1' | 'r2' | 'r3' | 'stop' = 'none';
    if (this.repeatBreakerEnabled) {
      if (streak >= REPEAT_FORCE_STOP_STREAK) {
        finalResult = forceStopResult(result, REMINDER_TEXT_3);
        action = 'stop';
        this.forceStoppedInStep = true;
      } else if (streak >= REPEAT_REMINDER_3_START) {
        finalResult = appendReminder(result, REMINDER_TEXT_3);
        action = 'r3';
      } else if (streak >= REPEAT_REMINDER_2_START) {
        finalResult = appendReminder(result, makeReminderText2(streak));
        action = 'r2';
      } else if (streak >= REPEAT_REMINDER_1_START) {
        finalResult = appendReminder(result, REMINDER_TEXT_1);
        action = 'r1';
      } else if (!this.ababRemindedInStep && index === this.stepCalls.length - 1) {
        const abab = evaluateAbabOscillation(this.ababState, stepBatchSignature(this.stepCalls));
        if (abab.cycleCount >= ABAB_FORCE_STOP_CYCLES) {
          finalResult = forceStopResult(finalResult, makeAbabForceStopText(abab.cycleCount));
          this.forceStoppedInStep = true;
          this.ababRemindedInStep = true;
        } else if (abab.cycleCount >= ABAB_REMINDER_2_START) {
          finalResult = appendReminder(finalResult, makeAbabReminderText2(abab.cycleCount));
          this.ababRemindedInStep = true;
        } else if (abab.cycleCount >= ABAB_REMINDER_1_START) {
          finalResult = appendReminder(finalResult, ABAB_REMINDER_TEXT_1);
          this.ababRemindedInStep = true;
        }
      }
    }

    if (streak >= 2) {
      const properties: ToolCallRepeatEvent = {
        turn_id: this.activeTurnId,
        tool_name: toolName,
        repeat_count: streak,
        action,
        trace_id: trace?.requestId,
      };
      this.telemetry.track2('tool_call_repeat', properties);
    }

    this.stepDeferreds.get(key)?.resolve(finalResult);
    return Promise.resolve(finalResult);
  }
}


function toolDedupeResultData(result: ToolDedupeResult): AgentToolResultData {
  return {
    output: result.output,
    ...(result.isError === true ? { isError: true as const } : {}),
    ...(result.stopTurn === true ? { stopTurn: true as const } : {}),
    ...(result.stopTurnReason === undefined ? {} : { stopTurnReason: result.stopTurnReason }),
    ...(result.note === undefined ? {} : { note: result.note }),
    ...((result as ToolDedupeResult & { readonly brief?: string }).brief === undefined
      ? {}
      : { brief: (result as ToolDedupeResult & { readonly brief?: string }).brief }),
    ...(result.spill === undefined ? {} : { spill: result.spill }),
    ...(result.truncated === undefined ? {} : { truncated: result.truncated }),
  };
}

function rejectToolDedupeResult(
  context: AgentToolDecisionContext,
  result: ToolDedupeResult,
): ToolCallRejection {
  const output =
    typeof result.output === 'string'
      ? result.output
      : result.output
          .map((part) => (part.type === 'text' ? part.text : ''))
          .join('');
  return { reject: output, result: toolResultToReturn(result, context.call.name) };
}

export const __testing = {
  REMINDER_TEXT_1,
  REMINDER_TEXT_3,
  makeReminderText2,
  ABAB_REMINDER_TEXT_1,
  makeAbabReminderText2,
  REPEAT_REMINDER_1_START,
  REPEAT_REMINDER_2_START,
  REPEAT_REMINDER_3_START,
  REPEAT_FORCE_STOP_STREAK,
  REPEAT_BREAKER_STOP_REASON,
  HANDOFF_VETO_TEXT,
};

registerScopedService(
  LifecycleScope.Agent,
  IAgentToolDedupeService,
  AgentToolDedupeService,
  ScopeActivation.OnScopeCreated,
  'toolDedupe',
);
