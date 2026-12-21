import type { HookFailure } from '@moonshot-ai/core/hook/result';
import { createUserMessage, type UserMessage } from '@moonshot-ai/core/llm/message';
import { errorText } from '@moonshot-ai/core/llm/protocol/errors';
import type { HookFailedEvent } from '@moonshot-ai/core/loop/contract/emitted';
import type { HookPoint as LoopHookPoint, ToolHookPoint } from '@moonshot-ai/core/loop/contract/hook';
import type { Cause } from '@moonshot-ai/core/loop/contract/outcome';

type HookPoint = LoopHookPoint | ToolHookPoint;

export type { HookFailure };

export interface HookFailureReport {
  readonly failure: HookFailure;
  readonly message: UserMessage;
}

export function hookFailureText(point: HookPoint, error: unknown): string {
  return `[hook failed] ${point}: ${errorText(error)}`;
}

export function hookFailureCause(point: HookPoint, error: unknown, by?: string): Cause {
  return { ...(by === undefined ? {} : { by }), reason: 'hook_failed', message: hookFailureText(point, error) };
}

export function hookFailureMessage(point: HookPoint, error: unknown): UserMessage {
  return createUserMessage(hookFailureText(point, error), { source: 'hook', key: point });
}

export function hookFailureReports(point: HookPoint, failures: readonly HookFailure[]): HookFailureReport[] {
  return failures.map((failure) => ({ failure, message: hookFailureMessage(point, failure.error) }));
}

export function runtimeFailure(error: unknown): HookFailure {
  return { error, paused: false, blocking: false };
}

export function hookFailedEvent(
  point: HookPoint,
  turnId: number,
  step: number,
  failure: HookFailure,
): HookFailedEvent {
  return {
    type: 'hook.failed',
    point,
    hookId: failure.hookId,
    turnId,
    step,
    error: failure.error,
    paused: failure.paused,
  };
}
