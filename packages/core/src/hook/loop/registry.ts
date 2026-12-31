import type { Message } from '@moonshot-ai/core/llm/message';
import type {
  HookPoint,
  LoopHooks,
  StepStartingDecision,
  StepStoppingVerdict,
  ToolBatchStartingDecision,
} from '@moonshot-ai/core/loop/contract/hook';
import type { QueuedItem } from '@moonshot-ai/core/loop/contract/inbox';
import type { Cause } from '@moonshot-ai/core/loop/contract/outcome';
import { hookFailureCause } from '@moonshot-ai/core/hook/loop/failure';
import {
  isMessageAppendingDecision,
  isStepContinuingVerdict,
  isStepStartingDecision,
  isStepStoppingVerdict,
  isToolBatchStartingDecision,
  isTurnStartingVerdict,
} from '@moonshot-ai/core/hook/loop/run';
import {
  createHookRegistry,
  type HookChainControl,
  type HookChains,
  type HookItem,
  type HookImplementerRegistrar,
  type HookRegistrar,
  type HookRegistry,
} from '@moonshot-ai/core/hook/registry';
import { isPromiseLike, wrapHookChainResult, type HookFailure } from '@moonshot-ai/core/hook/result';

interface ItemRun<D> {
  decision?: D;
  failure?: HookFailure;
  blocked?: Cause;
}

function itemFailure(item: HookItem, control: HookChainControl, error: unknown): ItemRun<never> {
  const blocking = item.onFailure === 'block';
  return {
    failure: {
      hookId: item.id,
      error,
      paused: !blocking,
      blocking,
      suspend: blocking ? undefined : () => { control.suspend(item); },
    },
    blocked: blocking ? hookFailureCause(item.point as HookPoint, error, item.id) : undefined,
  };
}

function itemDecision<D>(
  item: HookItem,
  control: HookChainControl,
  value: unknown,
  isValid: (value: unknown) => value is D,
): ItemRun<D> {
  try {
    if (value === undefined) return {};
    if (isValid(value)) return { decision: value };
    throw new Error(`invalid ${item.point} hook result`);
  } catch (error) {
    return itemFailure(item, control, error);
  }
}

function runItem<D>(
  item: HookItem,
  control: HookChainControl,
  args: readonly unknown[],
  isValid: (value: unknown) => value is D,
): ItemRun<D> | Promise<ItemRun<D>> {
  let value: unknown;
  try {
    value = control.invoke(item, args);
  } catch (error) {
    return itemFailure(item, control, error);
  }
  if (isPromiseLike(value)) {
    return Promise.resolve(value).then(
      (resolved) => itemDecision(item, control, resolved, isValid),
      (error: unknown) => itemFailure(item, control, error),
    );
  }
  return itemDecision(item, control, value, isValid);
}

function signed(cause: Cause, item: HookItem): Cause {
  return cause.by === undefined ? { ...cause, by: item.id } : cause;
}

interface FirstRun<D> {
  decision?: D;
  blocked?: Cause;
  failures: readonly HookFailure[];
}

function runFirst<D extends { readonly cause: Cause }, R>(
  items: readonly HookItem[],
  args: readonly unknown[],
  control: HookChainControl,
  isValid: (value: unknown) => value is D,
  map: (run: FirstRun<D>) => R,
): R | Promise<R> {
  const failures: HookFailure[] = [];
  const visit = (index: number): R | Promise<R> => {
    if (index >= items.length) return map({ failures });
    const item = items[index]!;
    const advance = (run: ItemRun<D>): R | Promise<R> => {
      if (run.failure !== undefined) failures.push(run.failure);
      if (run.decision !== undefined) {
        return map({ decision: { ...run.decision, cause: signed(run.decision.cause, item) }, failures });
      }
      if (run.blocked !== undefined) return map({ blocked: run.blocked, failures });
      return visit(index + 1);
    };
    const run = runItem(item, control, args, isValid);
    return isPromiseLike(run) ? run.then(advance) : advance(run);
  };
  return visit(0);
}

function firstResult<D extends { readonly cause: Cause }>(
  run: FirstRun<D>,
  blocked: (cause: Cause) => D,
): D {
  if (run.decision !== undefined) return wrapHookChainResult({ decision: run.decision, failures: run.failures });
  if (run.blocked !== undefined) return wrapHookChainResult({ decision: blocked(run.blocked), failures: run.failures });
  return wrapHookChainResult({ failures: run.failures });
}

function stepStartingChain(
  options?: LoopHookRegistryOptions,
): HookChains<LoopHooks>['step.starting'] {
  return async (items, [event, signal], control) => {
    const failures: HookFailure[] = [];
    let messages = event.messages;
    let seen = event.messages;
    let rewrittenBy: string | undefined;
    let rewrittenFrom: readonly Message[] | undefined;
    for (const item of items) {
      const live = options?.readMessages?.();
      if (live !== undefined && live !== seen) {
        messages = live;
        seen = live;
        rewrittenBy = undefined;
        rewrittenFrom = undefined;
      }
      const current = { ...event, messages };
      const run = await runItem(item, control, [current, signal], isStepStartingDecision);
      if (run.failure !== undefined) failures.push(run.failure);
      if (run.decision?.messages !== undefined) {
        messages = run.decision.messages;
        rewrittenBy = item.id;
        rewrittenFrom = seen;
      }
      const decided = run.decision?.blocked;
      const blocked = decided === undefined ? run.blocked : signed(decided, item);
      if (blocked !== undefined) {
        const turnOutcome = run.decision?.turnOutcome;
        return wrapHookChainResult({
          decision: { messages, blocked, ...(turnOutcome === undefined ? {} : { turnOutcome }) },
          failures,
          rewrittenBy,
          rewrittenFrom,
        });
      }
    }
    return wrapHookChainResult<StepStartingDecision | void>({
      decision: rewrittenBy === undefined ? undefined : { messages },
      failures,
      rewrittenBy,
      rewrittenFrom,
    });
  };
}

export interface LoopHookRegistryOptions {
  readonly readMessages?: () => readonly Message[] | undefined;
}

const chains: HookChains<LoopHooks> = {
  'turn.starting': (items, [event, signal], control) =>
    runFirst(items, [event, signal], control, isTurnStartingVerdict, (run) =>
      firstResult(run, (cause) => ({ type: 'blocked' as const, cause }))),
  'turn.ending': async (items, [event, signal], control) => {
    for (const item of items) {
      try {
        await control.invoke(item, [event, signal]);
      } catch (error) {
        control.fail(item, error);
      }
    }
  },
  'message.appending': async (items, [event, signal], control) => {
    const failures: HookFailure[] = [];
    let message: Message = event.item.message;
    for (const item of items) {
      const current = { ...event, item: { ...event.item, message } as QueuedItem };
      const run = await runItem(item, control, [current, signal], isMessageAppendingDecision);
      if (run.failure !== undefined) failures.push(run.failure);
      message = run.decision?.message ?? message;
      const decided = run.decision?.blocked;
      const blocked = decided === undefined ? run.blocked : signed(decided, item);
      if (blocked !== undefined) {
        return wrapHookChainResult({ decision: { message, blocked }, failures });
      }
    }
    return message === event.item.message && failures.length === 0
      ? undefined
      : wrapHookChainResult({ decision: { message }, failures });
  },
  'step.starting': stepStartingChain(),
  'tool.batch-starting': async (items, [event, signal], control) => {
    const failures: HookFailure[] = [];
    for (const item of items) {
      const run = await runItem(item, control, [event, signal], isToolBatchStartingDecision);
      if (run.failure !== undefined) failures.push(run.failure);
      if (run.decision !== undefined) {
        return wrapHookChainResult({
          decision: { blocked: signed(run.decision.blocked, item), result: run.decision.result },
          failures,
        });
      }
      if (run.blocked !== undefined) {
        return wrapHookChainResult<ToolBatchStartingDecision>({ decision: { blocked: run.blocked }, failures });
      }
    }
    return wrapHookChainResult({ failures });
  },
  'step.stopping': (items, [event, signal], control) =>
    runFirst(items, [event, signal], control, isStepStoppingVerdict, (run) => {
      if (run.decision !== undefined) {
        return wrapHookChainResult({ decision: run.decision, failures: run.failures });
      }
      return wrapHookChainResult<StepStoppingVerdict | void>({ blocked: run.blocked, failures: run.failures });
    }),
  'step.continuing': (items, [event, signal], control) =>
    runFirst(items, [event, signal], control, isStepContinuingVerdict, (run) =>
      firstResult(run, (cause) => ({ type: 'blocked' as const, cause }))),
};

export type LoopHookRegistry = Omit<HookRegistry<LoopHooks>, 'add' | 'addImplementer'> & {
  readonly hook: LoopHooks;
  readonly addLoopHook: HookRegistrar<LoopHooks, string>;
  readonly addLoopImplementer: HookImplementerRegistrar<LoopHooks, string>;
};

export function createLoopHookRegistry(options?: LoopHookRegistryOptions): LoopHookRegistry {
  const { hook, registry } = createHookRegistry(
    options === undefined
      ? chains
      : { ...chains, 'step.starting': stepStartingChain(options) },
  );
  const { add, addImplementer, ...rest } = registry;
  return { ...rest, hook, addLoopHook: add, addLoopImplementer: addImplementer };
}
