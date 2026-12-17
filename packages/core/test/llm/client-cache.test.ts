import { describe, expect, it } from 'bun:test';

import { type OpenAIOptions, openAIProtocol } from '#/llm/builtin/protocol/openai/index';
import type { ResolvedEndpoint } from '#/llm/endpoint';
import { createUserMessage } from '#/llm/message';
import { llmRequestedEvent, llmStartedEvent, runLlmRequest } from '#/llm/policy/policy';
import { createEndpointClientCache } from '#/llm/protocol/kit/http';
import type { LlmRequest } from '#/llm/request';

import { jsonResponse, openAICompletion, runGenerate, testModule } from './harness';

describe('createEndpointClientCache', () => {
  it('reuses clients across identical endpoints regardless of header insertion order', () => {
    let created = 0;
    const getClient = createEndpointClientCache((endpoint) => ({
      id: ++created,
      endpoint,
    }));

    const fetchA = (() => Promise.resolve(new Response('ok'))) as unknown as typeof globalThis.fetch;
    const fetchB = (() => Promise.resolve(new Response('ok'))) as unknown as typeof globalThis.fetch;

    const first = getClient({
      baseUrl: 'https://example.test/v1',
      apiKey: 'secret',
      headers: { 'x-a': '1', 'x-b': '2' },
      fetch: fetchA,
    });
    const reorderedHeaders = getClient({
      baseUrl: 'https://example.test/v1',
      apiKey: 'secret',
      headers: { 'x-b': '2', 'x-a': '1' },
      fetch: fetchA,
    });
    expect(reorderedHeaders).toBe(first);
    expect(created).toBe(1);

    const differentFetch = getClient({
      baseUrl: 'https://example.test/v1',
      apiKey: 'secret',
      headers: { 'x-a': '1', 'x-b': '2' },
      fetch: fetchB,
    });
    expect(differentFetch).not.toBe(first);
    expect(created).toBe(2);
  });

  it('distinguishes extraKey and evicts oldest clients beyond 16 per fetch', () => {
    let mode = 'a';
    let created = 0;
    const getClient = createEndpointClientCache(
      (endpoint) => ({ id: ++created, baseUrl: endpoint.baseUrl }),
      () => mode,
    );
    const sharedFetch = (() => Promise.resolve(new Response('ok'))) as unknown as typeof globalThis.fetch;

    const modeA = getClient({ baseUrl: 'https://0.example.test', fetch: sharedFetch });
    mode = 'b';
    const modeB = getClient({ baseUrl: 'https://0.example.test', fetch: sharedFetch });
    expect(modeB).not.toBe(modeA);

    mode = 'a';
    for (let i = 1; i <= 16; i += 1) {
      getClient({ baseUrl: `https://${String(i)}.example.test`, fetch: sharedFetch });
    }
    const evicted = getClient({ baseUrl: 'https://0.example.test', fetch: sharedFetch });
    expect(evicted).not.toBe(modeA);
  });
});

describe('policy request hashing', () => {
  it('produces identical hashes across standalone events and runLlmRequest execution', async () => {
    const endpoint: ResolvedEndpoint = {
      baseUrl: 'https://example.test/v1',
      apiKey: 'sk-test',
      fetch: (() =>
        Promise.resolve(
          jsonResponse(
            openAICompletion({ content: 'ok' }, { finishReason: 'stop' }),
          ),
        )) as unknown as typeof globalThis.fetch,
    };
    const module = testModule<OpenAIOptions>({
      model: { spec: { provider: 'openai', name: 'gpt-4o-mini' }, maxOutputTokens: 128 },
      profile: {
        systemPrompt: 'system prompt for hash stability test',
        tools: [
          {
            name: 'Echo',
            description: 'echo input',
            parameters: { type: 'object', properties: { text: { type: 'string' } } },
          },
        ],
      },
      messages: [createUserMessage('hi')],
    });
    const request: LlmRequest = {
      model: module.model,
      endpoint,
      protocol: { base: openAIProtocol, stream: false },
      profile: module.profile,
      content: module.content,
    };

    const standaloneStarted = llmStartedEvent(request);
    const standaloneRequested = llmRequestedEvent(request, 1);

    const events: Array<{ type: string; systemPromptHash?: string; toolsHash?: string }> = [];
    const outcome = await runLlmRequest(request, {
      signal: new AbortController().signal,
      onEvent: (event) => {
        events.push(event as { type: string; systemPromptHash?: string; toolsHash?: string });
      },
    });
    expect(outcome.type).toBe('done');

    const started = events.find((e) => e.type === 'llm.started');
    const requested = events.find((e) => e.type === 'llm.requested');
    expect(started?.systemPromptHash).toBe(standaloneStarted.systemPromptHash);
    expect(started?.toolsHash).toBe(standaloneStarted.toolsHash);
    expect(requested?.systemPromptHash).toBe(standaloneRequested.systemPromptHash);
    expect(requested?.toolsHash).toBe(standaloneRequested.toolsHash);

    const modifiedTools = [
      {
        name: 'Changed',
        description: 'changed tool',
        parameters: { type: 'object', properties: {} },
      },
    ];
    const resolvedRun = await runGenerate(openAIProtocol, {
      module,
      endpoint: {
        baseUrl: 'https://example.test/v1',
        credentials: { resolve: () => ({ apiKey: 'sk-test' }) },
        fetch: endpoint.fetch,
      },
      stream: false,
      resolvers: [
        {
          id: 'replace-tools',
          resolve: (req) =>
            Promise.resolve({
              ...req,
              profile: { ...req.profile, tools: modifiedTools },
            }),
        },
      ],
    });
    const started2 = resolvedRun.events.find((e) => e.type === 'llm.started');
    const requested2 = resolvedRun.events.find((e) => e.type === 'llm.requested');
    expect(started2?.toolsHash).toBe(standaloneStarted.toolsHash);
    expect(requested2?.toolsHash).toBe(
      llmRequestedEvent({ ...request, profile: { ...module.profile, tools: modifiedTools } }, 1).toolsHash,
    );
    expect(requested2?.toolsHash).not.toBe(started2?.toolsHash);
  });
});
