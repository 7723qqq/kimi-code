import { describe, expect, test } from 'bun:test';
import { resolve } from 'node:path';

import {
  createAssistantMessage,
  createToolMessage,
  createUserMessage,
  extractText,
  type AssistantMessage,
  type Message,
} from '@moonshot-ai/core/llm/message';

import {
  resolveEffectivePolicy,
  type CompletionGuardConfig,
} from '#/features/completionGuard/completionGuardConfig';
import { CompletionGuardService } from '#/features/completionGuard/completionGuardService';
import { evaluateCompletion } from '#/features/completionGuard/predicate';
import { buildRewritePlan } from '#/features/completionGuard/rewriter';
import { deriveWorkState } from '#/features/completionGuard/tracker';

const ROOT = resolve(process.cwd());

const checks = resolveEffectivePolicy(
  { enabled: true },
  'test-provider',
  'mock-model',
  new Set(),
).checks;

function makeAssistantWithTools(
  calls: { id: string; name: string; args: Record<string, unknown> }[],
): AssistantMessage {
  return createAssistantMessage(
    [],
    calls.map((call) => ({
      type: 'function' as const,
      id: call.id,
      name: call.name,
      arguments: JSON.stringify(call.args),
    })),
  );
}

function createService(
  config: CompletionGuardConfig,
  cwd = ROOT,
  debugLog?: unknown[][],
): CompletionGuardService {
  return new CompletionGuardService(
    { get: () => config } as never,
    {
      resolveModelContext: () => ({
        model: { provider: 'test-provider', name: 'mock-model' },
      }),
    } as never,
    { effectiveCwd: cwd } as never,
    { agentId: 'main' } as never,
    {
      warn: () => {},
      debug: (...args: unknown[]) => {
        debugLog?.push(args);
      },
    } as never,
  );
}

function writePairHistory(): Message[] {
  return [
    createUserMessage('edit two files'),
    makeAssistantWithTools([
      { id: 'w1', name: 'Write', args: { path: 'src/a.py', content: 'a = 1\n' } },
      { id: 'w2', name: 'Write', args: { path: 'src/b.py', content: 'b = 1\n' } },
      { id: 'w3', name: 'Write', args: { path: 'docs/AGENTS.md', content: 'note\n' } },
      {
        id: 'w4',
        name: 'Write',
        args: { path: resolve(ROOT, '..', 'outside', 'file.ts'), content: 'x\n' },
      },
    ]),
    createToolMessage('w1', 'ok'),
    createToolMessage('w2', 'ok'),
    createToolMessage('w3', 'ok'),
    createToolMessage('w4', 'ok'),
  ];
}

describe('verification scope tracking', () => {
  test('ignores docs and out-of-workspace edits and clears unverified edits after a passing verification', () => {
    const history = writePairHistory();
    const initial = deriveWorkState(history, checks, { workspaceRoot: ROOT });
    expect(initial.editedFiles).toEqual(['src/a.py', 'src/b.py']);
    expect(initial.unverifiedLines).toBeGreaterThan(0);

    const narrow: Message[] = [
      ...history,
      makeAssistantWithTools([{ id: 'v1', name: 'Bash', args: { command: 'pytest tests/test_a.py' } }]),
      createToolMessage('v1', '1 passed'),
    ];
    const partial = deriveWorkState(narrow, checks, { workspaceRoot: ROOT });
    expect(partial.editedFiles).toEqual([]);
    const evaluation = evaluateCompletion(partial, { blocked: false, reason: undefined }, undefined);
    expect(evaluation.type).toBe('allow');
  });

  test('a passing verify clears edits from every ecosystem', () => {
    const history: Message[] = [
      createUserMessage('edit ts and rust'),
      makeAssistantWithTools([
        { id: 'w1', name: 'Write', args: { path: 'src/a.ts', content: 'export const a = 1;\n' } },
        { id: 'w2', name: 'Write', args: { path: 'src/b.rs', content: 'pub fn b() {}\n' } },
      ]),
      createToolMessage('w1', 'ok'),
      createToolMessage('w2', 'ok'),
      makeAssistantWithTools([{ id: 'v1', name: 'Bash', args: { command: 'bun test' } }]),
      createToolMessage('v1', '1 pass'),
    ];
    const state = deriveWorkState(history, checks, { workspaceRoot: ROOT });
    expect(state.editedFiles).toEqual([]);
    const policy = resolveEffectivePolicy(
      { enabled: true, mode: 'msg_only' },
      'test-provider',
      'mock-model',
      new Set(),
    );
    const plan = buildRewritePlan({
      turnId: 1,
      targetStep: 2,
      state,
      policy,
      violations: [{ code: 'unverified_edits', message: 'unverified' }],
      goalCheck: undefined,
      progressSig: 'sig',
      consecutiveNoProgress: 1,
    });
    expect(plan.userNudge).toContain('bun test');
    expect(plan.userNudge).not.toContain('cargo');
  });

  test('distinguishes repeated commands by their full arguments', () => {
    const longPrefix = `echo ${'a'.repeat(180)}`;
    const messages: Message[] = [
      createUserMessage('inspect'),
      makeAssistantWithTools([{ id: 'b1', name: 'Bash', args: { command: `${longPrefix} one` } }]),
      createToolMessage('b1', 'one'),
      makeAssistantWithTools([{ id: 'b2', name: 'Bash', args: { command: `${longPrefix} two` } }]),
      createToolMessage('b2', 'two'),
    ];
    const state = deriveWorkState(messages, checks);
    expect(state.repeatedAction).toBeUndefined();
  });
});

describe('progressive guidance', () => {
  test('guides the next step after a single edit and keeps the prefix untouched', () => {
    const service = createService({
      enabled: true,
      mode: 'msg_only',
      proactiveCheckpoints: true,
    });
    const messages: Message[] = [
      createUserMessage('edit a.ts'),
      makeAssistantWithTools([{ id: 'r1', name: 'Read', args: { path: 'src/a.ts' } }]),
      createToolMessage('r1', 'export const a = 1;'),
      makeAssistantWithTools([{ id: 'w1', name: 'Write', args: { path: 'src/a.ts', content: 'export const a = 2;' } }]),
      createToolMessage('w1', 'ok'),
    ];
    const decision = service.onStepStarting({ turnId: 1, step: 2, messages, profile: {} as never });
    expect(decision?.messages).toBeDefined();
    const patched = decision!.messages!;
    expect(patched).toHaveLength(messages.length);
    expect(patched.slice(0, messages.length - 1)).toEqual(messages.slice(0, messages.length - 1));
    const tailText = extractText(patched.at(-1)!);
    expect(tailText).toContain('<completion_ledger');
    expect(tailText).toContain('Progress check: edited src/a.ts');
    expect(tailText).toContain('bun test');

    const verified: Message[] = [
      ...patched,
      makeAssistantWithTools([{ id: 'v1', name: 'Bash', args: { command: 'bun test src/a.test.ts' } }]),
      createToolMessage('v1', '1 pass'),
    ];
    const afterVerify = service.onStepStarting({ turnId: 1, step: 3, messages: verified, profile: {} as never });
    expect(afterVerify).toBeUndefined();
  });

  test('reports the failing location and rerun command after a failed verification', () => {
    const service = createService({
      enabled: true,
      mode: 'msg_only',
      proactiveCheckpoints: true,
    });
    const messages: Message[] = [
      createUserMessage('fix a.ts'),
      makeAssistantWithTools([{ id: 'r1', name: 'Read', args: { path: 'src/a.ts' } }]),
      createToolMessage('r1', 'export const a = 1;'),
      makeAssistantWithTools([{ id: 'w1', name: 'Write', args: { path: 'src/a.ts', content: 'export const a = 2;' } }]),
      createToolMessage('w1', 'ok'),
      makeAssistantWithTools([{ id: 'v1', name: 'Bash', args: { command: 'bun test' } }]),
      createToolMessage('v1', 'error: expected 1\n  at src/a.ts(1,2)\nexit code 1', { isError: true }),
    ];
    const decision = service.onStepStarting({ turnId: 2, step: 2, messages, profile: {} as never });
    const tailText = extractText(decision!.messages!.at(-1)!);
    expect(tailText).toContain('Progress check: last verification failed');
    expect(tailText).toContain('src/a.ts:1:2');
    expect(tailText).toContain('bun test');
  });

  test('detects mutation of messages already sent in the previous request', () => {
    const debugLog: unknown[][] = [];
    const service = createService(
      { enabled: true, mode: 'msg_only', proactiveCheckpoints: true },
      ROOT,
      debugLog,
    );
    const first: Message[] = [
      createUserMessage('first question'),
      makeAssistantWithTools([{ id: 'r1', name: 'Read', args: { path: 'src/a.ts' } }]),
      createToolMessage('r1', 'export const a = 1;'),
    ];
    expect(
      service.onStepStarting({ turnId: 9, step: 1, messages: first, profile: {} as never }),
    ).toBeUndefined();
    const mutated: Message[] = [createUserMessage('changed question'), ...first.slice(1)];
    service.onStepStarting({ turnId: 9, step: 2, messages: mutated, profile: {} as never });
    expect(
      debugLog.some(
        (entry) => entry[0] === 'completionGuard detected prefix mutation inside frozen window',
      ),
    ).toBe(true);
  });

  test('does not guide or intercept when only docs and out-of-workspace files were edited', async () => {
    const service = createService({
      enabled: true,
      mode: 'msg_only',
      proactiveCheckpoints: true,
    });
    const messages: Message[] = [
      createUserMessage('update docs'),
      makeAssistantWithTools([
        { id: 'w1', name: 'Write', args: { path: 'docs/AGENTS.md', content: 'updated\n' } },
        {
          id: 'w2',
          name: 'Write',
          args: { path: resolve(ROOT, '..', 'outside', 'file.ts'), content: 'x\n' },
        },
      ]),
      createToolMessage('w1', 'ok'),
      createToolMessage('w2', 'ok'),
    ];
    const started = service.onStepStarting({
      turnId: 7,
      step: 2,
      messages,
      profile: {} as never,
    });
    expect(started).toBeUndefined();
    const verdict = await service.onStepStopping(
      {
        turnId: 7,
        step: 2,
        draft: { type: 'done' },
        messages: [...messages, createAssistantMessage([{ type: 'text', text: 'Done.' }], [])],
      },
      new AbortController().signal,
    );
    expect(verdict).toBeUndefined();
  });

  test('a passing verification clears edits and allows stop', async () => {
    const service = createService({
      enabled: true,
      mode: 'msg_only',
      proactiveCheckpoints: true,
    });
    const messages: Message[] = [
      createUserMessage('fix a and b'),
      makeAssistantWithTools([
        { id: 'w1', name: 'Write', args: { path: 'src/a.py', content: 'a = 1\n' } },
        { id: 'w2', name: 'Write', args: { path: 'src/b.py', content: 'b = 1\n' } },
      ]),
      createToolMessage('w1', 'ok'),
      createToolMessage('w2', 'ok'),
      makeAssistantWithTools([{ id: 'v1', name: 'Bash', args: { command: 'pytest tests/test_a.py' } }]),
      createToolMessage('v1', '1 passed'),
      createAssistantMessage([{ type: 'text', text: 'Done.' }], []),
    ];
    const verdict = await service.onStepStopping(
      { turnId: 3, step: 2, draft: { type: 'done' }, messages },
      new AbortController().signal,
    );
    expect(verdict).toBeUndefined();
  });

  test('does not carry unverified edits into a new user turn', async () => {
    const service = createService({
      enabled: true,
      mode: 'msg_only',
      proactiveCheckpoints: false,
    });
    const prior: Message[] = [
      createUserMessage('edit a.ts'),
      makeAssistantWithTools([{ id: 'w1', name: 'Write', args: { path: 'src/a.ts', content: 'export const a = 1;' } }]),
      createToolMessage('w1', 'ok'),
    ];
    service.onStepStarting({ turnId: 1, step: 1, messages: prior, profile: {} as never });
    const nextTurn: Message[] = [
      ...prior,
      createUserMessage('what does this flag do?'),
      createAssistantMessage([{ type: 'text', text: 'It enables the feature.' }], []),
    ];
    service.onStepStarting({ turnId: 2, step: 1, messages: nextTurn, profile: {} as never });
    const verdict = await service.onStepStopping(
      { turnId: 2, step: 1, draft: { type: 'done' }, messages: nextTurn },
      new AbortController().signal,
    );
    expect(verdict).toBeUndefined();
  });
});
