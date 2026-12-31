import { describe, expect, it } from 'bun:test';
import { isSessionTurnLimitError, SESSION_TURN_LIMIT_EXCEEDED } from '@moonshot-ai/core/llm/policy/retry';

import type { ContextMessage } from '#/agent/contextMemory/types';
import { currentWindowStart } from '#/agent/contextMemory/compactionHandoff';
import { LoopControlSchema } from '#/agent/loop/loopControlConfig';
import { IAgentProfileService } from '#/agent/profile/profile';
import { IConfigService } from '#/app/config/config';
import { IAgentFullCompactionService } from '#/features/compaction/fullCompaction';
import { localCompactionSummary } from '#/features/compaction/localCompaction';
import { boundedTurnTail, countModelTurns, modelTurnThreshold } from '#/features/compaction/turnBudget';
import type { ProviderConfig } from '#/features/providerCatalog/catalog/provider/provider';
import { ProviderConfigSchema } from '#/features/providerCatalog/config/configSection';
import { openTestAgent } from '../../harness';

function textStream(text: string): Response {
  const events = [
    { type: 'response.output_text.delta', delta: text },
    { type: 'response.completed', response: { id: 'resp_ok', status: 'completed', usage: { input_tokens: 256, output_tokens: 10 } } },
  ];
  return new Response(events.map((event) => `data: ${JSON.stringify(event)}\n\n`).join(''), {
    headers: { 'content-type': 'text/event-stream' },
  });
}

function rejection(status = 400, code = SESSION_TURN_LIMIT_EXCEEDED): Response {
  return Response.json({ error: { code, message: 'Session full' } }, { status });
}

async function responsesAgent(config: ProviderConfig, ...replies: Response[]) {
  const requests: { path: string; body: string; window: string | null; metadata: string | null }[] = [];
  const endpoint = async (input: Parameters<typeof fetch>[0], init?: Parameters<typeof fetch>[1]) => {
    const request = input instanceof Request ? new Request(input, init) : new Request(String(input), init);
    const path = new URL(request.url).pathname;
    requests.push({ path, body: await request.text(), window: request.headers.get('x-codex-window-id'), metadata: request.headers.get('x-codex-turn-metadata') });
    const reply = replies.shift();
    if (reply === undefined) throw new Error(`Unexpected request to ${path}`);
    return reply;
  };
  const ctx = await openTestAgent({
    autoConfigure: false,
    model: { fetch: endpoint as typeof fetch },
    initialConfig: {
      providers: { gateway: { type: 'openai_responses', apiKey: 'test-key', baseUrl: 'https://gateway.example.test/v1', ...config } },
      models: { example: { provider: 'gateway', model: 'gpt-6.3-astra', maxContextSize: 977_000 } },
      defaultProvider: 'gateway',
      defaultModel: 'example',
      loopControl: { maxAttemptsPerStep: 1 },
    },
  });
  ctx.get(IAgentProfileService).update({ modelAlias: 'example', systemPrompt: 'Test context', thinkingLevel: 'off' });
  return { ctx, requests };
}

describe('provider turn budget', () => {
  it('recognizes the structured code only for a session error', () => {
    expect(isSessionTurnLimitError({ cause: { details: { providerErrorCode: SESSION_TURN_LIMIT_EXCEEDED, statusCode: 400 } } })).toBe(true);
    for (const statusCode of [401, 429, 500]) {
      expect(isSessionTurnLimitError({ statusCode, code: SESSION_TURN_LIMIT_EXCEEDED })).toBe(false);
    }
    expect(isSessionTurnLimitError({ statusCode: 400, message: SESSION_TURN_LIMIT_EXCEEDED })).toBe(false);
    const cycle: { cause?: unknown } = {};
    cycle.cause = cycle;
    expect(isSessionTurnLimitError(cycle)).toBe(false);
    expect(modelTurnThreshold(undefined)).toBe(Infinity);
    expect(modelTurnThreshold(100)).toBe(80);
    for (const value of [{ maxModelTurns: 0 }, { maxModelTurns: 2.5 }, { compactTurnRatio: 1 }, { compactTurnRatio: 0 }, { compactionMode: 'unknown' }]) {
      expect(ProviderConfigSchema.safeParse(value).success).toBe(false);
    }
  });

  it('bounds tool exchanges without retaining an orphan result or counting a placeholder', () => {
    const history: ContextMessage[] = [
      { role: 'assistant', content: [], toolCalls: [{ type: 'function', id: 'old', name: 'Read', arguments: '{}' }] },
      { role: 'tool', content: [], toolCalls: [], toolCallId: 'old' },
      { role: 'assistant', content: [], toolCalls: [{ type: 'function', id: 'new', name: 'Read', arguments: '{}' }] },
      { role: 'tool', content: [], toolCalls: [], toolCallId: 'new' },
      { role: 'user', content: [{ type: 'text', text: 'pending' }], toolCalls: [] },
    ];
    expect(countModelTurns([...history, { role: 'assistant', partial: true, toolCalls: [], content: [] }])).toBe(2);
    expect(boundedTurnTail(history, 1)).toEqual(history.slice(2));
    expect(boundedTurnTail(history, 0)).toEqual(history.slice(4));
    const pending = history.slice(4);
    const interleaved = [...history.slice(0, 1), ...pending, ...history.slice(1, 4)];
    expect(boundedTurnTail(interleaved, 1)).toEqual([...pending, ...history.slice(2, 4)]);
  });

  it('requires a positive whole number of replies and a known trigger', () => {
    expect(LoopControlSchema.safeParse({ compactionTriggerMode: 'both' }).success).toBe(false);
    for (const turns of [0, -1, 1.25, '5', Infinity, Number.MAX_SAFE_INTEGER + 1]) {
      expect(LoopControlSchema.safeParse({ compactionTriggerTurns: turns }).success).toBe(false);
    }
    expect(LoopControlSchema.safeParse({ compactionTriggerTurns: 1 }).success).toBe(true);
  });

  it('counts only replies after the retained history of the last successful compaction', () => {
    const reply: ContextMessage = { role: 'assistant', content: [{ type: 'text', text: 'old' }], toolCalls: [] };
    const summary: ContextMessage = {
      role: 'user', content: [], toolCalls: [], origin: { kind: 'compaction_summary' },
      compactionRetainedAfter: 1,
    };
    const history: ContextMessage[] = [reply, summary, reply, {
      role: 'assistant', content: [], toolCalls: [{ type: 'function', id: 'new', name: 'Read', arguments: '{}' }],
    }];
    expect(countModelTurns(history, currentWindowStart(history))).toBe(1);
  });

  it('triggers on exactly N model replies despite token pressure and starts counting again', async () => {
    const { ctx, requests } = await responsesAgent(
      { compactionMode: 'local', maxModelTurns: 2, compactTurnRatio: 0.5 },
      textStream('second answer'), textStream('first after compact'),
    );
    await ctx.get(IConfigService).set('loopControl', {
      compactionTriggerMode: 'turns', compactionTriggerTurns: 2, compactionTriggerRatio: 0.5,
    });
    ctx.appendExchange(1, 'old question', 'old answer', 950_000);
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'second question' }] });
    await ctx.untilTurnEnd();
    await ctx.get(IAgentFullCompactionService).settled();
    expect(requests[0]?.body).not.toContain('Local context handoff');
    expect(requests[0]?.body).toContain('old answer');
    expect(ctx.context.get().filter((m) => m.origin?.kind === 'compaction_summary')).toHaveLength(1);
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'new window' }] });
    await ctx.untilTurnEnd();
    await ctx.get(IAgentFullCompactionService).settled();
    expect(requests).toHaveLength(2);
    expect(requests[1]?.body).toContain('second answer');
    expect(countModelTurns(ctx.context.get(), currentWindowStart(ctx.context.get()))).toBe(1);
    await ctx.expectResumeMatches();
  });

  it('uses only the token threshold after switching back, even with a provider turn budget', async () => {
    const { ctx, requests } = await responsesAgent(
      { compactionMode: 'local', maxModelTurns: 2 }, textStream('low usage'), textStream('done'),
    );
    const config = ctx.get(IConfigService);
    await config.set('loopControl', { compactionTriggerMode: 'turns', compactionTriggerTurns: 1 });
    await config.set('loopControl', { compactionTriggerMode: 'tokens', compactionTriggerRatio: 0.7 });
    ctx.appendExchange(1, 'earlier', 'one reply', 100);
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'below' }] });
    await ctx.untilTurnEnd();
    expect(requests[0]?.body).not.toContain('Local context handoff');
    ctx.appendExchange(3, 'higher', 'large history', 700_000);
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'above' }] });
    await ctx.untilTurnEnd();
    expect(requests[1]?.body).toContain('Local context handoff');
    expect(requests[1]?.body).toContain('above');
  });

  it('uses a local handoff without sending a summary request and cuts at the unfiltered index', async () => {
    const { ctx, requests } = await responsesAgent({ compactionMode: 'local' }, textStream('Resumed'));
    ctx.appendUserMessage([{ type: 'text', text: 'Describe the parser.' }]);
    ctx.appendSystemReminder('Empty tools', {
      kind: 'injection', variant: 'loadable-tools', disclosure: { kind: 'snapshot', tools: [] },
    });
    ctx.appendAssistantTurn(1, 'The parser tokenizes the input.');
    const finished = ctx.once('compaction.completed');
    await ctx.rpc.beginCompaction({});
    await finished;
    expect(requests).toHaveLength(0);
    expect(ctx.compactHistory().some((m) => m.role === 'assistant')).toBe(false);
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Describe the emitter.' }] });
    await ctx.untilTurnEnd();
    expect(requests).toHaveLength(1);
    expect(requests[0]?.body).toContain('The parser tokenizes the input.');
    expect(requests[0]?.body).toContain('Describe the emitter.');
    expect(ctx.tokenCounting.statusSize()).toBe(266);
    await ctx.expectResumeMatches();
  });

  it('uses a configured turn threshold even with missing usage and switches windows after native compaction', async () => {
    const { ctx, requests } = await responsesAgent({
      maxModelTurns: 5, compactTurnRatio: 0.4, compactionMode: 'responses', compactionMetadata: true,
    }, Response.json({ output: [{ type: 'compaction', encrypted_content: 'opaque-window' }] }),
    textStream('Portable task state'), textStream('Resumed'));
    ctx.appendExchange(1, 'first question', 'first answer', 10);
    ctx.appendAssistantText(2, 'answer without usage');
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'pending question' }] });
    const events = await ctx.untilTurnEnd();
    expect(requests.map((req) => req.path)).toEqual(['/v1/responses/compact', '/v1/responses', '/v1/responses']);
    expect(requests[0]?.body).toContain('answer without usage');
    expect(requests[1]?.body).toContain('opaque-window');
    expect(requests[2]?.body).not.toContain('opaque-window');
    expect(requests[2]?.body).toContain('pending question');
    expect(requests[2]?.body).toContain('Portable task state');
    expect(requests[0]?.metadata).toContain('compaction');
    expect(requests[0]?.window).toBeTruthy();
    expect(requests[1]?.window).toBe(requests[0]?.window);
    expect(requests[2]?.window).not.toBe(requests[0]?.window);
    expect(requests[2]?.metadata).toContain('kimi-code');
    expect(events).toContainEqual(expect.objectContaining({ event: 'compaction.completed' }));
    expect(events).toContainEqual(expect.objectContaining({ event: 'turn.ended', args: expect.objectContaining({ reason: 'completed' }) }));
    expect(ctx.context.get().at(-1)?.usage?.inputOther).toBe(256);
    expect(ctx.tokenCounting.latestMeasured()).toBe(266);
    await ctx.expectResumeMatches();
  });

  it('handles a streamed turn limit in a manual summary and preserves the pending user input', async () => {
    const rejected = new Response(`data: ${JSON.stringify({
      type: 'response.failed', response: { status: 'failed', error: { code: SESSION_TURN_LIMIT_EXCEEDED, message: 'Session full' } },
    })}\n\n`, { headers: { 'content-type': 'text/event-stream' } });
    const { ctx, requests } = await responsesAgent({}, rejected);
    ctx.appendAssistantText(1, 'previous answer');
    ctx.appendUserMessage([{ type: 'text', text: 'still pending' }]);
    const finished = ctx.once('compaction.completed');
    await ctx.rpc.beginCompaction({});
    await finished;
    expect(requests).toHaveLength(1);
    expect(ctx.compactHistory().at(-1)).toMatchObject({ role: 'user', text: 'still pending' });
    expect(ctx.compactHistory().some((m) => m.role === 'assistant')).toBe(false);
    await ctx.expectResumeMatches();
  });

  it('keeps the original history on a model-not-found error from the native route', async () => {
    const { ctx, requests } = await responsesAgent({ compactionMode: 'responses' }, rejection(404, 'model_not_found'));
    ctx.appendExchange(1, 'previous question', 'previous answer', 315_000);
    const cancelled = ctx.once('compaction.cancelled');
    await ctx.rpc.beginCompaction({});
    await cancelled;
    expect(requests.map((req) => req.path)).toEqual(['/v1/responses/compact']);
    expect(ctx.tokenCounting.statusSize()).toBe(315_000);
    expect(ctx.compactHistory().at(-1)).toMatchObject({ role: 'assistant', text: 'previous answer' });
  });

  it('falls back to regular summarization before the limit on a gateway without native compaction', async () => {
    const { ctx, requests } = await responsesAgent(
      { compactionMode: 'responses' }, rejection(405, 'unsupported_endpoint'), textStream('Short summary'),
    );
    ctx.appendExchange(1, 'previous question', 'previous answer', 315_000);
    const completed = ctx.once('compaction.completed');
    await ctx.rpc.beginCompaction({});
    await completed;
    expect(requests.map((req) => req.path)).toEqual(['/v1/responses/compact', '/v1/responses']);
    expect(requests[1]?.body).toContain('previous answer');
    expect(JSON.stringify(ctx.compactHistory())).toContain('Short summary');
    expect(ctx.tokenCounting.statusSize()).toBeLessThan(315_000);
  });

  it('stops when the gateway rejects the reduced request, without a retry loop', async () => {
    const { ctx, requests } = await responsesAgent({}, rejection(), rejection());
    ctx.appendExchange(1, 'previous question', 'previous answer', 315_000);
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'still pending' }] });
    const events = await ctx.untilTurnEnd();
    expect(requests).toHaveLength(2);
    expect(requests[1]?.body).toContain('still pending');
    expect(requests[1]?.window).toBeNull();
    expect(events).toContainEqual(expect.objectContaining({ event: 'turn.ended', args: expect.objectContaining({ reason: 'failed' }) }));
  });

  it('uses a local handoff when the compact endpoint is missing at the hard limit', async () => {
    const { ctx, requests } = await responsesAgent(
      { maxModelTurns: 1, compactionMode: 'responses' },
      rejection(404, 'unsupported_endpoint'),
      textStream('Resumed'),
    );
    ctx.appendExchange(1, 'previous question', 'progress so far', 10);
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'continue' }] });
    const events = await ctx.untilTurnEnd();
    expect(requests.map((req) => req.path)).toEqual(['/v1/responses/compact', '/v1/responses']);
    expect(requests[1]?.body).toContain('progress so far');
    expect(events).toContainEqual(expect.objectContaining({ event: 'compaction.completed' }));
  });

  it('keeps deterministic evidence when the on-device model fails and honors cancellation', async () => {
    const history: ContextMessage[] = [
      { role: 'user', content: [{ type: 'text', text: 'finish testing' }], toolCalls: [] },
      { role: 'assistant', content: [{ type: 'think', think: 'private' }], toolCalls: [] },
      { role: 'tool', content: [{ type: 'text', text: 'raw tool data' }], toolCallId: 'call', toolCalls: [] },
    ];
    const abort = new AbortController();
    const runtime = {
      ensureGpuStarted: () => Promise.resolve(),
      gpuGenerate: () => Promise.reject(new Error('unavailable')),
    };
    const evidence = await localCompactionSummary(history, abort.signal, undefined, undefined, runtime);
    expect(evidence).toContain('finish testing');
    expect(evidence).not.toContain('private');
    expect(evidence).not.toContain('raw tool data');
    const active = localCompactionSummary(history, abort.signal, undefined, undefined, {
      ...runtime,
      gpuGenerate: () => {
        abort.abort();
        return Promise.resolve({ text: 'too late', tokens: 2, elapsedMs: 1 });
      },
    });
    await expect(active).rejects.toHaveProperty('name', 'AbortError');
  });
});
