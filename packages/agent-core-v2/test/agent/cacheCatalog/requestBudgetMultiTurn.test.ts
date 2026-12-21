import { afterEach, beforeEach, describe, expect, it } from 'bun:test';

import { mediaPlaceholderText } from '@moonshot-ai/core/llm/message';

import { LLM_REQUEST_BYTE_BUDGET_ENV } from '#/agent/llmRequester/configSection';
import { IAgentProfileService } from '#/index';

import { createTestAgent, type TestAgentContext } from '../../harness';

const OLDEST_URL = `data:image/png;base64,${'a'.repeat(20_000)}`;
const MIDDLE_URL = `data:image/png;base64,${'b'.repeat(20_000)}`;
const NEWEST_URL = `data:image/png;base64,${'c'.repeat(20_000)}`;
const LAST_URL = `data:image/png;base64,${'d'.repeat(20_000)}`;
const BUDGET_PLACEHOLDER = mediaPlaceholderText('image', 'budget');

type HistoryMessage = TestAgentContext['llmCalls'][number]['history'][number];

function imagePart(url: string, id: string) {
  return { type: 'image_url' as const, imageUrl: { url, id } };
}

function textParts(message: HistoryMessage): string[] {
  return message.content.flatMap((part) => (part.type === 'text' ? [part.text] : []));
}

function imageUrls(message: HistoryMessage): string[] {
  return message.content.flatMap((part) => (part.type === 'image_url' ? [part.imageUrl.url] : []));
}

function strip(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(strip);
  if (value !== null && typeof value === 'object') {
    return Object.fromEntries(Object.entries(value).map(([key, entry]) => [key, strip(entry)]));
  }
  return value;
}

function firstHistoryBreak(
  previous: readonly HistoryMessage[],
  next: readonly HistoryMessage[],
): number | undefined {
  const before = strip(previous) as unknown[];
  const after = strip(next) as unknown[];
  for (let index = 0; index < Math.min(before.length, after.length); index += 1) {
    if (JSON.stringify(before[index]) !== JSON.stringify(after[index])) return index;
  }
  return before.length > after.length ? after.length : undefined;
}

describe('request budget multi-turn prefix', () => {
  let ctx: TestAgentContext;

  beforeEach(async () => {
    ctx = createTestAgent();
    await ctx.restorePersisted();
    ctx.configure({
      modelCapabilities: {
        image_in: true,
        video_in: false,
        audio_in: false,
        thinking: false,
        tool_use: true,
        max_context_tokens: 1_000_000,
      },
    });
    ctx.get(IAgentProfileService).update({ activeToolNames: [] });
  });

  afterEach(async () => {
    delete process.env[LLM_REQUEST_BYTE_BUDGET_ENV];
    await ctx.dispose();
  });

  it('evicts older media across turns and rewrites already-sent messages', async () => {
    process.env[LLM_REQUEST_BYTE_BUDGET_ENV] = '50000';

    ctx.mockNextProviderResponse({ parts: [{ type: 'text', text: 'turn one' }] });
    await ctx.rpc.prompt({
      input: [{ type: 'text', text: 'first' }, imagePart(OLDEST_URL, 'oldest')],
    });
    await ctx.untilTurnEnd();
    expect(ctx.llmCalls).toHaveLength(1);
    expect(imageUrls(ctx.llmCalls[0]!.history[0]!)).toEqual([OLDEST_URL]);

    ctx.mockNextProviderResponse({ parts: [{ type: 'text', text: 'turn two' }] });
    await ctx.rpc.prompt({
      input: [
        { type: 'text', text: 'second' },
        imagePart(MIDDLE_URL, 'middle'),
        imagePart(NEWEST_URL, 'newest'),
      ],
    });
    await ctx.untilTurnEnd();
    expect(ctx.llmCalls).toHaveLength(2);
    const secondHistory = ctx.llmCalls[1]!.history;
    expect(imageUrls(secondHistory[0]!)).toEqual([]);
    expect(textParts(secondHistory[0]!)).toContain(BUDGET_PLACEHOLDER);
    const secondUser = secondHistory.find((message) => textParts(message).includes('second'))!;
    expect(imageUrls(secondUser)).toEqual([MIDDLE_URL, NEWEST_URL]);
    expect(firstHistoryBreak(ctx.llmCalls[0]!.history, secondHistory)).toBe(0);

    ctx.mockNextProviderResponse({ parts: [{ type: 'text', text: 'turn three' }] });
    await ctx.rpc.prompt({
      input: [{ type: 'text', text: 'third' }, imagePart(LAST_URL, 'last')],
    });
    await ctx.untilTurnEnd();
    expect(ctx.llmCalls).toHaveLength(3);
    const thirdHistory = ctx.llmCalls[2]!.history;
    expect(imageUrls(thirdHistory[0]!)).toEqual([]);
    expect(textParts(thirdHistory[0]!)).toContain(BUDGET_PLACEHOLDER);
    const breakIndex = firstHistoryBreak(secondHistory, thirdHistory);
    expect(thirdHistory.length).toBeGreaterThan(secondHistory.length);
    expect(breakIndex).toBe(2);
    expect(textParts(thirdHistory[0]!)).toContain(BUDGET_PLACEHOLDER);
    const thirdUser = thirdHistory.find((message) => textParts(message).includes('third'))!;
    expect(imageUrls(thirdUser)).toEqual([LAST_URL]);
    const secondUserInThird = thirdHistory.find((message) => textParts(message).includes('second'))!;
    expect(imageUrls(secondUserInThird)).toEqual([NEWEST_URL]);
    expect(textParts(secondUserInThird)).toContain(BUDGET_PLACEHOLDER);
  });
});
