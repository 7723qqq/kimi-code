import { describe, expect, it } from 'bun:test';

import { reasoningEffortForModel } from '@moonshot-ai/core/llm/modelFamily';

function historyEffort(model: string): string {
  return reasoningEffortForModel(model)?.historyDefault ?? 'medium';
}

describe('openai think history effort defaults', () => {
  it('uses the deepseek family history default', () => {
    expect(historyEffort('deepseek-v4-pro')).toBe('high');
    expect(historyEffort('deepseek-v3')).toBe('high');
    expect(historyEffort('workbuddy/deepseek-v4.1-flash')).toBe('high');
  });

  it('keeps the generic default outside a registered family', () => {
    expect(historyEffort('gpt-4o')).toBe('medium');
    expect(historyEffort('my-deepseek-clone')).toBe('medium');
    expect(historyEffort('')).toBe('medium');
  });
});
