import { describe, expect, test } from 'bun:test';
import { existsSync } from 'node:fs';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'pathe';

import {
  createAssistantMessage,
  createToolMessage,
  createUserMessage,
  extractText,
  type AssistantMessage,
  type Message,
} from '@moonshot-ai/core/llm/message';
import { anthropicThinkingHistoryPatterns } from '@moonshot-ai/core/llm/builtin/protocol/anthropic/legalize';
import { lowerMessage as lowerAnthropicMessage } from '@moonshot-ai/core/llm/builtin/protocol/anthropic/lower';
import { lowerMessage as lowerOpenAIMessage } from '@moonshot-ai/core/llm/builtin/protocol/openai/lower';
import { applyPatterns } from '@moonshot-ai/core/llm/protocol/pattern';
import { createLoopHookRegistry } from '@moonshot-ai/core/hook/loop/registry';
import { runStepEnding, runStepStarting } from '@moonshot-ai/core/hook/loop/run';
import { createLoop } from '@moonshot-ai/core/loop/create-loop';
import type { LlmOutcome } from '@moonshot-ai/core/llm/response';

import {
  ProgressBreaker,
  computeProgressSig,
} from '#/features/completionGuard/breaker';
import { runGoalCheck } from '#/features/completionGuard/checks';
import {
  classifyToolCall,
  detectRealBlocker,
} from '#/features/completionGuard/classifier';
import {
  completionGuardFromToml,
  completionGuardToToml,
  resolveEffectivePolicy,
  type CompletionGuardConfig,
} from '#/features/completionGuard/completionGuardConfig';
import { CompletionGuardService } from '#/features/completionGuard/completionGuardService';
import { evaluateCompletion } from '#/features/completionGuard/predicate';
import {
  DISCARDED_SUMMARY_PLACEHOLDER,
  applyRewritePlan,
  buildRewritePlan,
  isPrefillRejection,
  isThinkingTamperRejection,
} from '#/features/completionGuard/rewriter';
import { exportPreferencePairs, preferencePairsToJsonl } from '#/features/completionGuard/dataset';
import { detectHallucinatedPass, detectTrajectoryInvariants } from '#/features/completionGuard/invariants';
import { ExecutionLedger } from '#/features/completionGuard/ledger';
import { deriveWorkState } from '#/features/completionGuard/tracker';
import type { GoalCheckResult, GuardAuditEvent } from '#/features/completionGuard/types';

function makeAssistantWithTools(
  calls: { id: string; name: string; args: Record<string, unknown> }[],
  think?: string,
  encrypted?: string,
  reasoningKey?: string,
): AssistantMessage {
  const msg = createAssistantMessage(
    [
      ...(think === undefined
        ? []
        : [
            {
              type: 'think' as const,
              think,
              ...(encrypted === undefined ? {} : { encrypted }),
              ...(reasoningKey === undefined ? {} : { reasoningKey }),
            },
          ]),
    ],
    calls.map((c) => ({
      type: 'function' as const,
      id: c.id,
      name: c.name,
      arguments: JSON.stringify(c.args),
    })),
  );
  return msg;
}

function makePrematureStopHistory(): Message[] {
  return [
    createUserMessage('持续推进 TS->Rust 迁移，直至 manifest 里 900 多个红项全部修完并验证通过。'),
    makeAssistantWithTools(
      [
        {
          id: 'call_w1',
          name: 'write_file',
          args: { path: 'packages/kimi-agent/src/human/llm/provider/bedrock/credentials.rs', content: '...' },
        },
        {
          id: 'call_w2',
          name: 'write_file',
          args: { path: 'packages/kimi-agent/src/server/plugins.rs', content: '...' },
        },
      ],
      'Writing credentials.rs and plugins.rs now.',
      'sig_abc_64',
    ),
    createToolMessage('call_w1', 'Wrote 230 lines'),
    createToolMessage('call_w2', 'Wrote 100 lines'),
    createAssistantMessage(
      [
        {
          type: 'think',
          think: 'I wrote about 330 lines without running tests. Good time to summarize.',
          encrypted: 'sig_premature_64',
        },
        {
          type: 'text',
          text:
            '本轮写了约 330 行，未跑任何验证：\n' +
            '未完成：catalogFetch/artifactFetch、OAuth token\n' +
            '剩余：962 行红项；agent-core-v2 还剩 promptPredictionService(366) 等三行 unported。',
        },
      ],
      [],
      {
        usage: {
          inputOther: 200,
          output: 180,
          inputCacheRead: 1024,
          inputCacheCreation: 0,
        },
      },
    ),
  ];
}

function createFakeService(options: {
  config: CompletionGuardConfig | undefined;
  provider: string;
  model: string;
  cwd?: string;
}) {
  const warnings: unknown[] = [];
  const service = new CompletionGuardService(
    {
      get: () => options.config,
    } as never,
    {
      resolveModelContext: () => ({
        model: { provider: options.provider, name: options.model },
      }),
    } as never,
    {
      effectiveCwd: options.cwd ?? process.cwd(),
    } as never,
    {
      agentId: 'main',
    } as never,
    {
      warn: (...args: unknown[]) => warnings.push(args),
      debug: () => {},
    } as never,
  );
  return { service, warnings };
}

describe('completionGuardConfig', () => {
  test('defaults DeepSeek-Flash on minimax-cn-coding-plan to thinking_and_msg and LongCat to msg_only', () => {
    const cfg: CompletionGuardConfig = { enabled: true };
    const ds = resolveEffectivePolicy(cfg, 'minimax-cn-coding-plan', 'DeepSeek-Flash', new Set());
    expect(ds.active).toBe(true);
    expect(ds.mode).toBe('thinking_and_msg');
    expect(ds.thinkingMutable).toBe(true);

    const lc = resolveEffectivePolicy(cfg, 'LongCat', 'LongCat-2.6-Flash-Preview', new Set());
    expect(lc.active).toBe(true);
    expect(lc.mode).toBe('msg_only');
    expect(lc.thinkingMutable).toBe(false);

    const unknown = resolveEffectivePolicy(cfg, 'some-strict-api', 'claude-opus-4-6', new Set());
    expect(unknown.mode).toBe('msg_only');
    expect(unknown.thinkingMutable).toBe(false);
  });

  test('disables guard when config missing or enabled=false and honors runtime downgrade', () => {
    expect(resolveEffectivePolicy(undefined, 'minimax-cn-coding-plan', 'DeepSeek-Flash', new Set()).active).toBe(false);
    expect(resolveEffectivePolicy({ enabled: false }, 'minimax-cn-coding-plan', 'DeepSeek-Flash', new Set()).active).toBe(false);

    const downgraded = resolveEffectivePolicy(
      { enabled: true, mode: 'thinking_and_msg' },
      'minimax-cn-coding-plan',
      'DeepSeek-Flash',
      new Set(['minimax-cn-coding-plan:DeepSeek-Flash']),
    );
    expect(downgraded.mode).toBe('msg_only');
    expect(downgraded.thinkingMutable).toBe(false);
    expect(downgraded.downgradedToMsgOnly).toBe(true);
  });

  test('preserves provider keys during TOML round-trip', () => {
    const raw = {
      enabled: true,
      max_stops_without_progress: 3,
      strip_premature_text: true,
      checks: { goal_check_cmd: 'python manifest.py', goal_red_regex: 'RED:\\s*(\\d+)' },
      providers: {
        'minimax-cn-coding-plan': { thinking_mutable: true, rewrite_language: 'en' },
        LongCat: { thinking_mutable: false, mode: 'msg_only' },
      },
    };
    const parsed = completionGuardFromToml(raw) as Record<string, unknown>;
    expect((parsed['providers'] as Record<string, Record<string, unknown>>)['minimax-cn-coding-plan']?.['thinkingMutable']).toBe(true);
    expect((parsed['providers'] as Record<string, Record<string, unknown>>)['LongCat']?.['thinkingMutable']).toBe(false);

    const back = completionGuardToToml(parsed, raw) as Record<string, unknown>;
    expect((back['providers'] as Record<string, Record<string, unknown>>)['minimax-cn-coding-plan']?.['thinking_mutable']).toBe(true);
    expect((back['providers'] as Record<string, Record<string, unknown>>)['LongCat']?.['mode']).toBe('msg_only');
  });
});

describe('tracker, classifier, and predicate', () => {
  const policy = resolveEffectivePolicy(
    { enabled: true },
    'minimax-cn-coding-plan',
    'DeepSeek-Flash',
    new Set(),
  );

  test('classifies edits and verify commands cleanly', () => {
    expect(classifyToolCall({ name: 'write_file', arguments: '{"path":"src/a.rs"}' }, policy.checks).kind).toBe('edit');
    expect(classifyToolCall({ name: 'shell', arguments: '{"command":"cargo check -p kimi-agent"}' }, policy.checks).kind).toBe('verify');
    expect(classifyToolCall({ name: 'shell', arguments: '{"command":"ls -la"}' }, policy.checks).kind).toBe('other');
  });

  test('flags unverified edits and clears after passing verify command', () => {
    const unverified = makePrematureStopHistory();
    const s1 = deriveWorkState(unverified, policy.checks);
    expect(s1.editedFiles).toHaveLength(2);
    expect(s1.lastEditSeq).toBeGreaterThan(s1.lastVerifySeq);
    const ev1 = evaluateCompletion(s1, detectRealBlocker(s1.lastAssistantText, s1.lastErrorText), undefined);
    expect(ev1.type).toBe('reject');
    if (ev1.type === 'reject') {
      expect(ev1.violations.map((v) => v.code)).toContain('unverified_edits');
    }

    const verified: Message[] = [
      ...unverified,
      makeAssistantWithTools([{ id: 'call_v1', name: 'shell', args: { command: 'cargo test' } }]),
      createToolMessage('call_v1', 'exit=0\ntest result: ok. 4 passed'),
      createAssistantMessage([{ type: 'text', text: '全部通过。' }], []),
    ];
    const s2 = deriveWorkState(verified, policy.checks);
    expect(s2.editedFiles).toHaveLength(0);
    expect(s2.lastVerifyExit).toBe(0);
    expect(evaluateCompletion(s2, { blocked: false, reason: undefined }, undefined).type).toBe('allow');
  });

  test('flags failed verification and non-zero red count', () => {
    const failedVerify: Message[] = [
      makeAssistantWithTools([{ id: 'call_v1', name: 'shell', args: { command: 'cargo check' } }]),
      createToolMessage('call_v1', 'exit code 101\nerror[E0425]: cannot find value'),
      createAssistantMessage([{ type: 'text', text: '剩余 962 行红项。' }], []),
    ];
    const s = deriveWorkState(failedVerify, policy.checks);
    const ev = evaluateCompletion(s, detectRealBlocker(s.lastAssistantText, s.lastErrorText), {
      ok: false,
      redCount: 962,
      exitCode: 1,
      stdoutTail: 'RED: 962',
      stderrTail: '',
      timedOut: false,
      error: undefined,
    });
    expect(ev.type).toBe('reject');
    if (ev.type === 'reject') {
      expect(ev.violations.map((v) => v.code)).toEqual(['verification_failed', 'goal_remaining']);
    }
  });

  test('does NOT treat progress report or backlog as a blocker, but allows real blockers', () => {
    expect(
      detectRealBlocker(
        '本轮写了约 330 行，未跑任何验证。\n未完成：catalogFetch\n剩余：962 行红项。',
        undefined,
      ).blocked,
    ).toBe(false);

    expect(
      detectRealBlocker('需要你确认选择方案 A 还是方案 B 才能继续实现。', undefined).blocked,
    ).toBe(true);

    expect(
      detectRealBlocker('执行失败。', 'Error: permission denied (EACCES) opening /etc/foo').blocked,
    ).toBe(true);

    expect(
      detectRealBlocker(
        'Rust entry lacks clients/platforms fields. Should I add both fields to the struct, or drop the compatibility check?',
        undefined,
      ).blocked,
    ).toBe(true);

    expect(
      detectRealBlocker('Next steps: port promptPredictionService. Let me know if you want me to proceed. 剩余 962 项。', undefined).blocked,
    ).toBe(false);
  });

  test('clears stale tool errors once a newer non-verify tool succeeds', () => {
    const msgs: Message[] = [
      makeAssistantWithTools([{ id: 'e0', name: 'Read', args: { path: '/etc/secret' } }]),
      createToolMessage('e0', 'Error: permission denied (EACCES)', { isError: true }),
      makeAssistantWithTools([{ id: 'w1', name: 'Write', args: { path: 'src/a.rs' } }]),
      createToolMessage('w1', 'Wrote file'),
      createAssistantMessage([{ type: 'text', text: '本轮写了 src/a.rs，未跑验证。' }], []),
    ];
    const s = deriveWorkState(msgs, policy.checks);
    expect(s.lastErrorText).toBeUndefined();
    expect(detectRealBlocker(s.lastAssistantText, s.lastErrorText).blocked).toBe(false);
    expect(evaluateCompletion(s, { blocked: false, reason: undefined }, undefined).type).toBe('reject');
  });

  test('V5 extracts file:line location and concrete next remaining item hint', () => {
    const s2p: Message[] = [
      makeAssistantWithTools([{ id: 'v1', name: 'Bash', args: { command: 'cargo check' } }]),
      createToolMessage(
        'v1',
        'error[E0425]: cannot find value `EXPIRY_MARGIN_MS` in this scope\n  --> packages/kimi-agent/src/human/llm/provider/bedrock/credentials.rs:142:9\nCommand failed with exit code: 101.',
        { isError: true },
      ),
      createAssistantMessage([{ type: 'text', text: '剩余 962 项' }], []),
    ];
    const st2 = deriveWorkState(s2p, policy.checks);
    const plan2 = buildRewritePlan({
      turnId: 1,
      targetStep: 2,
      state: st2,
      policy,
      violations: [{ code: 'verification_failed', message: 'failed' }],
      goalCheck: undefined,
      progressSig: 'loc1',
      consecutiveNoProgress: 1,
    });
    expect(plan2.rewrittenThinking).toContain('credentials.rs:142:9');
    expect(plan2.userNudge).toContain('credentials.rs:142:9');

    const s3: Message[] = [
      makeAssistantWithTools([{ id: 'v2', name: 'Bash', args: { command: 'cargo check' } }]),
      createToolMessage('v2', 'Command executed successfully.'),
      createAssistantMessage([{ type: 'text', text: '剩余：962 行红项；promptPredictionService(366) 未移植。' }], []),
    ];
    const st3 = deriveWorkState(s3, policy.checks);
    const plan3 = buildRewritePlan({
      turnId: 1,
      targetStep: 2,
      state: st3,
      policy,
      violations: [{ code: 'goal_remaining', message: '962 left' }],
      goalCheck: {
        ok: false,
        redCount: 962,
        exitCode: 1,
        stdoutTail: 'RED: 962\nunported: promptPredictionService(366), sessionInitService(129)',
        stderrTail: '',
        timedOut: false,
        error: undefined,
      },
      progressSig: 's3',
      consecutiveNoProgress: 1,
    });
    expect(plan3.rewrittenThinking).toContain('promptPredictionService(366)');
    expect(plan3.userNudge).toContain('promptPredictionService(366)');

                                                                                                                               
    const pyMsgs: Message[] = [
      makeAssistantWithTools([{ id: 'p1', name: 'Write', args: { path: 'dst_py/a.py' } }]),
      createToolMessage('p1', 'ok'),
      createAssistantMessage([{ type: 'text', text: '未跑验证。' }], []),
    ];
    const pyPolicy = resolveEffectivePolicy(
      { enabled: true, mode: 'thinking_and_msg', checks: { goalCheckCmd: 'python manifest.py' } },
      'minimax-cn-coding-plan',
      'DeepSeek-Flash',
      new Set(),
    );
    const pyState = deriveWorkState(pyMsgs, pyPolicy.checks);
    const pyPlan = buildRewritePlan({
      turnId: 1,
      targetStep: 2,
      state: pyState,
      policy: pyPolicy,
      violations: [{ code: 'unverified_edits', message: 'unverified' }],
      goalCheck: undefined,
      progressSig: 'py1',
      consecutiveNoProgress: 1,
    });
    expect(pyPlan.rewrittenThinking).toContain('python manifest.py');
    expect(pyPlan.userNudge).toContain('python manifest.py');
    expect(pyPlan.rewrittenThinking).not.toContain('pytest');
  });
});

describe('rewriter & protocol survival', () => {
  test('rewrites only the final think part, clears signature, folds premature summary, and survives Anthropic stripUnsignedThinking', () => {
    const messages = makePrematureStopHistory();
    const policy = resolveEffectivePolicy(
      { enabled: true, mode: 'thinking_and_msg', stripPrematureText: true },
      'minimax-cn-coding-plan',
      'DeepSeek-Flash',
      new Set(),
    );
    const state = deriveWorkState(messages, policy.checks);
    const plan = buildRewritePlan({
      turnId: 1,
      targetStep: 2,
      state,
      policy,
      violations: [
        { code: 'unverified_edits', message: 'Modified 2 files without verification' },
        { code: 'goal_remaining', message: '962 red items left', details: { redCount: 962 } },
      ],
      goalCheck: {
        ok: false,
        redCount: 962,
        exitCode: 1,
        stdoutTail: 'RED: 962',
        stderrTail: '',
        timedOut: false,
        error: undefined,
      },
      progressSig: 'abc123',
      consecutiveNoProgress: 1,
    });

    const rewritten = applyRewritePlan(messages, plan, state.historyReasoningKey);
    const patchedAssistant = rewritten[state.lastAssistantIndex]!;
    expect(patchedAssistant.role).toBe('assistant');
    const thinkPart = patchedAssistant.content.find((p) => p.type === 'think');
    expect(thinkPart?.type).toBe('think');
    if (thinkPart?.type === 'think') {
      expect(thinkPart.think).toContain('962');
      expect(thinkPart.think).toContain('NOT met');
      expect(thinkPart.encrypted).toBeUndefined();
    }
    const textPart = patchedAssistant.content.find((p) => p.type === 'text');
    expect(textPart?.type === 'text' ? textPart.text : '').toBe(DISCARDED_SUMMARY_PLACEHOLDER);

                                                                                              
    const earlierAssistant = rewritten[1]!;
    const earlierThink = earlierAssistant.content.find((p) => p.type === 'think');
    expect(earlierThink?.type === 'think' ? earlierThink.encrypted : undefined).toBe('sig_abc_64');

                                                                                                  
    const patterns = anthropicThinkingHistoryPatterns({ provider: 'minimax-cn-coding-plan', name: 'DeepSeek-Flash' });
    const legalized = applyPatterns([...rewritten], patterns);
    const wireThink = legalized[state.lastAssistantIndex]!.content.find((p) => p.type === 'think');
    expect(wireThink?.type).toBe('think');
    if (wireThink?.type === 'think') {
      expect(wireThink.think).toContain('NOT met');
    }

                                                              
    const oaiMsgs: Message[] = [
      createUserMessage('continue'),
      makeAssistantWithTools([{ id: 'w1', name: 'write_file', args: { path: 'a.rs' } }], 'old think', undefined, 'reasoning_content'),
      createToolMessage('w1', 'ok'),
      createAssistantMessage(
        [{ type: 'think', think: 'wrap up', reasoningKey: 'reasoning_content' }, { type: 'text', text: '剩余 10 项' }],
        [],
      ),
    ];
    const oaiState = deriveWorkState(oaiMsgs, policy.checks);
    const oaiPlan = buildRewritePlan({
      turnId: 2,
      targetStep: 3,
      state: oaiState,
      policy,
      violations: [{ code: 'unverified_edits', message: 'unverified' }],
      goalCheck: undefined,
      progressSig: 'sig2',
      consecutiveNoProgress: 1,
    });
    const oaiOut = applyRewritePlan(oaiMsgs, oaiPlan, oaiState.historyReasoningKey);
    const oaiThink = oaiOut[oaiState.lastAssistantIndex]!.content.find((p) => p.type === 'think');
    expect(oaiThink?.type === 'think' ? oaiThink.reasoningKey : undefined).toBe('reasoning_content');
  });

  test('detects HTTP 400 thinking-tamper rejection accurately', () => {
    expect(isThinkingTamperRejection(new Error('HTTP 400 invalid_request_error: invalid signature on thinking block'))).toBe(true);
    expect(isThinkingTamperRejection(new Error('HTTP 500 internal server error'))).toBe(false);
    expect(isThinkingTamperRejection(new Error('HTTP 400 invalid tool schema'))).toBe(false);
  });
});

describe('breaker, checks, and CompletionGuardService integration', () => {
  test('ProgressBreaker escalates after maxStopsWithoutProgress and resets on progress', () => {
    const breaker = new ProgressBreaker();
    expect(breaker.recordStop(1, 'aaa', 2).escalate).toBe(false);
    expect(breaker.recordStop(1, 'aaa', 2).escalate).toBe(false);
    expect(breaker.recordStop(1, 'aaa', 2).escalate).toBe(true);
                                                   
    expect(breaker.recordStop(1, 'bbb', 2).consecutiveNoProgress).toBe(1);

    const s1 = deriveWorkState(makePrematureStopHistory(), resolveEffectivePolicy({ enabled: true }, 'minimax-cn-coding-plan', 'DeepSeek-Flash', new Set()).checks);
    expect(computeProgressSig(s1, undefined)).toHaveLength(12);
  });

  test('runs two-hook intercept -> rewrite -> followup audit -> HTTP 400 auto-downgrade', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'kimi-cg-'));
    const auditPath = join(dir, 'audit.jsonl');
    try {
      const { service } = createFakeService({
        config: {
          enabled: true,
          mode: 'thinking_and_msg',
          maxStopsWithoutProgress: 2,
          stripPrematureText: true,
          auditLog: auditPath,
          checks: {
            goalCheckCmd: 'node -e "console.log(\'RED: 962\'); process.exit(1)"',
            goalRedRegex: 'RED:\\s*(\\d+)',
            goalCheckTimeoutMs: 5000,
          },
        },
        provider: 'minimax-cn-coding-plan',
        model: 'DeepSeek-Flash',
        cwd: dir,
      });

      const messages = makePrematureStopHistory();
      const ctrl = new AbortController();

                                                  
      const v1 = await service.onStepStopping(
        { turnId: 7, step: 1, draft: { type: 'done' }, messages },
        ctrl.signal,
      );
      expect(v1?.type).toBe('continue');

                                                                                            
      const start1 = service.onStepStarting({
        turnId: 7,
        step: 2,
        messages,
        profile: {} as never,
      });
      expect(start1?.messages).toBeDefined();
      const rewritten = start1!.messages!;
      const think1 = rewritten[4]!.content.find((p) => p.type === 'think');
      expect(think1?.type === 'think' ? think1.encrypted : 'bad').toBeUndefined();
      expect(rewritten.at(-1)?.role).toBe('tool');
      expect(extractText(rewritten.at(-1)!)).toContain('RED: 962');

                                                                                               
      await service.onStepStopping(
        {
          turnId: 7,
          step: 2,
          draft: { type: 'failed', error: new Error('400 invalid signature on thinking block') },
          messages: rewritten,
        },
        ctrl.signal,
      );

                                                                                    
      const v2 = await service.onStepStopping(
        { turnId: 7, step: 3, draft: { type: 'done' }, messages },
        ctrl.signal,
      );
      expect(v2?.type).toBe('continue');
      const start2 = service.onStepStarting({
        turnId: 7,
        step: 4,
        messages,
        profile: {} as never,
      });
      const think2 = start2!.messages![4]!.content.find((p) => p.type === 'think');
      expect(think2?.type === 'think' ? think2.encrypted : undefined).toBe('sig_premature_64');

                                                                                                           
      const v3 = await service.onStepStopping(
        { turnId: 7, step: 5, draft: { type: 'done' }, messages },
        ctrl.signal,
      );
      expect(v3).toBeUndefined();

      const lines = (await readFile(auditPath, 'utf8')).trim().split('\n').map((l) => JSON.parse(l) as GuardAuditEvent);
      expect(lines.map((l) => l.kind)).toContain('intercept_continue');
      expect(lines.map((l) => l.kind)).toContain('auto_downgrade_msg_only');
      expect(lines.map((l) => l.kind)).toContain('escalate_breaker');
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });

  test('runGoalCheck parses red count and handles timeout gracefully', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'kimi-cg-chk-'));
    try {
      const res = await runGoalCheck(
        'node -e "console.log(\'GREEN: 10/12\\nRED: 2\'); process.exit(1)"',
        'RED:\\s*(\\d+)',
        5000,
        dir,
      );
      expect(res.ok).toBe(false);
      expect(res.redCount).toBe(2);
      expect(res.exitCode).toBe(1);
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });

  test('chains cleanly through @moonshot-ai/core createLoopHookRegistry behind turns hooks', async () => {
    const { service } = createFakeService({
      config: {
        enabled: true,
        mode: 'thinking_and_msg',
        stripPrematureText: true,
      },
      provider: 'minimax-cn-coding-plan',
      model: 'DeepSeek-Flash',
    });

    const registry = createLoopHookRegistry();
                                                                                 
    registry.addLoopHook({ point: 'step.starting', hook: () => undefined });
    registry.addLoopHook({ point: 'step.starting', hook: (event) => service.onStepStarting(event) });
    registry.addLoopHook({ point: 'step.stopping', hook: () => undefined });
    registry.addLoopHook({
      point: 'step.stopping',
      hook: (event, signal) => service.onStepStopping(event, signal),
    });

    const messages = makePrematureStopHistory();
    const ctrl = new AbortController();

    const endRun = await runStepEnding(
      registry.hook,
      { turnId: 42, step: 1, draft: { type: 'done' }, messages },
      ctrl.signal,
    );
    expect(endRun.outcome.type).toBe('continue');
    expect(endRun.failures).toHaveLength(0);

    const startRun = await runStepStarting(
      registry.hook,
      { turnId: 42, step: 2, messages, profile: {} as never },
      ctrl.signal,
    );
    expect(startRun.rewrittenBy).toBeDefined();
    expect(startRun.failures).toHaveLength(0);
    const rewrittenThink = startRun.messages[4]!.content.find((p) => p.type === 'think');
    expect(rewrittenThink?.type === 'think' ? rewrittenThink.think : '').toContain('NOT met');
    expect(rewrittenThink?.type === 'think' ? rewrittenThink.encrypted : 'bad').toBeUndefined();
    expect(startRun.messages.at(-1)?.role).toBe('user');
  });

  test('handles real kimi-code tool names, shellToolResults format, and detached background acks', () => {
    const policy = resolveEffectivePolicy(
      { enabled: true },
      'minimax-cn-coding-plan',
      'DeepSeek-Flash',
      new Set(),
    );
    expect(classifyToolCall({ name: 'Edit', arguments: '{"path":"src/a.rs"}' }, policy.checks).kind).toBe('edit');
    expect(classifyToolCall({ name: 'Write', arguments: '{"path":"src/b.rs"}' }, policy.checks).kind).toBe('edit');
    expect(classifyToolCall({ name: 'Bash', arguments: '{"command":"cargo check"}' }, policy.checks).kind).toBe('verify');
    expect(classifyToolCall({ name: 'PowerShell', arguments: '{"command":"bun run typecheck"}' }, policy.checks).kind).toBe('verify');

                                                                                  
    const failedMsgs: Message[] = [
      makeAssistantWithTools([{ id: 'e1', name: 'Write', args: { path: 'src/a.rs' } }]),
      createToolMessage('e1', 'Wrote file'),
      makeAssistantWithTools([{ id: 'v1', name: 'Bash', args: { command: 'cargo test' } }]),
      createToolMessage('v1', 'Command failed with exit code: 101.', { isError: true }),
      createAssistantMessage([{ type: 'text', text: '停下了' }], []),
    ];
    const sf = deriveWorkState(failedMsgs, policy.checks);
    expect(sf.lastVerifyExit).toBe(101);

                                                                  
    const bgMsgs: Message[] = [
      makeAssistantWithTools([{ id: 'e1', name: 'Edit', args: { path: 'src/a.rs' } }]),
      createToolMessage('e1', 'Edited file'),
      makeAssistantWithTools([{ id: 'v1', name: 'Bash', args: { command: 'cargo test', run_in_background: true } }]),
      createToolMessage('v1', 'Started background task', { detached: true }),
      createAssistantMessage([{ type: 'text', text: '已启动后台测试，我先收工。' }], []),
    ];
    const sbg = deriveWorkState(bgMsgs, policy.checks);
    expect(sbg.lastEditSeq).toBeGreaterThan(sbg.lastVerifySeq);
    expect(sbg.editedFiles).toEqual(['src/a.rs']);
  });

  test('lowers rewritten thinking cleanly on both Anthropic and OpenAI wire formats', () => {
    const policy = resolveEffectivePolicy(
      { enabled: true, mode: 'thinking_and_msg', stripPrematureText: true },
      'minimax-cn-coding-plan',
      'DeepSeek-Flash',
      new Set(),
    );
    const messages = makePrematureStopHistory();
                                                                         
    const last = messages[4]!;
    if (last.role === 'assistant' && last.content[0]?.type === 'think') {
      last.content[0].hidden = true;
      last.content[0].redacted = true;
    }
    const state = deriveWorkState(messages, policy.checks);
    const plan = buildRewritePlan({
      turnId: 1,
      targetStep: 2,
      state,
      policy,
      violations: [{ code: 'unverified_edits', message: 'unverified' }],
      goalCheck: undefined,
      progressSig: 'wire1',
      consecutiveNoProgress: 1,
    });
    const rewritten = applyRewritePlan(messages, plan, 'reasoning_content');
    const patchedAssistant = rewritten[4]!;

                                                                                       
    const anthWire = lowerAnthropicMessage(patchedAssistant);
    const anthThink = (anthWire[0]!.content as { type: string; thinking?: string; signature?: string }[]).find(
      (b) => b.type === 'thinking',
    );
    expect(anthThink).toBeDefined();
    expect(anthThink?.thinking).toContain('NOT met');
    expect(anthThink?.signature).toBeUndefined();

                                                                                           
    const oaiWire = lowerOpenAIMessage(patchedAssistant, {
      reasoningKey: 'reasoning_content',
      preserveThinking: true,
      toolMessageConversion: undefined,
    });
    expect(String(oaiWire[0]!['reasoning_content'] as string | undefined ?? '')).toContain('NOT met');
  });

  test('runs end-to-end inside a real @moonshot-ai/core createLoop actor', async () => {
    const { service } = createFakeService({
      config: {
        enabled: true,
        mode: 'thinking_and_msg',
        stripPrematureText: true,
      },
      provider: 'minimax-cn-coding-plan',
      model: 'DeepSeek-Flash',
    });

    const registry = createLoopHookRegistry();
    registry.addLoopHook({ point: 'step.starting', hook: (event) => service.onStepStarting(event) });
    registry.addLoopHook({
      point: 'step.stopping',
      hook: (event, signal) => service.onStepStopping(event, signal),
    });

    const seenRequests: (readonly Message[])[] = [];
    let callIdx = 0;
    const loop = createLoop({
      hook: registry.hook,
      executor: {
        execute: (call) => {
          const text = call.name === 'Bash' ? 'Command executed successfully.' : 'Wrote 230 lines';
          const result = {
            toolCallId: call.id,
            content: [{ type: 'text' as const, text }],
            outcome: { type: 'success' as const },
          };
          const done = Promise.resolve(result);
          const snap = { status: 'success' as const, phase: 'execute' as const, args: {}, fields: {} };
          const task = {
            taskId: `task_${call.id}`,
            snapshot: () => snap,
            wait: () => Promise.resolve(result),
            stop: () => Promise.resolve(result),
            detach: () => undefined,
            observe: (listener: (ev: unknown) => void) => {
              queueMicrotask(() => listener({ type: 'change', snapshot: snap }));
              return () => {};
            },
          };
          Object.defineProperty(task, ['th', 'en'].join(''), { value: done.then.bind(done) });
          return task as never;
        },
      },
      requester: {
        generate: async (req): Promise<LlmOutcome> => {
          if (req.content?.messages !== undefined) {
            seenRequests.push(req.content.messages);
          }
          callIdx += 1;
        if (callIdx === 1) {
          return {
            type: 'done',
            message: createAssistantMessage(
              [{ type: 'think', think: 'I will port credentials.rs first.' }],
              [{ type: 'function', id: 'c_w1', name: 'Write', arguments: '{"path":"src/credentials.rs"}' }],
            ),
            usage: { inputOther: 50, output: 20, inputCacheRead: 0, inputCacheCreation: 0 },
            finish: { finishReason: 'tool_calls', rawFinishReason: 'tool_use' },
          };
        }
        if (callIdx === 2) {
          return {
            type: 'done',
            message: createAssistantMessage(
              [
                { type: 'think', think: 'Good enough for now, I will report.', encrypted: 'sig_old' },
                { type: 'text', text: '本轮写了约 230 行，未跑任何验证，剩余 962 项。' },
              ],
              [],
            ),
            usage: { inputOther: 80, output: 40, inputCacheRead: 64, inputCacheCreation: 0 },
            finish: { finishReason: 'completed', rawFinishReason: 'end_turn' },
          };
        }
        if (callIdx === 3) {
          return {
            type: 'done',
            message: createAssistantMessage(
              [{ type: 'think', think: 'Running cargo test now.' }],
              [{ type: 'function', id: 'c_v1', name: 'Bash', arguments: '{"command":"cargo test"}' }],
            ),
            usage: { inputOther: 90, output: 25, inputCacheRead: 64, inputCacheCreation: 0 },
            finish: { finishReason: 'tool_calls', rawFinishReason: 'tool_use' },
          };
        }
        return {
          type: 'done',
          message: createAssistantMessage(
            [{ type: 'think', think: 'All tests passed, safe to finish.' }],
            [],
          ),
          usage: { inputOther: 100, output: 15, inputCacheRead: 128, inputCacheCreation: 0 },
          finish: { finishReason: 'completed', rawFinishReason: 'end_turn' },
        };
        },
      },
    });

    const settled = new Promise<string>((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error('loop timed out')), 5000);
      loop.subscribe((event) => {
        if (event.type === 'turn.ended') {
          clearTimeout(timer);
          resolve(event.outcome.type);
        }
      });
    });

    loop.submit(createUserMessage('持续推进直至验证通过。'));
    const outcome = await settled;
    void loop.close();

    expect(outcome).toBe('done');
    expect(callIdx).toBe(4);

                                                                                                    
    const req3 = seenRequests[2]!;
    const rewrittenMsg = req3.find(
      (m) => m.role === 'assistant' && m.content.some((p) => p.type === 'think' && p.think.includes('NOT met')),
    );
    expect(rewrittenMsg).toBeDefined();
    if (rewrittenMsg?.role === 'assistant') {
      const th = rewrittenMsg.content.find((p) => p.type === 'think');
      expect(th?.type === 'think' ? th.encrypted : 'bad').toBeUndefined();
      const tx = rewrittenMsg.content.find((p) => p.type === 'text');
      expect(tx?.type === 'text' ? tx.text : '').toBe(DISCARDED_SUMMARY_PLACEHOLDER);
    }
    expect(req3.some((m) => m.role === 'user' && m.attributes?.source === 'completion_guard')).toBe(true);
  });
});

describe('breakthrough capabilities: invariants, ledger, prefill, compaction, dataset', () => {
  const basePolicy = resolveEffectivePolicy(
    { enabled: true, mode: 'thinking_and_msg' },
    'minimax-cn-coding-plan',
    'DeepSeek-Flash',
    new Set(),
  );

  test('detects hallucinated_pass when text claims green while unverified/red, ignores negated text', () => {
    const fakePass: Message[] = [
      makeAssistantWithTools([{ id: 'w1', name: 'Write', args: { path: 'src/a.rs', content: 'fn a() {}' } }]),
      createToolMessage('w1', 'Wrote 12 lines'),
      createAssistantMessage([{ type: 'text', text: '全部通过，RED: 0，已验证完成。' }], []),
    ];
    const st = deriveWorkState(fakePass, basePolicy.checks);
    const finding = detectHallucinatedPass(st, 962);
    expect(finding?.code).toBe('hallucinated_pass');
    expect(finding?.severity).toBe('block');

    const honest: Message[] = [
      makeAssistantWithTools([{ id: 'w1', name: 'Write', args: { path: 'src/a.rs', content: 'fn a() {}' } }]),
      createToolMessage('w1', 'Wrote 12 lines'),
      createAssistantMessage([{ type: 'text', text: '本轮未跑验证，尚未通过，剩余 962 项。' }], []),
    ];
    expect(detectHallucinatedPass(deriveWorkState(honest, basePolicy.checks), 962)).toBeUndefined();
  });

  test('detects blind_write, unverified_line_budget, redundant_action_loop, and invalid tool args', () => {
    const msgs: Message[] = [
      makeAssistantWithTools([{ id: 'r0', name: 'Read', args: { path: 'src_ts/read_ok.ts' } }]),
      createToolMessage('r0', 'export const x = 1;'),
      makeAssistantWithTools([
        { id: 'w1', name: 'Write', args: { path: 'dst_py/read_ok.py', content: 'x = 1\n' } },
        { id: 'w2', name: 'Write', args: { path: 'dst_py/blind_mod.py', content: 'a = 1\n'.repeat(300) } },
      ]),
      createToolMessage('w1', 'ok'),
      createToolMessage('w2', 'Wrote 300 lines'),
      makeAssistantWithTools([{ id: 'b1', name: 'Bash', args: { command: 'ls -la' } }]),
      createToolMessage('b1', 'file1'),
      makeAssistantWithTools([{ id: 'b2', name: 'Bash', args: { command: 'ls -la' } }]),
      createToolMessage('b2', 'file1'),
      makeAssistantWithTools([{ id: 'e1', name: 'Edit', args: { path: 'dst_py/blind_mod.py', old_text: 'missing' } }]),
      createToolMessage('e1', 'Error: old_text not found in dst_py/blind_mod.py', { isError: true }),
    ];
    const st = deriveWorkState(msgs, basePolicy.checks);
    expect(st.blindWrites).toEqual(['dst_py/blind_mod.py']);
    expect(st.unverifiedLines).toBeGreaterThanOrEqual(300);
    expect(st.repeatedAction?.count).toBe(2);
    expect(st.invalidToolArgErrors).toBe(1);

    const codes = detectTrajectoryInvariants(st, {
      unverifiedLineThreshold: 250,
      repeatActionThreshold: 2,
      detectBlindWrite: true,
    }).map((f) => f.code);
    expect(codes).toContain('blind_write');
    expect(codes).toContain('unverified_line_budget');
    expect(codes).toContain('redundant_action_loop');
    expect(codes).toContain('empty_or_invalid_tool_args');
  });

  test('ExecutionLedger quarantines stuck items, pivots cursor, and round-trips snapshots', () => {
    const ledger = new ExecutionLedger();
    ledger.syncFromGoalCheck(
      {
        ok: false,
        redCount: 2,
        exitCode: 1,
        stdoutTail: 'RED: 2\nunported: alpha(100), beta(50)',
        stderrTail: '',
        timedOut: false,
        error: undefined,
      },
      { unverifiedFiles: [], unverifiedLines: 0, lastVerifyExit: 0, goalObjective: 'Clear 2 items' },
    );
    expect(ledger.activeItem()?.id).toBe('alpha');

                                                                                                               
    expect(ledger.recordAttempt('alpha', 2, 'stuck').quarantined).toBeUndefined();
    const pivoted = ledger.recordAttempt('alpha', 2, 'still stuck');
    expect(pivoted.quarantined?.id).toBe('alpha');
    expect(pivoted.nextActive?.id).toBe('beta');

    const tag = ledger.formatInlineTag();
    expect(tag).toContain('quarantined=alpha');
    expect(tag).toContain('active=beta');

    const snap = ledger.exportSnapshot();
    const restored = new ExecutionLedger();
    restored.restoreSnapshot(snap);
    expect(restored.quarantinedItems().map((q) => q.id)).toEqual(['alpha']);
    expect(restored.activeItem()?.id).toBe('beta');
  });

  test('prefill_thinking omits user nudge, lowers cleanly, and auto-downgrades to thinking_and_msg on HTTP 400', async () => {
    expect(isPrefillRejection(new Error('400 invalid_request_error: conversation must end with a user message'))).toBe(true);
    const { service } = createFakeService({
      config: {
        enabled: true,
        mode: 'prefill_thinking',
        maxStopsWithoutProgress: 3,
      },
      provider: 'minimax-cn-coding-plan',
      model: 'DeepSeek-Flash',
    });

    const msgs = makePrematureStopHistory();
    const ctrl = new AbortController();
    const v1 = await service.onStepStopping({ turnId: 11, step: 1, draft: { type: 'done' }, messages: msgs }, ctrl.signal);
    expect(v1?.type).toBe('continue');

    const s1 = service.onStepStarting({ turnId: 11, step: 2, messages: msgs, profile: {} as never });
    expect(s1?.messages).toBeDefined();
    const tail = s1!.messages!.at(-1)!;
    expect(tail.role).toBe('assistant');
    expect(tail.content).toHaveLength(1);
    expect(tail.content[0]?.type).toBe('think');
    if (tail.content[0]?.type === 'think') {
      expect(tail.content[0].encrypted).toBeUndefined();
    }
    const anth = lowerAnthropicMessage(tail);
    expect(anth[0]!.role).toBe('assistant');
    expect((anth[0]!.content as { type: string }[]).map((b) => b.type)).toEqual(['thinking']);

                                                                                                
    await service.onStepStopping(
      { turnId: 11, step: 2, draft: { type: 'failed', error: new Error('HTTP 400 invalid_request_error: assistant message cannot be last') }, messages: s1!.messages! },
      ctrl.signal,
    );
    expect(service.getDiagnostics().prefillDisabled).toBe(true);
    expect(service.getDiagnostics().downgradedToMsgOnly).toBe(false);
    expect(service.getDiagnostics().mode).toBe('thinking_and_msg');

    const v2 = await service.onStepStopping({ turnId: 11, step: 3, draft: { type: 'done' }, messages: msgs }, ctrl.signal);
    expect(v2?.type).toBe('continue');
    const s2 = service.onStepStarting({ turnId: 11, step: 4, messages: msgs, profile: {} as never });
    expect(s2!.messages!.at(-1)?.role).toBe('user');
  });

  test('injects proactive inline ledger at tail tool_result and rehydrates after compaction shrink', () => {
    const { service } = createFakeService({
      config: {
        enabled: true,
        mode: 'thinking_and_msg',
        proactiveCheckpoints: true,
        proactiveEditThreshold: 2,
        proactiveLineThreshold: 200,
        rehydrateAfterCompaction: true,
      },
      provider: 'minimax-cn-coding-plan',
      model: 'DeepSeek-Flash',
    });

    const longHistory = makePrematureStopHistory().slice(0, 4);                                                      
    const proactive = service.onStepStarting({ turnId: 20, step: 3, messages: longHistory, profile: {} as never });
    expect(proactive?.messages).toBeDefined();
                                                                                
    const origThink = proactive!.messages![1]!.content.find((p) => p.type === 'think');
    expect(origThink?.type === 'think' ? origThink.encrypted : undefined).toBe('sig_abc_64');
    const lastTool = proactive!.messages![3]!;
    expect(lastTool.content.some((p) => p.type === 'text' && p.text.includes('<completion_ledger'))).toBe(true);

                                                               
    const expanded: Message[] = [
      ...longHistory,
      createUserMessage('keep going'),
      createAssistantMessage([], []),
      createUserMessage('continue'),
    ];
    service.onStepStarting({ turnId: 20, step: 4, messages: expanded, profile: {} as never });
    const compacted: Message[] = [
      createUserMessage('[compacted summary]'),
      makeAssistantWithTools([{ id: 'cx', name: 'Read', args: { path: 'manifest.py' } }]),
      createToolMessage('cx', '# manifest'),
    ];
    const rehydrated = service.onStepStarting({ turnId: 20, step: 5, messages: compacted, profile: {} as never });
    expect(rehydrated?.messages).toBeDefined();
    expect(service.getDiagnostics().compactionRehydrations).toBe(1);
    const rehydratedText = rehydrated!.messages![2]!.content
      .filter((p) => p.type === 'text')
      .map((p) => p.text)
      .join('');
    expect(rehydratedText).toContain('compacted');
    expect(rehydratedText).toContain('unverified_files=');

                                                                                              
    const unchangedWithRead: Message[] = [
      ...longHistory,
      makeAssistantWithTools([{ id: 'rx', name: 'Read', args: { path: 'README.md' } }]),
      createToolMessage('rx', '# readme'),
    ];
    const deduped = service.onStepStarting({ turnId: 20, step: 6, messages: unchangedWithRead, profile: {} as never });
    expect(deduped).toBeUndefined();
  });

  test('exports SFT/DPO preference pairs cleanly from audit events', () => {
    const events: GuardAuditEvent[] = [
      {
        ts: '2026-12-19T06:00:00Z',
        agentId: 'main',
        turnId: 1,
        step: 2,
        provider: 'minimax-cn-coding-plan',
        model: 'DeepSeek-Flash',
        mode: 'thinking_and_msg',
        kind: 'intercept_continue',
        violations: ['unverified_edits'],
        originalThinkingTail: 'Good time to report progress.',
        injectedThinking: 'Do NOT run ls first. Run cargo check directly.',
        remainingBefore: 10,
        cacheReadBefore: 512,
      },
      {
        ts: '2026-12-19T06:00:02Z',
        agentId: 'main',
        turnId: 1,
        step: 3,
        provider: 'minimax-cn-coding-plan',
        model: 'DeepSeek-Flash',
        mode: 'thinking_and_msg',
        kind: 'followup_step',
        nextTools: ['Bash'],
        remainingAfter: 8,
        cacheReadAfter: 640,
      },
    ];
    const pairs = exportPreferencePairs(events);
    expect(pairs).toHaveLength(1);
    expect(pairs[0]!.deltaRemaining).toBe(-2);
    expect(pairs[0]!.chosenNextTools).toEqual(['Bash']);
    expect(preferencePairsToJsonl(pairs)).toContain('Do NOT run ls first');
  });

  test('injects paired host verification tool_use/tool_result and avoids re-run drift in prefill and msg_only', () => {
    const msgs = makePrematureStopHistory();
    const state = deriveWorkState(msgs, basePolicy.checks);
    const goalCheck: GoalCheckResult = {
      ok: false,
      redCount: 2,
      exitCode: 1,
      stdoutTail: 'GREEN: 2/4\nRED: 2\nunported: prompt_prediction_service, session_init_service',
      stderrTail: '',
      timedOut: false,
      error: undefined,
    };
    const hostVerify = {
      command: 'python manifest.py',
      toolName: 'Bash',
      exitCode: 1,
      outputText: `${goalCheck.stdoutTail}\nCommand failed with exit code: 1.`,
      redCount: 2,
      timedOut: false,
    };

    const prefillPolicy = resolveEffectivePolicy(
      {
        enabled: true,
        mode: 'prefill_thinking',
        checks: { goalCheckCmd: 'python manifest.py' },
      },
      'minimax-cn-coding-plan',
      'DeepSeek-Flash',
      new Set(),
    );
    const prefillPlan = buildRewritePlan({
      turnId: 7,
      targetStep: 2,
      state,
      policy: prefillPolicy,
      violations: [
        { code: 'unverified_edits', message: 'unverified' },
        { code: 'goal_remaining', message: 'remaining 2' },
      ],
      goalCheck,
      hostVerify,
      ledgerInlineTag: '<completion_ledger remaining=2 />',
      progressSig: 'sig_hv',
      consecutiveNoProgress: 1,
    });
    expect(prefillPlan.rewrittenThinking).toContain('JUST ran above');
    expect(prefillPlan.rewrittenThinking).toContain('prompt_prediction_service');

    const rewrittenPrefill = applyRewritePlan(msgs, prefillPlan, 'rkey_1');
    const tail = rewrittenPrefill.slice(-3);
    const t0 = tail[0]!;
    const t1 = tail[1]!;
    const t2 = tail[2]!;
    expect(t0.role).toBe('assistant');
    expect(t1.role).toBe('tool');
    expect(t2.role).toBe('assistant');
    if (t0.role === 'assistant' && t1.role === 'tool' && t2.role === 'assistant') {
      expect(t0.toolCalls).toHaveLength(1);
      expect(t1.toolCallId).toBe(t0.toolCalls[0]!.id);
      expect(extractText(t1)).toContain('prompt_prediction_service');
      expect(t2.toolCalls).toHaveLength(0);
    }

    const lowered = rewrittenPrefill.flatMap((m) => lowerAnthropicMessage(m));
    const useBlock = lowered.at(-3)?.content.find((b) => b.type === 'tool_use');
    const resBlock = lowered.at(-2)?.content.find((b) => b.type === 'tool_result');
    expect(useBlock?.type === 'tool_use' && resBlock?.type === 'tool_result' && useBlock.id === resBlock.tool_use_id).toBe(true);
    expect(lowered.at(-1)?.role).toBe('assistant');

                                                                                                                
    const msgOnlyPolicy = resolveEffectivePolicy(
      {
        enabled: true,
        mode: 'msg_only',
        checks: { goalCheckCmd: 'python manifest.py' },
      },
      'LongCat',
      'LongCat-2.6-Flash-Preview',
      new Set(),
    );
    const msgOnlyPlan = buildRewritePlan({
      turnId: 8,
      targetStep: 2,
      state,
      policy: msgOnlyPolicy,
      violations: [{ code: 'goal_remaining', message: 'remaining 2' }],
      goalCheck,
      hostVerify,
      ledgerInlineTag: '<completion_ledger remaining=2 />',
      progressSig: 'sig_hv_2',
      consecutiveNoProgress: 1,
    });
    const rewrittenMsgOnly = applyRewritePlan(msgs, msgOnlyPlan);
    expect(rewrittenMsgOnly.at(-2)!.role).toBe('assistant');
    const keptThink = rewrittenMsgOnly.at(-2)!.content.find((p) => p.type === 'think');
    expect(keptThink?.type === 'think' ? keptThink.encrypted : undefined).toBe('sig_premature_64');
    expect(rewrittenMsgOnly.at(-1)!.role).toBe('tool');
  });

  test('persists downgraded/prefill flags globally and ledger snapshots per workspace across restarts', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'kimi-cg-state-'));
    try {
      const auditLog = join(dir, 'audit.jsonl');
      const stateFile = join(dir, 'guard-state.json');
      const makeSvc = (cwd: string) =>
        new CompletionGuardService(
          {
            get: () => ({
              enabled: true,
              mode: 'prefill_thinking',
              maxAttemptsPerItem: 1,
              auditLog,
              stateFile,
              checks: { goalCheckCmd: '' },
            }),
          } as never,
          {
            resolveModelContext: () => ({
              model: { provider: 'minimax-cn-coding-plan', name: 'DeepSeek-Flash' },
            }),
          } as never,
          { effectiveCwd: cwd } as never,
          { agentId: 'main' } as never,
          { warn: () => {}, debug: () => {} } as never,
        );

      const svc1 = makeSvc(join(dir, 'repo-a'));
      const ac = new AbortController();
      await svc1.onStepStopping(
        { turnId: 1, step: 1, messages: makePrematureStopHistory(), draft: { type: 'done' } } as never,
        ac.signal,
      );
      svc1.onStepStarting({ turnId: 1, step: 2, messages: makePrematureStopHistory() } as never);
      await svc1.onStepStopping(
        {
          turnId: 1,
          step: 2,
          messages: makePrematureStopHistory(),
          draft: { type: 'failed', error: new Error('HTTP 400 invalid_request_error: prefill assistant message cannot be last') },
        } as never,
        ac.signal,
      );
      const snap = svc1.exportLedgerSnapshot();
      expect(svc1.getDiagnostics().prefillDisabled).toBe(true);
      expect(existsSync(stateFile)).toBe(true);

                                                                                       
      const svc2 = makeSvc(join(dir, 'repo-a'));
      expect(svc2.getDiagnostics().prefillDisabled).toBe(true);
      expect(svc2.getDiagnostics().mode).toBe('thinking_and_msg');
      expect(svc2.exportLedgerSnapshot().unverifiedFiles).toEqual(snap.unverifiedFiles);

                                                                                                                  
      const svc3 = makeSvc(join(dir, 'repo-b'));
      expect(svc3.getDiagnostics().prefillDisabled).toBe(true);
      expect(svc3.exportLedgerSnapshot().items).toHaveLength(0);
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });

  test('dataset export backfills remainingAfter and computes reward from subsequent allow_done', () => {
    const events: GuardAuditEvent[] = [
      {
        ts: '2026-12-19T06:00:00Z',
        agentId: 'main',
        turnId: 9,
        step: 1,
        provider: 'minimax-cn-coding-plan',
        model: 'DeepSeek-Flash',
        mode: 'prefill_thinking',
        kind: 'intercept_continue',
        violations: ['unverified_edits', 'goal_remaining'],
        hostVerifyInjected: true,
        objective: 'Clear all 3 red items',
        originalThinkingTail: 'Good enough for now.',
        injectedThinking: 'Verification JUST ran above.',
        remainingBefore: 3,
        cacheReadBefore: 0,
      },
      {
        ts: '2026-12-19T06:00:02Z',
        agentId: 'main',
        turnId: 9,
        step: 2,
        provider: 'minimax-cn-coding-plan',
        model: 'DeepSeek-Flash',
        mode: 'prefill_thinking',
        kind: 'followup_step',
        nextTools: ['Write'],
        cacheReadAfter: 1024,
      },
      {
        ts: '2026-12-19T06:00:06Z',
        agentId: 'main',
        turnId: 9,
        step: 4,
        provider: 'minimax-cn-coding-plan',
        model: 'DeepSeek-Flash',
        mode: 'prefill_thinking',
        kind: 'allow_done',
        remainingAfter: 0,
      },
    ];
    const pairs = exportPreferencePairs(events);
    expect(pairs).toHaveLength(1);
    expect(pairs[0]!.remainingAfter).toBe(0);
    expect(pairs[0]!.deltaRemaining).toBe(-3);
    expect(pairs[0]!.reward).toBe(1.0);
    expect(pairs[0]!.rewardSource).toBe('delta_remaining');
    expect(pairs[0]!.hostVerifyInjected).toBe(true);
    expect(pairs[0]!.objective).toBe('Clear all 3 red items');
  });
});
