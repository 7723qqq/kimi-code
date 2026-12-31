import { describe, expect, test } from 'bun:test';

import {
  createAssistantMessage,
  createToolMessage,
  createUserMessage,
  type Message,
} from '@moonshot-ai/core/llm/message';

import { historyFromContextPreservingToolNotes } from '#/agent/loop/history';
import { buildContextCompactionShape } from '#/agent/contextMemory/compactionHandoff';
import type { ContextMessage } from '#/agent/contextMemory/types';
import type { CompletionGuardConfig } from '#/features/completionGuard/completionGuardConfig';
import { CompletionGuardService } from '#/features/completionGuard/completionGuardService';

function createFakeService(config: CompletionGuardConfig) {
  const service = new CompletionGuardService(
    { get: () => config } as never,
    {
      resolveModelContext: () => ({
        model: { provider: 'test-provider', name: 'mock-model' },
      }),
    } as never,
    { effectiveCwd: process.cwd() } as never,
    { agentId: 'main' } as never,
    { warn: () => {}, debug: () => {} } as never,
  );
  return service;
}

function writeCall(id: string, filePath: string) {
  return {
    type: 'function' as const,
    id,
    name: 'Write',
    arguments: JSON.stringify({ file_path: filePath, content: 'export const value = 1;' }),
  };
}

function editingHistory(): Message[] {
  return [
    createUserMessage('edit two files'),
    createAssistantMessage([{ type: 'text', text: 'editing a' }], [writeCall('w1', 'a.ts')]),
    createToolMessage('w1', 'Wrote 26 bytes to a.ts'),
    createAssistantMessage([{ type: 'text', text: 'editing b' }], [writeCall('w2', 'b.ts')]),
    createToolMessage('w2', 'Wrote 26 bytes to b.ts'),
    createAssistantMessage([{ type: 'text', text: 'done editing' }], []),
  ];
}

function guardConfig(overrides: Partial<CompletionGuardConfig> = {}): CompletionGuardConfig {
  return {
    enabled: true,
    mode: 'msg_only',
    proactiveCheckpoints: true,
    proactiveEditThreshold: 2,
    proactiveLineThreshold: 500,
    detectBlindWrite: true,
    rehydrateAfterCompaction: true,
    ...overrides,
  };
}

describe('completion guard cross-turn ledger injection', () => {
  test('a new turn does not rewrite the last tool result of the previous turn', () => {
    const service = createFakeService(guardConfig());
    const turnOne = editingHistory();
    const turnTwoUser = createUserMessage('continue with another task');
    const messages = [...turnOne, turnTwoUser];

    const decision = service.onStepStarting({
      turnId: 2,
      step: 1,
      messages,
      profile: {} as never, append: () => {},
    });

    expect(decision?.messages).toBeUndefined();
  });

  test('a trailing tool result of the current turn still receives the inline ledger', () => {
    const service = createFakeService(guardConfig());
    const messages: Message[] = [
      createUserMessage('edit two files'),
      createAssistantMessage([{ type: 'text', text: 'editing a' }], [writeCall('w1', 'a.ts')]),
      createToolMessage('w1', 'Wrote 26 bytes to a.ts'),
      createAssistantMessage([{ type: 'text', text: 'editing b' }], [writeCall('w2', 'b.ts')]),
      createToolMessage('w2', 'Wrote 26 bytes to b.ts'),
    ];

    const decision = service.onStepStarting({
      turnId: 3,
      step: 2,
      messages,
      profile: {} as never, append: () => {},
    });

    expect(decision?.messages).toBeDefined();
    const patched = decision!.messages!;
    expect(patched[4]!.content.some((part) => part.type === 'text' && part.text.includes('<completion_ledger'))).toBe(true);
    expect(patched.slice(0, 4)).toEqual(messages.slice(0, 4));
  });

  test('a real compaction shape ending with summary and retained user messages does not rehydrate by rewriting history', () => {
    const service = createFakeService(guardConfig());
    const history: ContextMessage[] = [
      { role: 'user', content: [{ type: 'text', text: 'first' }], toolCalls: [] },
      { role: 'assistant', content: [{ type: 'text', text: 'reply one' }], toolCalls: [] },
      { role: 'user', content: [{ type: 'text', text: 'second' }], toolCalls: [] },
      { role: 'assistant', content: [{ type: 'text', text: 'reply two' }], toolCalls: [] },
      { role: 'user', content: [{ type: 'text', text: 'third' }], toolCalls: [] },
      { role: 'assistant', content: [{ type: 'text', text: 'reply three' }], toolCalls: [] },
      { role: 'user', content: [{ type: 'text', text: 'latest' }], toolCalls: [] },
    ];
    const longMessages: Message[] = [
      createUserMessage('first'),
      createAssistantMessage([{ type: 'text', text: 'reply one' }], [writeCall('w1', 'a.ts'), writeCall('w2', 'b.ts')]),
      createToolMessage('w1', 'Wrote 26 bytes to a.ts'),
      createToolMessage('w2', 'Wrote 26 bytes to b.ts'),
      createAssistantMessage([{ type: 'text', text: 'done editing' }], []),
      createUserMessage('second'),
      createAssistantMessage([{ type: 'text', text: 'reply two' }], []),
      createUserMessage('third'),
      createAssistantMessage([{ type: 'text', text: 'reply three' }], []),
      createUserMessage('latest'),
    ];
    service.onStepStarting({ turnId: 4, step: 1, messages: longMessages, profile: {} as never, append: () => {} });

    const shape = buildContextCompactionShape(historyFromContextPreservingToolNotes(history), {
      summary: 'Compacted summary.',
      compactedCount: 4,
      tokensBefore: 10_000,
      protectedTailStart: history.length,
      keptUserMessageCount: 2,
    });
    const compacted = shape.messages;
    expect(compacted.at(-1)?.role).not.toBe('tool');

    const decision = service.onStepStarting({
      turnId: 4,
      step: 2,
      messages: compacted,
      profile: {} as never, append: () => {},
    });

    expect(decision?.messages).toBeUndefined();
    expect(service.getDiagnostics().compactionRehydrations).toBe(0);
  });

  test('a synthetic compacted history ending in a tool result still injects the ledger', () => {
    const service = createFakeService(guardConfig());
    const longMessages: Message[] = [
      createUserMessage('first'),
      createAssistantMessage([{ type: 'text', text: 'reply' }], [writeCall('w1', 'a.ts'), writeCall('w2', 'b.ts')]),
      createToolMessage('w1', 'Wrote 26 bytes to a.ts'),
      createToolMessage('w2', 'Wrote 26 bytes to b.ts'),
      createAssistantMessage([{ type: 'text', text: 'done' }], []),
      createUserMessage('second'),
      createAssistantMessage([{ type: 'text', text: 'reply two' }], []),
      createUserMessage('third'),
      createAssistantMessage([{ type: 'text', text: 'reply three' }], []),
    ];
    service.onStepStarting({ turnId: 5, step: 1, messages: longMessages, profile: {} as never, append: () => {} });

    const synthetic: Message[] = [
      createUserMessage('[compacted summary]'),
      ...editingHistory().slice(1, 3),
    ];
    expect(synthetic.at(-1)?.role).toBe('tool');
    const decision = service.onStepStarting({
      turnId: 5,
      step: 2,
      messages: synthetic,
      profile: {} as never, append: () => {},
    });
    expect(decision?.messages).toBeDefined();
    const text = decision!.messages!.at(-1)!.content
      .filter((part) => part.type === 'text')
      .map((part) => part.text)
      .join('');
    expect(text).toContain('unverified_files=');
  });
});
