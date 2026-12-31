import { describe, expect, it } from 'bun:test';

import type { AssistantMessage, ToolCall } from '@moonshot-ai/core/llm/message';
import type { FinishReason } from '@moonshot-ai/core/llm/response';
import type { StepOutcome } from '@moonshot-ai/core/loop/index';
import { stepFinishReason } from '#/wire/stepFinishReason';

const toolCall: ToolCall = { type: 'function', id: 'call_1', name: 'Read', arguments: '{}' };

function assistant(finishReason: FinishReason | null | undefined, toolCalls: ToolCall[] = []): AssistantMessage {
  return {
    role: 'assistant',
    content: [{ type: 'text', text: 'hi' }],
    toolCalls,
    ...(finishReason === undefined ? {} : { attributes: { finish: { finishReason, rawFinishReason: null } } }),
  };
}

describe('stepFinishReason', () => {
  it.each<[string, StepOutcome, AssistantMessage | undefined, string]>([
    ['continuing with tool calls', { type: 'continue' }, assistant('tool_calls', [toolCall]), 'tool_use'],
    ['done with tool calls', { type: 'done' }, assistant('tool_calls', [toolCall]), 'tool_use'],
    ['done with a completed reply', { type: 'done' }, assistant('completed'), 'end_turn'],
    ['done with a truncated reply', { type: 'done' }, assistant('truncated'), 'max_tokens'],
    ['done with tool_calls but no tool calls', { type: 'done' }, assistant('tool_calls', []), 'other'],
    ['done because of steer', { type: 'done', cause: { by: 'loop', reason: 'steered' } }, assistant('completed'), 'interrupted'],
    ['continuing because of steer', { type: 'continue', cause: { by: 'loop', reason: 'steered' } }, assistant('tool_calls', [toolCall]), 'interrupted'],
    ['aborted step', { type: 'aborted' }, assistant('completed'), 'interrupted'],
    ['failed step', { type: 'failed', error: new Error('boom') }, assistant('completed'), 'error'],
    ['blocked step', { type: 'blocked', at: 'step.starting', cause: { by: 'step', reason: 'blocked' } }, assistant('completed'), 'error'],
    ['continuing without a finish reason', { type: 'continue' }, assistant(undefined), 'tool_use'],
    ['done without a finish reason', { type: 'done' }, assistant(undefined), 'end_turn'],
    ['continuing with a null finish reason', { type: 'continue' }, assistant(null), 'tool_use'],
    ['done with a null finish reason', { type: 'done' }, assistant(null), 'end_turn'],
  ])('%s', (_case, outcome, message, expected) => {
    expect(stepFinishReason(outcome, message)).toBe(expected);
  });
});
