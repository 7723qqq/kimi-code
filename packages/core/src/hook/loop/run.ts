import { isPromiseLike, readHookChainResult, type HookFailure } from '@moonshot-ai/core/hook/result';
import type { Message } from '@moonshot-ai/core/llm/message';
import type {
  LoopHooks,
  HookPoint,
  MessageAppendingDecision,
  MessageAppendingEvent,
  StepContinuingVerdict,
  StepFactFields,
  StepStartingDecision,
  StepStartingEvent,
  StepStoppingVerdict,
  ToolResult,
  ToolBatchStartingDecision,
  ToolBatchStartingEvent,
  TurnEndingEvent,
  TurnStartingEvent,
  TurnStartingVerdict,
} from '@moonshot-ai/core/loop/contract/hook';
import type { Cause, StepEndingPoint, StepOutcome, TerminalTurnOutcome } from '@moonshot-ai/core/loop/contract/outcome';
import { isCause, isMessage, isObject, isTerminalTurnOutcome, isToolResult } from '@moonshot-ai/core/loop/guards';

export function isTurnStartingVerdict(value: unknown): value is TurnStartingVerdict {
  return isObject(value) && value['type'] === 'blocked' && isCause(value['cause']);
}

export function isMessageAppendingDecision(value: unknown): value is MessageAppendingDecision {
  return (
    isObject(value) &&
    (value['message'] === undefined || isMessage(value['message'])) &&
    (value['blocked'] === undefined || isCause(value['blocked']))
  );
}

export function isStepStartingDecision(value: unknown): value is StepStartingDecision {
  return (
    isObject(value) &&
    (value['messages'] === undefined ||
      (Array.isArray(value['messages']) && value['messages'].every(isMessage))) &&
    (value['blocked'] === undefined || isCause(value['blocked'])) &&
    (value['turnOutcome'] === undefined || isTerminalTurnOutcome(value['turnOutcome']))
  );
}

export function isToolBatchStartingDecision(value: unknown): value is ToolBatchStartingDecision {
  return (
    isObject(value) &&
    isCause(value['blocked']) &&
    (value['result'] === undefined || isToolResult(value['result']))
  );
}

export function isStepStoppingVerdict(value: unknown): value is StepStoppingVerdict {
  return (
    isObject(value) &&
    (value['type'] === 'continue' || value['type'] === 'done') &&
    isCause(value['cause']) &&
    (value['turnOutcome'] === undefined || isTerminalTurnOutcome(value['turnOutcome']))
  );
}

export function isStepContinuingVerdict(value: unknown): value is StepContinuingVerdict {
  return isObject(value) && (value['type'] === 'done' || value['type'] === 'blocked') && isCause(value['cause']);
}

interface ItemRun<D> {
  decision?: D;
  blocked?: Cause;
  failures: HookFailure[];
  rewrittenBy?: string;
  rewrittenFrom?: readonly unknown[];
}

function runItem<D>(
  point: HookPoint,
  call: () => unknown,
  isValid: (value: unknown) => value is D,
): ItemRun<D> | Promise<ItemRun<D>> {
  const failures: HookFailure[] = [];
  const fail = (error: unknown): ItemRun<D> => {
    failures.push({ error, paused: false, blocking: false });
    return { failures };
  };
  const settle = (returned: unknown): ItemRun<D> => {
    try {
      const chained = readHookChainResult(returned);
      if (chained !== undefined) failures.push(...chained.failures);
      const blocked = chained?.blocked;
      if (blocked !== undefined && !isCause(blocked)) throw new Error(`invalid ${point} hook blocked cause`);
      const value = chained === undefined ? returned : chained.decision;
      if (value === undefined) return { failures, rewrittenBy: chained?.rewrittenBy, rewrittenFrom: chained?.rewrittenFrom, blocked };
      if (isValid(value)) return { decision: value, failures, rewrittenBy: chained?.rewrittenBy, rewrittenFrom: chained?.rewrittenFrom, blocked };
      throw new Error(`invalid ${point} hook result`);
    } catch (error) {
      return fail(error);
    }
  };
  try {
    const returned = call();
    return isPromiseLike(returned) ? Promise.resolve(returned).then(settle, fail) : settle(returned);
  } catch (error) {
    return fail(error);
  }
}

export interface TurnStartingRun {
  blocked?: Cause;
  failures: HookFailure[];
}

export async function runTurnStarting(
  hooks: Partial<LoopHooks>,
  event: TurnStartingEvent,
  signal: AbortSignal,
): Promise<TurnStartingRun> {
  const hook = hooks['turn.starting'];
  if (hook === undefined) return { failures: [] };
  const run = await runItem('turn.starting', () => hook(event, signal), isTurnStartingVerdict);
  const blocked = run.decision?.cause ?? run.blocked;
  return blocked === undefined ? { failures: run.failures } : { blocked, failures: run.failures };
}

export interface TurnEndingRun {
  readonly failures: readonly HookFailure[];
}

export async function runTurnEnding(
  hooks: Partial<LoopHooks>,
  event: TurnEndingEvent,
  signal: AbortSignal,
): Promise<TurnEndingRun> {
  const hook = hooks['turn.ending'];
  if (hook === undefined) return { failures: [] };
  const run = await runItem(
    'turn.ending',
    () => hook(event, signal),
    (value): value is void => value === undefined,
  );
  return { failures: run.failures };
}

export interface MessageAppendingRun {
  message: Message;
  blocked?: Cause;
  failures: HookFailure[];
}

export async function runMessageAppending(
  hooks: Partial<LoopHooks>,
  event: MessageAppendingEvent,
  signal: AbortSignal,
): Promise<MessageAppendingRun> {
  const hook = hooks['message.appending'];
  if (hook === undefined) return { message: event.item.message, failures: [] };
  const run = await runItem('message.appending', () => hook(event, signal), isMessageAppendingDecision);
  return {
    message: run.decision?.message ?? event.item.message,
    blocked: run.decision?.blocked ?? run.blocked,
    failures: run.failures,
  };
}

export interface StepStartingRun {
  messages: readonly Message[];
  rewrittenBy?: string;
  rewrittenFrom?: readonly unknown[];
  blocked?: Cause;
  turnOutcome?: TerminalTurnOutcome;
  failures: HookFailure[];
}

export async function runStepStarting(
  hooks: Partial<LoopHooks>,
  event: StepStartingEvent,
  signal: AbortSignal,
): Promise<StepStartingRun> {
  const hook = hooks['step.starting'];
  if (hook === undefined) return { messages: event.messages, failures: [] };
  const run = await runItem('step.starting', () => hook(event, signal), isStepStartingDecision);
  const blocked = run.decision?.blocked ?? run.blocked;
  return {
    messages: run.decision?.messages ?? event.messages,
    rewrittenBy: run.rewrittenBy,
    rewrittenFrom: run.rewrittenFrom,
    blocked,
    turnOutcome: run.decision?.blocked === undefined ? undefined : run.decision.turnOutcome,
    failures: run.failures,
  };
}

export interface ToolBatchStartingRun {
  blocked?: { cause: Cause; result?: ToolResult };
  failures: HookFailure[];
}

export async function runToolBatchStarting(
  hooks: Partial<LoopHooks>,
  event: ToolBatchStartingEvent,
  signal: AbortSignal,
): Promise<ToolBatchStartingRun> {
  const hook = hooks['tool.batch-starting'];
  if (hook === undefined) return { failures: [] };
  const run = await runItem('tool.batch-starting', () => hook(event, signal), isToolBatchStartingDecision);
  if (run.decision !== undefined) {
    return { blocked: { cause: run.decision.blocked, result: run.decision.result }, failures: run.failures };
  }
  return run.blocked === undefined
    ? { failures: run.failures }
    : { blocked: { cause: run.blocked }, failures: run.failures };
}

export interface StepEndingInput extends StepFactFields {
  readonly draft: StepOutcome;
}

export interface StepEndingFailure {
  readonly point: StepEndingPoint;
  readonly failure: HookFailure;
}

export interface StepEndingRun {
  outcome: StepOutcome;
  stoppingDecided: boolean;
  turnOutcome?: TerminalTurnOutcome;
  failures: StepEndingFailure[];
}

export function runStepEnding(
  hooks: Partial<LoopHooks>,
  { draft, ...event }: StepEndingInput,
  signal: AbortSignal,
): StepEndingRun | Promise<StepEndingRun> {
  const failures: StepEndingFailure[] = [];
  if (draft.type === 'blocked') return { outcome: draft, stoppingDecided: true, failures };
  const finishContinuing = (continuing: ItemRun<StepContinuingVerdict>, cause: Cause | undefined): StepEndingRun => {
    failures.push(...continuing.failures.map((failure) => ({ point: 'step.continuing' as const, failure })));
    const decision = continuing.decision;
    const blocked = decision?.type === 'blocked' ? decision.cause : continuing.blocked;
    if (blocked !== undefined) return { outcome: { type: 'blocked', at: 'step.continuing', cause: blocked }, stoppingDecided: false, failures };
    if (decision !== undefined) return { outcome: { type: 'done', cause: decision.cause }, stoppingDecided: false, failures };
    return { outcome: cause === undefined ? { type: 'continue' } : { type: 'continue', cause }, stoppingDecided: false, failures };
  };
  const finishStopping = (stopping: ItemRun<StepStoppingVerdict>): StepEndingRun | Promise<StepEndingRun> => {
    failures.push(...stopping.failures.map((failure) => ({ point: 'step.stopping' as const, failure })));
    if (draft.type === 'aborted') return { outcome: draft, stoppingDecided: true, failures };
    if (stopping.decision?.turnOutcome !== undefined) {
      return {
        outcome: draft.type === 'failed' ? draft : { type: 'done', cause: stopping.decision.cause },
        stoppingDecided: true,
        turnOutcome: stopping.decision.turnOutcome,
        failures,
      };
    }
    if (stopping.blocked !== undefined) {
      return { outcome: { type: 'blocked', at: 'step.stopping', cause: stopping.blocked }, stoppingDecided: true, failures };
    }
    if (stopping.decision?.type === 'done') {
      return { outcome: { type: 'done', cause: stopping.decision.cause }, stoppingDecided: true, failures };
    }
    let cause: Cause | undefined;
    if (stopping.decision === undefined) {
      if (draft.type !== 'continue') return { outcome: draft, stoppingDecided: false, failures };
      cause = draft.cause;
    } else {
      cause = stopping.decision.cause;
    }
    const continuingHook = hooks['step.continuing'];
    const continuing: ItemRun<StepContinuingVerdict> | Promise<ItemRun<StepContinuingVerdict>> =
      continuingHook === undefined
        ? { failures: [] }
        : runItem(
            'step.continuing',
            () => continuingHook({ ...event, ...(cause === undefined ? {} : { cause }) }, signal),
            isStepContinuingVerdict,
          );
    return isPromiseLike(continuing)
      ? continuing.then((run) => finishContinuing(run, cause))
      : finishContinuing(continuing, cause);
  };
  const stoppingHook = hooks['step.stopping'];
  const stopping: ItemRun<StepStoppingVerdict> | Promise<ItemRun<StepStoppingVerdict>> = stoppingHook === undefined
    ? { failures: [] }
    : runItem('step.stopping', () => stoppingHook({ ...event, draft }, signal), isStepStoppingVerdict);
  return isPromiseLike(stopping) ? stopping.then(finishStopping) : finishStopping(stopping);
}
