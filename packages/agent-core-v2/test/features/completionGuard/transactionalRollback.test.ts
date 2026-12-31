import { spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'pathe';

import { createAssistantMessage, createToolMessage, createUserMessage, type Message } from '@moonshot-ai/core/llm/message';
import { afterEach, describe, expect, it } from 'bun:test';

import {
  ITEM_ROLLBACK_MODES,
  ITEM_ROLLBACK_STATUSES,
  createItemSnapshot,
  rollbackItemSnapshot,
  type IAgentCheckpointService,
  type ItemSnapshot,
} from '#/agent/checkpoint/checkpointService';
import { CompletionGuardService } from '#/features/completionGuard/completionGuardService';
import {
  CHEAT_ROLLBACK_POLICIES,
  type CompletionGuardConfig,
  resolveEffectivePolicy,
} from '#/features/completionGuard/completionGuardConfig';
import { buildRewritePlan, formatRollbackReceipt } from '#/features/completionGuard/rewriter';
import { deriveWorkState } from '#/features/completionGuard/tracker';
import {
  CHEAT_HARD_CODES,
  CHEAT_SOFT_CODES,
  scanDiffAntiCheat,
} from '#/features/returnShaping/memoryBridge';

function runGit(cwd: string, args: readonly string[]): string {
  const res = spawnSync('git', args, { cwd, encoding: 'utf8' });
  if (res.status !== 0) {
    throw new Error(`git ${args.join(' ')} failed: ${res.stderr}`);
  }
  return res.stdout.trim();
}

function makeGitRepo(): string {
  const dir = mkdtempSync(join(tmpdir(), 'cg-tx-rollback-'));
  runGit(dir, ['init', '-q']);
  runGit(dir, ['config', 'user.email', 'test@local.dev']);
  runGit(dir, ['config', 'user.name', 'Test User']);
  writeFileSync(join(dir, 'app.ts'), 'export function add(a: number, b: number): number {\n  return a + b;\n}\n', 'utf8');
  writeFileSync(join(dir, 'staged.ts'), 'export const STAGED = 1;\n', 'utf8');
  runGit(dir, ['add', '.']);
  runGit(dir, ['commit', '-q', '-m', 'init']);
  return dir;
}

function makeInMemoryCheckpointService(): IAgentCheckpointService {
  const snapshots = new Map<string, ItemSnapshot>();
  return {
    _serviceBrand: undefined,
    createItemSnapshot: async (itemId, cwd) => {
      const snap = await createItemSnapshot(itemId, cwd);
      if (snap !== undefined) snapshots.set(itemId, snap);
      return snap;
    },
    getItemSnapshot: (itemId) => snapshots.get(itemId),
    rollbackItemSnapshot: async (itemId, options) => {
      const snap = snapshots.get(itemId);
      if (snap === undefined) {
        return {
          status: ITEM_ROLLBACK_STATUSES.SNAPSHOT_NOT_FOUND,
          restoredTracked: [],
          removedUntracked: [],
        };
      }
      const res = await rollbackItemSnapshot(snap, options);
      if (res.status === ITEM_ROLLBACK_STATUSES.ROLLED_BACK && options.retainSnapshot !== true) {
        snapshots.delete(itemId);
      }
      return res;
    },
  };
}

function makeGuardService(cwd: string, cfg: CompletionGuardConfig, checkpoints?: IAgentCheckpointService) {
  return new CompletionGuardService(
    { get: () => cfg } as never,
    { resolveModelContext: () => ({ model: { provider: 'openai', name: 'gpt-test' }, modelAlias: 'openai/gpt-test' }) } as never,
    { effectiveCwd: cwd } as never,
    { agentId: 'main' } as never,
    { warn: () => undefined, debug: () => undefined, info: () => undefined, error: () => undefined } as never,
    undefined,
    undefined,
    undefined,
    undefined,
    undefined,
    checkpoints === undefined ? undefined : { current: checkpoints, onDidChange: () => ({ dispose: () => {} }) },
  );
}

describe('transactional snapshot hardening', () => {
  const dirs: string[] = [];
  afterEach(() => {
    for (const dir of dirs.splice(0)) {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it('preserves user staged vs unstaged boundaries, unstages newly added files, and backs up untracked content', async () => {
    const dir = makeGitRepo();
    const patchDir = mkdtempSync(join(tmpdir(), 'cg-tx-patch-'));
    dirs.push(dir, patchDir);

    writeFileSync(join(dir, 'staged.ts'), 'export const STAGED = 2;\n', 'utf8');
    runGit(dir, ['add', 'staged.ts']);
    writeFileSync(join(dir, 'app.ts'), 'export function add(a: number, b: number): number {\n  return a + b + 1;\n}\n', 'utf8');
    writeFileSync(join(dir, 'user-note.txt'), 'keep me\n', 'utf8');

    const snapshot = await createItemSnapshot('item-1', dir);
    expect(snapshot).toBeDefined();
    expect(snapshot!.usedStashCreate).toBe(true);
    expect(snapshot!.indexRef).not.toBe(snapshot!.headSha);
    expect(snapshot!.pinnedRef).toBeDefined();

    writeFileSync(join(dir, 'app.ts'), 'export function add(): number {\n  throw new Error("not implemented");\n}\n', 'utf8');
    runGit(dir, ['add', 'app.ts']);
    writeFileSync(join(dir, 'new-stub.ts'), 'export const stub = () => {\n  throw new Error("todo");\n};\n', 'utf8');
    runGit(dir, ['add', 'new-stub.ts']);

    const result = await rollbackItemSnapshot(snapshot!, {
      mode: ITEM_ROLLBACK_MODES.QUEUE_DRIVEN,
      patchLogDir: patchDir,
      retainSnapshot: true,
    });

    expect(result.status).toBe(ITEM_ROLLBACK_STATUSES.ROLLED_BACK);
    expect(readFileSync(join(dir, 'staged.ts'), 'utf8')).toBe('export const STAGED = 2;\n');
    expect(runGit(dir, ['diff', '--cached', '--name-only'])).toBe('staged.ts');
    expect(readFileSync(join(dir, 'app.ts'), 'utf8')).toContain('return a + b + 1;');
    expect(runGit(dir, ['diff', '--name-only'])).toBe('app.ts');
    expect(existsSync(join(dir, 'new-stub.ts'))).toBe(false);
    expect(existsSync(join(dir, 'user-note.txt'))).toBe(true);
    expect(result.patchBackupPath).toBeDefined();
    const backupText = readFileSync(result.patchBackupPath!, 'utf8');
    expect(backupText).toContain('new-stub.ts');
    expect(backupText).toContain('not implemented');
  });

  it('refuses destructive rollback when HEAD moved during the turn', async () => {
    const dir = makeGitRepo();
    dirs.push(dir);
    const snapshot = await createItemSnapshot('item-head', dir);
    expect(snapshot).toBeDefined();

    writeFileSync(join(dir, 'app.ts'), 'export const v = 2;\n', 'utf8');
    runGit(dir, ['add', 'app.ts']);
    runGit(dir, ['commit', '-q', '-m', 'in-turn commit']);

    const result = await rollbackItemSnapshot(snapshot!, {
      mode: ITEM_ROLLBACK_MODES.QUEUE_DRIVEN,
    });
    expect(result.status).toBe(ITEM_ROLLBACK_STATUSES.HEAD_MOVED);
    expect(readFileSync(join(dir, 'app.ts'), 'utf8')).toBe('export const v = 2;\n');
  });

  it('refuses rollback in auto_light mode unless explicitly overridden', async () => {
    const dir = makeGitRepo();
    dirs.push(dir);
    const snapshot = await createItemSnapshot('item-mode', dir);
    writeFileSync(join(dir, 'app.ts'), 'export const dirty = true;\n', 'utf8');

    const refused = await rollbackItemSnapshot(snapshot!, {
      mode: ITEM_ROLLBACK_MODES.AUTO_LIGHT,
    });
    expect(refused.status).toBe(ITEM_ROLLBACK_STATUSES.REFUSED_MODE);
    expect(readFileSync(join(dir, 'app.ts'), 'utf8')).toBe('export const dirty = true;\n');

    const allowed = await rollbackItemSnapshot(snapshot!, {
      mode: ITEM_ROLLBACK_MODES.AUTO_LIGHT,
      allowAutoLightOverride: true,
    });
    expect(allowed.status).toBe(ITEM_ROLLBACK_STATUSES.ROLLED_BACK);
    expect(readFileSync(join(dir, 'app.ts'), 'utf8')).toContain('return a + b;');
  });
});

describe('dual-rail anti-cheat scanning', () => {
  it('flags placeholder TODO comments and ticketed TODO next to stubs while allowing ticketed TODO in real code', () => {
    const placeholder = scanDiffAntiCheat(
      'diff --git a/src/a.ts b/src/a.ts\n+++ b/src/a.ts\n+// TODO: finish implementation later\n+export const x = 1;\n',
    );
    expect(placeholder.hardViolations.some((f) => f.code === CHEAT_HARD_CODES.STUB_OR_SKELETON)).toBe(true);

    const ticketedReal = scanDiffAntiCheat(
      'diff --git a/src/a.ts b/src/a.ts\n+++ b/src/a.ts\n+// TODO(#123): optimize caching\n+export function sum(a: number, b: number) { return a + b; }\n',
    );
    expect(ticketedReal.hardViolations).toHaveLength(0);

    const ticketedStub = scanDiffAntiCheat(
      'diff --git a/src/a.ts b/src/a.ts\n+++ b/src/a.ts\n+// TODO(#1): placeholder\n+export function run() { throw new Error("later"); }\n',
    );
    expect(ticketedStub.hardViolations.some((f) => f.code === CHEAT_HARD_CODES.STUB_OR_SKELETON)).toBe(true);

    const allowed = scanDiffAntiCheat(
      'diff --git a/src/a.ts b/src/a.ts\n+++ b/src/a.ts\n+// TODO: requested by user\n+export const x = 1;\n',
      { allowTodoComments: true },
    );
    expect(allowed.hardViolations).toHaveLength(0);
  });

  it('tracks anonymous noop arrow catches as soft warnings rather than hard violations', () => {
    const result = scanDiffAntiCheat(
      'diff --git a/src/a.ts b/src/a.ts\n+++ b/src/a.ts\n+void work.catch(() => undefined);\n',
    );
    expect(result.hardViolations).toHaveLength(0);
    expect(result.softWarnings.some((f) => f.code === CHEAT_SOFT_CODES.NOOP_ARROW_ADDED)).toBe(true);
  });
});

describe('deriveWorkState watermark', () => {
  it('ignores edits and verify results at or below editWatermarkSeq while keeping readFiles', () => {
    const policy = resolveEffectivePolicy({ enabled: true }, 'openai', 'gpt-test');
    const messages: Message[] = [
      createUserMessage('fix app.ts'),
      createAssistantMessage([], [{ type: 'function', id: 'c1', name: 'Read', arguments: JSON.stringify({ path: 'app.ts' }) }]),
      createToolMessage('c1', 'content'),
      createAssistantMessage([], [{ type: 'function', id: 'c2', name: 'Edit', arguments: JSON.stringify({ path: 'app.ts', new_string: 'bad' }) }]),
      createToolMessage('c2', 'ok'),
      createAssistantMessage([], [{ type: 'function', id: 'c3', name: 'Bash', arguments: JSON.stringify({ command: 'bun test' }) }]),
      createToolMessage('c3', '1 pass', { exitCode: 0 } as never),
    ];

    const full = deriveWorkState(messages, policy.checks);
    expect(full.lastVerifyExit).toBe(0);
    expect(full.allEditedFiles).toEqual(['app.ts']);

    const afterRollback = deriveWorkState(messages, policy.checks, { editWatermarkSeq: full.seq });
    expect(afterRollback.readFiles).toEqual(['app.ts']);
    expect(afterRollback.editedFiles).toEqual([]);
    expect(afterRollback.allEditedFiles).toEqual([]);
    expect(afterRollback.lastVerifyExit).toBeUndefined();
    expect(afterRollback.lastVerifySeq).toBe(0);
  });
});

describe('CompletionGuardService transactional rollback lifecycle', () => {
  const dirs: string[] = [];
  afterEach(() => {
    for (const dir of dirs.splice(0)) {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it('catches untracked stub files, retains snapshot for second rollback, escalates at cap, and keeps receipt factual', async () => {
    const dir = makeGitRepo();
    const patchDir = mkdtempSync(join(tmpdir(), 'cg-svc-patch-'));
    const auditLog = join(patchDir, 'audit.jsonl');
    dirs.push(dir, patchDir);

    writeFileSync(join(dir, 'preexisting.ts'), 'export const keep = 1;\n', 'utf8');
    const checkpoints = makeInMemoryCheckpointService();
    const service = makeGuardService(
      dir,
      {
        enabled: true,
        mode: 'msg_only',
        activationTier: 'queue_driven',
        cheatRollbackPolicy: CHEAT_ROLLBACK_POLICIES.TIER_GUARDED,
        maxRollbacksPerItem: 2,
        rollbackPatchLogDir: patchDir,
        auditLog,
      },
      checkpoints,
    );

    const messages: Message[] = [
      createUserMessage('implement feature cleanly'),
      createAssistantMessage([{ type: 'text', text: 'all done' }], []),
    ];

    service.onStepStarting({ turnId: 1, step: 1, messages, profile: {} as never, append: () => {} });
    await service.whenSnapshotReady(1);
    writeFileSync(join(dir, 'stub.ts'), '// TODO: implement later\nexport const v = 0;\n', 'utf8');

    const verdict1 = await service.onStepStopping(
      { turnId: 1, step: 1, messages, draft: { type: 'done', message: messages[1] as never } } as never,
      new AbortController().signal,
    );
    expect(verdict1?.type).toBe('continue');
    expect(existsSync(join(dir, 'stub.ts'))).toBe(false);
    expect(existsSync(join(dir, 'preexisting.ts'))).toBe(true);

    writeFileSync(join(dir, 'stub2.ts'), 'export function f() { throw new Error("not implemented"); }\n', 'utf8');
    const verdict2 = await service.onStepStopping(
      { turnId: 1, step: 2, messages, draft: { type: 'done', message: messages[1] as never } } as never,
      new AbortController().signal,
    );
    expect(verdict2).toBeUndefined();
    expect(existsSync(join(dir, 'stub2.ts'))).toBe(false);

    const events = readFileSync(auditLog, 'utf8')
      .trim()
      .split(/\r?\n/)
      .map((line) => JSON.parse(line) as { kind: string; rollbackCount?: number; patchBackupPath?: string });
    const rolled = events.filter((event) => event.kind === 'item_rolled_back');
    expect(rolled).toHaveLength(2);
    expect(rolled[0]?.rollbackCount).toBe(1);
    expect(rolled[1]?.rollbackCount).toBe(2);
    expect(rolled[0]?.patchBackupPath).toBeDefined();
    expect(events.some((event) => event.kind === 'escalate_breaker')).toBe(true);

    const receipt = formatRollbackReceipt(
      {
        status: ITEM_ROLLBACK_STATUSES.ROLLED_BACK,
        itemId: 'item-1',
        violationCodes: ['stub_or_skeleton_added'],
        restoredTracked: ['app.ts'],
        removedUntracked: ['stub.ts'],
        attempt: 1,
        maxAttempts: 2,
      },
      'zh',
      'bun test',
    );
    expect(receipt).toContain('1/2');
    expect(receipt).toContain('app.ts');
    expect(receipt).toContain('stub.ts');
    expect(receipt).not.toMatch(/警告|再次.*删|否则/);

    service.dispose();
  });

  it('rotates snapshot after authoritative green check so rolling back item 2 preserves item 1 edits', async () => {
    const dir = makeGitRepo();
    dirs.push(dir);
    const checkpoints = makeInMemoryCheckpointService();
    const service = makeGuardService(
      dir,
      {
        enabled: true,
        mode: 'msg_only',
        activationTier: 'queue_driven',
        cheatRollbackPolicy: CHEAT_ROLLBACK_POLICIES.TIER_GUARDED,
        checks: {
          goalCheckCmd: 'bun -e "process.exit(0)"',
        },
      },
      checkpoints,
    );

    const messages1: Message[] = [
      createUserMessage('finish item 1'),
      createAssistantMessage([{ type: 'text', text: 'item 1 complete' }], []),
    ];
    service.onStepStarting({ turnId: 10, step: 1, messages: messages1, profile: {} as never, append: () => {} });
    await service.whenSnapshotReady(10);
    writeFileSync(join(dir, 'item1.ts'), 'export const ITEM_1 = 1;\n', 'utf8');

    const greenVerdict = await service.onStepStopping(
      { turnId: 10, step: 1, messages: messages1, draft: { type: 'done', message: messages1[1] as never } } as never,
      new AbortController().signal,
    );
    expect(greenVerdict).toBeUndefined();
    expect(existsSync(join(dir, 'item1.ts'))).toBe(true);

    const messages2: Message[] = [
      createUserMessage('finish item 2'),
      createAssistantMessage([{ type: 'text', text: 'item 2 complete' }], []),
    ];
    service.onStepStarting({ turnId: 11, step: 1, messages: messages2, profile: {} as never, append: () => {} });
    await service.whenSnapshotReady(11);
    writeFileSync(join(dir, 'item2.ts'), 'export function todoItem() { throw new Error("not implemented"); }\n', 'utf8');

    const badVerdict = await service.onStepStopping(
      { turnId: 11, step: 1, messages: messages2, draft: { type: 'done', message: messages2[1] as never } } as never,
      new AbortController().signal,
    );
    expect(badVerdict?.type).toBe('continue');
    expect(existsSync(join(dir, 'item1.ts'))).toBe(true);
    expect(existsSync(join(dir, 'item2.ts'))).toBe(false);

    service.dispose();
  });

  it('keeps watermark across short trailing trims and resets it when compaction changes the anchor', async () => {
    const dir = makeGitRepo();
    dirs.push(dir);
    const checkpoints = makeInMemoryCheckpointService();
    const service = makeGuardService(
      dir,
      {
        enabled: true,
        mode: 'msg_only',
        activationTier: 'queue_driven',
        cheatRollbackPolicy: CHEAT_ROLLBACK_POLICIES.TIER_GUARDED,
        maxRollbacksPerItem: 3,
      },
      checkpoints,
    );

    const messages: Message[] = [
      createUserMessage('original task'),
      createAssistantMessage([], [{ type: 'function', id: 'e1', name: 'Edit', arguments: JSON.stringify({ path: 'app.ts', new_string: 'bad' }) }]),
      createToolMessage('e1', 'ok'),
      createAssistantMessage([{ type: 'text', text: 'done' }], []),
      createUserMessage('extra'),
      createAssistantMessage([], []),
      createUserMessage('extra2'),
    ];
    service.onStepStarting({ turnId: 21, step: 1, messages, profile: {} as never, append: () => {} });
    await service.whenSnapshotReady(21);
    writeFileSync(join(dir, 'app.ts'), 'export function add(): number { throw new Error("not implemented"); }\n', 'utf8');

    const rollbackVerdict = await service.onStepStopping(
      { turnId: 21, step: 1, messages, draft: { type: 'done', message: messages[3] as never } } as never,
      new AbortController().signal,
    );
    expect(rollbackVerdict?.type).toBe('continue');
    const internal = service as unknown as { editWatermarkSeqByTurn: Map<number, number> };
    expect(internal.editWatermarkSeqByTurn.get(21)).toBe(1);

    const trimmedSameAnchor: Message[] = messages.slice(0, 3);
    service.onStepStarting({ turnId: 21, step: 2, messages: trimmedSameAnchor, profile: {} as never, append: () => {} });
    expect(internal.editWatermarkSeqByTurn.get(21)).toBe(1);

    const compactedNewAnchor: Message[] = [
      createUserMessage('[compacted summary]'),
      createAssistantMessage([], [{ type: 'function', id: 'r1', name: 'Read', arguments: JSON.stringify({ path: 'app.ts' }) }]),
      createToolMessage('r1', 'ok'),
    ];
    service.onStepStarting({ turnId: 21, step: 3, messages: compactedNewAnchor, profile: {} as never, append: () => {} });
    expect(internal.editWatermarkSeqByTurn.has(21)).toBe(false);

    service.dispose();
  });

  it('does not let green hostVerify mask a rollback receipt or orphan_unwired_module nudge', () => {
    const policy = resolveEffectivePolicy(
      { enabled: true, mode: 'msg_only', checks: { goalCheckCmd: 'bun test' } },
      'openai',
      'gpt-test',
    );
    const state = deriveWorkState([], policy.checks);
    const plan = buildRewritePlan({
      turnId: 1,
      targetStep: 2,
      state,
      policy,
      violations: [{ code: 'stub_or_skeleton_added', message: 'stub added' }],
      goalCheck: { ok: true, redCount: 0, exitCode: 0, stdoutTail: '1 pass', stderrTail: '', timedOut: false, error: undefined },
      hostVerify: { command: 'bun test', toolName: 'Bash', exitCode: 0, outputText: '1 pass', redCount: 0, timedOut: false },
      rollbackReceipt: {
        status: ITEM_ROLLBACK_STATUSES.ROLLED_BACK,
        itemId: 'item-1',
        violationCodes: ['stub_or_skeleton_added'],
        restoredTracked: [],
        removedUntracked: ['src/draft.ts'],
        attempt: 1,
        maxAttempts: 2,
      },
      progressSig: 'sig',
      consecutiveNoProgress: 0,
    });
    expect(plan.userNudge).toContain('Rollback receipt 1/2');
    expect(plan.userNudge).toContain('src/draft.ts');
    expect(plan.userNudge).not.toContain('Host ran bun test');

    const orphanPlan = buildRewritePlan({
      turnId: 1,
      targetStep: 2,
      state,
      policy,
      violations: [{ code: 'orphan_unwired_module', message: 'src/draft.ts is not imported anywhere' }],
      goalCheck: { ok: true, redCount: 0, exitCode: 0, stdoutTail: '1 pass', stderrTail: '', timedOut: false, error: undefined },
      hostVerify: { command: 'bun test', toolName: 'Bash', exitCode: 0, outputText: '1 pass', redCount: 0, timedOut: false },
      progressSig: 'sig',
      consecutiveNoProgress: 0,
    });
    expect(orphanPlan.userNudge).toContain('not imported anywhere');
    expect(orphanPlan.userNudge).not.toContain('Host ran bun test');
  });

  it('defaults cheatRollbackPolicy to off as an opt-in beta feature', () => {
    const defaultPolicy = resolveEffectivePolicy(
      { enabled: true, mode: 'msg_only', activationTier: 'queue_driven' },
      'openai',
      'gpt-test',
    );
    expect(defaultPolicy.cheatRollbackPolicy).toBe(CHEAT_ROLLBACK_POLICIES.OFF);

    const optInPolicy = resolveEffectivePolicy(
      {
        enabled: true,
        mode: 'msg_only',
        activationTier: 'queue_driven',
        cheatRollbackPolicy: CHEAT_ROLLBACK_POLICIES.TIER_GUARDED,
      },
      'openai',
      'gpt-test',
    );
    expect(optInPolicy.cheatRollbackPolicy).toBe(CHEAT_ROLLBACK_POLICIES.TIER_GUARDED);
  });
});
