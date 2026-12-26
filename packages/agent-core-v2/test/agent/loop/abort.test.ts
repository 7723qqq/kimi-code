import { legacyTool } from '#test/tools/fixtures/execute-tool';
import { afterEach, beforeEach, describe, expect, it } from 'bun:test';

import { onCoreLoopEvent } from '#/agent/loop/coreLoopEvent';
import { IAgentLoopService } from '#/agent/loop/loop';
import { IEventBus } from '#/app/event/eventBus';
import { ISessionUsageService } from '#/features/usage/session/sessionUsage';
import type { ExecutableTool } from '#/tool/toolContract';
import type { ExecutableToolResult, ToolExecution } from '#test/harness/legacyTypes';


import {
  permissionModeServices,
  requesterFromGenerateFn,
  type LegacyGenerateFn,
  type TestAgentContext,
} from '../../harness';
import {
  coreLoopEnvelopes,
  createLoopTestAgent,
  makeEchoTool,
  nextTurnMessage,
  registerTool,
  submitTurn,
} from './helpers';

type GenerateFn = LegacyGenerateFn;

function rpcEvents(ctx: TestAgentContext, event: string): Array<Record<string, unknown>> {
  if (event === 'turn.ended') {
    return coreLoopEnvelopes(ctx)
      .filter((envelope) => envelope.event.type === 'turn.ended')
      .map((envelope) => (envelope.committed ?? envelope.event) as unknown as Record<string, unknown>);
  }
  return ctx.allEvents
    .filter((entry) => entry.type === '[rpc]' && entry.event === event)
    .map((entry) => entry.args as Record<string, unknown>);
}

function makeAbortAwareTool(
  name: string,
  onStarted?: () => void,
): ExecutableTool<Record<string, never>> {
  return legacyTool({
    name,
    description: 'Hangs until aborted.',
    parameters: { type: 'object', properties: {}, additionalProperties: false },
    resolveExecution: (): ToolExecution => ({
      approvalRule: name,
      execute: async ({ signal }): Promise<ExecutableToolResult> => {
        onStarted?.();
        if (!signal.aborted) {
          await new Promise<void>((_resolve, reject) => {
            signal.addEventListener('abort', () => reject(signal.reason), { once: true });
          });
        }
        return { output: 'never reached' };
      },
    }),
  });
}

describe('Agent loop — abort handling', () => {
  let ctx: TestAgentContext;

  beforeEach(async () => {
    ctx = createLoopTestAgent();
    await ctx.open();
  });

  afterEach(async () => {
    await ctx.dispose();
  });

  it('returns cancelled when the LLM call itself observes the signal', async () => {
    const loop = ctx.get(IAgentLoopService);
    const subscription = onCoreLoopEvent(ctx.get(IEventBus), 'llm.delta.part', () => {
      loop.cancel();
    });

    ctx.mockNextResponse({ type: 'text', text: 'partial' }, { type: 'text', text: ' more' });
    const { turn } = submitTurn(loop, { message: nextTurnMessage('Hello') });
    await expect(turn.result).resolves.toMatchObject({ type: 'cancelled' });
    subscription.dispose();

    expect(ctx.llmCalls).toHaveLength(1);
    expect(rpcEvents(ctx, 'turn.ended')[0]).toMatchObject({
      reason: 'cancelled',
      interruptReason: 'user_cancelled',
    });
  });

  it('preserves usage already recorded by an earlier step when later steps abort', async () => {
    const usages = [
      { inputOther: 100, output: 50, inputCacheRead: 0, inputCacheCreation: 0 },
      { inputOther: 7, output: 11, inputCacheRead: 0, inputCacheCreation: 0 },
    ];
    let requestIndex = 0;
    const generate: GenerateFn = async () => {
      const usage = usages[requestIndex];
      if (usage === undefined) throw new Error('Unexpected model request');
      requestIndex += 1;
      return {
        id: `abort-usage-${String(requestIndex)}`,
        message: {
          role: 'assistant',
          content: [],
          toolCalls: [
            {
              type: 'function',
              id: `tc-${String(requestIndex)}`,
              name: requestIndex === 1 ? 'echo' : 'hang',
              arguments: requestIndex === 1 ? '{"text":"hi"}' : '{}',
            },
          ],
        },
        usage,
        finishReason: 'tool_calls',
        rawFinishReason: 'tool_calls',
      };
    };

    const echo = makeEchoTool();
    const hangStarted = deferredVoid();
    const hang = makeAbortAwareTool('hang', () => hangStarted.resolve());
    ctx = createLoopTestAgent(
      { generate: requesterFromGenerateFn(generate) },
      permissionModeServices('yolo'),
    );
    await ctx.open();
    registerTool(ctx, echo);
    registerTool(ctx, hang);

    const { turn } = submitTurn(ctx.get(IAgentLoopService), { message: nextTurnMessage('run') });
    await hangStarted.promise;
    turn.cancel();
    await expect(turn.result).resolves.toMatchObject({ type: 'cancelled' });

    expect(ctx.get(ISessionUsageService).status(ctx.agentContext).total).toEqual({
      inputOther: 107,
      output: 61,
      inputCacheRead: 0,
      inputCacheCreation: 0,
    });
  });

  it('pairs every tool.call with a tool.result when aborted mid-batch', async () => {
    const started = deferredVoid();
    let starts = 0;
    const work = makeAbortAwareTool('work', () => {
      starts += 1;
      if (starts === 1) started.resolve();
    });
    ctx = createLoopTestAgent(permissionModeServices('yolo'));
    await ctx.open();
    registerTool(ctx, work);

    ctx.mockNextResponse(
      { type: 'function', id: 'tc-1', name: 'work', arguments: '{}' },
      { type: 'function', id: 'tc-2', name: 'work', arguments: '{}' },
      { type: 'function', id: 'tc-3', name: 'work', arguments: '{}' },
    );

    const { turn } = submitTurn(ctx.get(IAgentLoopService), { message: nextTurnMessage('run') });
    await started.promise;
    turn.cancel();
    await expect(turn.result).resolves.toMatchObject({ type: 'cancelled' });

    const callIds = rpcEvents(ctx, 'tool.call.started')
      .map((e) => e['toolCallId'])
      .toSorted();
    const resultIds = rpcEvents(ctx, 'tool.result')
      .map((e) => e['toolCallId'])
      .toSorted();
    expect(callIds).toEqual(['tc-1', 'tc-2', 'tc-3']);
    expect(resultIds).toEqual(callIds);
  });

  it('does not crash when an aborted turn still has work to drain', async () => {
    const started = deferredVoid();
    const hang = makeAbortAwareTool('hang', () => started.resolve());
    ctx = createLoopTestAgent(permissionModeServices('yolo'));
    await ctx.open();
    registerTool(ctx, hang);

    ctx.mockNextResponse({ type: 'function', id: 'tc-1', name: 'hang', arguments: '{}' });

    const { turn } = submitTurn(ctx.get(IAgentLoopService), { message: nextTurnMessage('run') });
    await started.promise;
    turn.cancel();
    await expect(turn.result).resolves.toMatchObject({ type: 'cancelled' });

    expect(rpcEvents(ctx, 'turn.ended')).toHaveLength(1);
    expect(rpcEvents(ctx, 'tool.result')).toHaveLength(1);
  });
});

function deferredVoid(): { readonly promise: Promise<void>; readonly resolve: () => void } {
  let resolve!: () => void;
  const promise = new Promise<void>((resolvePromise) => {
    resolve = resolvePromise;
  });
  return { promise, resolve };
}
