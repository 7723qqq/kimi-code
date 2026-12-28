import { describe, expect, test } from 'bun:test';
import { execFile } from 'node:child_process';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { promisify } from 'node:util';
import { join } from 'pathe';

import {
  createAssistantMessage,
  createToolMessage,
  createUserMessage,
  extractText,
  type Message,
} from '@moonshot-ai/core/llm/message';

import { CompletionGuardService } from '#/features/completionGuard/completionGuardService';
import { resolveEffectivePolicy } from '#/features/completionGuard/completionGuardConfig';
import { extractFailedVerifyItems } from '#/features/returnShaping/distiller';
import { exportPreferencePairs } from '#/features/completionGuard/dataset';
import { detectHallucinatedPass } from '#/features/completionGuard/invariants';
import {
  ADAPTIVE_CACHE_MIN_EPOCH_GAIN_TOKENS,
  AdaptiveCacheHitTracker,
  FrozenReturnProjector,
  PrefixByteHashTracker,
  RefinerController,
  ReturnMemoryBridge,
  buildFactCard,
  buildRefinerPrompt,
  classifyTaskShape,
  collectReturnReceipts,
  computeBreakEvenHorizon,
  computeCacheHitRatio,
  computeMessagePrefixHashes,
  computeRequestUsdCost,
  computeSpillRecallRate,
  createEditReceipt,
  createReadReceipt,
  createRefinerAdapter,
  createVerifyReceipt,
  deriveAdaptivePolicy,
  detectCheatPatternsInDiff,
  effectiveCacheCostParams,
  diffPrefixHashes,
  distillToolOutput,
  estimateRemainingSteps,
  evaluateEpochFold,
  formatFactCard,
  invalidateStaleHypotheses,
  isPinnedControlMessage,
  loadEpochManifestSync,
  makeAdaptiveStatsKey,
  normalizeErrorText,
  parseRefinerJson,
  prependPinnedLedgerToSummary,
  projectMessagesForModel,
  redactSecretsAndBlobs,
  resolveProviderWireCapabilities,
  runGatedRefiner,
  saveEpochManifestSync,
  scanOptimalFoldCut,
  shouldTriggerRefiner,
  updateAdaptiveModelStats,
} from '#/features/returnShaping/index';

describe('returnShaping (P0-P2 hardened)', () => {
  test('redactSecretsAndBlobs uses typed hashes, respects fixture/lock paths, and stays ReDoS-safe', () => {
    const bigB64 = 'AbCdEfGhIjKlMnOpQrStUvWxYz012345+/'.repeat(72);
    const input = [
      'key=sk-1234567890abcdefghijklmnop',
      'Authorization: Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.payload12345',
      '-----BEGIN RSA PRIVATE KEY-----\nabc\n-----END RSA PRIVATE KEY-----',
      `payload=${bigB64}`,
    ].join('\n');

    const res = redactSecretsAndBlobs(input);
    expect(res.containsRedactions).toBe(true);
    expect(res.redactedSecrets).toBeGreaterThanOrEqual(3);
    expect(res.elidedBlobs).toBe(1);
    expect(res.text).toMatch(/<REDACTED:SECRET:[0-9a-f]{6}>/);
    expect(res.text).toMatch(/<REDACTED:TOKEN:[0-9a-f]{6}>/);
    expect(res.text).toMatch(/<REDACTED:PRIVATE_KEY:[0-9a-f]{6}>/);
    expect(res.text).toContain('[blob_elided:');

     
    const fixtureRes = redactSecretsAndBlobs(
      'Authorization: Bearer mock-test-token-value-1234567890\nreal=sk-1234567890abcdefghijklmnop',
      { filePath: 'src/__fixtures__/auth.spec.ts' },
    );
    expect(fixtureRes.text).toContain('mock-test-token-value-1234567890');
    expect(fixtureRes.text).not.toContain('sk-1234567890abcdefghijklmnop');

     
    const minified = 'x'.repeat(50_000) + ' sk-1234567890abcdefghijklmnop';
    const minRes = redactSecretsAndBlobs(minified);
    expect(minRes.text.length).toBeGreaterThan(40_000);
  });

  test('distillToolOutput normalizes error signatures across line shifts, ANSI codes, and durations', () => {
    const raw1 = [
      '\u001B[31m- ttl_cache: FAIL (NameError: EXPIRY_MARGIN_MS at /repo/dst_py/ttl_cache.py:4 142ms)\u001B[0m',
      'Command failed with exit code: 1.',
    ].join('\n');
    const raw2 =
      '- ttl_cache: FAIL (NameError: EXPIRY_MARGIN_MS at /repo/dst_py/ttl_cache.py:19 988ms)';

    expect(normalizeErrorText('Error at /abs/src/a.ts:42:9 (123ms) 0x7fff', '/abs')).toBe(
      'Error at <repo>/src/a.ts:<line> (<dur>) <hex>',
    );

    const v1 = createVerifyReceipt({
      step: 2,
      toolCallId: 'v1',
      cmd: 'python manifest.py',
      outputText: raw1,
      exitCode: 1,
      workspaceRoot: '/repo',
    });
    const v2 = createVerifyReceipt({
      step: 5,
      toolCallId: 'v2',
      cmd: 'python manifest.py',
      outputText: raw2,
      exitCode: 1,
      prevVerify: v1,
      workspaceRoot: '/repo',
    });
    expect(v1.failedItems[0]?.canonicalErrorSig).toBeDefined();
    expect(v1.failedItems[0]?.canonicalErrorSig).toBe(v2.failedItems[0]?.canonicalErrorSig);
    expect(v2.deltaVsPrev?.unchanged).toHaveLength(1);
    expect(v2.deltaVsPrev?.regressed).toHaveLength(0);
  });

  test('exact H*(p) formula, optimal cut scan, piggyback window, and price cliff math', () => {
     
    expect(
      computeBreakEvenHorizon({
        cachedPrefixTokens: 40_000,
        mutationOffsetTokens: 0,
        savedTokens: 30_000,
        cacheWriteMultiplier: 1.0,
        cacheReadMultiplier: 0.1,
        remainingEstSteps: 20,
      }),
    ).toBe(3);

     
    expect(
      computeBreakEvenHorizon({
        cachedPrefixTokens: 40_000,
        mutationOffsetTokens: 0,
        savedTokens: 30_000,
        cacheWriteMultiplier: 1.25,
        cacheReadMultiplier: 0.1,
        remainingEstSteps: 20,
      }),
    ).toBeCloseTo(3.8333, 3);

     
    expect(
      computeBreakEvenHorizon({
        cachedPrefixTokens: 40_000,
        mutationOffsetTokens: 0,
        savedTokens: 3_000,
        cacheWriteMultiplier: 1.25,
        cacheReadMultiplier: 0.1,
        remainingEstSteps: 20,
      }),
    ).toBeCloseTo(141.8333, 3);

     
    expect(
      computeBreakEvenHorizon({
        cachedPrefixTokens: 40_000,
        mutationOffsetTokens: 0,
        savedTokens: 30_000,
        cardOverheadTokens: 5_000,
        cacheWriteMultiplier: 1.0,
        cacheReadMultiplier: 0.1,
        remainingEstSteps: 20,
      }),
    ).toBeCloseTo(5.4, 2);

     
    const best = scanOptimalFoldCut(
      [
        { cutOffsetTokens: 0, cutMessageIndex: 0, grossRemovedTokens: 8_000 },
        { cutOffsetTokens: 30_000, cutMessageIndex: 20, grossRemovedTokens: 8_000 },
      ],
      {
        cachedPrefixTokens: 40_000,
        remainingEstSteps: 6,
        cacheWriteMultiplier: 1.0,
        cacheReadMultiplier: 0.1,
      },
    );
    expect(best?.best.cutMessageIndex).toBe(20);

     
    const piggyback = evaluateEpochFold({
      cacheAgeMs: 10_000,
      contextUsageRatio: 0.3,
      cachedPrefixTokens: 50_000,
      mutationOffsetTokens: 0,
      estimatedSavingsTokens: 4_000,
      remainingEstSteps: 5,
      piggybackInvalidation: true,
    });
    expect(piggyback.shouldFold).toBe(true);
    expect(piggyback.reason).toBe('piggyback_invalidation');
    expect(piggyback.breakEvenSteps).toBe(0);

    const cliff = evaluateEpochFold({
      cacheAgeMs: 10_000,
      contextUsageRatio: 0.7,
      cachedPrefixTokens: 195_000,
      mutationOffsetTokens: 0,
      estimatedSavingsTokens: 10_000,
      remainingEstSteps: 5,
      contextPriceCliffTokens: 200_000,
    });
    expect(cliff.shouldFold).toBe(true);
    expect(cliff.reason).toBe('price_cliff');

     
    expect(estimateRemainingSteps({ remainingRedCount: 4, emaStepsPerRed: 3 })).toBe(12);
    expect(estimateRemainingSteps({ currentStep: 35, maxSteps: 40 })).toBe(5);
  });

  test('wireCapabilities matrix blocks prefill on Anthropic/Gemini/OpenAI reasoning and calculates real billing', () => {
    expect(resolveProviderWireCapabilities('anthropic', 'claude-sonnet-4').allowPrefillThinking).toBe(false);
    expect(resolveProviderWireCapabilities('google', 'gemini-2.5-pro').allowPrefillThinking).toBe(false);
    expect(resolveProviderWireCapabilities('openai', 'o3-mini').allowPrefillThinking).toBe(false);
    const minimaxDeepSeek = resolveProviderWireCapabilities('minimax-cn-coding-plan', 'DeepSeek-Flash');
    expect(minimaxDeepSeek.allowPrefillThinking).toBe(false);
    expect(minimaxDeepSeek.supportsThinkingShaping).toBe(false);
    expect(minimaxDeepSeek.refinerInjectionChannel).toBe('tail_tool_result');

    const policy = resolveEffectivePolicy(
      { enabled: true, mode: 'prefill_thinking', providers: { anthropic: { thinkingMutable: true, supportsPrefill: true } } },
      'anthropic',
      'claude-sonnet-4',
      new Set(),
    );
    expect(policy.supportsPrefill).toBe(false);
    expect(policy.mode).not.toBe('prefill_thinking');

    const minimaxPolicy = resolveEffectivePolicy(
      { enabled: true, mode: 'prefill_thinking' },
      'minimax-cn-coding-plan',
      'DeepSeek-Flash',
      new Set(),
    );
    expect(minimaxPolicy.supportsPrefill).toBe(false);
    expect(minimaxPolicy.thinkingMutable).toBe(false);
    expect(minimaxPolicy.mode).toBe('msg_only');

    const minimaxOverridePolicy = resolveEffectivePolicy(
      { enabled: true, mode: 'prefill_thinking', providers: { 'minimax-cn-coding-plan': { thinkingMutable: true, supportsPrefill: true } } },
      'minimax-cn-coding-plan',
      'DeepSeek-Flash',
      new Set(),
    );
    expect(minimaxOverridePolicy.supportsPrefill).toBe(false);
    expect(minimaxOverridePolicy.thinkingMutable).toBe(false);
    expect(minimaxOverridePolicy.mode).toBe('msg_only');

    expect(computeCacheHitRatio({ inputTokens: 10_000, cacheWriteTokens: 0, cacheReadTokens: 90_000 })).toBe(0.9);
    expect(
      computeRequestUsdCost(
        { inputTokens: 1_000_000, cacheWriteTokens: 1_000_000, cacheReadTokens: 1_000_000, outputTokens: 1_000_000 },
        { inputPerM: 3, outputPerM: 15, cacheWriteMultiplier: 1.25, cacheReadMultiplier: 0.1 },
      ),
    ).toBeCloseTo(3 + 3.75 + 0.3 + 15, 5);
  });

  test('range-aware Read superseding, mutation-epoch Search dedup, FrozenReturnProjector, and deferred unpinning', () => {
    const chunk = 'export const line = 1;\n'.repeat(25);
    const msgs: Message[] = [
      createUserMessage('start'),
      createAssistantMessage(
        [{ type: 'think', think: 'old hypothesis '.repeat(40), encrypted: 'sig_1' }],
        [
          { type: 'function', id: 'r_head', name: 'Read', arguments: '{"path":"src/a.ts","start_line":1,"end_line":100}' },
          { type: 'function', id: 'r_tail', name: 'Read', arguments: '{"path":"src/a.ts","start_line":101,"end_line":200}' },
        ],
      ),
      createToolMessage('r_head', chunk),
      createToolMessage('r_tail', chunk),
      createAssistantMessage([], [{ type: 'function', id: 'e_small', name: 'Edit', arguments: '{"path":"src/a.ts","old_text":"1","new_text":"2"}' }]),
      createToolMessage('e_small', 'Edited'),
      createAssistantMessage([], [{ type: 'function', id: 'g1', name: 'Grep', arguments: '{"pattern":"foo"}' }]),
      createToolMessage('g1', 'src/a.ts:1:foo\n'.repeat(30)),
      createAssistantMessage([], [{ type: 'function', id: 'g2', name: 'Grep', arguments: '{"pattern":"foo"}' }]),
      createToolMessage('g2', 'src/a.ts:1:foo\n'.repeat(30)),
      createAssistantMessage([], [{ type: 'function', id: 'e_mut', name: 'Edit', arguments: '{"path":"src/b.ts","old_text":"foo","new_text":"bar"}' }]),
      createToolMessage('e_mut', 'Edited b'),
      createAssistantMessage([], [{ type: 'function', id: 'g3', name: 'Grep', arguments: '{"pattern":"foo"}' }]),
      createToolMessage('g3', 'src/a.ts:1:foo\n'.repeat(30)),
      createToolMessage('cg_verify_1_1', `[Host verification executed: test]\n${'RED: 1\n'.repeat(40)}`),
      createToolMessage('cg_verify_1_2', `[Host verification executed: test]\n${'RED: 0\n'.repeat(40)}`),
      createUserMessage('hot tail'),
    ];

     
    const proj = projectMessagesForModel(msgs, {
      hotWindowMessages: 1,
      minFoldChars: 100,
      minThinkPruneChars: 200,
      pruneClosedThinking: true,
      thinkingFoldStrategy: 'drop_closed_turn',
      foldEligibleLedgers: false,
    });
    expect(proj.stats.supersededReads).toBe(0);
    expect(proj.stats.duplicateSearchesCollapsed).toBe(1);
    expect(extractText(proj.messages[9]!)).toContain('DUPLICATE search collapsed');
    expect(extractText(proj.messages[13]!)).not.toContain('DUPLICATE search collapsed');
     
    expect(proj.messages[1]!.content.some((p) => p.type === 'think')).toBe(false);
     
    expect(proj.stats.eligibleUnpinnedLedgers).toBe(1);
    expect(extractText(proj.messages[14]!)).toContain('[Host verification executed:');

    const foldedBoundary = projectMessagesForModel(msgs, {
      hotWindowMessages: 1,
      minFoldChars: 100,
      foldEligibleLedgers: true,
    });
    expect(foldedBoundary.stats.clearedToolResults).toBe(1);
    expect(extractText(foldedBoundary.messages[14]!)).toContain('superseded ledger/verify folded');
    expect(extractText(foldedBoundary.messages[15]!)).toContain('[Host verification executed:');

     
    const frozen = new FrozenReturnProjector();
    const ep1 = frozen.project({
      step: 1,
      messages: msgs,
      advanceEpoch: true,
      options: { hotWindowMessages: 2, minFoldChars: 100 },
    });
    const appended = [...msgs, createUserMessage('next step')];
    const ep1Hot = frozen.project({ step: 2, messages: appended, advanceEpoch: false });
    expect(ep1Hot.epochRevision).toBe(ep1.epochRevision);
    expect(ep1Hot.prefixDriftIndex).toBe(-1);

     
    const h1 = computeMessagePrefixHashes(msgs.slice(0, 4));
    const mutated = msgs.slice(0, 4);
    mutated[2] = createToolMessage('r_head', 'changed!');
    const h2 = computeMessagePrefixHashes(mutated);
    expect(diffPrefixHashes(h1, h2).firstChangedIndex).toBe(2);
    const tracker = new PrefixByteHashTracker();
    tracker.observe({ step: 1, messages: msgs.slice(0, 4), frozenWatermarkIndex: 3 });
    expect(
      tracker.observe({ step: 2, messages: mutated, frozenWatermarkIndex: 3 }).mutatedInsideFrozenWindow,
    ).toBe(true);
  });

  test('FactCard stale_hint invalidation, pinned token cap, and EpochManifest atomic persistence', async () => {
    const receipts = [
      createReadReceipt({ step: 1, toolCallId: 'r1', path: 'dst_py/a.py', content: 'def foo(): pass\n' }),
      createEditReceipt({
        step: 2,
        toolCallId: 'e1',
        path: 'dst_py/a.py',
        linesDelta: 10,
        diffStats: '+10/-0',
        blindWrite: false,
        isError: true,
        errorSig: 'old_text not found',
      }),
      createVerifyReceipt({
        step: 3,
        toolCallId: 'v1',
        cmd: 'python manifest.py',
        outputText: 'GREEN: 1/1\nRED: 0',
        exitCode: 0,
        spillRef: '/tmp/spill-1.txt',
      }),
    ];
    const card = buildFactCard({
      epochId: 'ep_1',
      stepRange: [1, 3],
      receipts,
      establishedConstraints: ['Run pytest with -q'],
      openFacts: { unverifiedFiles: [], activeFails: [], quarantined: ['stuck_mod'] },
      wireLines: [10, 40],
    });
    expect(formatFactCard(card)).toContain('constraints: Run pytest with -q');
    const downgraded = invalidateStaleHypotheses(card, new Set(['dst_py/a.py']));
    expect(downgraded.eliminatedHypotheses[0]?.status).toBe('stale_hint');
    expect(formatFactCard(downgraded)).toContain('[stale_hint]');

    const bigCards = Array.from({ length: 6 }, (_, i) =>
      buildFactCard({
        epochId: `ep_${i}`,
        stepRange: [i * 10, i * 10 + 9],
        receipts: [
          ...receipts,
          createEditReceipt({
            step: 4,
            toolCallId: `e_${i}`,
            path: `src/module_${i}_${'x'.repeat(80)}.ts`,
            linesDelta: 5,
            blindWrite: false,
            isError: true,
            errorSig: `failure_${i}_${'y'.repeat(80)}`,
          }),
        ],
        openFacts: { unverifiedFiles: ['src/b.rs'], activeFails: ['mod_a'], quarantined: [] },
      }),
    );
    const capped = prependPinnedLedgerToSummary('Narrative summary.', {
      remainingCount: 2,
      unverifiedFiles: ['src/b.rs'],
      quarantinedIds: ['stuck_mod'],
      goalCheckCmd: 'cargo check',
      establishedConstraints: ['Use bun test'],
      recentFactCards: bigCards,
      maxPinnedTokens: 320,
    });
    expect(capped).toContain('Use bun test');
    expect(capped).toContain('omitted under pinned token cap');

    const dir = await mkdtemp(join(tmpdir(), 'kimi-rs-manifest-'));
    try {
      const path = join(dir, 'epoch-manifest.json');
      expect(
        saveEpochManifestSync(path, {
          version: 1,
          updatedAt: new Date().toISOString(),
          sessionId: 'sess_manifest',
          conversationRootHash: 'root_hash_abc',
          epochRevision: 3,
          frozenWatermarkIndex: 18,
          workspaceMutationEpoch: 5,
          prefixHashes: ['aaa', 'bbb'],
          frozenFactCards: [card],
          foldedIndices: [2, 4],
          eligibleUnpinIndices: [6],
        }),
      ).toBe(true);
      const loaded = loadEpochManifestSync(path);
      expect(loaded?.epochRevision).toBe(3);
      expect(loaded?.prefixHashes).toEqual(['aaa', 'bbb']);
      expect(loaded?.workspaceMutationEpoch).toBe(5);
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });

  test('two-stage anti-cheat promotion, epoch reactivation cooldown, and Beta-Binomial hysteresis', () => {
    expect(detectCheatPatternsInDiff('+ it.skip("broken", () => {})').suspicious).toBe(true);
    expect(detectCheatPatternsInDiff('+ // @ts-ignore').suspicious).toBe(true);
    expect(detectCheatPatternsInDiff('- expect(foo).toBe(1)').suspicious).toBe(true);
    expect(detectCheatPatternsInDiff('+ export const EXPIRY_MARGIN_MS = 900000;').suspicious).toBe(false);

    const bridge = new ReturnMemoryBridge();
    const t0 = 1_000_000;
    bridge.recordReceipt(
      createReadReceipt({
        step: 1,
        toolCallId: 'r1',
        path: 'src_ts/ttl_cache.ts',
        content: 'export const EXPIRY_MARGIN_MS = 900000;\nexport class TtlCache {}\n',
      }),
      t0,
    );
     
    expect(
      bridge.reactivateForCue('ttl_cache error', 320, t0 + 20 * 60 * 1000, { epochId: 'ep_1' }),
    ).toContain('ttl_cache.ts');
    expect(
      bridge.reactivateForCue('ttl_cache error', 320, t0 + 20 * 60 * 1000, { epochId: 'ep_1' }),
    ).toBeUndefined();
    expect(
      bridge.reactivateForCue('ttl_cache error', 320, t0 + 20 * 60 * 1000, { epochId: 'ep_2' }),
    ).toContain('ttl_cache.ts');

     
    bridge.stageSessionRecipe({
      scopeKey: 'main::/repo',
      errorSig: 'NameError EXPIRY_MARGIN_MS',
      hint: 'Add constant',
      deltaRemaining: -1,
    });
    expect(bridge.matchRecipes('main::/repo', 'EXPIRY_MARGIN_MS')).toHaveLength(0);
    expect(
      bridge.promoteStagedRecipes({
        scopeKey: 'main::/repo',
        regressionFree: true,
      }).rejectedReason,
    ).toBe('diff_unavailable');
    expect(bridge.hasStagedRecipes('main::/repo')).toBe(true);
    expect(
      bridge.promoteStagedRecipes({
        scopeKey: 'main::/repo',
        regressionFree: true,
        diffText: '+ // @ts-ignore',
      }).rejectedReason,
    ).toBe('suppression_or_skip_added_in_diff');
    expect(
      bridge.promoteStagedRecipes({
        scopeKey: 'main::/repo',
        regressionFree: true,
        diffText: '+ EXPIRY_MARGIN_MS = 900000',
        treeHash: 'tree_abc',
      }).promoted,
    ).toHaveLength(1);
    expect(bridge.matchRecipes('main::/repo', 'EXPIRY_MARGIN_MS', 2, 'tree_abc')).toHaveLength(1);
    expect(bridge.matchRecipes('main::/repo', 'EXPIRY_MARGIN_MS', 2, 'tree_other')).toHaveLength(0);

     
    let stats: ReturnType<typeof updateAdaptiveModelStats> | undefined;
    for (let i = 0; i < 2; i += 1) {
      stats = updateAdaptiveModelStats(stats, {
        hallucinatedPass: true,
        blindWriteFailed: true,
        prefillDrifted: true,
        stalled: true,
      });
    }
    const coldPolicy = deriveAdaptivePolicy(stats, {
      proactiveEditThreshold: 4,
      proactiveLineThreshold: 250,
      maxAttemptsPerItem: 3,
    });
    expect(coldPolicy.forceHostVerify).toBe(false);
    expect(coldPolicy.disablePrefillForDrift).toBe(false);

     
    for (let i = 0; i < 12; i += 1) {
      stats = updateAdaptiveModelStats(stats, {
        hallucinatedPass: true,
        blindWriteFailed: true,
        prefillDrifted: true,
        stalled: true,
      });
    }
    const hotPolicy = deriveAdaptivePolicy(stats, {
      proactiveEditThreshold: 4,
      proactiveLineThreshold: 250,
      maxAttemptsPerItem: 3,
    });
    expect(hotPolicy.forceHostVerify).toBe(true);
    expect(hotPolicy.proactiveEditThreshold).toBe(2);
    expect(hotPolicy.proactiveLineThreshold).toBe(120);
    expect(hotPolicy.maxAttemptsPerItem).toBe(2);
    expect(hotPolicy.disablePrefillForDrift).toBe(true);

     
    expect(stats).toBeDefined();
    const downgradedStats = {
      ...stats!,
      tightenedFlags: { disablePrefillForDrift: true },
      lastSwitchStep: 1,
      sessionsSinceDowngrade: 20,
    };
    expect(
      deriveAdaptivePolicy(downgradedStats, {
        proactiveEditThreshold: 4,
        proactiveLineThreshold: 250,
        maxAttemptsPerItem: 3,
      }).disablePrefillForDrift,
    ).toBe(false);

    expect(classifyTaskShape({ redCount: 5 })).toBe('bulk_fix');
    expect(makeAdaptiveStatsKey({ provider: 'p', model: 'm', promptTemplateHash: 'abcdef123456', taskShape: 'bulk_fix' })).toBe(
      'p:m|tpl=abcdef12|shape=bulk_fix',
    );
  });

  test('4-layer refiner firewall, RefinerController circuit breaker, and n-step dataset reward', async () => {
    expect(
      shouldTriggerRefiner({ consecutiveNoProgress: 2, failedEditCountInEpoch: 0, hasExtractedLocationOrItem: true }),
    ).toBe('repeated_failure_loop');

    const firewall = {
      allowedEvidenceTokens: new Set(['dst_py/ttl_cache.py', 'cg_verify_1_2']),
      allowedTools: new Set(['Read', 'Edit', 'Bash']),
      validateTargetPath: (target: string) => !target.includes('..'),
      activeEliminated: [
        {
          target: 'dst_py/ttl_cache.py',
          tried: 'edit dst_py/ttl_cache.py',
          errorSig: 'missing EXPIRY_MARGIN_MS',
          status: 'active' as const,
        },
      ],
      hasFalsePassClaim: (text: string) =>
        detectHallucinatedPass(
          {
            seq: 1,
            messageCount: 1,
            editedFiles: ['dst_py/ttl_cache.py'],
            readFiles: [],
            blindWrites: [],
            unverifiedLines: 20,
            lastEditSeq: 1,
            lastVerifySeq: 0,
            lastVerifyExit: undefined,
            lastVerifyCmd: undefined,
            lastVerifyTail: undefined,
            lastErrorText: undefined,
            invalidToolArgErrors: 0,
            repeatedAction: undefined,
            lastAssistantIndex: 0,
            lastAssistantText: text,
            lastAssistantThinkIndex: -1,
            lastAssistantThink: undefined,
            lastAssistantReasoningKey: undefined,
            lastAssistantUsage: undefined,
            historyReasoningKey: undefined,
          },
          2,
        ) !== undefined,
    };

    const badTool = await runGatedRefiner({
      fallbackThinking: 'FALLBACK',
      firewall,
      generate: async () => ({
        evidenceRefs: ['dst_py/ttl_cache.py'],
        rootCauseHypothesis: 'needs shell',
        eliminatedApproaches: [],
        nextAction: { tool: 'NonExistentTool', target: 'dst_py/ttl_cache.py', why: 'run' },
      }),
    });
    expect(badTool.fallbackReason).toContain('disallowed_next_action_tool');

    const deadEnd = await runGatedRefiner({
      fallbackThinking: 'FALLBACK',
      firewall,
      generate: async () => ({
        evidenceRefs: ['dst_py/ttl_cache.py'],
        rootCauseHypothesis: 'retry',
        eliminatedApproaches: [],
        nextAction: { tool: 'Edit', target: 'dst_py/ttl_cache.py', why: 'ignore missing EXPIRY_MARGIN_MS' },
      }),
    });
    expect(deadEnd.fallbackReason).toContain('collides_with_eliminated_hypothesis');

    const overBudget = await runGatedRefiner({
      fallbackThinking: 'FALLBACK',
      firewall,
      generate: async () => ({
        evidenceRefs: ['dst_py/ttl_cache.py'],
        rootCauseHypothesis: 'long',
        eliminatedApproaches: [],
        nextAction: { tool: 'Edit', target: 'dst_py/ttl_cache.py', why: 'add constant' },
        rewrittenThinking: 'word '.repeat(130),
      }),
    });
    expect(overBudget.fallbackReason).toContain('rewritten_thinking_over_budget');

     
    const ctrl = new RefinerController();
    expect(ctrl.canTrigger({ step: 1, errorSig: 'e1' }).allowed).toBe(true);
    ctrl.recordAttempt({ step: 1, errorSig: 'e1', usedRefiner: false });
    expect(ctrl.canTrigger({ step: 3, errorSig: 'e2' }).reason).toBe('global_cooldown');
    expect(ctrl.canTrigger({ step: 10, errorSig: 'e1' }).reason).toBe('error_sig_already_refined');
    ctrl.recordAttempt({ step: 10, errorSig: 'e2', usedRefiner: false });
    ctrl.recordAttempt({ step: 20, errorSig: 'e3', usedRefiner: false });
    ctrl.recordAttempt({ step: 30, errorSig: 'e4', usedRefiner: true });
    expect(ctrl.getStats().circuitOpen).toBe(true);
    expect(ctrl.canTrigger({ step: 40, errorSig: 'e5' }).reason).toBe('circuit_open');

     
    const pairs = exportPreferencePairs([
      {
        ts: 't1',
        agentId: 'main',
        turnId: 1,
        step: 1,
        provider: 'p',
        model: 'm',
        mode: 'prefill_thinking',
        kind: 'intercept_continue',
        injectedThinking: 'read def first',
        remainingBefore: 3,
        consecutiveNoProgress: 2,
      },
      {
        ts: 't2',
        agentId: 'main',
        turnId: 1,
        step: 2,
        provider: 'p',
        model: 'm',
        mode: 'prefill_thinking',
        kind: 'followup_step',
        nextTools: ['Read'],
        remainingAfter: 3,
      },
      {
        ts: 't3',
        agentId: 'main',
        turnId: 1,
        step: 3,
        provider: 'p',
        model: 'm',
        mode: 'prefill_thinking',
        kind: 'intercept_continue',
        injectedThinking: 'edit now',
        remainingBefore: 1,
      },
      {
        ts: 't4',
        agentId: 'main',
        turnId: 1,
        step: 4,
        provider: 'p',
        model: 'm',
        mode: 'prefill_thinking',
        kind: 'allow_done',
        remainingAfter: 0,
      },
    ]);
    expect(pairs).toHaveLength(1);
    expect(pairs[0]?.errorCountAtStep).toBe(3);
    expect(pairs[0]?.consecutiveFails).toBe(2);
     
    expect(pairs[0]?.discountedReward).toBeCloseTo(1.89, 3);
  });

  test('collectReturnReceipts tracks lineRange, workspaceMutationEpoch, mutating bash, and spillRecallRate', () => {
    const msgs: Message[] = [
      createUserMessage('fix a.ts'),
      createAssistantMessage(
        [],
        [
          { type: 'function', id: 'e_blind', name: 'Edit', arguments: '{"path":"src/a.ts","old_text":"x","new_text":"y\\nz"}' },
          { type: 'function', id: 'r1', name: 'Read', arguments: '{"path":"src/a.ts","start_line":10,"end_line":30}' },
          { type: 'function', id: 's1', name: 'Grep', arguments: '{"pattern":"foo"}' },
        ],
      ),
      createToolMessage('e_blind', 'Error: old_text not found\nline 2', { isError: true }),
      createToolMessage('r1', 'export function foo() {}\nexport const BAR = 1;\n'),
      createToolMessage('s1', 'src/a.ts:1:export function foo() {}'),
      createAssistantMessage(
        [],
        [
          { type: 'function', id: 's2', name: 'Grep', arguments: '{"pattern":"foo"}' },
          { type: 'function', id: 'b_mut', name: 'Bash', arguments: '{"command":"sed -i s/a/b/ src/a.ts"}' },
          { type: 'function', id: 's3', name: 'Grep', arguments: '{"pattern":"foo"}' },
        ],
      ),
      createToolMessage('s2', 'src/a.ts:1:export function foo() {}'),
      createToolMessage('b_mut', 'done'),
      createToolMessage('s3', 'src/a.ts:1:export function foo() {}'),
      createAssistantMessage([], [{ type: 'function', id: 're_spill', name: 'Read', arguments: '{"path":"/tmp/spill-1.txt"}' }]),
    ];

    const full = collectReturnReceipts(msgs);
    expect(full.workspaceMutationEpoch).toBe(1);
    const r1 = full.receipts.find((r) => r.kind === 'read');
    expect(r1?.kind === 'read' ? r1.lineRange : undefined).toEqual([10, 30]);

    const searches = full.receipts.filter((r) => r.kind === 'search');
    expect(searches[1]?.duplicateOfStep).toBe(3);  
    expect(searches[2]?.duplicateOfStep).toBeUndefined();  

    const recall = computeSpillRecallRate(msgs, new Set(['/tmp/spill-1.txt', '/tmp/spill-2.txt']));
    expect(recall.recalled).toBe(1);
    expect(recall.rate).toBe(0.5);
  });

  test('refiner prompt, JSON adapter, and CompletionGuardService two-stage associativeMemory writeback', async () => {
    const prompt = buildRefinerPrompt({
      trigger: 'repeated_failure_loop',
      stateSummary: '<completion_ledger red="2" />',
      allowedEvidenceTokens: ['dst_py/ttl_cache.py'],
    });
    expect(prompt).toContain('120 tokens');
    expect(parseRefinerJson('bad')).toBeUndefined();
    const adapter = createRefinerAdapter(
      async () =>
        '```json\n{"evidenceRefs":["dst_py/ttl_cache.py"],"rootCauseHypothesis":"missing const","eliminatedApproaches":[],"nextAction":{"tool":"Edit","target":"dst_py/ttl_cache.py","why":"add const"}}\n```',
    );
    const out = await adapter({
      trigger: 'repeated_failure_loop',
      stateSummary: 'red=2',
      allowedEvidenceTokens: ['dst_py/ttl_cache.py'],
      signal: new AbortController().signal,
    });
    expect((out as { rootCauseHypothesis?: string })?.rootCauseHypothesis).toBe('missing const');

    const dir = await mkdtemp(join(tmpdir(), 'kimi-rs-assoc-'));
    try {
      const runGit = promisify(execFile);
      await writeFile(join(dir, 'note.txt'), 'v1\n');
      await runGit('git', ['init', '-b', 'main'], { cwd: dir });
      await runGit('git', ['config', 'user.email', 'rs-test@example.com'], { cwd: dir });
      await runGit('git', ['config', 'user.name', 'RS Test'], { cwd: dir });
      await runGit('git', ['add', '.'], { cwd: dir });
      await runGit('git', ['-c', 'commit.gpgsign=false', 'commit', '-m', 'init'], { cwd: dir });
      let currentRed = 1;
      const notes: { text: string; scope?: string; source?: string }[] = [];
      const svc = new CompletionGuardService(
        {
          get: () => ({
            enabled: true,
            mode: 'prefill_thinking',
            stateFile: join(dir, 'guard-state.json'),
            checks: {
              goalCheckCmd: `${process.execPath} -e "process.exit(0)"`,
              goalRedRegex: 'RED:\\s*(\\d+)',
            },
          }),
        } as never,
        {
          resolveModelContext: () => ({
            model: { provider: 'minimax-cn-coding-plan', name: 'DeepSeek-Flash' },
          }),
        } as never,
        { effectiveCwd: dir } as never,
        { agentId: 'main' } as never,
        { warn: () => {}, debug: () => {} } as never,
        undefined,
        undefined,
        {
          current: {
            writeNote: async (text: string, scope?: string, source?: string) => {
              notes.push({ text, scope, source });
              return { noteId: 'n1', atomIds: [], blockedByCode: false, scope: 'project', decision: 'added' };
            },
          },
        } as never,
      );
       
      svc.restoreLedgerSnapshot({
        items: [],
        activeItemId: undefined,
        unverifiedFiles: [],
        unverifiedLines: 0,
        remainingCount: 3,
        lastVerifyExit: undefined,
        lastGoalObjective: undefined,
        updatedAt: new Date().toISOString(),
      });
      const partialSvc = new CompletionGuardService(
        {
          get: () => ({
            enabled: true,
            mode: 'prefill_thinking',
            stateFile: join(dir, 'guard-partial.json'),
            checks: {
              goalCheckCmd: `${process.execPath} -e "console.log('RED: ${currentRed}'); process.exit(1)"`,
              goalRedRegex: 'RED:\\s*(\\d+)',
            },
          }),
        } as never,
        {
          resolveModelContext: () => ({
            model: { provider: 'minimax-cn-coding-plan', name: 'DeepSeek-Flash' },
          }),
        } as never,
        { effectiveCwd: dir } as never,
        { agentId: 'main' } as never,
        { warn: () => {}, debug: () => {} } as never,
        undefined,
        undefined,
        {
          current: {
            writeNote: async (text: string, scope?: string, source?: string) => {
              notes.push({ text, scope, source });
              return { noteId: 'n1', atomIds: [], blockedByCode: false, scope: 'project', decision: 'added' };
            },
          },
        } as never,
      );
      partialSvc.restoreLedgerSnapshot({
        items: [],
        activeItemId: undefined,
        unverifiedFiles: [],
        unverifiedLines: 0,
        remainingCount: 3,
        lastVerifyExit: undefined,
        lastGoalObjective: undefined,
        updatedAt: new Date().toISOString(),
      });
      await partialSvc.onStepStopping(
        {
          turnId: 1,
          step: 2,
          messages: [createUserMessage('port all')],
          draft: { type: 'done' },
        } as never,
        new AbortController().signal,
      );
      expect(notes).toHaveLength(0);

       
      svc.restoreLedgerSnapshot({
        items: [],
        activeItemId: undefined,
        unverifiedFiles: [],
        unverifiedLines: 0,
        remainingCount: 3,
        lastVerifyExit: undefined,
        lastGoalObjective: undefined,
        updatedAt: new Date().toISOString(),
      });
      const greenSvc = new CompletionGuardService(
        {
          get: () => ({
            enabled: true,
            mode: 'prefill_thinking',
            stateFile: join(dir, 'guard-green.json'),
            checks: {
              goalCheckCmd: `${process.execPath} -e "console.log('RED: 0'); process.exit(0)"`,
              goalRedRegex: 'RED:\\s*(\\d+)',
            },
          }),
        } as never,
        {
          resolveModelContext: () => ({
            model: { provider: 'minimax-cn-coding-plan', name: 'DeepSeek-Flash' },
          }),
        } as never,
        { effectiveCwd: dir } as never,
        { agentId: 'main' } as never,
        { warn: () => {}, debug: () => {} } as never,
        undefined,
        undefined,
        {
          current: {
            writeNote: async (text: string, scope?: string, source?: string) => {
              notes.push({ text, scope, source });
              return { noteId: 'n1', atomIds: [], blockedByCode: false, scope: 'project', decision: 'added' };
            },
          },
        } as never,
      );
      greenSvc.restoreLedgerSnapshot({
        items: [],
        activeItemId: undefined,
        unverifiedFiles: [],
        unverifiedLines: 0,
        remainingCount: 3,
        lastVerifyExit: undefined,
        lastGoalObjective: undefined,
        updatedAt: new Date().toISOString(),
      });
      await writeFile(join(dir, 'note.txt'), 'v2\n');
      await greenSvc.onStepStopping(
        {
          turnId: 1,
          step: 3,
          messages: [createUserMessage('port all')],
          draft: { type: 'done' },
        } as never,
        new AbortController().signal,
      );
      expect(notes).toHaveLength(1);
      expect(notes[0]?.scope).toBe('project');
      expect(notes[0]?.source).toBe('external');
      expect(notes[0]?.text).toContain('[verified_recipe]');
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });
});

describe('adaptive observed cache hit ratio', () => {
  test('smooths observed cache hit ratio and adapts read multiplier and min epoch gain dynamically', () => {
    const longcat = resolveProviderWireCapabilities('LongCat', 'LongCat-2.6-Flash-Preview');
    const tracker = new AdaptiveCacheHitTracker();

    const noSamples = effectiveCacheCostParams(longcat, tracker);
    expect(noSamples.usingObserved).toBe(false);
    expect(noSamples.cacheReadMultiplier).toBe(0.9);
    expect(noSamples.minEpochGainTokens).toBe(ADAPTIVE_CACHE_MIN_EPOCH_GAIN_TOKENS);

    tracker.observeUsage({ inputOther: 1000, inputCacheRead: 0, inputCacheCreation: 0 });
    expect(effectiveCacheCostParams(longcat, tracker).usingObserved).toBe(false);

    tracker.observeUsage({ inputOther: 980, inputCacheRead: 20, inputCacheCreation: 0 });
    const stillLow = effectiveCacheCostParams(longcat, tracker);
    expect(stillLow.usingObserved).toBe(true);
    expect(stillLow.cacheReadMultiplier).toBe(0.9);
    expect(stillLow.minEpochGainTokens).toBe(ADAPTIVE_CACHE_MIN_EPOCH_GAIN_TOKENS);

    for (let i = 0; i < 8; i += 1) {
      tracker.observeUsage({ inputOther: 100, inputCacheRead: 900, inputCacheCreation: 0 });
    }
    const recovered = effectiveCacheCostParams(longcat, tracker);
    expect(recovered.observedHitRatio).toBeGreaterThan(0.35);
    expect(recovered.cacheReadMultiplier).toBe(0.1);
    expect(recovered.minEpochGainTokens).toBeUndefined();

    for (let i = 0; i < 12; i += 1) {
      tracker.observeUsage({ inputOther: 1000, inputCacheRead: 0, inputCacheCreation: 0 });
    }
    const degraded = effectiveCacheCostParams(longcat, tracker);
    expect(degraded.cacheReadMultiplier).toBe(0.9);
    expect(degraded.minEpochGainTokens).toBe(ADAPTIVE_CACHE_MIN_EPOCH_GAIN_TOKENS);
  });

  test('interpolates between low and high hit thresholds for non-longcat providers', () => {
    const anthropic = resolveProviderWireCapabilities('anthropic', 'claude-sonnet-4.6');
    const tracker = new AdaptiveCacheHitTracker();
    tracker.observeUsage({ inputOther: 800, inputCacheRead: 200, inputCacheCreation: 0 });
    tracker.observeUsage({ inputOther: 800, inputCacheRead: 200, inputCacheCreation: 0 });
    const mid = effectiveCacheCostParams(anthropic, tracker);
    expect(mid.observedHitRatio).toBeCloseTo(0.2, 2);
    expect(mid.cacheReadMultiplier).toBeGreaterThan(0.1);
    expect(mid.cacheReadMultiplier).toBeLessThan(0.9);
    expect(mid.minEpochGainTokens).toBeGreaterThan(0);
  });
});

describe('refiner firewall hardening', () => {
  test('rejects short substring evidence bypasses, false-pass hypotheses, and over-budget synthesized thinking', async () => {
    const firewall = {
      allowedEvidenceTokens: new Set(['packages/agent-core-v2/src/features/completionGuard/rewriter.ts']),
      allowedTools: new Set(['Read', 'Edit']),
      hasFalsePassClaim: (text: string) => /all tests pass/i.test(text),
      maxThinkingTokens: 40,
    };

    const shortBypass = await runGatedRefiner({
      fallbackThinking: 'FALLBACK',
      firewall,
      generate: async () => ({
        evidenceRefs: ['ts'],
        rootCauseHypothesis: 'missing import',
        eliminatedApproaches: [],
        nextAction: { tool: 'Read', target: 'rewriter.ts', why: 'inspect' },
      }),
    });
    expect(shortBypass.usedRefiner).toBe(false);
    expect(shortBypass.fallbackReason).toContain('ungrounded_evidence_ref');

    const falsePassHypothesis = await runGatedRefiner({
      fallbackThinking: 'FALLBACK',
      firewall,
      generate: async () => ({
        evidenceRefs: ['rewriter.ts:42'],
        rootCauseHypothesis: 'All tests pass already',
        eliminatedApproaches: [],
        nextAction: { tool: 'Read', target: 'rewriter.ts', why: 'verify' },
      }),
    });
    expect(falsePassHypothesis.usedRefiner).toBe(false);
    expect(falsePassHypothesis.fallbackReason).toContain('hallucinated_pass_in_refiner_output');

    const overBudgetSynthesized = await runGatedRefiner({
      fallbackThinking: 'FALLBACK',
      firewall,
      generate: async () => ({
        evidenceRefs: ['rewriter.ts:42'],
        rootCauseHypothesis: 'token '.repeat(35).trim(),
        eliminatedApproaches: [],
        nextAction: { tool: 'Read', target: 'rewriter.ts', why: 'inspect carefully' },
      }),
    });
    expect(overBudgetSynthesized.usedRefiner).toBe(false);
    expect(overBudgetSynthesized.fallbackReason).toContain('synthesized_thinking_over_budget');

    const zhPrompt = buildRefinerPrompt({
      trigger: 'repeated_failure_loop',
      stateSummary: 'summary',
      allowedEvidenceTokens: ['rewriter.ts'],
      language: 'zh',
    });
    expect(zhPrompt).toContain('concise Chinese');
  });

  test('redacts secrets beyond 4096 chars on a single line and in middle of >256KB text', () => {
    const tailSecret = 'sk-tail-1234567890abcdefghijklmnop';
    const longSingleLine = `${'a'.repeat(5000)} token=${tailSecret} end`;
    const singleLineRes = redactSecretsAndBlobs(longSingleLine);
    expect(singleLineRes.containsRedactions).toBe(true);
    expect(singleLineRes.text).not.toContain(tailSecret);
    expect(singleLineRes.text).toContain('<REDACTED:SECRET:');

    const midSecret = 'ghp_1234567890abcdefghijklmnopqrstuvwxyz';
    const fillerLine = `${'x'.repeat(200)}\n`;
    const hugeText = `${fillerLine.repeat(1400)}KEY=${midSecret}\n${fillerLine.repeat(250)}`;
    const hugeRes = redactSecretsAndBlobs(hugeText);
    expect(hugeRes.containsRedactions).toBe(true);
    expect(hugeRes.text).not.toContain(midSecret);
    expect(hugeRes.text).toContain('<REDACTED:SECRET:');
  });

  test('classifies Chinese task shapes and allows net-neutral refactored assertions in diff', () => {
    expect(classifyTaskShape({ promptText: '帮我重构这个状态机模块' })).toBe('refactor');
    expect(classifyTaskShape({ promptText: '这里一直报错，请帮我修一下' })).toBe('single_bug');
    expect(classifyTaskShape({ promptText: '先帮我看看并分析一下这里的调用链' })).toBe('exploration');

    const refactoredDiff = [
      '@@ -10,2 +10,2 @@',
      '-  expect(foo()).toBe(1);',
      '+  expect(foo()).toEqual(1);',
    ].join('\n');
    expect(detectCheatPatternsInDiff(refactoredDiff).suspicious).toBe(false);

    const netDeletedDiff = [
      '@@ -10,3 +10,1 @@',
      '-  expect(foo()).toBe(1);',
      '-  expect(bar()).toBe(2);',
      '+  expect(foo()).toEqual(1);',
    ].join('\n');
    expect(detectCheatPatternsInDiff(netDeletedDiff)).toEqual({
      suspicious: true,
      reason: 'assertion_deleted_in_diff',
    });
  });

  test('resolves proxied OpenAI reasoning models, Gemini price cliff, Windows temp paths, and bun/vitest/cargo failures', () => {
    expect(resolveProviderWireCapabilities('openrouter', 'openai/o3-mini').providerFamily).toBe('openai_reasoning');
    expect(resolveProviderWireCapabilities('azure', 'gpt-5').providerFamily).toBe('openai_reasoning');
    expect(resolveProviderWireCapabilities('google', 'gemini-2.5-pro').contextPriceCliffTokens).toBe(200_000);

    const winErr = normalizeErrorText('Error at C:\\Users\\alice\\AppData\\Local\\Temp\\run-1\\a.ts:12:3');
    expect(winErr).toContain('<tmp>');
    expect(winErr).not.toContain('AppData');

    const failed = extractFailedVerifyItems(
      [
        '✗ Suite > fails cleanly [1.4ms]',
        'FAIL src/foo.test.ts > bar',
        'test cache::eviction ... FAILED',
      ].join('\n'),
    );
    expect(failed.map((f) => f.id)).toEqual([
      'Suite > fails cleanly',
      'src/foo.test.ts',
      'cache::eviction',
    ]);
  });

  test('triggers refiner on regression_introduced and forwards modelAlias through createRefinerAdapter', async () => {
    expect(
      shouldTriggerRefiner({
        consecutiveNoProgress: 0,
        failedEditCountInEpoch: 0,
        hasExtractedLocationOrItem: true,
        regressedCount: 1,
      }),
    ).toBe('regression_introduced');

    const regPrompt = buildRefinerPrompt({
      trigger: 'regression_introduced',
      stateSummary: 'VerifyDelta: regressed=[test_b]',
      allowedEvidenceTokens: ['src/b.ts'],
    });
    expect(regPrompt).toContain('introduced a regression');

    let seenAlias: string | undefined;
    const adapter = createRefinerAdapter(async (_prompt, _signal, modelAlias) => {
      seenAlias = modelAlias;
      return JSON.stringify({
        evidenceRefs: ['src/b.ts'],
        rootCauseHypothesis: 'regression from recent edit',
        eliminatedApproaches: [],
        nextAction: { tool: 'Read', target: 'src/b.ts', why: 'inspect regression' },
      });
    });
    await adapter({
      trigger: 'regression_introduced',
      stateSummary: 'VerifyDelta: regressed=[test_b]',
      allowedEvidenceTokens: ['src/b.ts'],
      modelAlias: 'strong-refiner',
      signal: new AbortController().signal,
    });
    expect(seenAlias).toBe('strong-refiner');
  });
});
