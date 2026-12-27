import { describe, expect, test } from 'bun:test';
import { createAssistantMessage, createToolMessage } from '@moonshot-ai/core/llm/message';

import { resolveEffectivePolicy } from '#/features/completionGuard/completionGuardConfig';
import { deriveWorkState } from '#/features/completionGuard/tracker';

const checks = resolveEffectivePolicy({ enabled: true }, 'provider', 'model', new Set()).checks;

function toolCall(id: string, name: string, args: Record<string, unknown>) {
  return { type: 'function' as const, id, name, arguments: JSON.stringify(args) };
}

describe('deriveWorkState deleted edit targets', () => {
  test('clears a written file from the unverified ledger once shell rm removes it', () => {
    const messages = [
      createAssistantMessage(
        [],
        [toolCall('write_1', 'write_file', { path: 'D:/kimi/kimi-code/.tmp_wire.py', content: 'print(1)\nprint(2)' })],
      ),
      createToolMessage('write_1', 'Wrote 2 lines'),
      createAssistantMessage(
        [],
        [toolCall('remove_1', 'bash', { command: 'cd D:/kimi/kimi-code && rm -f .tmp_wire.py' })],
      ),
      createToolMessage('remove_1', ''),
    ];

    const state = deriveWorkState(messages, checks, { workspaceRoot: 'D:/kimi/kimi-code' });

    expect(state.editedFiles).not.toContain('D:/kimi/kimi-code/.tmp_wire.py');
    expect(state.unverifiedLines).toBe(0);
  });

  test('keeps other edited files unverified when a different file is removed', () => {
    const messages = [
      createAssistantMessage(
        [],
        [
          toolCall('write_1', 'write_file', { path: 'D:/kimi/kimi-code/.tmp_wire.py', content: 'print(1)' }),
          toolCall('write_2', 'write_file', { path: 'D:/kimi/kimi-code/src/keep.ts', content: 'export {};' }),
        ],
      ),
      createToolMessage('write_1', 'Wrote 1 line'),
      createToolMessage('write_2', 'Wrote 1 line'),
      createAssistantMessage(
        [],
        [toolCall('remove_1', 'bash', { command: 'cd D:/kimi/kimi-code && rm -f .tmp_wire.py' })],
      ),
      createToolMessage('remove_1', ''),
    ];

    const state = deriveWorkState(messages, checks, { workspaceRoot: 'D:/kimi/kimi-code' });

    expect(state.editedFiles).toEqual(['D:/kimi/kimi-code/src/keep.ts']);
    expect(state.unverifiedLines).toBe(1);
  });
});
