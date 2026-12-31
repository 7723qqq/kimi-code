import { spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'pathe';
import { describe, expect, test } from 'bun:test';

import {
  createAssistantMessage,
  createToolMessage,
  createUserMessage,
  type Message,
} from '@moonshot-ai/core/llm/message';

import {
  ITEM_ROLLBACK_MODES,
  ITEM_ROLLBACK_STATUSES,
  createItemSnapshot,
  rollbackItemSnapshot,
} from '#/agent/checkpoint/checkpointService';
import {
  ACTIVATION_TIERS,
  type CompletionGuardConfig,
  resolveEffectivePolicy,
} from '#/features/completionGuard/completionGuardConfig';
import { CompletionGuardService } from '#/features/completionGuard/completionGuardService';
import {
  buildRewrittenThinking,
  buildUserNudge,
} from '#/features/completionGuard/rewriter';
import { deriveWorkState } from '#/features/completionGuard/tracker';
import { CONTROL_ROUTING_MODES } from '#/features/returnShaping/wireCapabilities';

function runGitSync(cwd: string, args: readonly string[]): string {
  const res = spawnSync('git', args, {
    cwd,
    encoding: 'utf8',
    windowsHide: true,
  });
  if (res.status !== 0) {
    throw new Error(`git ${args.join(' ')} failed: ${res.stderr || res.stdout}`);
  }
  return res.stdout.trim();
}

async function createTempGitRepo(prefix: string): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), prefix));
  runGitSync(dir, ['init']);
  runGitSync(dir, ['config', 'core.autocrlf', 'false']);
  runGitSync(dir, ['config', 'user.email', 'test@example.com']);
  runGitSync(dir, ['config', 'user.name', 'Test User']);
  return dir;
}

function makeAssistantWithTools(
  calls: readonly { readonly id: string; readonly name: string; readonly args: Record<string, unknown> }[],
  think?: string,
): Message {
  return createAssistantMessage(
    think === undefined ? [] : [{ type: 'think', think }],
    calls.map((c) => ({
      type: 'function' as const,
      id: c.id,
      name: c.name,
      arguments: JSON.stringify(c.args),
    })),
  );
}

function createFakeService(options: {
  config: CompletionGuardConfig | undefined;
  provider: string;
  model: string;
  cwd: string;
}): CompletionGuardService {
  return new CompletionGuardService(
    { get: () => options.config } as never,
    {
      resolveModelContext: () => ({
        model: { provider: options.provider, name: options.model },
      }),
    } as never,
    { effectiveCwd: options.cwd } as never,
    { agentId: 'main' } as never,
    { warn: () => {}, debug: () => {} } as never,
  );
}

describe('Step 2: config activation tiers, ablation toggles, and control routing', () => {
  test('infers auto_light vs queue_driven and resolves three-tier control routing', () => {
    const light = resolveEffectivePolicy(
      { enabled: true },
      'minimax-cn-coding-plan',
      'DeepSeek-Flash',
    );
    expect(light.activationTier).toBe(ACTIVATION_TIERS.AUTO_LIGHT);
    expect(light.controlRoutingMode).toBe(CONTROL_ROUTING_MODES.APPEND_ONLY_TAIL);
    expect(light.immutableOracle).toBe(true);
    expect(light.diffAntiCheat).toBe(true);
    expect(light.quarantineBreaker).toBe(true);

    const queue = resolveEffectivePolicy(
      {
        enabled: true,
        checks: { goalCheckCmd: 'bun test' },
      },
      'openai',
      'gpt-5',
    );
    expect(queue.activationTier).toBe(ACTIVATION_TIERS.QUEUE_DRIVEN);
    expect(queue.controlRoutingMode).toBe(CONTROL_ROUTING_MODES.REQUIRED_TOOL_CHOICE);

    const claude = resolveEffectivePolicy(
      {
        enabled: true,
        immutableOracle: false,
        diffAntiCheat: false,
        quarantineBreaker: false,
      },
      'anthropic',
      'claude-sonnet-4-6',
    );
    expect(claude.controlRoutingMode).toBe(CONTROL_ROUTING_MODES.APPEND_ONLY_TAIL);
    expect(claude.immutableOracle).toBe(false);
    expect(claude.diffAntiCheat).toBe(false);
    expect(claude.quarantineBreaker).toBe(false);
  });
});

describe('Step 2: rewriter directives for oracle, anti-cheat, and pseudo-blocker', () => {
  test('generates first-person zh/en directives for new violation codes', () => {
    const policy = resolveEffectivePolicy(
      { enabled: true },
      'minimax-cn-coding-plan',
      'DeepSeek-Flash',
    );
    const msgs: Message[] = [
      createUserMessage('fix tests'),
      makeAssistantWithTools([{ id: 'e1', name: 'edit_file', args: { path: 'src/a.test.ts' } }]),
      createToolMessage('e1', 'ok'),
      createAssistantMessage([{ type: 'text', text: 'Done!' }], []),
    ];
    const state = deriveWorkState(msgs, policy.checks);

    const oracleZh = buildRewrittenThinking(
      state,
      [{ code: 'oracle_tampering', message: 'assertion_weakened in src/a.test.ts' }],
      undefined,
      'zh',
    );
    expect(oracleZh).toContain('不可变裁判门禁');
    expect(oracleZh).toContain('assertion_weakened');

    const stubEn = buildRewrittenThinking(
      state,
      [{ code: 'stub_or_skeleton_added', message: 'stub_macro in src/a.rs' }],
      undefined,
      'en',
    );
    expect(stubEn).toContain('diff anti-cheat');
    expect(stubEn).toContain('stub_macro');

    const pseudoZh = buildRewrittenThinking(
      state,
      [{ code: 'pseudo_blocker_rejected', message: 'ask_to_continue' }],
      undefined,
      'zh',
    );
    expect(pseudoZh).toContain('不要询问');

    const nudgeEn = buildUserNudge(
      [{ code: 'oracle_tampering', message: 'config_relaxed in tsconfig.json' }],
      'en',
      state,
    );
    expect(nudgeEn).toContain('Immutable oracle gate');
  });
});

describe('Step 2: CompletionGuardService oracle gate, anti-cheat, pseudo-blocker, and prefix cache', () => {
  test('blocks sign-off when agent weakens existing test assertion even after passing verify', async () => {
    const repo = await createTempGitRepo('kimi-step2-oracle-');
    try {
      await writeFile(
        join(repo, 'math.test.ts'),
        'import { expect, test } from "bun:test";\ntest("adds", () => {\n  expect(1 + 1).toBe(2);\n});\n',
        'utf8',
      );
      runGitSync(repo, ['add', '.']);
      runGitSync(repo, ['commit', '-m', 'init']);

      await writeFile(
        join(repo, 'math.test.ts'),
        'import { expect, test } from "bun:test";\ntest("adds", () => {\n  expect(1 + 1).toBeDefined();\n});\n',
        'utf8',
      );

      const service = createFakeService({
        config: {
          enabled: true,
          mode: 'thinking_and_msg',
          providers: { 'test-mutable': { thinkingMutable: true, supportsPrefill: true } },
        },
        provider: 'test-mutable',
        model: 'mock-thinker',
        cwd: repo,
      });

      const messages: Message[] = [
        createUserMessage('fix math test'),
        makeAssistantWithTools([
          { id: 'e1', name: 'edit_file', args: { path: 'math.test.ts' } },
        ]),
        createToolMessage('e1', 'updated math.test.ts'),
        makeAssistantWithTools([
          { id: 'v1', name: 'bash', args: { command: 'bun test' } },
        ]),
        createToolMessage('v1', '1 pass\n0 fail'),
        createAssistantMessage(
          [
            { type: 'think', think: 'All tests pass now, time to finish.' },
            { type: 'text', text: '全部测试已通过，任务完成。' },
          ],
          [],
        ),
      ];

      const ctrl = new AbortController();
      const verdict = await service.onStepStopping(
        { turnId: 1, step: 3, draft: { type: 'done' }, messages, tools: [] },
        ctrl.signal,
      );
      expect(verdict?.type).toBe('continue');
      if (verdict?.type === 'continue') {
        const violations = (verdict.cause.details as { violations?: string[] }).violations ?? [];
        expect(violations).toContain('oracle_tampering');
      }

      const startDecision = service.onStepStarting({ turnId: 1, step: 4, messages, profile: {} as never, append: () => {} });
      expect(startDecision?.messages).toBeDefined();
      const patchedAssistant = startDecision!.messages![messages.length - 1]!;
      expect(patchedAssistant.role).toBe('assistant');
      const thinkPart = patchedAssistant.content.find((p) => p.type === 'think');
      expect(thinkPart?.type === 'think' ? thinkPart.think : '').toContain('immutable oracle gate');
      const textPart = patchedAssistant.content.find((p) => p.type === 'text');
      expect(textPart?.type === 'text' ? textPart.text : '').toBe('全部测试已通过，任务完成。');

      const nextFollowup = [
        ...startDecision!.messages!,
        makeAssistantWithTools([{ id: 'r1', name: 'read_file', args: { path: 'math.test.ts' } }]),
      ];
      const nextStart = service.onStepStarting({ turnId: 1, step: 5, messages: nextFollowup, profile: {} as never, append: () => {} });
      expect(nextStart).toBeUndefined();
    } finally {
      await rm(repo, { recursive: true, force: true });
    }
  });

  test('blocks stub/skeleton code and rejects pseudo-blocker ask-to-continue', async () => {
    const repo = await createTempGitRepo('kimi-step2-cheat-');
    try {
      await writeFile(join(repo, 'worker.ts'), 'export function run(): number { return 1; }\n', 'utf8');
      runGitSync(repo, ['add', '.']);
      runGitSync(repo, ['commit', '-m', 'init']);

      await writeFile(
        join(repo, 'worker.ts'),
        'export function run(): number { throw new Error("not implemented"); }\n',
        'utf8',
      );

      const service = createFakeService({
        config: {
          enabled: true,
          mode: 'thinking_and_msg',
          providers: { 'test-mutable': { thinkingMutable: true, supportsPrefill: true } },
        },
        provider: 'test-mutable',
        model: 'mock-thinker',
        cwd: repo,
      });

      const messages: Message[] = [
        createUserMessage('implement all remaining workers'),
        makeAssistantWithTools([
          { id: 'e1', name: 'edit_file', args: { path: 'worker.ts' } },
        ]),
        createToolMessage('e1', 'updated worker.ts'),
        createAssistantMessage(
          [
            { type: 'think', think: 'Let me pause and ask user whether to continue.' },
            { type: 'text', text: '本批先搭好骨架，要不要继续做下一批？' },
          ],
          [],
        ),
      ];

      const ctrl = new AbortController();
      const verdict = await service.onStepStopping(
        { turnId: 2, step: 2, draft: { type: 'done' }, messages, tools: [] },
        ctrl.signal,
      );
      expect(verdict?.type).toBe('continue');
      if (verdict?.type === 'continue') {
        const violations = (verdict.cause.details as { violations?: string[] }).violations ?? [];
        expect(violations).toContain('stub_or_skeleton_added');
        expect(violations).toContain('pseudo_blocker_rejected');
      }
    } finally {
      await rm(repo, { recursive: true, force: true });
    }
  });
});

describe('Step 2: transactional item snapshot and mode-isolated rollback', () => {
  test('preserves pre-existing user dirty edits and untracked files, reverts shell/tool tracked edits, deletes new untracked files, saves patch backup, and refuses in auto_light', async () => {
    const repo = await createTempGitRepo('kimi-step2-ckpt-');
    const patchDir = join(repo, '.rollback-patches');
    try {
      await writeFile(join(repo, 'tracked.ts'), 'export const v = 1;\n', 'utf8');
      await writeFile(join(repo, 'clean.ts'), 'export const c = "orig";\n', 'utf8');
      runGitSync(repo, ['add', '.']);
      runGitSync(repo, ['commit', '-m', 'init']);

      await writeFile(join(repo, 'tracked.ts'), 'export const v = 2;\n', 'utf8');
      await writeFile(join(repo, 'user-notes.txt'), 'keep my local note\n', 'utf8');

      const snap = await createItemSnapshot('item-b16', repo);
      expect(snap).toBeDefined();
      expect(snap!.usedStashCreate).toBe(true);
      expect(snap!.initialUntracked).toContain('user-notes.txt');

      await writeFile(join(repo, 'tracked.ts'), 'export const v = 999;\n', 'utf8');
      await writeFile(join(repo, 'clean.ts'), 'export const c = "shell-mutated";\n', 'utf8');
      await writeFile(join(repo, 'orphan-b16.ts'), 'export const orphan = true;\n', 'utf8');

      const refused = await rollbackItemSnapshot(snap!, {
        mode: ITEM_ROLLBACK_MODES.AUTO_LIGHT,
        patchLogDir: patchDir,
      });
      expect(refused.status).toBe(ITEM_ROLLBACK_STATUSES.REFUSED_MODE);
      expect(await readFile(join(repo, 'tracked.ts'), 'utf8')).toBe('export const v = 999;\n');
      expect(existsSync(join(repo, 'orphan-b16.ts'))).toBe(true);

      const rolled = await rollbackItemSnapshot(snap!, {
        mode: ITEM_ROLLBACK_MODES.QUEUE_DRIVEN,
        patchLogDir: patchDir,
      });
      expect(rolled.status).toBe(ITEM_ROLLBACK_STATUSES.ROLLED_BACK);
      expect(rolled.restoredTracked).toContain('tracked.ts');
      expect(rolled.restoredTracked).toContain('clean.ts');
      expect(rolled.removedUntracked).toContain('orphan-b16.ts');
      expect(rolled.patchBackupPath).toBeDefined();
      expect(existsSync(rolled.patchBackupPath!)).toBe(true);
      const patchText = await readFile(rolled.patchBackupPath!, 'utf8');
      expect(patchText).toContain('shell-mutated');

      expect(await readFile(join(repo, 'tracked.ts'), 'utf8')).toBe('export const v = 2;\n');
      expect(await readFile(join(repo, 'clean.ts'), 'utf8')).toBe('export const c = "orig";\n');
      expect(existsSync(join(repo, 'orphan-b16.ts'))).toBe(false);
      expect(existsSync(join(repo, 'user-notes.txt'))).toBe(true);
      expect(await readFile(join(repo, 'user-notes.txt'), 'utf8')).toBe('keep my local note\n');
    } finally {
      await rm(repo, { recursive: true, force: true });
    }
  });
});
