import type { IDisposable } from '#/_base/di/lifecycle';
import type { IAgentScopeHandle } from '#/_base/di/scope';
import { codePointBoundaryStart } from '#/_base/text/code-points';
import { userCancellationReason } from '#/_base/utils/abort';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import type { ContextMessage, PromptOrigin } from '#/agent/contextMemory/types';
import { CoreLoopEvent, onCoreLoopEvent } from '#/agent/loop/coreLoopEvent';
import {
  IAgentLoopService,
  isMaxStepsExceededError,
  type Turn,
  type TurnResult,
} from '#/agent/loop/loop';
import { loopUserEntry } from '#/agent/loop/userEntry';
import { agentContextOf } from '#/agent/scopeContext/scopeContext';
import { IAgentTaskService } from '#/agent/task/task';
import { TaskTerminatedNotice } from '#/agent/task/taskOps';
import { IEventBus } from '#/app/event/eventBus';
import { Error2, ErrorCodes, toKimiErrorPayload, type KimiErrorPayload } from '#/errors';
import { ISessionUsageService } from '#/features/usage/session/sessionUsage';
import { APIProviderRateLimitError, isProviderRateLimitError } from '#/llm-adapter/contract/errors';

import type { AgentRunCompletion, AgentRunHandle, AgentRunRequest } from './subagent';

const PARTIAL_OUTPUT_MAX_CHARS = 32 * 1024;
const PARTIAL_OUTPUT_TRUNCATED_MARKER = '[earlier text truncated]';

export const AGENT_RUN_PROMPT_ORIGIN: PromptOrigin = {
  kind: 'system_trigger',
  name: 'subagent',
};

function originForRequest(request: AgentRunRequest): PromptOrigin {
  if (request.kind !== 'prompt') return { kind: 'retry' };
  if (request.helper === undefined) return AGENT_RUN_PROMPT_ORIGIN;
  return { kind: 'system_trigger', name: 'subagent', backgroundHelper: request.helper };
}

const SUBAGENT_MAX_TOKENS_ERROR =
  'Subagent turn failed before completing its final summary: reason=max_tokens';

type CompletedTurnResult = Extract<TurnResult, { readonly type: 'completed' }>;

export interface RunAgentTurnOptions {
  readonly signal: AbortSignal;
  readonly onReady?: () => void;
}

export async function runAgentTurn(
  target: IAgentScopeHandle,
  request: AgentRunRequest,
  options: RunAgentTurnOptions,
): Promise<AgentRunHandle> {
  options.signal.throwIfAborted();
  const loop = target.accessor.get(IAgentLoopService);
  await loop.ready();
  options.signal.throwIfAborted();
  const bus = target.accessor.get(IEventBus);
  const output = collectRunOutput(bus);
  let turn: Turn;
  try {
    const { id } =
      request.kind === 'prompt'
        ? loop.submit(loopUserEntry({
            message: { role: 'user', content: [{ type: 'text', text: request.prompt }] },
            meta: { origin: originForRequest(request), tracked: true },
          }))
        : loop.submit(loopUserEntry({
            message: { role: 'user', content: [] },
            meta: { origin: { kind: 'retry' } },
          }));
    const launched = await loop.waitPrompt(id, 'launched');
    if (launched === undefined) throw new Error2(ErrorCodes.INTERNAL, 'Agent turn could not be started');
    turn = launched;
  } catch (error) {
    output.dispose();
    throw error;
  }
  output.bind(turn.id);

  if (options.onReady !== undefined) {
    void turn.ready.then(() => options.onReady?.()).catch(() => {});
  }

  let firstResult: TurnResult | undefined;
  void turn.result.then(
    (result) => {
      firstResult = result;
    },
    () => {},
  );
  const completion = watchRunCompletion(target, options.signal, () => firstResult).finally(() => {
    output.dispose();
  });
  void completion.catch(() => {});
  return { agentId: target.id, turn, completion, partialOutput: () => output.text() };
}

function watchRunCompletion(
  target: IAgentScopeHandle,
  signal: AbortSignal,
  initialResult: () => TurnResult | undefined,
): Promise<AgentRunCompletion> {
  const loop = target.accessor.get(IAgentLoopService);
  const tasks = target.accessor.get(IAgentTaskService);
  const bus = target.accessor.get(IEventBus);
  return new Promise<AgentRunCompletion>((resolve) => {
    const subscriptions: IDisposable[] = [];
    let disposed = false;
    let abortCleanup: Promise<void> | undefined;

    const dispose = (): void => {
      if (disposed) return;
      disposed = true;
      signal.removeEventListener('abort', onAbort);
      for (const subscription of subscriptions.splice(0)) subscription.dispose();
    };

    const onAbort = (): void => {
      const reason = signal.reason ?? userCancellationReason();
      loop.cancel(undefined, reason, { continue: false });
      abortCleanup ??= stopChildTasks(tasks, loop, reason);
      void evaluate();
    };

    const evaluate = async (): Promise<void> => {
      if (disposed) return;
      try {
        if (signal.aborted) {
          const reason = signal.reason ?? userCancellationReason();
          abortCleanup ??= stopChildTasks(tasks, loop, reason);
          await abortCleanup;
          await stopChildTasks(tasks, loop, reason);
          await loop.settled().catch(() => {});
          await stopChildTasks(tasks, loop, reason);
          if (disposed) return;
          dispose();
          resolve(rejectedRun(reason));
          return;
        }
        if (hasPendingWork(loop, tasks)) return;
        const last = await loop.settled();
        if (disposed) return;
        if (signal.aborted) {
          void evaluate();
          return;
        }
        if (hasPendingWork(loop, tasks)) return;
        const completion = summarizeRun(target, loop, initialResult() ?? last, last);
        dispose();
        resolve(completion);
      } catch (error) {
        if (disposed) return;
        dispose();
        resolve(rejectedRun(error));
      }
    };

    subscriptions.push(
      bus.subscribe(CoreLoopEvent, (envelope) => {
        const event = envelope.event;
        if (event.type === 'turn.ended' && event.continuation === 'turn') return;
        if (event.type === 'prompt.canceled' && !event.canceled) return;
        if (event.type !== 'turn.ended' && event.type !== 'prompt.canceled') return;
        void evaluate();
      }),
      bus.subscribe(TaskTerminatedNotice, () => {
        void evaluate();
      }),
      tasks.onDidChangeTask(() => {
        void evaluate();
      }),
    );
    if (signal.aborted) onAbort();
    else signal.addEventListener('abort', onAbort, { once: true });

    void evaluate();
  });
}

async function rejectedRun(reason: unknown): Promise<AgentRunCompletion> {
  if (reason instanceof Error) throw reason;
  const controller = new AbortController();
  controller.abort(reason);
  controller.signal.throwIfAborted();
  throw new Error('Agent turn failed');
}

function hasPendingWork(loop: IAgentLoopService, tasks: IAgentTaskService): boolean {
  return (
    loop.snapshot().hasPendingRequests ||
    tasks.list(true).length > 0 ||
    (tasks.hasPendingNotifications?.() ?? false)
  );
}

function summarizeRun(
  target: IAgentScopeHandle,
  loop: IAgentLoopService,
  first: TurnResult | undefined,
  last: TurnResult | undefined,
): AgentRunCompletion {
  const initial = first ?? last;
  if (initial === undefined) {
    throw new Error2(ErrorCodes.INTERNAL, 'Agent turn could not be started');
  }
  const fallback = classifyTurnResult(initial);
  const result = last === undefined ? fallback : classifyTurnResult(last);
  const summary = latestAssistantText(target.accessor.get(IAgentContextMemoryService).get());
  const stopReason = result.stopReason;
  if (summary.trim().length === 0) {
    throw new Error2(
      ErrorCodes.AGENT_NO_FINAL_MESSAGE,
      noFinalMessageError(stopReason),
      stopReason === undefined ? undefined : { details: { stopReason } },
    );
  }
  const usage = target.accessor.get(ISessionUsageService)?.status(agentContextOf(target)).total;
  return { summary, usage, stopReason };
}

async function stopChildTasks(
  tasks: IAgentTaskService,
  loop: IAgentLoopService,
  reason: unknown,
): Promise<void> {
  const active = tasks.list(true);
  if (active.length === 0) return;
  loop.suppressTaskNotifications(active.map((task) => task.taskId));
  const message = toRunError(reason).message;
  await Promise.all(active.map((task) => tasks.stop(task.taskId, message)));
}

function classifyTurnResult(result: TurnResult): CompletedTurnResult {
  switch (result.type) {
    case 'completed':
      if (result.truncated) {
        throw new Error2(ErrorCodes.AGENT_MAX_TOKENS_EXCEEDED, SUBAGENT_MAX_TOKENS_ERROR);
      }
      return result;
    case 'failed': {
      const error = result.error;
      if (isProviderRateLimitError(error)) throw error;
      const payload = toKimiErrorPayload(error);
      if (payload.code === ErrorCodes.PROVIDER_RATE_LIMIT) {
        throw providerRateLimitErrorFromPayload(payload);
      }
      if (isMaxStepsExceededError(error)) {
        throw maxStepsErrorFromPayload(payload);
      }
      throw toRunError(error);
    }
    case 'cancelled':
      throw toRunError(result.reason ?? userCancellationReason());
  }
}

function noFinalMessageError(stopReason: string | undefined): string {
  const base = 'Subagent turn ended without a final message';
  return stopReason === undefined ? `${base}.` : `${base} (stop reason: ${stopReason}).`;
}

function maxStepsErrorFromPayload(payload: KimiErrorPayload): Error2 {
  const maxSteps = payload.details?.['maxSteps'];
  const cap = typeof maxSteps === 'number' ? ` (maxSteps=${String(maxSteps)})` : '';
  return new Error2(
    ErrorCodes.LOOP_MAX_STEPS_EXCEEDED,
    `Subagent hit the per-turn step cap${cap} before finishing its handoff.`,
    typeof maxSteps === 'number' ? { details: { maxSteps } } : undefined,
  );
}

function toRunError(error: unknown): Error {
  if (error instanceof Error) return error;
  if (error === undefined || error === null) return new Error('Agent turn failed');
  return new Error(stringifyRunError(error));
}

function stringifyRunError(value: unknown): string {
  if (typeof value === 'string') return value;
  return String(value);
}

function providerRateLimitErrorFromPayload(error: KimiErrorPayload): APIProviderRateLimitError {
  const requestId =
    typeof error.details?.['requestId'] === 'string' ? error.details['requestId'] : null;
  const statusCode =
    typeof error.details?.['statusCode'] === 'number' ? error.details['statusCode'] : undefined;
  return new APIProviderRateLimitError(error.message, requestId, null, null, { statusCode });
}

function latestAssistantText(messages: readonly ContextMessage[]): string {
  for (let i = messages.length - 1; i >= 0; i--) {
    const message = messages[i]!;
    if (message.role !== 'assistant') continue;
    return contentText(message.content);
  }
  return '';
}

function contentText(content: ContextMessage['content']): string {
  if (typeof content === 'string') return content;
  return content
    .filter(
      (part): part is Extract<(typeof content)[number], { type: 'text' }> => part.type === 'text',
    )
    .map((part) => part.text)
    .join('');
}

interface RunOutputCollector extends IDisposable {
  bind(turnId: number | undefined): void;
  text(): string;
}

function collectRunOutput(bus: IEventBus): RunOutputCollector {
  const turns = new Map<number, RunText>();
  let bound = false;
  let boundTurnId: number | undefined;
  const textOf = (turnId: number): RunText | undefined => {
    if (bound && turnId !== boundTurnId) return undefined;
    let text = turns.get(turnId);
    if (text === undefined) {
      text = new RunText();
      turns.set(turnId, text);
    }
    return text;
  };
  const subscriptions = [
    onCoreLoopEvent(bus, 'step.started', (event) => {
      textOf(event.turnId)?.startStep();
    }),
    onCoreLoopEvent(bus, 'llm.delta.part', (event) => {
      if (event.part.type !== 'text') return;
      textOf(event.turnId)?.append(event.part.text);
    }),
    onCoreLoopEvent(bus, 'llm.retry', (event) => {
      if (event.reason === 'recovery') return;
      textOf(event.turnId)?.discardStep();
    }),
  ];
  return {
    bind(turnId) {
      bound = true;
      boundTurnId = turnId;
      for (const id of turns.keys()) {
        if (id !== turnId) turns.delete(id);
      }
    },
    text() {
      return boundTurnId === undefined ? '' : (turns.get(boundTurnId)?.render() ?? '');
    },
    dispose() {
      for (const subscription of subscriptions.splice(0)) subscription.dispose();
    },
  };
}

class RunText {
  private readonly steps: string[] = [];
  private length = 0;
  private truncated = false;

  startStep(): void {
    this.steps.push('');
  }

  append(delta: string): void {
    if (this.steps.length === 0) this.steps.push('');
    this.steps[this.steps.length - 1] += delta;
    this.length += delta.length;
    if (this.length > PARTIAL_OUTPUT_MAX_CHARS * 2) {
      this.dropHead(this.length - PARTIAL_OUTPUT_MAX_CHARS);
    }
  }

  discardStep(): void {
    const last = this.steps.length - 1;
    if (last < 0) return;
    this.length -= this.steps[last]!.length;
    this.steps[last] = '';
  }

  render(): string {
    const text = this.steps
      .map((step) => step.trim())
      .filter((step) => step.length > 0)
      .join('\n\n');
    const start = codePointBoundaryStart(text, Math.max(0, text.length - PARTIAL_OUTPUT_MAX_CHARS));
    const kept = text.slice(start);
    if (kept.length === 0 || (!this.truncated && start === 0)) return kept;
    return `${PARTIAL_OUTPUT_TRUNCATED_MARKER}\n${kept}`;
  }

  private dropHead(excess: number): void {
    this.truncated = true;
    let remaining = excess;
    while (this.steps.length > 1 && this.steps[0]!.length <= remaining) {
      const dropped = this.steps.shift()!;
      remaining -= dropped.length;
      this.length -= dropped.length;
    }
    if (remaining === 0) return;
    const first = this.steps[0]!;
    const start = codePointBoundaryStart(first, Math.min(remaining, first.length));
    this.steps[0] = first.slice(start);
    this.length -= start;
  }
}
