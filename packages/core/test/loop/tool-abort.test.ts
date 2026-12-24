import { describe, expect, it } from 'vitest';

import { createUserMessage, type ToolCall } from '#/llm/message';
import type { LoopToolContext } from '#/loop/create-loop';
import { createLoop } from '#/loop/index';
import { ToolExecutor } from '#/tool/tool-executor';
const DEFAULT_TASK_STOP_GRACE_MS = 2_000;
import { deferred, done, fullRequester } from './helpers';

describe('tool signal isolation from turn and step abort signals', () => {
  it('keeps handler task signal independent of external steer/turn signals and stops it only via stop (abortBatch)', async () => {
    const toolStarted = deferred();
    const releaseTool = deferred();
    let taskSignal: AbortSignal | undefined;
    const executor = new ToolExecutor([
      {
        name: 'external_signal_probe',
        description: 'records task signal',
        parameters: { type: 'object' },
        execute: async (ctx) => {
          taskSignal = ctx.signal;
          toolStarted.resolve();
          await releaseTool.promise;
          return { content: [{ type: 'text', text: 'ok' }] };
        },
      },
    ]);
    const steerSignal = new AbortController();
    const handler = executor.execute(
      { type: 'function', id: 'call_external_probe', name: 'external_signal_probe', arguments: '{}' },
      { origin: 'loop', turnId: 1, steerSignal: steerSignal.signal },
    );
    await toolStarted.promise;

    expect(taskSignal).toBeDefined();
    expect(taskSignal).not.toBe(steerSignal.signal);
    expect(taskSignal!.aborted).toBe(false);

    steerSignal.abort('steer');
    expect(taskSignal!.aborted).toBe(false);
    expect(handler.snapshot().status).toBe('running');

    const stopped = handler.stop('explicit abortBatch stop');
    expect(taskSignal!.aborted).toBe(true);
    releaseTool.resolve();
    await stopped;
    await handler.wait();
  });
});
