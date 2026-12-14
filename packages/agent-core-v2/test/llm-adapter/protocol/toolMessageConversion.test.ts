import { describe, expect, it } from 'bun:test';

import type { Model } from '#/llm-adapter/model/catalog';
import type { ModelRequestEvent } from '#/llm-adapter/model/model-requester';
import { ModelRequesterImpl } from '#/llm-adapter/model/model-requester-impl';
import { ProtocolAdapterRegistry } from '#/llm-adapter/protocol/protocolAdapterRegistry';

import { startMockUpstream } from '../../helpers/mockUpstream';

const registry = new ProtocolAdapterRegistry();

function responsesModel(
  baseUrl: string,
  providerOptions?: Model['providerOptions'],
): Model {
  return {
    id: 'm1',
    name: 'stub-model',
    aliases: [],
    protocol: 'openai_responses',
    headers: {},
    capabilities: {
      image_in: false,
      video_in: false,
      audio_in: false,
      thinking: false,
      tool_use: true,
      max_context_tokens: 128000,
    },
    maxContextSize: 128000,
    alwaysThinking: false,
    providerType: 'stub',
    providerName: 'stub',
    baseUrl,
    providerOptions,
  };
}

const TOOL_MESSAGE = {
  role: 'tool' as const,
  toolCallId: 'call_1',
  toolCalls: [],
  content: [{ type: 'text' as const, text: 'tool output text' }],
};

const MEDIA_TOOL_MESSAGE = {
  ...TOOL_MESSAGE,
  content: [
    { type: 'text' as const, text: 'tool output text' },
    { type: 'image_url' as const, imageUrl: { url: 'data:image/png;base64,BBBB' } },
  ],
};

async function collect(stream: AsyncIterable<ModelRequestEvent>): Promise<ModelRequestEvent[]> {
  const events: ModelRequestEvent[] = [];
  for await (const event of stream) events.push(event);
  return events;
}

async function capturedToolOutput(
  providerOptions: Model['providerOptions'],
  toolMessage: typeof TOOL_MESSAGE | typeof MEDIA_TOOL_MESSAGE = TOOL_MESSAGE,
): Promise<unknown> {
  const upstream = startMockUpstream({ kind: 'text', chunks: ['hello'] });
  try {
    const model = responsesModel(upstream.baseUrl, providerOptions);
    const impl = new ModelRequesterImpl(model, { resolve: () => registry.resolve(model) });
    await collect(impl.request({ systemPrompt: 'sys', tools: [], messages: [toolMessage] }));
    const body = JSON.parse(upstream.requests[0]?.rawBody ?? '{}') as {
      input?: { type?: string; output?: unknown }[];
    };
    return body.input?.find((item) => item.type === 'function_call_output')?.output;
  } finally {
    await upstream.close();
  }
}

describe('protocol adapter registry tool message conversion', () => {
  it('sends a text-only tool result as a plain string by default', async () => {
    const output = await capturedToolOutput(undefined);

    expect(output).toBe('tool output text');
    expect(Array.isArray(output)).toBe(false);
  });

  it('keeps the structured tool result for media output and for keep_parts', async () => {
    const media = await capturedToolOutput(undefined, MEDIA_TOOL_MESSAGE);
    const forced = await capturedToolOutput({ toolMessageConversion: 'keep_parts' });

    expect(Array.isArray(media)).toBe(true);
    expect(JSON.stringify(media)).toContain('input_image');
    expect(Array.isArray(forced)).toBe(true);
  });

  it('does not keep media items when extract_text is configured', async () => {
    const output = await capturedToolOutput(
      { toolMessageConversion: 'extract_text' },
      MEDIA_TOOL_MESSAGE,
    );

    expect(output).toBe(
      'tool output text\n(image omitted: tool result converted to plain text)',
    );
    expect(JSON.stringify(output)).not.toContain('input_image');
  });
});
