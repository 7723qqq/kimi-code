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

const fixture = 'apps/desktop/e2e/fixtures/app.ts';

function answer(text: string): AssistantMessage {
  return createAssistantMessage([{ type: 'text', text }]);
}

function fixtureHistory(): Message[] {
  return [
    createUserMessage('change the startup fixture'),
    makeAssistantWithTools([{ id: 'edit', name: 'Edit', args: { path: fixture, new_string: 'setup()' } }]),
    createToolMessage('edit', 'Replaced 1 occurrence'),
  ];
}

function verify(command: string, result: string, id = 'verify'): Message[] {
  return [
    makeAssistantWithTools([{ id, name: 'Bash', args: { command } }]),
    createToolMessage(id, result),
  ];
}

describe('verification scope tracking', () => {
  test.each([
    'bun run tsc --version', 'tsc -v', 'bun test --help', 'vitest list', 'pytest --collect-only',
    'npx playwright test --list', 'bun run e2e:headless --help', 'echo "try && bun test now"',
  ])('does not count a probe as verification: %s', (cmd) => {
    const state = deriveWorkState([...fixtureHistory(), ...verify(cmd, 'success')], checks);
    expect(state.editedFiles).toEqual([fixture]);
    expect(state.lastVerifyCmd).toBeUndefined();
  });

  test.each([
    'bun run e2e:headless --no-build --no-deps lifecycle-onboarding.spec.ts',
    'bun --bun vitest run --configLoader native test/app.test.ts',
    'bun check --no-script', 'npx playwright test app.spec.ts', 'bun run tsc --version && bun test app.test.ts',
  ])('recognizes a successful project check: %s', (cmd) => {
    const messages = [...fixtureHistory(), ...verify(cmd, '2 passed (51.1s)'), answer('Tests passed.')];
    const state = deriveWorkState(messages, checks);
    expect(state.lastVerifyExit).toBe(0);
    expect(state.editedFiles).toEqual([]);
    expect(evaluateCompletion(state, { blocked: false, reason: undefined }, undefined).type).toBe('allow');
  });

  test('does not treat a rejected edit as a new change or erase an earlier successful edit', () => {
    const rejected = [
      makeAssistantWithTools([{ id: 'miss', name: 'Edit', args: { path: fixture, new_string: 'replace()' } }]),
      createToolMessage('miss', 'old_string not found', { isError: true }),
    ];
    expect(deriveWorkState(rejected, checks).editedFiles).toEqual([]);
    const state = deriveWorkState([...fixtureHistory(), ...rejected], checks);
    expect(state.editedFiles).toEqual([fixture]);
    expect(state.unverifiedLines).toBe(1);
  });

  test('recognizes only a matching completed background verification after the latest edit', () => {
    const pending = [
      ...fixtureHistory(),
      makeAssistantWithTools([{ id: 'bg', name: 'Bash', args: { command: 'bun run e2e:headless', run_in_background: true } }]),
      createToolMessage('bg', 'task_id: test-task\nstatus: running', { detached: true }),
    ];
    const notify = (status: string, toolCallId = 'bg', output = '2 passed', taskId = 'test-task') => {
      const origin = { kind: 'task', status, taskId, notificationId: `task:${taskId}:${status}` };
      return createUserMessage(output, { source: 'async-tool', origin, toolCallId });
    };
    expect(deriveWorkState(pending, checks).editedFiles).toEqual([fixture]);
    const otherTask = notify('completed', 'bg', '1 passed', 'different-task');
    expect(deriveWorkState([...pending, otherTask], checks).editedFiles).toEqual([fixture]);
    expect(deriveWorkState([...pending, notify('completed', 'other')], checks).editedFiles).toEqual([fixture]);
    expect(deriveWorkState([...pending, createUserMessage('2 passed')], checks).editedFiles).toEqual([fixture]);
    expect(deriveWorkState([...pending, notify('completed')], checks).editedFiles).toEqual([]);
    expect(deriveWorkState([...pending, notify('failed')], checks).lastVerifyExit).toBe(1);
    const late = [
      ...pending,
      makeAssistantWithTools([{ id: 'new', name: 'Edit', args: { path: fixture, new_string: 'new()' } }]),
      createToolMessage('new', 'Replaced 1 occurrence'), notify('completed'),
    ];
    expect(deriveWorkState(late, checks).editedFiles).toEqual([fixture]);
    const newer = [...pending, ...verify('bun test', 'exit code 2'), notify('completed')];
    expect(deriveWorkState(newer, checks).lastVerifyExit).toBe(2);
    expect(deriveWorkState([...pending, notify('completed', 'bg', 'Ran 0 tests across 1 file.')], checks).editedFiles).toEqual([fixture]);
  });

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
  test('points to a consuming E2E test after zero tests and accepts the actual suite', async () => {
    const service = createService({ enabled: true, mode: 'msg_only' });
    const turnId = 19;
    const signal = new AbortController().signal;
    const messages = [
      ...fixtureHistory(),
      ...verify(`bun test ./${fixture}`, '0 pass\n0 fail\nRan 0 tests across 1 file.'),
    ];
    const guidance = service.onStepStarting({ turnId, step: 3, messages, profile: {} as never, append: () => {} });
    const inline = extractText(guidance!.messages!.at(-1)!);
    expect(inline).toContain('E2E');
    expect(inline).not.toContain('bun test');
    const draft = [...messages, answer('All tests passed.')];
    const stop = await service.onStepStopping({ turnId, step: 3, draft: { type: 'done' }, messages: draft, tools: [] }, signal);
    expect(stop?.type).toBe('continue');
    const followUp = service.onStepStarting({ turnId, step: 4, messages: draft, profile: {} as never, append: () => {} });
    const nudge = followUp!.messages!.at(-1)!;
    expect(nudge.attributes?.source).toBe('completion_guard');
    expect(extractText(nudge)).toContain('No tests ran');
    expect(extractText(nudge)).toContain('E2E');
    expect(extractText(nudge)).not.toContain('bun test');
    const checked = [
      ...followUp!.messages!,
      ...verify('bun run e2e:headless lifecycle-onboarding.spec.ts', '1 passed', 'actual'),
      answer('All tests passed.'),
    ];
    expect(await service.onStepStopping({ turnId, step: 5, draft: { type: 'done' }, messages: checked, tools: [] }, signal)).toBeUndefined();
    service.dispose();
  });

  test('uses a different, concise follow-up when the model repeats the same unverified answer', () => {
    const state = deriveWorkState(fixtureHistory(), checks);
    const policy = resolveEffectivePolicy({
      enabled: true, mode: 'msg_only', providers: { mock: { rewriteLanguage: 'zh' } },
    }, 'mock', 'model');
    const reminder = (consecutiveNoProgress: number) => buildRewritePlan({
      turnId: 1, targetStep: 3, state, policy,
      violations: [{ code: 'unverified_edits', message: 'unverified' }],
      goalCheck: undefined, progressSig: 'same', consecutiveNoProgress,
    }).userNudge;
    expect(reminder(1)).toContain('引用该夹具');
    expect(reminder(2)).toContain('验证结果');
    expect(reminder(2)).not.toBe(reminder(1));
    expect(reminder(2)).not.toContain('bun test');
  });

  test('requires evidence for a pass claim even in a verification-only request', async () => {
    const guard = createService({ enabled: true, mode: 'msg_only' });
    const messages = [
      createUserMessage('run the tests'),
      ...verify('bun test', 'Ran 0 tests across 1 file.'),
      answer('All tests passed.'),
    ];
    const result = await guard.onStepStopping(
      { turnId: 1, step: 2, draft: { type: 'done' }, messages, tools: [] }, new AbortController().signal,
    );
    expect(result?.type).toBe('continue');
    const nudge = guard.onStepStarting({ turnId: 1, step: 3, messages, profile: {} as never, append: () => {} });
    expect(extractText(nudge!.messages!.at(-1)!)).toContain('No tests ran');
    guard.dispose();
  });

  test('does not ask to restart verification while the matching background task runs', () => {
    const service = createService({ enabled: true, mode: 'msg_only' });
    const messages = [
      ...fixtureHistory(),
      makeAssistantWithTools([{ id: 'bg', name: 'Bash', args: { command: 'bun test', run_in_background: true } }]),
      createToolMessage('bg', 'task_id: test-task\nstatus: running', { detached: true }),
    ];
    const decision = service.onStepStarting({ turnId: 4, step: 3, messages, profile: {} as never, append: () => {} });
    const hint = extractText(decision!.messages!.at(-1)!);
    expect(hint).toContain('already running');
    expect(hint).not.toContain('run bun test');
    service.dispose();
  });

  test('does not re-open an earlier edit when the first turn observed is a restored chat', async () => {
    const service = createService({ enabled: true, mode: 'msg_only' });
    const messages = [
      ...fixtureHistory(), answer('Previous answer.'),
      createUserMessage('unrelated question', { promptId: 'new-prompt' }),
    ];
    service.onStepStarting({ turnId: 5, step: 1, messages, profile: {} as never, append: () => {} });
    const stop = await service.onStepStopping({
      turnId: 5, step: 1, draft: { type: 'done' }, tools: [],
      messages: [...messages, answer('Current answer.')],
    }, new AbortController().signal);
    expect(stop).toBeUndefined();
    service.dispose();
  });

  test('spaces out ordinary edit reminders but immediately surfaces a new failure', () => {
    const service = createService({
      enabled: true, mode: 'msg_only', proactiveEditThreshold: 3, proactiveLineThreshold: 100,
    });
    const messages: Message[] = [
      createUserMessage('update a'),
      makeAssistantWithTools([{ id: 'read', name: 'Read', args: { path: 'a.ts' } }]),
      createToolMessage('read', 'export const value = 1;'),
    ];
    const step = (index: number) => service.onStepStarting({
      turnId: 1, step: index, messages: [...messages], profile: {} as never, append: () => {},
    });
    const edit = (index: number, lines = 1) => {
      const id = `edit-${index}`;
      messages.push(
        makeAssistantWithTools([{ id, name: 'Edit', args: { path: 'a.ts', new_string: 'a\n'.repeat(lines) } }]),
        createToolMessage(id, 'ok'),
      );
      return step(index);
    };
    expect(edit(1)).toBeDefined();
    expect(edit(2)).toBeUndefined();
    expect(service.exportLedgerSnapshot().unverifiedLines).toBe(4);
    expect(edit(3)).toBeDefined();
    expect(edit(4, 100)).toBeDefined();
    messages.push(...verify('bun test a.test.ts', '0 pass\n2 fail\nCommand failed with exit code: 1.'));
    expect(extractText(step(5)!.messages!.at(-1)!)).toContain('last verification failed');
    messages.push(...verify('bun test a.test.ts', '2 pass', 'green'));
    expect(step(6)).toBeUndefined();
    expect(edit(7)).toBeDefined();
    service.dispose();
  });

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
    const decision = service.onStepStarting({ turnId: 1, step: 2, messages, profile: {} as never, append: () => {} });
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
    const afterVerify = service.onStepStarting({ turnId: 1, step: 3, messages: verified, profile: {} as never, append: () => {} });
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
    const decision = service.onStepStarting({ turnId: 2, step: 2, messages, profile: {} as never, append: () => {} });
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
      service.onStepStarting({ turnId: 9, step: 1, messages: first, profile: {} as never, append: () => {} }),
    ).toBeUndefined();
    const mutated: Message[] = [createUserMessage('changed question'), ...first.slice(1)];
    service.onStepStarting({ turnId: 9, step: 2, messages: mutated, profile: {} as never, append: () => {} });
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
      profile: {} as never, append: () => {},
    });
    expect(started).toBeUndefined();
    const verdict = await service.onStepStopping(
      {
        turnId: 7,
        step: 2,
        draft: { type: 'done' },
        tools: [],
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
      { turnId: 3, step: 2, draft: { type: 'done' }, messages, tools: [] },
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
    service.onStepStarting({ turnId: 1, step: 1, messages: prior, profile: {} as never, append: () => {} });
    const nextTurn: Message[] = [
      ...prior,
      createUserMessage('what does this flag do?'),
      createAssistantMessage([{ type: 'text', text: 'It enables the feature.' }], []),
    ];
    service.onStepStarting({ turnId: 2, step: 1, messages: nextTurn, profile: {} as never, append: () => {} });
    const verdict = await service.onStepStopping(
      { turnId: 2, step: 1, draft: { type: 'done' }, messages: nextTurn, tools: [] },
      new AbortController().signal,
    );
    expect(verdict).toBeUndefined();
  });
});
