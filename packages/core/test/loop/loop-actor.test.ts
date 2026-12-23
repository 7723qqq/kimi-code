import { describe, expect, it } from 'bun:test';

import type { ToolCall } from '@moonshot-ai/core/llm/message';
import { createAssistantMessage, createUserMessage } from '@moonshot-ai/core/llm/message';
import type { LoopToolExecutor } from '#/loop/create-loop';
import { createLoopHookRegistry } from '#/hook/loop/registry';
import { createLoop } from '#/loop/index';
import type { LoopLlmRequester } from '#/loop/request';
import type { TurnOutcome } from '#/loop/contract/outcome';
import type { LlmOutcome } from '#/llm/response';
import { emptyUsage } from '@moonshot-ai/core/llm/usage';
import type {
  ToolDetachAck,
  ToolExecutionHandler,
  ToolExecutionResponse,
  ToolResult,
} from '#/tool/types';

function legacy(outcome: () => LlmOutcome): LoopLlmRequester {
  return { generate: () => Promise.resolve(outcome()) };
}

function textOutcome(text: string): LlmOutcome {
  const usage = emptyUsage();
  return { type: 'done', message: createAssistantMessage([{ type: 'text', text }], [], { usage }), usage };
}

function toolCallOutcome(call: ToolCall): LlmOutcome {
  const usage = emptyUsage();
  return { type: 'done', message: createAssistantMessage([], [call], { usage }), usage };
}

function snapshotOf(call: ToolCall, taskId: string) {
  return {
    id: call.id,
    taskId,
    name: call.name,
    status: 'running' as const,
    phase: 'execute' as const,
    args: {},
    timing: { total: { startedAt: 0, endedAt: null, elapsedMs: 0 }, execute: null },
    detached: false,
    fields: {},
  };
}

function hangingHandler(call: ToolCall): ToolExecutionHandler {
  const response = new Promise<ToolExecutionResponse>(() => {});
  const taskId = 'task-hang';
  return Object.assign(response, {
    taskId,
    wait: () => new Promise<ToolResult>(() => {}),
    stop: () => new Promise<ToolResult>(() => {}),
    detach: () => undefined,
    snapshot: () => snapshotOf(call, taskId),
    output: () => ({ totalBytes: 0, preview: '', truncated: false }),
    fields: () => ({}),
    observe: () => () => {},
  }) as unknown as ToolExecutionHandler;
}

function detachingHandler(call: ToolCall, result: ToolResult, delayMs: number): ToolExecutionHandler {
  const taskId = 'task-detach';
  const ack: ToolDetachAck = {
    detached: true,
    taskId,
    toolCallId: call.id,
    content: [{ type: 'text', text: 'moved to background' }],
  };
  return Object.assign(Promise.resolve(ack as ToolExecutionResponse), {
    taskId,
    wait: () => new Promise<ToolResult>((resolve) => setTimeout(() => resolve(result), delayMs)),
    stop: () => Promise.resolve(result),
    detach: () => ack,
    snapshot: () => snapshotOf(call, taskId),
    output: () => ({ totalBytes: 0, preview: '', truncated: false }),
    fields: () => ({}),
    observe: () => () => {},
  }) as unknown as ToolExecutionHandler;
}

async function waitFor(assertion: () => boolean, timeoutMs = 2_000): Promise<void> {
  const deadline = Date.now() + timeoutMs;
  while (!assertion()) {
    if (Date.now() >= deadline) throw new Error('condition was never met');
    await Bun.sleep(5);
  }
}

const throwingExecutor: LoopToolExecutor = {
  execute: () => {
    throw new Error('unexpected tool call');
  },
};

describe('loop listener failures', () => {
  it('does not escalate a throwing listener into an unhandled rejection', async () => {
    const rejections: unknown[] = [];
    const onUnhandled = (reason: unknown): void => {
      rejections.push(reason);
    };
    process.on('unhandledRejection', onUnhandled);
    try {
      const loop = createLoop({
        requester: legacy(() => textOutcome('ok')),
        executor: throwingExecutor,
      });
      loop.subscribe(() => {
        throw new Error('listener boom');
      });

      const outcome = await loop.runTurn(createUserMessage('hello'));
      await Bun.sleep(50);

      expect(outcome.type).toBe('done');
      expect(rejections).toEqual([]);
      await loop.close();
    } finally {
      process.off('unhandledRejection', onUnhandled);
    }
  });

  it('reports listener failures through onListenerError when it is provided', async () => {
    const reported: { readonly error: unknown; readonly type: string | undefined }[] = [];
    const loop = createLoop({
      requester: legacy(() => textOutcome('ok')),
      executor: throwingExecutor,
      onListenerError: (error, event) => {
        reported.push({ error, type: event?.type });
      },
    });
    loop.subscribe(() => {
      throw new Error('listener boom');
    });

    expect((await loop.runTurn(createUserMessage('hello'))).type).toBe('done');
    expect(reported.length).toBeGreaterThan(0);
    expect(reported.every((entry) => entry.error instanceof Error)).toBe(true);
    await loop.close();
  });
});

describe('loop abort and close deadlines', () => {
  it('forces an aborted acting turn to finish after the grace period', async () => {
    const call: ToolCall = { type: 'function', id: 'call-hang', name: 'hang', arguments: '{}' };
    const loop = createLoop({
      requester: legacy(() => toolCallOutcome(call)),
      executor: { execute: (toolCall) => hangingHandler(toolCall) },
      abortGraceMs: 20,
    });

    const turn = loop.runTurn(createUserMessage('go'));
    await waitFor(() => loop.state.calls.length === 1);
    loop.abort('stop');

    const settled = await Promise.race([
      turn,
      Bun.sleep(2_000).then(() => 'timeout' as const),
    ]);
    expect(settled).not.toBe('timeout');
    expect((settled as TurnOutcome).type).toBe('aborted');
    await loop.close();
  });

  it('forces a closing acting turn to finish after the grace period', async () => {
    const call: ToolCall = { type: 'function', id: 'call-hang', name: 'hang', arguments: '{}' };
    const loop = createLoop({
      requester: legacy(() => toolCallOutcome(call)),
      executor: { execute: (toolCall) => hangingHandler(toolCall) },
      abortGraceMs: 20,
    });

    const turn = loop.runTurn(createUserMessage('go'));
    await waitFor(() => loop.state.calls.length === 1);

    const closed = await Promise.race([
      loop.close().then(() => 'closed' as const),
      Bun.sleep(2_000).then(() => 'timeout' as const),
    ]);
    expect(closed).toBe('closed');
    expect((await turn).type).toBe('aborted');
  });
});

describe('loop reset', () => {
  it('drops a parked completion continuation so a stale continue never runs', async () => {
    const call: ToolCall = { type: 'function', id: 'call-detach', name: 'detach', arguments: '{}' };
    const result: ToolResult = {
      toolCallId: call.id,
      content: [{ type: 'text', text: 'background done' }],
      outcome: { type: 'success' },
    };
    let requests = 0;
    let resolveCompletion: (message: ReturnType<typeof createUserMessage>) => void = () => undefined;
    const completion = new Promise<ReturnType<typeof createUserMessage>>((resolve) => {
      resolveCompletion = resolve;
    });

    const loop = createLoop({
      requester: legacy(() => {
        requests += 1;
        return requests === 1 ? toolCallOutcome(call) : textOutcome('second step');
      }),
      executor: { execute: (toolCall) => detachingHandler(toolCall, result, 0) },
      completionMessage: () => completion,
      shouldQueueTaskNotification: () => false,
    });

    const turn = loop.runTurn(createUserMessage('go'));
    expect((await turn).type).toBe('done');
    await waitFor(() => loop.state.completionPending === true);
    const requestsBeforeReset = requests;

    loop.continue();
    await loop.reset(async () => ({ messages: [createUserMessage('fresh')] }));

    resolveCompletion(createUserMessage('async tool completed'));
    await Bun.sleep(50);

    expect(requests).toBe(requestsBeforeReset);
    expect(loop.state.status).not.toBe('running');
    await loop.close();
  });
});

describe('step.starting context refresh', () => {
  it('passes refreshed messages to later hooks when an earlier hook calls setContext', async () => {
    const seenBySecondHook: string[] = [];
    const seenByRequest: string[] = [];
    let loop!: ReturnType<typeof createLoop>;
    const registry = createLoopHookRegistry({
      readMessages: () => loop.state.messages,
    });
    registry.addLoopHook({
      point: 'step.starting',
      id: 'compact',
      hook: () => {
        loop.setContext([createUserMessage('compacted')], 'compaction');
      },
    });
    registry.addLoopHook({
      point: 'step.starting',
      id: 'guard',
      hook: (event) => {
        seenBySecondHook.push(
          event.messages.map((m) => (m.content[0]?.type === 'text' ? m.content[0].text : '')).join('|'),
        );
        return {
          messages: [...event.messages, createUserMessage('ledger')],
        };
      },
    });
    loop = createLoop({
      hook: registry.hook,
      requester: {
        generate: (request) => {
          seenByRequest.push(
            (request.content?.messages ?? []).map((m) => (m.content[0]?.type === 'text' ? m.content[0].text : '')).join('|'),
          );
          return Promise.resolve(textOutcome('ok'));
        },
      },
      executor: throwingExecutor,
    });

    const outcome = await loop.runTurn(createUserMessage('original'));

    expect(outcome.type).toBe('done');
    expect(seenBySecondHook).toEqual(['compacted']);
    expect(seenByRequest).toEqual(['compacted|ledger']);
    await loop.close();
  });

  it('does not overwrite a compaction with a rewrite built from stale step.starting messages', async () => {
    const seenByRequest: string[] = [];
    let loop!: ReturnType<typeof createLoop>;
    const registry = createLoopHookRegistry();
    registry.addLoopHook({
      point: 'step.starting',
      id: 'compact',
      hook: () => {
        loop.setContext([createUserMessage('compacted')], 'compaction');
      },
    });
    registry.addLoopHook({
      point: 'step.starting',
      id: 'stale-guard',
      hook: (event) => ({
        messages: [...event.messages, createUserMessage('stale-ledger')],
      }),
    });
    loop = createLoop({
      hook: registry.hook,
      requester: {
        generate: (request) => {
          seenByRequest.push(
            (request.content?.messages ?? []).map((m) => (m.content[0]?.type === 'text' ? m.content[0].text : '')).join('|'),
          );
          return Promise.resolve(textOutcome('ok'));
        },
      },
      executor: throwingExecutor,
    });

    const outcome = await loop.runTurn(createUserMessage('original'));

    expect(outcome.type).toBe('done');
    expect(seenByRequest).toEqual(['compacted']);
    await loop.close();
  });
});
