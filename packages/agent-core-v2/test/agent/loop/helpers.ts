import { legacyTool } from '#test/tools/fixtures/execute-tool';
import type { CoreLoopEvent } from '#/agent/loop/coreLoopEvent';
import type { IAgentLoopService, Turn } from '#/agent/loop/loop';
import type { TurnEndedPayload } from '#/agent/loop/turnOps';
import { IAgentToolRegistryService } from '#/agent/toolRegistry/toolRegistry';
import { IAgentProfileService } from '#/index';
import type { ExecutableTool } from '#/tool/toolContract';
import type { ExecutableToolResult, ToolExecution } from '#test/harness/legacyTypes';

import type { UserMessage } from '#human/llm/message';

import {
  createTestAgent,
  type TestAgentContext,
  type TestAgentOptions,
  type TestAgentServiceOverride,
} from '../../harness';
import { submitPromptTurn } from './stubs';

export interface Deferred<T = void> {
  readonly promise: Promise<T>;
  readonly resolve: (value: T) => void;
}

export function deferred<T = void>(): Deferred<T> {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((resolvePromise) => {
    resolve = resolvePromise;
  });
  return { promise, resolve };
}

export function nextTurnMessage(text: string): UserMessage {
  return { role: 'user', content: [{ type: 'text', text }] };
}

export function submitTurn(
  loop: IAgentLoopService,
  input: { readonly message: UserMessage },
): { readonly turn: Turn } {
  return submitPromptTurn(loop, {
    message: input.message,
    meta: { origin: { kind: 'user' } },
  });
}

export interface EchoCall {
  readonly id: string;
  readonly turnId: number;
  readonly args: { readonly text: string };
}

export interface EchoTool extends ExecutableTool<{ readonly text: string }> {
  readonly calls: EchoCall[];
}

export function makeEchoTool(): EchoTool {
  const calls: EchoCall[] = [];
  const tool: ExecutableTool<{ readonly text: string }> = legacyTool({
    name: 'echo',
    description: 'Echo back the input text.',
    parameters: {
      type: 'object',
      properties: { text: { type: 'string' } },
      required: ['text'],
      additionalProperties: false,
    },
    resolveExecution: (input): ToolExecution => ({
      approvalRule: 'echo',
      execute: async (ctx): Promise<ExecutableToolResult> => {
        calls.push({ id: ctx.toolCallId ?? '', turnId: ctx.turnId ?? 0, args: input });
        return { output: input.text };
      },
    }),
  });
  return Object.assign(tool, { calls });
}

export interface GatedTool extends ExecutableTool<Record<string, never>> {
  readonly started: Deferred;
  readonly calls: Array<{ readonly id: string; readonly turnId: number }>;
  release(): void;
}

export function makeGatedTool(): GatedTool {
  const started = deferred();
  const calls: Array<{ readonly id: string; readonly turnId: number }> = [];
  let release!: () => void;
  const gate = new Promise<void>((resolve) => {
    release = resolve;
  });
  const tool: ExecutableTool<Record<string, never>> = legacyTool({
    name: 'gated',
    description: 'Blocks until the test releases it.',
    parameters: { type: 'object', properties: {}, additionalProperties: false },
    resolveExecution: (): ToolExecution => ({
      approvalRule: 'gated',
      execute: async (ctx): Promise<ExecutableToolResult> => {
        calls.push({ id: ctx.toolCallId ?? '', turnId: ctx.turnId ?? 0 });
        started.resolve();
        await gate;
        return { output: 'gated done' };
      },
    }),
  });
  return Object.assign(tool, { started, calls, release: () =>{  release(); } });
}

export function registerTool(ctx: TestAgentContext, tool: ExecutableTool): void {
  ctx.get(IAgentToolRegistryService).register(tool);
  const profile = ctx.get(IAgentProfileService);
  const active = [...(profile.data().activeToolNames ?? [])];
  if (!active.includes(tool.name)) {
    profile.update({ activeToolNames: [...active, tool.name] });
  }
}

export function createLoopTestAgent(
  ...inputs: readonly (TestAgentServiceOverride | TestAgentOptions)[]
): TestAgentContext {
  return createTestAgent(...inputs);
}


export function coreLoopEnvelopes(ctx: TestAgentContext): CoreLoopEvent[] {
  return ctx.allEvents
    .filter((entry) => entry.type === '[rpc]' && entry.event === 'core.loop.event')
    .map((entry) => entry.args as CoreLoopEvent);
}

export function turnEndedPayload(ctx: TestAgentContext): TurnEndedPayload | undefined {
  const envelope = coreLoopEnvelopes(ctx)
    .filter((entry) => entry.event.type === 'turn.ended')
    .at(-1);
  return envelope?.committed;
}

export function wireStepEnds(ctx: TestAgentContext): Array<Record<string, unknown>> {
  return ctx.allEvents
    .filter((entry) => entry.type === '[wire]' && entry.event === 'context.append_loop_event')
    .map((entry) => (entry.args as { readonly event?: Record<string, unknown> }).event)
    .filter(
      (event): event is Record<string, unknown> =>
        event !== undefined && event['type'] === 'step.end',
    );
}
