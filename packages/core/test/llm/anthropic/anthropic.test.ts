import { describe, expect, it } from 'bun:test';
import { acceptanceProblems } from '@moonshot-ai/testkit/model';

import { getAnthropicModelCapability } from '#/llm/builtin/protocol/anthropic/capability';
import { anthropicProtocol } from '#/llm/builtin/protocol/anthropic/index';
import { SYSTEM_PROMPT_DYNAMIC_BOUNDARY } from '#/llm/request';

import {
  runDecodeFixtures,
  runEncodeFixtures,
  runTransportFixtures,
  TEST_MODEL,
  testModule,
} from '../harness';
import { anthropicDecodeFixtures } from './fixtures/decode';
import { anthropicEncodeFixtures } from './fixtures/encode';
import { anthropicTransportFixtures } from './fixtures/transport';

describe('Anthropic encode fixtures', () => {
  runEncodeFixtures(anthropicProtocol, anthropicEncodeFixtures, (request) => acceptanceProblems('anthropic', request.params));
});

describe('Anthropic decode fixtures', () => {
  runDecodeFixtures(anthropicProtocol, anthropicDecodeFixtures);
});

describe('Anthropic transport fixtures', () => {
  runTransportFixtures(anthropicProtocol, anthropicTransportFixtures);
});

describe('Anthropic output token ceilings', () => {
  it.each([
    { model: 'claude-opus-5-5' },
    { model: 'claude-haiku-5-5' },
  ])('clamps compaction-sized budgets for $model', ({ model }) => {
    const request = anthropicProtocol.encode(testModule({
      model: {
        ...TEST_MODEL,
        spec: {
          ...TEST_MODEL.spec,
          provider: 'anthropic',
          name: model,
          maxContextSize: 1_000_000,
        },
        maxOutputTokens: 131_072,
      },
      usedTokens: 869_827,
    }));

    expect(request.params.max_tokens).toBe(128_000);
  });

  it('preserves smaller explicit budgets and unknown-model behavior', () => {
    const maxTokens = (model: string, maxOutputTokens?: number) => anthropicProtocol.encode(
      testModule({
        model: {
          ...TEST_MODEL,
          spec: { ...TEST_MODEL.spec, provider: 'anthropic', name: model },
          maxOutputTokens,
        },
      }),
    ).params.max_tokens;

    expect(maxTokens('claude-opus-5-5', 64_000)).toBe(64_000);
    expect(maxTokens('claude-unknown-5-5', 130_173)).toBe(130_173);
    expect(maxTokens('claude-unknown-5-5')).toBe(64_000);
  });
});

describe('Anthropic model capability by parsed version', () => {
  it('declares thinking and pdf input for current families', () => {
    expect(getAnthropicModelCapability('claude-sonnet-5')).toMatchObject({
      thinking: true,
      pdf_in: true,
    });
    expect(getAnthropicModelCapability('anthropic.claude-opus-4-5')).toMatchObject({
      thinking: true,
      pdf_in: true,
    });
    expect(getAnthropicModelCapability('claude-mythos-5')).toMatchObject({
      thinking: true,
      pdf_in: true,
    });
    expect(getAnthropicModelCapability('claude-fable')).toMatchObject({
      thinking: true,
      pdf_in: true,
    });
  });

  it('declares vision without thinking for older families', () => {
    expect(getAnthropicModelCapability('claude-3-5-sonnet-20241022')).toMatchObject({
      thinking: false,
      pdf_in: true,
    });
  });

  it('returns undefined for pre-5 mythos and unknown models', () => {
    expect(getAnthropicModelCapability('claude-mythos-1')).toBeUndefined();
    expect(getAnthropicModelCapability('some-other-model')).toBeUndefined();
  });
});

describe('Anthropic cache breakpoints', () => {
  it('places both a sliding stable breakpoint and a tail breakpoint once length reaches 4', () => {
    const baseMessages = [
      { role: 'user' as const, content: [{ type: 'text' as const, text: 'turn 1' }] },
      { role: 'assistant' as const, content: [{ type: 'text' as const, text: 'reply 1' }], toolCalls: [] },
      { role: 'user' as const, content: [{ type: 'text' as const, text: 'turn 2' }] },
      { role: 'assistant' as const, content: [{ type: 'text' as const, text: 'reply 2' }], toolCalls: [] },
    ];
    const encoded4 = anthropicProtocol.encode(testModule({ messages: baseMessages }));
    const msgs4 = encoded4.params.messages as Array<{ content: Array<{ cache_control?: unknown }> }>;
    expect(msgs4[0]?.content[0]?.cache_control).toBeUndefined();
    expect(msgs4[1]?.content[0]?.cache_control).toEqual({ type: 'ephemeral' });
    expect(msgs4[2]?.content[0]?.cache_control).toBeUndefined();
    expect(msgs4[3]?.content[0]?.cache_control).toEqual({ type: 'ephemeral' });

    const encoded6 = anthropicProtocol.encode(testModule({
      messages: [
        ...baseMessages,
        { role: 'user' as const, content: [{ type: 'text' as const, text: 'turn 3' }] },
        { role: 'assistant' as const, content: [{ type: 'text' as const, text: 'reply 3' }], toolCalls: [] },
      ],
    }));
    const msgs6 = encoded6.params.messages as Array<{ content: Array<{ cache_control?: unknown }> }>;
    expect(msgs6[1]?.content[0]?.cache_control).toBeUndefined();
    expect(msgs6[3]?.content[0]?.cache_control).toEqual({ type: 'ephemeral' });
    expect(msgs6[4]?.content[0]?.cache_control).toBeUndefined();
    expect(msgs6[5]?.content[0]?.cache_control).toEqual({ type: 'ephemeral' });
  });

  it('honors a frozen prefix boundary marker within the four-breakpoint budget', () => {
    const base = [
      { role: 'user' as const, content: [{ type: 'text' as const, text: 'turn 1' }] },
      { role: 'assistant' as const, content: [{ type: 'text' as const, text: 'reply 1' }], toolCalls: [] },
      {
        role: 'user' as const,
        content: [{ type: 'text' as const, text: 'turn 2 (frozen boundary)' }],
        attributes: { frozenCacheBoundary: true },
      },
      { role: 'assistant' as const, content: [{ type: 'text' as const, text: 'reply 2' }], toolCalls: [] },
      { role: 'user' as const, content: [{ type: 'text' as const, text: 'turn 3' }] },
      { role: 'assistant' as const, content: [{ type: 'text' as const, text: 'reply 3' }], toolCalls: [] },
    ];
    const encoded = anthropicProtocol.encode(
      testModule({
        profile: {
          systemPrompt: 'sys',
          tools: [{ name: 'bash', description: 'run', parameters: { type: 'object', properties: {} } }],
        },
        messages: base,
      }),
    );
    const params = encoded.params as {
      system?: Array<{ cache_control?: unknown }>;
      tools?: Array<{ cache_control?: unknown }>;
      messages: Array<{ content: Array<{ cache_control?: unknown }> }>;
    };
    expect(params.system?.[0]?.cache_control).toEqual({ type: 'ephemeral' });
    expect(params.tools?.[0]?.cache_control).toEqual({ type: 'ephemeral' });
    expect(params.messages[2]?.content[0]?.cache_control).toEqual({ type: 'ephemeral' });
    expect(params.messages[3]?.content[0]?.cache_control).toBeUndefined();
    expect(params.messages[5]?.content[0]?.cache_control).toEqual({ type: 'ephemeral' });
    let breakpoints = 0;
    for (const message of params.messages) {
      breakpoints += message.content.filter((block) => block.cache_control !== undefined).length;
    }
    breakpoints += (params.tools ?? []).filter((tool) => tool.cache_control !== undefined).length;
    breakpoints += (params.system ?? []).filter((block) => block.cache_control !== undefined).length;
    expect(breakpoints).toBe(4);
  });

  it('falls back to the last cacheable block when a message trails with thinking', () => {
    const encoded = anthropicProtocol.encode(testModule({
      messages: [
        {
          role: 'assistant',
          content: [
            { type: 'text', text: 'visible preamble', blockIndex: 0 },
            { type: 'think', think: 'hidden tail', encrypted: 'sig-1', blockIndex: 1 },
          ],
          toolCalls: [],
        },
      ],
    }));
    const msgs = encoded.params.messages as Array<{ content: Array<{ type: string; cache_control?: unknown }> }>;
    expect(msgs[0]?.content[0]?.cache_control).toEqual({ type: 'ephemeral' });
    expect(msgs[0]?.content[1]?.cache_control).toBeUndefined();
  });

  it('splits system prompts at SYSTEM_PROMPT_DYNAMIC_BOUNDARY and caches only the static prefix', () => {
    const encoded = anthropicProtocol.encode(
      testModule({
        profile: {
          systemPrompt: `static rules\n\n${SYSTEM_PROMPT_DYNAMIC_BOUNDARY}\n\n# Environment\ncwd=/repo`,
          tools: [{ name: 'bash', description: 'run', parameters: { type: 'object', properties: {} } }],
        },
        messages: [
          { role: 'user', content: [{ type: 'text', text: 'hello' }] },
        ],
      }),
    );
    const params = encoded.params as {
      system?: Array<{ type: string; text: string; cache_control?: unknown }>;
      tools?: Array<{ cache_control?: unknown }>;
      messages: Array<{ content: Array<{ cache_control?: unknown }> }>;
    };
    expect(params.system).toEqual([
      { type: 'text', text: 'static rules', cache_control: { type: 'ephemeral' } },
      { type: 'text', text: '# Environment\ncwd=/repo' },
    ]);
    expect(params.tools?.[0]?.cache_control).toEqual({ type: 'ephemeral' });
    expect(params.messages[0]?.content[0]?.cache_control).toEqual({ type: 'ephemeral' });
  });
});
