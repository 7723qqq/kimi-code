import { describe, expect, it } from 'bun:test';

import { getAnthropicModelCapability } from '#/llm/builtin/protocol/anthropic/capability';
import { anthropicProtocol } from '#/llm/builtin/protocol/anthropic/index';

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
  runEncodeFixtures(anthropicProtocol, anthropicEncodeFixtures);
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
