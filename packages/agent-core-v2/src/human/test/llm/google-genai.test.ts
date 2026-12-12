import { describe, expect, it } from 'bun:test';

import { UNKNOWN_CAPABILITY } from '#/llm/capability';
import { createToolMessage, createUserMessage } from '#/llm/message';
import type { LlmModel } from '#/llm/model';
import { createDecoder } from '@moonshot-ai/core/llm/builtin/protocol/google-genai/decode';
import { createGoogleGenAIRequester } from '#/llm/requester/bases/google-genai/requester';
import type { LlmRequestEvent } from '#/llm/requester/requester';

const model: LlmModel = {
  provider: 'test',
  model: 'gemini-2.5-flash',
  baseUrl: 'https://example.test',
  apiKey: 'test-key',
  capability: UNKNOWN_CAPABILITY,
};

const messages = [createUserMessage('hi')];

const ABORT_EVENT = {
  type: 'llm.failed.remote',
  error: { kind: 'abort', message: 'The operation was aborted.', retryable: false },
};

interface StuckStreamClient {
  readonly clientFactory: (request: { model: LlmModel }) => unknown;
  readonly captured: Record<string, unknown>[];
}

function createStuckStreamClient(): StuckStreamClient {
  const captured: Record<string, unknown>[] = [];
  return {
    captured,
    clientFactory: () => ({
      models: {
        generateContentStream: (params: Record<string, unknown>) => {
          captured.push(params);
          const config = params['config'] as { abortSignal?: AbortSignal } | undefined;
          const signal = config?.abortSignal;
          return Promise.resolve({
            [Symbol.asyncIterator]() {
              return {
                next: () =>
                  new Promise<IteratorResult<Record<string, unknown>>>((_resolve, reject) => {
                    if (signal === undefined) {
                      return;
                    }
                    const abort = (): void => {
                      reject(new DOMException('The operation was aborted.', 'AbortError'));
                    };
                    if (signal.aborted) {
                      abort();
                      return;
                    }
                    signal.addEventListener('abort', abort, { once: true });
                  }),
              };
            },
          });
        },
      },
    }),
  };
}

async function settlesWithin(promise: Promise<unknown>, ms: number): Promise<boolean> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const timeout = new Promise<false>((resolve) => {
    timer = setTimeout(() => {
      resolve(false);
    }, ms);
  });
  const settled = promise.then(() => true);
  const result = await Promise.race([settled, timeout]);
  if (timer !== undefined) {
    clearTimeout(timer);
  }
  return result;
}

async function nextTick(): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, 0));
}

describe('google genai tool result media', () => {
  it('keeps tool media outside the function response for legacy models', async () => {
    const client = createStuckStreamClient();
    const requester = createGoogleGenAIRequester({
      clientFactory: client.clientFactory as never,
    });
    const controller = new AbortController();
    const generate = requester.generate(
      { model },
      {
        messages: [
          createUserMessage('read it'),
          createToolMessage('call_1', [
            { type: 'text', text: 'shot taken' },
            { type: 'image_url', imageUrl: { url: 'data:image/png;base64,AAAA' } },
          ]),
        ],
      },
      { signal: controller.signal },
    );
    await nextTick();

    const contents = client.captured.at(0)?.['contents'] as Array<{
      role: string;
      parts: Array<Record<string, any>>;
    }>;
    const last = contents.at(-1)!;
    expect(last.role).toBe('user');
    expect(last.parts).toHaveLength(2);
    const functionResponse = last.parts[0]?.['functionResponse'] as {
      parts: Array<Record<string, unknown>> | undefined;
    };
    expect(functionResponse.parts).toBeUndefined();
    expect(last.parts[1]?.['inlineData']).toMatchObject({ mimeType: 'image/png' });

    controller.abort();
    expect(await settlesWithin(generate, 1000)).toBe(true);
  });
});

describe('google genai abort propagation', () => {
  it('hands the request signal to the SDK so a stuck stream is cancelled', async () => {
    const client = createStuckStreamClient();
    const requester = createGoogleGenAIRequester({
      clientFactory: client.clientFactory as never,
    });
    const controller = new AbortController();
    const events: LlmRequestEvent[] = [];
    const generate = requester.generate(
      { model },
      { messages },
      { signal: controller.signal, onEvent: (event) => events.push(event) },
    );
    await nextTick();
    controller.abort();

    expect(await settlesWithin(generate, 1000)).toBe(true);
    const config = client.captured.at(0)?.['config'] as { abortSignal?: AbortSignal } | undefined;
    expect(config?.abortSignal).toBe(controller.signal);
    expect(events).toContainEqual(ABORT_EVENT);
    expect(events.some((event) => event.type === 'llm.done')).toBe(false);
  });

  it('keeps the assembled config when attaching the abort signal', async () => {
    const client = createStuckStreamClient();
    const requester = createGoogleGenAIRequester({
      clientFactory: client.clientFactory as never,
    });
    const controller = new AbortController();
    const generate = requester.generate(
      { model, maxCompletionTokens: 256 },
      { messages },
      { signal: controller.signal },
    );
    await nextTick();

    const config = client.captured.at(0)?.['config'] as
      | { abortSignal?: AbortSignal; maxOutputTokens?: number }
      | undefined;
    expect(config?.maxOutputTokens).toBe(256);
    expect(config?.abortSignal).toBe(controller.signal);

    controller.abort();
    expect(await settlesWithin(generate, 1000)).toBe(true);
  });
});

describe('google-genai vertex routing fields', () => {
  it('carries vertex project and location on the model handed to the client factory', async () => {
    const seen: LlmModel[] = [];
    const requester = createGoogleGenAIRequester({
      clientFactory: ((request: { model: LlmModel }) => {
        seen.push(request.model);
        return {
          models: {
            generateContentStream: () => Promise.resolve({
              *[Symbol.asyncIterator]() {
                yield {
                  candidates: [
                    { content: { parts: [{ text: 'hi' }] }, finishReason: 'STOP' },
                  ],
                  usageMetadata: { promptTokenCount: 1, candidatesTokenCount: 1 },
                };
              },
            }),
          },
        };
      }) as never,
    });

    await requester.generate(
      {
        model: {
          ...model,
          vertexai: true,
          vertexProject: 'proj-1',
          vertexLocation: 'us-central1',
        },
      },
      { messages },
      { signal: new AbortController().signal },
    );

    expect(seen).toHaveLength(1);
    expect(seen[0]).toMatchObject({
      vertexai: true,
      vertexProject: 'proj-1',
      vertexLocation: 'us-central1',
    });
  });
});

describe('google-genai non-streaming replay', () => {
  function isStreamPartEvent(
    event: unknown,
  ): event is { type: string; part: { type: string; text?: string } } {
    return (
      typeof event === 'object' &&
      event !== null &&
      (event as { type?: unknown }).type === 'llm.streaming.part'
    );
  }

  it('uses generateContent and parses the single response', async () => {
    let streamCalled = false;
    const requester = createGoogleGenAIRequester({
      clientFactory: (() =>
        ({
          models: {
            generateContentStream: () => {
              streamCalled = true;
              return Promise.reject(new Error('streaming must not be used'));
            },
            generateContent: () => Promise.resolve({
              responseId: 'resp-1',
              candidates: [
                { content: { parts: [{ text: 'hi' }] }, finishReason: 'STOP' },
              ],
              usageMetadata: { promptTokenCount: 3, candidatesTokenCount: 4 },
            }),
          },
        }) as never) as never,
    });
    const events: unknown[] = [];
    await requester.generate(
      { model, stream: false },
      { messages },
      { signal: new AbortController().signal, onEvent: (event) => events.push(event) },
    );

    expect(streamCalled).toBe(false);
    const parts = events.filter(isStreamPartEvent);
    expect(parts.map((event) => event.part)).toContainEqual(expect.objectContaining({ text: 'hi' }));
    expect(events).toContainEqual(
      expect.objectContaining({
        type: 'llm.streaming.finish',
        finish: expect.objectContaining({ finishReason: 'completed' }),
      }),
    );
  });
});

describe('google-genai stream parsing', () => {
  it('counts thought tokens as output usage', () => {
    const usages: unknown[] = [];
    const decoder = createDecoder({
      onDelta: () => {},
      onFinish: () => {},
      onMessageId: () => {},
      onUsage: (usage) => usages.push(usage),
      onError: () => {},
      onToolCallEnd: () => {},
    });
    decoder.push({
      candidates: [],
      usageMetadata: {
        promptTokenCount: 100,
        candidatesTokenCount: 20,
        thoughtsTokenCount: 30,
        totalTokenCount: 150,
      },
    });
    expect(usages).toEqual([
      expect.objectContaining({ inputOther: 100, output: 50 }),
    ]);
  });

  it('fails explicitly when the prompt is blocked instead of ending silently', () => {
    const errors: unknown[] = [];
    let finished = false;
    const decoder = createDecoder({
      onDelta: () => {},
      onFinish: () => {
        finished = true;
      },
      onMessageId: () => {},
      onUsage: () => {},
      onError: (message) => errors.push(message),
      onToolCallEnd: () => {},
    });
    decoder.push({
      promptFeedback: { blockReason: 'SAFETY', blockReasonMessage: 'unsafe content' },
    });
    expect(finished).toBe(false);
    expect(errors).toEqual([
      expect.objectContaining({
        kind: 'provider',
        retryable: false,
      }),
    ]);
    expect((errors[0] as { message: string }).message).toContain('SAFETY');
    expect((errors[0] as { message: string }).message).toContain('unsafe content');
  });
});
