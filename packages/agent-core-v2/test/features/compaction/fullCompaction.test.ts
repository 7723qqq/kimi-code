import { legacyTool } from '#test/tools/fixtures/execute-tool';
import { afterEach, describe, expect, it, jest, spyOn } from 'bun:test';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';

import { join } from 'pathe';

import {
  buildCompactionContinuationText,
  COMPACTION_SUMMARY_PREFIX,
} from '#/agent/contextMemory/compactionHandoff';
import type { SystemTriggerOrigin, TaskOrigin } from '#/agent/contextMemory/types';
import { ILogService } from '#/_base/log/log';
import { IAssociativeMemoryService } from '#/features/associativeMemory/service';
import { renderCompactionInstruction } from '#/features/compaction/compactionInstruction';
import {
  COMPACTION_SNIP_CONTEXT_TRIGGER_RATIO,
  shouldSnipCompactionHistory,
} from '#/features/compaction/compactionGeneration';
import { SNIPPED_TOOL_RESULT_MARKER } from '#/features/compaction/compactionUtils';
import {
  DEFAULT_COMPACTION_CONFIG,
  DefaultCompactionStrategy,
} from '#/features/compaction/strategy';
import {
  COMPACTION_COMPLETION_BUDGET_MARGIN_RATIO,
  compactionRequestUsedTokens,
} from '#/features/compaction/compactionBudget';
import { openAIProtocol } from '@moonshot-ai/core/llm/builtin/protocol/openai/index';
import {
  batch,
  call,
  finishWith,
  held,
  httpError,
  say,
  think,
  withUsage,
  type ModelRequest,
} from '@moonshot-ai/testkit/model';
import type { LlmRequest } from '@moonshot-ai/core/llm/request';
import type { TokenUsage as CoreTokenUsage } from '@moonshot-ai/core/llm/usage';
import {
  fullCompactionActiveTurnIdKey,
  fullCompactionCompactionCountInTurnKey,
  fullCompactionConsecutiveOverflowCompactionsKey,
  fullCompactionLastCompactedTokenCountKey,
} from '#/features/compaction/fullCompactionService';
import { CoreLoopEvent } from '#/agent/loop/coreLoopEvent';
import { IAgentLoopService } from '#/agent/loop/loop';
import { ISessionActivityView } from '#/session/sessionActivity/sessionActivity';
import { IEventBus } from '#/app/event/eventBus';
import { IAgentStateService } from '#/agent/state/agentState';
import { IAgentToolSelectService } from '#/features/toolSelect/toolSelect';
import { IAgentToolSelectAnnouncementsService } from '#/features/toolSelect/toolSelectAnnouncements';
import { MASTER_ENV } from '#/app/flag/experimentalConfig';
import type { IExternalHooksRunnerService } from '#/features/externalHooks/app/externalHooksRunner';
import { IAgentGoalService } from '#/features/goal/goalService';
import { PERSISTENT_INJECTION_VARIANT } from '#/features/persistent/persistent';
import { IAgentTodoService } from '#/features/todo/todoService';
import {
  IAgentFullCompactionService,
  IModelOAuthTokens,
  IAgentProfileService,
  ITelemetryService,
  IAgentToolRegistryService,
  DYNAMIC_TOOL_SCHEMA_VARIANT,
  normalizeAgentProfile,
  type ExecutableTool,
  type ResolvedAgentProfile,
} from '#/index';
import type { ToolExecution } from '#test/harness/legacyTypes';
import { UNKNOWN_CAPABILITY } from '#/llm-adapter/contract/capability';
import {
  APIConnectionError,
  APIContextOverflowError,
  APIRequestTooLargeError,
  APIStatusError,
} from '#/llm-adapter/contract/errors';
import { type Message } from '#/llm-adapter/contract/message';
import { fromLlmMessage } from '#/llm-adapter/contract/message';
import { estimateTokensForMessages } from '#/llm-adapter/contract/tokens';
import { HostFileSystem } from '#/os/backends/node-local/hostFsService';
import { InMemoryStorageService } from '#/persistence/backends/memory/inMemoryStorageService';
import { IFileSystemStorageService } from '#/persistence/interface/storage';
import { ISessionTokenCountingService } from '#/features/tokenCounting/session/sessionTokenCounting';
import { IWireService } from '#/wire/wire';
import type { FinishReason } from '@moonshot-ai/core/llm/response';
import { type StreamedMessagePart, type ToolCall } from '#/llm-adapter/contract/message';
import type { TokenUsage } from '#human/llm/usage';
import { setEnv, restoreEnvs } from '#test/helpers/stubs';
import {
  advanceTimersByTimeAsync,
  advanceUntilNoTimersRemain,
  waitForAssertion,
  waitUntil,
} from '#test/helpers/waitFor';

import { recordingTelemetry, type TelemetryRecord } from '../../app/telemetry/stubs';
import { makeHookRunner } from '../../features/externalHooks/runner-stub';
import type { TestAgentContext, TestAgentOptions, TestAgentServiceOverride } from '../../harness';
import {
  agentService,
  appService,
  appServices,
  createCommandRunner,
  execEnvServices,
  findGenerateCallPrefixBreak,
  hostEnvironmentServices,
  renderSnapshot,
  requesterFromGenerateFn,
  sessionServices,
  openTestAgent,
  useTestkitModel,
  type LegacyGenerateResult,
} from '../../harness';

type GenerateFn = NonNullable<TestAgentOptions['generate']>;

const CATALOGUED_PROVIDER = {
  type: 'kimi',
  apiKey: 'test-key',
  baseUrl: 'https://api.example/v1',
  model: 'kimi-code',
} as const;
const CATALOGUED_MODEL_CAPABILITIES = {
  image_in: true,
  video_in: true,
  audio_in: false,
  thinking: true,
  tool_use: true,
  max_context_tokens: 256_000,
} as const;
const SNAPSHOT_VISIBLE_TOOLS = [
  'Agent',
  'AgentSwarm',
  'CronCreate',
  'CronDelete',
  'CronList',
  'ExitPlanMode',
] as const;
const LARGE_MCP_TOOL = 'mcp__srv__large';
const EXACT_COMPACTION_PROFILE: ResolvedAgentProfile = normalizeAgentProfile({
  name: 'exact-compaction-refresh',
  systemPrompt: (context) =>
    [
      `cwd:${context.cwd ?? ''}`,
      `os:${context.osKind ?? ''}`,
      `shell:${context.shellName ?? ''}:${context.shellPath ?? ''}`,
      `agents:${context.agentsMd ?? ''}`,
      `ls:${context.cwdListing ?? ''}`,
      `extra:${context.additionalDirsInfo ?? ''}`,
    ].join('\n'),
  tools: ['Read', 'Write', 'Skill'],
});

describe('compaction request budget', () => {
  const usage: CoreTokenUsage = { inputOther: 800, inputCacheRead: 100, inputCacheCreation: 0, output: 100 };
  const input = (overrides: Partial<Parameters<typeof compactionRequestUsedTokens>[0]> = {}) => ({
    anchorUsage: usage as CoreTokenUsage | undefined,
    extendedToolResultTokens: 0,
    instructionTokens: 14,
    estimatedRequestTokens: 21_000,
    maxTokens: 10_000,
    droppedCount: 0,
    ...overrides,
  });

  it('uses the anchor grand total plus extended tool results, instruction, and two percent margin without accumulating it', () => {
    const args = input({ extendedToolResultTokens: 30 });
    expect(compactionRequestUsedTokens(args)).toBe(1_244);
    expect(compactionRequestUsedTokens(args)).toBe(1_244);
    expect(args.estimatedRequestTokens).toBe(21_000);
  });

  it('uses numeric grand totals when cache read details are unreported', () => {
    expect(compactionRequestUsedTokens(input({
      anchorUsage: { inputOther: 800, inputCacheCreation: 0, output: 100 },
    }))).toBe(1_114);
  });

  it('uses the shrunk prefix estimate after overflow shrink instead of the pre-shrink anchor', () => {
    expect(compactionRequestUsedTokens(input({ droppedCount: 2, estimatedRequestTokens: 4_000 }))).toBe(4_200);
  });

  it.each([
    ['missing', undefined],
    ['empty', { inputOther: 0, inputCacheRead: 0, inputCacheCreation: 0, output: 0 }],
    ['non-finite', { ...usage, output: Infinity }],
    ['invalid', { ...usage, inputOther: Number.NaN }],
  ] as const)('falls back to the estimated request size with %s anchor usage', (_label, anchorUsage) => {
    expect(compactionRequestUsedTokens(input({ anchorUsage }))).toBe(21_200);
  });

  it('keeps exhausted windows anchored to measured usage', () => {
    expect(compactionRequestUsedTokens(input({
      anchorUsage: { ...usage, inputOther: 10_000 },
    }))).toBe(10_414);
  });

  it('returns undefined when the configured window or fallback estimate is unavailable', () => {
    for (const maxTokens of [0, Number.NaN, Infinity, -1]) {
      expect(compactionRequestUsedTokens(input({ maxTokens }))).toBeUndefined();
    }
    for (const estimatedRequestTokens of [Number.NaN, Infinity]) {
      expect(compactionRequestUsedTokens(input({ anchorUsage: undefined, estimatedRequestTokens }))).toBeUndefined();
    }
  });
});

describe('FullCompaction', () => {
  it('reserves response context by default before the ratio threshold is reached', () => {
    const strategy = new DefaultCompactionStrategy(() => 256_000);

    expect(strategy.shouldCompact(210_000)).toBe(true);
    expect(strategy.shouldBlock(210_000)).toBe(true);
  });

  it('ignores reserved context when the reserve is not smaller than the model window', () => {
    const strategy = new DefaultCompactionStrategy(() => 32_000, {
      triggerRatio: 0.85,
      blockRatio: 0.85,
      reservedContextSize: 50_000,
      maxCompactionPerTurn: 3,
      maxOverflowCompactionAttempts: 3,
    });

    expect(strategy.shouldCompact(1)).toBe(false);
    expect(strategy.shouldBlock(1)).toBe(false);
    expect(strategy.shouldCompact(28_000)).toBe(true);
    expect(strategy.shouldBlock(28_000)).toBe(true);
  });

  it('runs manual compaction and applies the compacted context', async () => {
    const records: TelemetryRecord[] = [];
    const ctx = await openTestAgent({ telemetry: recordingTelemetry(records) });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
      tools: SNAPSHOT_VISIBLE_TOOLS,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'old user two', 'old assistant two', 40);
    ctx.appendExchange(3, 'recent user three', 'recent assistant three', 120);
    expect(ctx.get(IAgentLoopService).snapshot().state).toBe('idle');
    const compacted = new Promise<void>((resolve) => {
      ctx.emitter.once('full_compaction.complete', () => {
        resolve();
      });
    });
    const completed = ctx.once('compaction.completed');

    ctx.mockNextResponse({ type: 'text', text: 'Compacted summary.' });
    await ctx.rpc.beginCompaction({ instruction: 'Keep the important test facts.' });
    await compacted;
    await completed;

    const events = ctx.newEvents();
    expect(countEvents(events, 'context.append_message')).toBeGreaterThanOrEqual(6);
    expect(countEvents(events, 'context.apply_compaction')).toBeGreaterThanOrEqual(1);
    expect(events).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ type: '[wire]', event: 'full_compaction.begin' }),
        expect.objectContaining({ type: '[rpc]', event: 'compaction.started' }),
        expect.objectContaining({ type: '[wire]', event: 'full_compaction.complete' }),
        expect.objectContaining({ type: '[rpc]', event: 'compaction.completed' }),
      ]),
    );
    type WireCompleteEvent = {
      type: '[wire]';
      event: 'full_compaction.complete';
      args: Record<string, unknown>;
    };
    const completeEvent = events.find((event): event is WireCompleteEvent => {
      if (event === null || typeof event !== 'object') return false;
      const candidate = event as { type?: unknown; event?: unknown };
      return candidate.type === '[wire]' && candidate.event === 'full_compaction.complete';
    });
    expect(completeEvent?.args).toEqual({ agentId: 'main', time: '<time>' });
    const compactionInput = ctx.lastLlmInput();
    expect(JSON.stringify(compactionInput)).toContain('The user requested context compaction.');
    expect(JSON.stringify(compactionInput)).not.toContain('You are about to run out of context.');
    expect(renderSnapshot(compactionInput)).toMatchInlineSnapshot(`
      "system: <system-prompt>
      tools: Agent, AgentSwarm, CronCreate, CronDelete, CronList, ExitPlanMode
      messages:
        user: text "old user one"
        assistant: text "old assistant one"
        user: text "old user two"
        assistant: text "old assistant two"
        user: text "recent user three"
        assistant: text "recent assistant three"
        user: text <compaction-instruction>"
    `);
    expect(ctx.compactHistory()).toEqual([
      { role: 'user', text: 'old user one' },
      { role: 'user', text: 'old user two' },
      { role: 'user', text: 'recent user three' },
      {
        role: 'user',
        text: expect.stringContaining('Compacted summary.'),
      },
      { role: 'user', text: buildCompactionContinuationText() },
    ]);
    expect(ctx.context.get().at(-2)?.content[0]).toMatchObject({
      type: 'text',
      text: expect.stringContaining('The conversation so far has been compacted'),
    });
    expect(ctx.context.get().at(-1)).toMatchObject({
      role: 'user',
      origin: { kind: 'injection', variant: 'compaction_continuation' },
    });
    expect(records).toContainEqual({
      event: 'compaction_finished',
      properties: expect.objectContaining({
        agent_id: 'main',
        source: 'manual',
        tokens_before: expect.any(Number),
        tokens_after: expect.any(Number),
        duration_ms: expect.any(Number),
        compacted_count: 6,
        retry_count: 0,
        thinking_effort: 'off',
        input_tokens: expect.any(Number),
        output_tokens: 8,
        input_cache_read: 0,
        input_cache_creation: 0,
      }),
    });
    await ctx.expectResumeMatches();
  });

  it('finishes compaction and logs a failed optional memory write without console output', async () => {
    const ctx = await openTestAgent();
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user', 'old assistant', 20);
    ctx.appendExchange(2, 'recent user', 'recent assistant', 40);
    const error = Object.assign(new Error('memory database is held by another process'), {
      code: 'ELOCKED',
    });
    const write = spyOn(ctx.get(IAssociativeMemoryService), 'writeNote').mockRejectedValue(error);
    const warning = spyOn(ctx.get(ILogService), 'warn');
    const output = spyOn(console, 'error').mockImplementation(() => {});
    try {
      const completed = ctx.once('compaction.completed');
      ctx.mockNextResponse({ type: 'text', text: 'Summary retained despite memory contention.' });
      await ctx.rpc.beginCompaction({});
      await completed;
      expect(ctx.compactHistory()).toContainEqual({
        role: 'user',
        text: expect.stringContaining('Summary retained despite memory contention.'),
      });
      expect(write).toHaveBeenCalledWith(
        'Summary retained despite memory contention.',
        'project',
        'external',
      );
      expect(warning).toHaveBeenCalledWith('compaction.associativeMemory.writeFailed', { error });
      expect(output).not.toHaveBeenCalled();
      expect(ctx.get(IAgentFullCompactionService).compacting).toBeNull();
      await ctx.expectResumeMatches();
    } finally {
      write.mockRestore();
      warning.mockRestore();
      output.mockRestore();
    }
  });

  it('finishes compaction without a recovery pointer when the wire flush fails', async () => {
    const ctx = await openTestAgent();
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user', 'old assistant', 20);
    ctx.appendExchange(2, 'recent user', 'recent assistant', 40);
    const error = Object.assign(new Error('journal flush failed'), { code: 'EIO' });
    const flush = spyOn(ctx.get(IWireService), 'flush').mockRejectedValueOnce(error);
    const warning = spyOn(ctx.get(ILogService), 'warn');
    const output = spyOn(console, 'error').mockImplementation(() => {});
    try {
      const completed = ctx.once('compaction.completed');
      ctx.mockNextResponse({ type: 'text', text: 'Summary retained despite journal failure.' });
      await ctx.rpc.beginCompaction({});
      await completed;
      expect(ctx.compactHistory()).toContainEqual({
        role: 'user',
        text: expect.stringContaining('Summary retained despite journal failure.'),
      });
      expect(ctx.context.get().some((message) =>
        message.content.some((part) => part.type === 'text' && part.text.includes('Context Recovery')),
      )).toBe(false);
      expect(warning).toHaveBeenCalledWith('compaction.wire.flushFailed', { error });
      expect(output).not.toHaveBeenCalled();
    } finally {
      flush.mockRestore();
      warning.mockRestore();
      output.mockRestore();
    }
  });

  it('preserves full tool results before overflow and snips large tool results on overflow retry', async () => {
    const histories: Message[][] = [];
    const generate: GenerateFn = requesterFromGenerateFn(
      async (_provider, _system, _tools, history) => {
        histories.push(history);
        if (histories.length === 1) {
          throw new APIContextOverflowError(400, 'Context length exceeded', 'req-snip-overflow');
        }
        return textResult('Snipped compaction summary.');
      },
    );
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: { ...CATALOGUED_MODEL_CAPABILITIES, max_context_tokens: 2_000 },
    });
    const bigOutput = Array.from({ length: 200 }, (_, i) => `tool output line ${String(i)}`).join(
      '\n',
    );
    const bigToolMessage: Message = {
      role: 'tool',
      content: [{ type: 'text', text: bigOutput }],
      toolCalls: [],
      toolCallId: 'call_big',
    };
    const filler = 'earlier context '.repeat(200);
    ctx.context.append(
      { role: 'user', content: [{ type: 'text', text: `turn 1 ${filler}` }], toolCalls: [], origin: { kind: 'user' } },
      { role: 'assistant', content: [{ type: 'text', text: `reply 1 ${filler}` }], toolCalls: [] },
      { role: 'user', content: [{ type: 'text', text: `turn 2 ${filler}` }], toolCalls: [], origin: { kind: 'user' } },
      { role: 'assistant', content: [{ type: 'text', text: `reply 2 ${filler}` }], toolCalls: [] },
      {
        role: 'user',
        content: [{ type: 'text', text: 'run the big tool' }],
        toolCalls: [],
        origin: { kind: 'user' },
      },
      {
        role: 'assistant',
        content: [{ type: 'text', text: 'Calling the big tool.' }],
        toolCalls: [{ type: 'function', id: 'call_big', name: 'Lookup', arguments: '{}' }],
      },
      bigToolMessage,
    );

    const completed = ctx.once('compaction.completed');
    await ctx.rpc.beginCompaction({});
    await completed;

    expect(histories).toHaveLength(2);
    const firstToolMessage = histories[0]!.find((message) => message.role === 'tool');
    expect((firstToolMessage!.content[0] as { type: 'text'; text: string }).text).toBe(bigOutput);

    const sentToolMessage = histories[1]!.find((message) => message.role === 'tool');
    const sentText = (sentToolMessage!.content[0] as { type: 'text'; text: string }).text;
    expect(sentText.startsWith(SNIPPED_TOOL_RESULT_MARKER)).toBe(true);
    expect(sentText).toContain('tool output line 0');
    expect(sentText).toContain('tool output line 199');
    expect(sentText).toContain('120 lines omitted');
    expect(sentText.length).toBeLessThan(bigOutput.length);

    const storedText = (bigToolMessage.content[0] as { type: 'text'; text: string }).text;
    expect(storedText).toBe(bigOutput);
    await ctx.expectResumeMatches();
  });

  it('preserves full tool results when the compaction request fits comfortably inside the window', async () => {
    const histories: Message[][] = [];
    const generate: GenerateFn = requesterFromGenerateFn(
      (_provider, _system, _tools, history) => {
        histories.push(history);
        return Promise.resolve(textResult('Unsnipped compaction summary.'));
      },
    );
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    const bigOutput = Array.from({ length: 200 }, (_, i) => `tool output line ${String(i)}`).join(
      '\n',
    );
    ctx.context.append(
      {
        role: 'user',
        content: [{ type: 'text', text: 'run the big tool' }],
        toolCalls: [],
        origin: { kind: 'user' },
      },
      {
        role: 'assistant',
        content: [{ type: 'text', text: 'Calling the big tool.' }],
        toolCalls: [{ type: 'function', id: 'call_big', name: 'Lookup', arguments: '{}' }],
      },
      {
        role: 'tool',
        content: [{ type: 'text', text: bigOutput }],
        toolCalls: [],
        toolCallId: 'call_big',
      },
    );

    const completed = ctx.once('compaction.completed');
    await ctx.rpc.beginCompaction({});
    await completed;

    expect(histories).toHaveLength(1);
    const sentToolMessage = histories[0]!.find((message) => message.role === 'tool');
    const sentText = (sentToolMessage!.content[0] as { type: 'text'; text: string }).text;
    expect(sentText).toBe(bigOutput);
    await ctx.expectResumeMatches();
  });

  it('probes the compaction request against the last completed turn', async () => {
    const records: TelemetryRecord[] = [];
    const ctx = await openTestAgent({ telemetry: recordingTelemetry(records) });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
      tools: SNAPSHOT_VISIBLE_TOOLS,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 40);

    ctx.mockNextResponse({ type: 'text', text: 'Turn reply.' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Answer the turn' }] });
    await ctx.untilTurnEnd();

    const completed = ctx.once('compaction.completed');
    ctx.mockNextResponse({ type: 'text', text: 'Compacted summary.' });
    await ctx.rpc.beginCompaction({ instruction: 'Keep the important test facts.' });
    await completed;

    const probes = records.filter((record) => record.event === 'prompt_cache_probe');
    expect(probes).toHaveLength(1);
    expect(probes[0]?.properties).toMatchObject({
      source: 'compaction',
      input_cache_read: 0,
      input_cache_creation: 0,
      model_match: true,
      tools_match: true,
      system_prompt_match: true,
      history_prefix_match: true,
      parent_input_tokens: expect.any(Number),
    });
  });

  it('holds the loop quiescence lease for the full manual compaction', async () => {
    const ctx = await openTestAgent();
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
    let release!: () => void;
    const canCompact = new Promise<void>((resolve) => {
      release = resolve;
    });
    let started!: () => void;
    const compactionStarted = new Promise<void>((resolve) => {
      started = resolve;
    });
    const hook = ctx
      .get(IAgentFullCompactionService)
      .hooks.onWillCompact.register('test-quiescence', async (_task, next) => {
        started();
        await canCompact;
        await next();
      });
    ctx.mockNextResponse({ type: 'text', text: 'Compacted summary.' });

    expect(ctx.get(IAgentFullCompactionService).begin({ source: 'manual' })).toBe(true);
    await compactionStarted;
    expect(ctx.get(IAgentLoopService).loop.tryAcquireHold('quiescence')).toBeUndefined();

    release();
    await ctx.get(IAgentFullCompactionService).compacting?.promise;
    const lease = ctx.get(IAgentLoopService).loop.tryAcquireHold('quiescence');
    expect(lease).toBeDefined();
    lease?.dispose();
    hook.dispose();
  });

  it('keeps the active profile system prompt frozen after compaction without resetting active tools', async () => {
    const homeDir = mkdtempSync(join(tmpdir(), 'kimi-compact-refresh-home-'));
    const workDir = mkdtempSync(join(tmpdir(), 'kimi-compact-refresh-work-'));
    try {
      writeFileSync(join(workDir, 'AGENTS.md'), 'old project instructions', 'utf-8');
      const ctx = await openTestAgent(
        execEnvServices({ hostFs: new HostFileSystem() }),
        hostEnvironmentServices(homeDir),
        { autoConfigure: false, cwd: workDir },
      );
      ctx.configureRuntimeModel(CATALOGUED_PROVIDER, CATALOGUED_MODEL_CAPABILITIES);
      const profile = ctx.get(IAgentProfileService);
      await profile.applyProfile(EXACT_COMPACTION_PROFILE);
      profile.update({ activeToolNames: ['Read'] });

      const before = profile.data().systemPrompt;
      expect(before).toBe(exactCompactionPrompt(workDir, 'old project instructions'));

      writeFileSync(join(workDir, 'AGENTS.md'), 'new project instructions', 'utf-8');
      ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
      ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
      const completed = ctx.once('compaction.completed');

      ctx.mockNextResponse({ type: 'text', text: 'Compacted summary.' });
      await ctx.rpc.beginCompaction({});
      await completed;

      expect(profile.data().systemPrompt).toBe(before);
      expect(profile.getActiveToolNames()).toEqual(['Read']);
    } finally {
      rmSync(homeDir, { recursive: true, force: true });
      rmSync(workDir, { recursive: true, force: true });
    }
  });

  it('rejects a manual compaction while a turn is active', async () => {
    const ctx = await openTestAgent(
      execEnvServices({ processRunner: createCommandRunner('should-not-run') }),
    );
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
      tools: ['Bash'],
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.mockNextResponse({ type: 'text', text: 'I will wait for approval.' }, bashCall());

    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Start the active turn' }] });
    const approval = await ctx.takeApprovalRequest();
    expect(ctx.get(IAgentLoopService).snapshot().activeTurnId).toBeDefined();

    await expect(ctx.rpc.beginCompaction({})).rejects.toMatchObject({
      code: 'compaction.unable',
      message: 'Cannot compact while a turn is active. Wait for it to finish, then retry.',
    });
    const events = ctx.newEvents();
    expect(eventIndex(events, 'full_compaction.begin')).toBe(-1);
    expect(eventIndex(events, 'compaction.started')).toBe(-1);
    expect(ctx.get(IAgentFullCompactionService).compacting).toBeNull();
    expect(ctx.llmCalls).toHaveLength(1);

    ctx.mockNextResponse({ type: 'text', text: 'Turn done.' });
    approval.respond({ decision: 'rejected', selectedLabel: 'reject' });
    await ctx.untilTurnEnd();
    expect(ctx.get(IAgentLoopService).snapshot().activeTurnId).toBeUndefined();
  });

  it('projects the compacted prefix before sending the summary request', async () => {
    const ctx = await openTestAgent();
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
      tools: SNAPSHOT_VISIBLE_TOOLS,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    await ctx.dispatch({
      type: 'context.append_message',
      message: { role: 'assistant', content: [], toolCalls: [] },
    });
    ctx.appendExchange(3, 'old user two', 'old assistant two', 40);
    const compacted = new Promise<void>((resolve) => {
      ctx.emitter.once('full_compaction.complete', () => {
        resolve();
      });
    });

    ctx.mockNextResponse({ type: 'text', text: 'Compacted summary.' });
    await ctx.rpc.beginCompaction({ instruction: 'Keep the important test facts.' });
    await compacted;

    const [compactionCall] = ctx.llmCalls;
    expect(compactionCall?.history.map((message) => message.role)).toEqual([
      'user',
      'assistant',
      'user',
      'assistant',
      'user',
    ]);
    expect(
      compactionCall?.history.some(
        (message) =>
          message.role === 'assistant' &&
          message.content.length === 0 &&
          message.toolCalls.length === 0,
      ),
    ).toBe(false);
  });

  it('force-refreshes OAuth credentials on compaction 401 and treats replay 401 as provider auth error', async () => {
    const tokenCalls: Array<boolean | undefined> = [];
    const authKeys: string[] = [];
    const oauthOptions = oauthTestAgentOptions(async (options) => {
      tokenCalls.push(options?.force);
      return options?.force === true ? 'forced-refresh-token' : 'fresh-token';
    });
    const generate: GenerateFn = requesterFromGenerateFn(
      async (_provider, _system, _tools, _history, _callbacks, options) => {
        authKeys.push(options?.auth?.apiKey ?? '<missing>');
        if (authKeys.length <= 2) {
          throw new APIStatusError(401, 'Unauthorized', false, 'req-compact-401');
        }
        return textResult('Recovered compacted summary.');
      },
    );
    const ctx = await openTestAgent(oauthOptions.services, {
      initialConfig: oauthOptions.initialConfig,
      generate,
    });
    ctx.configure();
    await ctx.rpc.setModel({ model: 'kimi-code' });
    ctx.newEvents();
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
    const outcome = ctx.onceAny(['full_compaction.complete', 'error']);

    await ctx.rpc.beginCompaction({});

    expect(await outcome).toBe('error');
    expect(ctx.newEvents()).toContainEqual(
      expect.objectContaining({
        event: 'error',
        args: expect.objectContaining({
          code: 'provider.auth_error',
          details: expect.objectContaining({
            statusCode: 401,
            requestId: 'req-compact-401',
          }),
        }),
      }),
    );
    expect(authKeys).toEqual(['fresh-token', 'forced-refresh-token']);
    expect(tokenCalls).toEqual([undefined, true]);
    expect(ctx.compactHistory()).toEqual([
      { role: 'user', text: 'old user one' },
      { role: 'assistant', text: 'old assistant one' },
      { role: 'user', text: 'recent user two' },
      { role: 'assistant', text: 'recent assistant two' },
    ]);

    const retryOutcome = ctx.onceAny(['full_compaction.complete', 'error']);
    const completed = ctx.once('compaction.completed');

    await ctx.rpc.beginCompaction({});

    expect(await retryOutcome).toBe('full_compaction.complete');
    await completed;
    expect(authKeys).toEqual(['fresh-token', 'forced-refresh-token', 'fresh-token']);
    expect(tokenCalls).toEqual([undefined, true, undefined]);
    expect(ctx.compactHistory()).toEqual([
      { role: 'user', text: 'old user one' },
      { role: 'user', text: 'recent user two' },
      {
        role: 'user',
        text: expect.stringContaining('Recovered compacted summary.'),
      },
      { role: 'user', text: buildCompactionContinuationText() },
    ]);
    await ctx.expectResumeMatches();
  });

  it('fires PreCompact and PostCompact hooks from the compaction module', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'kimi-compact-hooks-'));
    const hookLog = join(dir, 'hooks.jsonl');
    const hookCommand = hookPayloadLoggerCommand(hookLog);
    const ctx = await openTestAgent({
      hookEngine: makeHookRunner(
        [
          { event: 'PreCompact', matcher: 'auto', command: hookCommand, timeout: 5 },
          { event: 'PostCompact', matcher: 'auto', command: hookCommand, timeout: 5 },
        ],
        { cwd: dir },
      ),
      cwd: dir,
    });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
      tools: SNAPSHOT_VISIBLE_TOOLS,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'old user two', 'old assistant two', 40);
    ctx.appendExchange(3, 'recent user three', 'recent assistant three', 120);
    const compacted = ctx.once('full_compaction.complete');

    ctx.mockNextResponse({ type: 'text', text: 'Compacted summary.' });
    ctx.get(IAgentFullCompactionService).begin({ source: 'auto', instruction: undefined });
    await compacted;
    await waitForAssertion(() => {
      expect(readHookPayloads(hookLog).map((payload) => payload['hook_event_name'])).toEqual([
        'PreCompact',
        'PostCompact',
      ]);
    });

    const [pre, post] = readHookPayloads(hookLog);
    expect(pre).toMatchObject({
      hook_event_name: 'PreCompact',
      session_id: 'test-session',
      cwd: dir,
      trigger: 'auto',
      token_count: expect.any(Number),
    });
    expect(post).toMatchObject({
      hook_event_name: 'PostCompact',
      session_id: 'test-session',
      cwd: dir,
      trigger: 'auto',
      estimated_token_count: ctx.tokenCounting.statusSize(),
    });
  });

  it('cancels while waiting for a PreCompact hook', async () => {
    let preCompactSignal: AbortSignal | undefined;
    const trigger = jest.fn(async (_event: string, args?: { signal?: AbortSignal }) => {
      preCompactSignal = args?.signal;
      await new Promise<void>((resolve) => {
        args?.signal?.addEventListener(
          'abort',
          () => {
            resolve();
          },
          { once: true },
        );
      });
      return [];
    });
    const ctx = await openTestAgent({ hookEngine: { trigger } as unknown as IExternalHooksRunnerService });

    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
      tools: SNAPSHOT_VISIBLE_TOOLS,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);

    void ctx.rpc.beginCompaction({ instruction: undefined });
    await waitForAssertion(() => {
      expect(preCompactSignal).toBeInstanceOf(AbortSignal);
    });
    const canceled = ctx.once('compaction.cancelled');
    void ctx.rpc.cancelCompaction({});
    await canceled;

    expect(trigger).toHaveBeenCalledWith(
      'PreCompact',
      expect.objectContaining({
        matcherValue: 'manual',
        inputData: expect.objectContaining({ trigger: 'manual' }),
      }),
    );
    expect(preCompactSignal?.aborted).toBe(true);
    expect(ctx.llmCalls).toHaveLength(0);
  });

  it('reports compaction retry_count after a retryable generation failure recovers', async () => {
    const records: TelemetryRecord[] = [];
    let attempts = 0;
    const generate: GenerateFn = requesterFromGenerateFn(async () => {
      attempts += 1;
      if (attempts === 1) {
        throw new APIConnectionError('socket hang up');
      }
      return textResult('Recovered compacted summary.', 'trace-compact-1');
    });
    const ctx = await openTestAgent({ generate, telemetry: recordingTelemetry(records) });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
    const compacted = ctx.once('full_compaction.complete');
    const completed = ctx.once('compaction.completed');

    await ctx.rpc.beginCompaction({});
    await compacted;
    await completed;

    expect(attempts).toBe(2);
    expect(records).toContainEqual({
      event: 'compaction_finished',
      properties: expect.objectContaining({
        source: 'manual',
        tokens_before: expect.any(Number),
        retry_count: 1,
        trace_id: 'trace-compact-1',
      }),
    });
    await ctx.expectResumeMatches();
  });

  it('retries any compaction request error indefinitely when KIMI_CODE_INFINITE_RETRY is set', async () => {
    setEnv('KIMI_CODE_INFINITE_RETRY', '1');
    let attempts = 0;
    const generate: GenerateFn = requesterFromGenerateFn(async () => {
      attempts += 1;
      if (attempts === 1) throw new APIStatusError(400, 'endpoint broken', false, null, 1);
      if (attempts === 2) throw new APIStatusError(404, 'model not found', false, null, 1);
      return textResult('Recovered compacted summary.');
    });
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
    const compacted = ctx.once('full_compaction.complete');
    const completed = ctx.once('compaction.completed');

    await ctx.rpc.beginCompaction({});
    await compacted;
    await completed;

    expect(attempts).toBe(3);
    await ctx.expectResumeMatches();
  });

  it('lets context overflow reach compaction shrink instead of retrying when KIMI_CODE_INFINITE_RETRY is set', async () => {
    setEnv('KIMI_CODE_INFINITE_RETRY', '1');
    let attempts = 0;
    const generate: GenerateFn = requesterFromGenerateFn(async () => {
      attempts += 1;
      if (attempts === 1) throw new APIContextOverflowError(400, 'context length exceeded');
      return textResult('Recovered compacted summary.');
    });
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
    const compacted = ctx.once('full_compaction.complete');
    const completed = ctx.once('compaction.completed');

    await ctx.rpc.beginCompaction({});
    await compacted;
    await completed;

    expect(attempts).toBe(2);
    await ctx.expectResumeMatches();
  });

  it('recovers from an image-format rejection with a media-stripped resend', async () => {
    let attempts = 0;
    let sawMedia = false;
    let sawStrippedResend = false;
    const generate: GenerateFn = requesterFromGenerateFn(
      async (_provider, _system, _tools, history) => {
        attempts += 1;
        const hasMedia = history.some((message) =>
          message.content.some((part) => part.type === 'image_url' || part.type === 'video_url'),
        );
        if (hasMedia) {
          sawMedia = true;
          throw new APIStatusError(400, 'unsupported image format: image/avif', false);
        }
        sawStrippedResend = true;
        return textResult('Recovered compacted summary.');
      },
    );
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendRichToolExchange();
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
    const compacted = ctx.once('full_compaction.complete');
    const completed = ctx.once('compaction.completed');

    await ctx.rpc.beginCompaction({});
    await compacted;
    await completed;

    expect(attempts).toBe(2);
    expect(sawMedia).toBe(true);
    expect(sawStrippedResend).toBe(true);
    await ctx.expectResumeMatches();
  });

  it('recovers from a request-body 413 with a media-degraded resend', async () => {
    let attempts = 0;
    let sawFullMedia = false;
    let sawDegradedResend = false;
    const generate: GenerateFn = requesterFromGenerateFn(
      async (_provider, _system, _tools, history) => {
        attempts += 1;
        const mediaCount = history.reduce(
          (count, message) =>
            count +
            message.content.filter((part) => part.type === 'image_url' || part.type === 'video_url')
              .length,
          0,
        );
        if (mediaCount > 2) {
          sawFullMedia = true;
          throw new APIRequestTooLargeError(413, 'Request Entity Too Large');
        }
        sawDegradedResend = true;
        return textResult('Recovered compacted summary.');
      },
    );
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendRichToolExchange();
    ctx.appendRichToolExchange();
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
    const compacted = ctx.once('full_compaction.complete');
    const completed = ctx.once('compaction.completed');

    await ctx.rpc.beginCompaction({});
    await compacted;
    await completed;

    expect(attempts).toBe(2);
    expect(sawFullMedia).toBe(true);
    expect(sawDegradedResend).toBe(true);
    await ctx.expectResumeMatches();
  });

  it('retries compaction responses with empty summaries before applying context', async () => {
    jest.useFakeTimers();
    const firstEmptySummary = deferred<void>();
    let attempts = 0;
    const generate: GenerateFn = requesterFromGenerateFn(async () => {
      attempts += 1;
      if (attempts <= 2) {
        if (attempts === 1) firstEmptySummary.resolve();
        return textResult(attempts === 1 ? '' : '   \n');
      }
      return textResult('Recovered compacted summary.');
    });
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
    const compacted = ctx.once('full_compaction.complete');
    const completed = ctx.once('compaction.completed');

    await ctx.rpc.beginCompaction({});
    await firstEmptySummary.promise;
    await advanceUntilNoTimersRemain(
      (ms) => {
        jest.advanceTimersByTime(ms);
      },
      10_000,
      () => jest.getTimerCount(),
    );
    await compacted;
    await completed;

    expect(attempts).toBe(3);
    expect(ctx.compactHistory()).toEqual([
      { role: 'user', text: 'old user one' },
      { role: 'user', text: 'recent user two' },
      { role: 'user', text: wrappedCompactionSummary('Recovered compacted summary.') },
      { role: 'user', text: buildCompactionContinuationText() },
    ]);
    expect(ctx.allEvents.filter((event) => event.event === 'compaction.completed')).toEqual([
      expect.objectContaining({
        args: expect.objectContaining({
          result: expect.objectContaining({
            summary: expect.stringContaining('Recovered compacted summary.'),
          }),
        }),
      }),
    ]);
    jest.useRealTimers();
    await ctx.expectResumeMatches();
  });

  it('retries the same history when the model returns only thinking content', async () => {
    jest.useFakeTimers();
    const firstThinkOnly = deferred<void>();
    const inputs: string[][] = [];
    const generate = realKosongGenerate((attempt, history) => {
      inputs.push(inputHistorySnapshot(history));
      if (attempt === 1) {
        firstThinkOnly.resolve();
        return mockStreamedMessage([
          { type: 'think', think: 'Reasoning about the summary but never writing it...' },
        ]);
      }
      return mockStreamedMessage([{ type: 'text', text: 'Recovered compacted summary.' }]);
    });
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
    const compacted = ctx.once('full_compaction.complete');
    const completed = ctx.once('compaction.completed');

    await ctx.rpc.beginCompaction({});
    await firstThinkOnly.promise;
    await advanceUntilNoTimersRemain(
      (ms) => {
        jest.advanceTimersByTime(ms);
      },
      10_000,
      () => jest.getTimerCount(),
    );
    await compacted;
    await completed;

    expect(inputs).toHaveLength(2);
    expect(inputs[1]).toEqual(inputs[0]);
    expect(ctx.compactHistory()).toEqual([
      { role: 'user', text: 'old user one' },
      { role: 'user', text: 'recent user two' },
      { role: 'user', text: wrappedCompactionSummary('Recovered compacted summary.') },
      { role: 'user', text: buildCompactionContinuationText() },
    ]);
    jest.useRealTimers();
    await ctx.expectResumeMatches();
  });

  it('reduces the compacted prefix and retries when compaction receives plain 413', async () => {
    jest.useFakeTimers();
    const firstAttemptFailed = deferred<void>();
    let attempts = 0;
    const inputs: string[][] = [];
    const generate: GenerateFn = requesterFromGenerateFn(
      async (_provider, _system, _tools, history) => {
        attempts += 1;
        inputs.push(inputHistorySnapshot(history));
        if (attempts === 1) {
          firstAttemptFailed.resolve();
          throw new APIStatusError(413, 'Request Entity Too Large', false, 'req-compact-plain-413');
        }
        return textResult('Recovered compacted summary.');
      },
    );
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: {
        ...CATALOGUED_MODEL_CAPABILITIES,
        max_context_tokens: 20_000,
      },
    });
    ctx.appendExchange(1, 'old user one', `old assistant one ${'x'.repeat(45_000)}`, 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
    const compacted = ctx.once('full_compaction.complete');
    const completed = ctx.once('compaction.completed');

    await ctx.rpc.beginCompaction({});
    await firstAttemptFailed.promise;
    await advanceUntilNoTimersRemain(
      (ms) => {
        jest.advanceTimersByTime(ms);
      },
      10_000,
      () => jest.getTimerCount(),
    );
    await compacted;
    await completed;

    expect(inputs).toHaveLength(2);
    expect(inputs[1]!.length).toBeLessThan(inputs[0]!.length);
    const compactedHistory = ctx.compactHistory();
    expect(compactedHistory.some((message) => message.text.includes('old assistant one'))).toBe(
      false,
    );
    expect(
      compactedHistory.some((message) => message.text.includes('Recovered compacted summary.')),
    ).toBe(true);
    jest.useRealTimers();
    await ctx.expectResumeMatches();
  });

  it('fails after exhausting retries when the model only ever returns thinking content', async () => {
    jest.useFakeTimers();
    const records: TelemetryRecord[] = [];
    const inputs: string[][] = [];
    const firstResponse = deferred<void>();
    const generate = realKosongGenerate((attempt, history) => {
      inputs.push(inputHistorySnapshot(history));
      if (attempt === 1) {
        firstResponse.resolve();
      }
      return mockStreamedMessage([
        { type: 'think', think: 'Still only thinking, no summary produced.' },
      ]);
    });
    const ctx = await openTestAgent({ generate, telemetry: recordingTelemetry(records) });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
    const failed = ctx.once('error');

    await ctx.rpc.beginCompaction({});
    await firstResponse.promise;
    await advanceUntilNoTimersRemain(
      (ms) => {
        jest.advanceTimersByTime(ms);
      },
      60_000,
      () => jest.getTimerCount(),
    );
    await failed;

    expect(inputs).toHaveLength(5);
    expect(new Set(inputs.map((input) => JSON.stringify(input))).size).toBe(1);
    expect(records).toContainEqual({
      event: 'compaction_failed',
      properties: expect.objectContaining({
        source: 'manual',
        retry_count: 4,
        error_type: 'APIEmptyResponseError',
      }),
    });
    expect(ctx.compactHistory()).toEqual([
      { role: 'user', text: 'old user one' },
      { role: 'assistant', text: 'old assistant one' },
      { role: 'user', text: 'recent user two' },
      { role: 'assistant', text: 'recent assistant two' },
    ]);
  });

  it('fails fast without shrinking when the provider filters the compaction response', async () => {
    const inputs: string[][] = [];
    const generate = realKosongGenerate((_attempt, history) => {
      inputs.push(inputHistorySnapshot(history));
      return mockStreamedMessage(
        [{ type: 'think', think: 'Filtered while reasoning about the summary.' }],
        null,
        { finishReason: 'filtered', rawFinishReason: 'content_filter' },
      );
    });
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
    const failed = ctx.once('error');

    await ctx.rpc.beginCompaction({});
    await failed;

    expect(inputs).toHaveLength(1);
    expect(ctx.compactHistory()).toEqual([
      { role: 'user', text: 'old user one' },
      { role: 'assistant', text: 'old assistant one' },
      { role: 'user', text: 'recent user two' },
      { role: 'assistant', text: 'recent assistant two' },
    ]);
  });

  it('fails the compaction instead of compacting an empty history when overflow shrink drops everything', async () => {
    let calls = 0;
    const generate: GenerateFn = requesterFromGenerateFn(async () => {
      calls += 1;
      if (calls === 1) {
        throw new APIContextOverflowError(400, 'Context length exceeded', 'req-shrink-empty');
      }
      return textResult('Groundless summary.');
    });
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'small user one', `small assistant one ${'X'.repeat(400_000)}`, 20);
    const failed = ctx.once('error');

    await ctx.rpc.beginCompaction({});
    await failed;

    expect(calls).toBe(1);
    expect(ctx.context.get()).toHaveLength(2);
  });

  it('waits before retrying compaction generation after a retryable failure', async () => {
    jest.useFakeTimers();
    const firstAttemptFailed = deferred<void>();
    let attempts = 0;
    const generate: GenerateFn = requesterFromGenerateFn(async () => {
      attempts += 1;
      if (attempts === 1) {
        firstAttemptFailed.resolve();
        throw new APIConnectionError('socket hang up');
      }
      return textResult('Recovered compacted summary.');
    });
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
    const compacted = ctx.once('full_compaction.complete');

    await ctx.rpc.beginCompaction({});
    await firstAttemptFailed.promise;
    await advanceTimersByTimeAsync((ms) => {
      jest.advanceTimersByTime(ms);
    }, 299);

    expect(attempts).toBe(1);

    await advanceUntilNoTimersRemain(
      (ms) => {
        jest.advanceTimersByTime(ms);
      },
      10_000,
      () => jest.getTimerCount(),
    );
    await compacted;

    expect(attempts).toBe(2);
    jest.useRealTimers();
    await ctx.expectResumeMatches();
  });

  it('cancels retry backoff with the failed compaction request trace', async () => {
    jest.useFakeTimers();
    const records: TelemetryRecord[] = [];
    const firstAttemptFailed = deferred<void>();
    let attempts = 0;
    const generate: GenerateFn = requesterFromGenerateFn(async () => {
      attempts += 1;
      if (attempts === 1) {
        firstAttemptFailed.resolve();
      }
      throw new APIStatusError(429, 'rate limited', true, null, null, 'trace-compact-retry');
    });
    const ctx = await openTestAgent({ generate, telemetry: recordingTelemetry(records) });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
    const cancelled = ctx.once('compaction.cancelled');

    await ctx.rpc.beginCompaction({});
    await firstAttemptFailed.promise;
    const fullCompaction = ctx.get(IAgentFullCompactionService);
    for (let i = 0; i < 10 && fullCompaction.compacting?.requestId === undefined; i += 1) {
      await Promise.resolve();
    }
    expect(fullCompaction.compacting?.requestId).toBe('trace-compact-retry');

    void ctx.rpc.cancelCompaction({});
    await cancelled;
    await advanceUntilNoTimersRemain(
      (ms) => {
        jest.advanceTimersByTime(ms);
      },
      10_000,
      () => jest.getTimerCount(),
    );

    expect(attempts).toBe(1);
    expect(records).toContainEqual({
      event: 'cancel',
      properties: {
        agent_id: 'main',
        from: 'compacting',
        trace_id: 'trace-compact-retry',
        mode: 'agent',
        model: 'kimi-code',
        protocol: 'openai',
        provider_type: 'kimi',
      },
    });
    jest.useRealTimers();
    await ctx.expectResumeMatches();
  });

  it('cancels the compaction lifecycle when manual compaction generation fails', async () => {
    const records: TelemetryRecord[] = [];
    const generate: GenerateFn = requesterFromGenerateFn(async () => {
      throw new Error('compaction exploded');
    });
    const ctx = await openTestAgent({ generate, telemetry: recordingTelemetry(records) });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
    const failed = ctx.once('error');

    await ctx.rpc.beginCompaction({});
    await failed;

    const events = ctx.newEvents();
    expect(events).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ type: '[wire]', event: 'full_compaction.cancel' }),
        expect.objectContaining({ type: '[rpc]', event: 'compaction.cancelled' }),
        expect.objectContaining({ type: '[rpc]', event: 'error' }),
      ]),
    );
    expect(eventIndex(events, 'compaction.cancelled')).toBeLessThan(eventIndex(events, 'error'));
    expect(events).toContainEqual(
      expect.objectContaining({
        type: '[wire]',
        event: 'full_compaction.cancel',
        args: expect.objectContaining({
          error: expect.objectContaining({
            code: 'compaction.failed',
            message: expect.stringContaining('compaction exploded'),
          }),
        }),
      }),
    );
    expect(ctx.compactHistory()).toEqual([
      { role: 'user', text: 'old user one' },
      { role: 'assistant', text: 'old assistant one' },
      { role: 'user', text: 'recent user two' },
      { role: 'assistant', text: 'recent assistant two' },
    ]);
    expect(records).toContainEqual({
      event: 'compaction_failed',
      properties: expect.objectContaining({
        agent_id: 'main',
        source: 'manual',
        tokens_before: expect.any(Number),
        duration_ms: expect.any(Number),
        round: 1,
        retry_count: 0,
        error_type: 'Error',
      }),
    });
    expect(
      records.find((record) => record.event === 'compaction_failed')?.properties,
    ).not.toHaveProperty('tokens_after');
    await ctx.expectResumeMatches();
  });

  it('attaches the failed request trace id to compaction_failed', async () => {
    const records: TelemetryRecord[] = [];
    const generate: GenerateFn = requesterFromGenerateFn(async () => {
      throw new APIStatusError(400, 'Bad request', false, null, null, 'trace-compact-fail');
    });
    const ctx = await openTestAgent({ generate, telemetry: recordingTelemetry(records) });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
    const failed = ctx.once('error');

    await ctx.rpc.beginCompaction({});
    await failed;

    expect(records).toContainEqual({
      event: 'compaction_failed',
      properties: expect.objectContaining({
        source: 'manual',
        error_type: 'APIStatusError',
        trace_id: 'trace-compact-fail',
      }),
    });
    await ctx.expectResumeMatches();
  });

  it('attributes compaction_failed to the in-flight request trace on a mid-stream failure', async () => {
    const records: TelemetryRecord[] = [];
    const generate = realKosongGenerate(() => {
      const base = mockStreamedMessage([], 'trace-mid-stream');
      return {
        ...base,
        async *[Symbol.asyncIterator]() {
          yield { type: 'text', text: 'partial summary' } as StreamedMessagePart;
          throw new Error('stream reset');
        },
      };
    });
    const ctx = await openTestAgent({ generate, telemetry: recordingTelemetry(records) });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
    ctx.get(ITelemetryService).setContext({ trace_id: 'trace-turn-1' });
    const failed = ctx.once('error');

    await ctx.rpc.beginCompaction({});
    await failed;

    const apiError = records.find((record) => record.event === 'api_error');
    expect(apiError?.properties?.['trace_id']).toBe('trace-mid-stream');
    expect(records).toContainEqual({
      event: 'compaction_failed',
      properties: expect.objectContaining({
        source: 'manual',
        trace_id: 'trace-mid-stream',
      }),
    });
    expect(ctx.get(ITelemetryService).getContext().trace_id).toBe('trace-turn-1');
    await ctx.expectResumeMatches();
  });

  it('fails a blocked turn when auto compaction generation fails', async () => {
    let attempts = 0;
    const generate: GenerateFn = requesterFromGenerateFn(async () => {
      attempts += 1;
      throw new APIStatusError(400, 'Bad request', false);
    });
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: { ...CATALOGUED_MODEL_CAPABILITIES, max_context_tokens: 14 },
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 13);

    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'x'.repeat(40) }] });
    const events = await ctx.untilTurnEnd();

    expect(attempts).toBe(1);
    expect(events).not.toContainEqual(expect.objectContaining({ event: 'error' }));
    expect(events).toContainEqual(
      expect.objectContaining({
        type: '[wire]',
        event: 'full_compaction.cancel',
        args: expect.not.objectContaining({ error: expect.anything() }),
      }),
    );
    expect(events).toContainEqual(
      expect.objectContaining({
        event: 'turn.ended',
        args: expect.objectContaining({
          turnId: 0,
          reason: 'failed',
          error: expect.objectContaining({
            code: 'compaction.failed',
            message: 'APIStatusError: Bad request',
          }),
          interruptReason: 'error',
        }),
      }),
    );
    const errorEvents = (ctx.newEvents() as readonly { event?: string }[]).filter(
      (entry) => entry.event === 'error',
    );
    expect(errorEvents).toHaveLength(1);
    expect(errorEvents[0]).toMatchObject({
      event: 'error',
      args: expect.objectContaining({
        code: 'compaction.failed',
        message: 'APIStatusError: Bad request',
      }),
    });
    await ctx.expectResumeMatches();
  });

  it('aborts an in-flight compaction when the agent is disposed', async () => {
    const started = deferred<void>();
    let signal: AbortSignal | undefined;
    const generate: GenerateFn = requesterFromGenerateFn(
      async (_chat, _systemPrompt, _tools, _history, _callbacks, options) => {
        signal = options?.signal;
        started.resolve();
        return new Promise(() => {});
      },
    );
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);

    const pending = ctx.rpc.beginCompaction({}).catch(() => {});
    await started.promise;
    await ctx.dispose();

    expect(signal?.aborted).toBe(true);
    await pending;
  });

  it('does not apply a summary that arrives after the compaction was cancelled', async () => {
    const started = deferred<void>();
    const release = deferred<void>();
    const generate: GenerateFn = {
      async generate(_config, _content, control) {
        started.resolve();
        await release.promise;
        control.onEvent?.({
          type: 'llm.streaming.part',
          part: { type: 'text', text: 'Late summary.' },
        });
        control.onEvent?.({
          type: 'llm.streaming.finish',
          finish: { finishReason: 'completed', rawFinishReason: 'stop' },
        });
        control.onEvent?.({ type: 'llm.done' });
      },
    };
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);

    await ctx.rpc.beginCompaction({});
    await started.promise;
    const fullCompaction = ctx.get(IAgentFullCompactionService);
    const task = fullCompaction.compacting;
    expect(task).not.toBeNull();
    fullCompaction.cancel();
    release.resolve();
    await task?.promise.catch(() => {});

    expect(countEvents(ctx.newEvents(), 'context.apply_compaction')).toBe(0);
    expect(ctx.compactHistory()).toEqual([
      { role: 'user', text: 'old user one' },
      { role: 'assistant', text: 'old assistant one' },
      { role: 'user', text: 'recent user two' },
      { role: 'assistant', text: 'recent assistant two' },
    ]);
  });

  it('fails a truncated compaction without retrying when the window left room for the summary', async () => {
    let attempts = 0;
    const generate: GenerateFn = requesterFromGenerateFn(async () => {
      attempts += 1;
      return {
        ...textResult('Partial summary.'),
        finishReason: 'truncated',
        rawFinishReason: 'length',
      };
    });
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
    const failed = ctx.once('error');

    await ctx.rpc.beginCompaction({});
    await failed;

    expect(attempts).toBe(1);
    expect(ctx.newEvents()).toContainEqual(
      expect.objectContaining({
        event: 'error',
        args: expect.objectContaining({
          code: 'compaction.failed',
          message:
            'CompactionTruncatedError: Compaction response was truncated before producing a complete summary.',
          name: 'Error2',
        }),
      }),
    );
    await ctx.expectResumeMatches();
  });

  it('resets turn-scoped state at core step.started and clears activeTurnId at core turn.ended', async () => {
    const ctx = await openTestAgent();
    await ctx.rpc.setPermission({ mode: 'yolo' });
    ctx.configure({ modelCapabilities: CATALOGUED_MODEL_CAPABILITIES });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 950_000);

    ctx.mockNextResponse({ type: 'text', text: 'Auto compacted summary.' });
    ctx.mockNextResponse({ type: 'text', text: 'First turn answer.' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'First turn' }] });
    await ctx.untilTurnEnd();

    const states = ctx.get(IAgentStateService);
    const floorAfterFirstTurn = states.get(fullCompactionLastCompactedTokenCountKey);
    expect(states.get(fullCompactionCompactionCountInTurnKey)).toBe(1);
    expect(floorAfterFirstTurn).not.toBeNull();
    expect(states.get(fullCompactionActiveTurnIdKey)).toBeUndefined();

    const observations: Array<{
      readonly point: string;
      readonly count: number;
      readonly floor: number | null;
      readonly activeTurnId: number | undefined;
    }> = [];
    const record = (point: string): void => {
      observations.push({
        point,
        count: states.get(fullCompactionCompactionCountInTurnKey),
        floor: states.get(fullCompactionLastCompactedTokenCountKey),
        activeTurnId: states.get(fullCompactionActiveTurnIdKey),
      });
    };
    const subscription = ctx.get(IEventBus).subscribe(CoreLoopEvent, (envelope) => {
      const { event } = envelope;
      if (event.type !== 'turn.started' && event.type !== 'step.started' && event.type !== 'turn.ended') {
        return;
      }
      if (event.turnId !== 1) return;
      record(`core.${event.type}`);
    });
    const hook = ctx
      .get(IAgentLoopService)
      .hooks.onWillBeginStep.register('test-observe', async (hookCtx, next) => {
        if (hookCtx.turnId === 1) record('onWillBeginStep');
        await next();
      });
    try {
      ctx.mockNextResponse({ type: 'text', text: 'Second turn answer.' });
      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Second turn' }] });
      await ctx.untilTurnEnd();
    } finally {
      subscription.dispose();
      hook.dispose();
    }

    expect(observations).toEqual([
      { point: 'core.turn.started', count: 1, floor: floorAfterFirstTurn, activeTurnId: undefined },
      { point: 'core.step.started', count: 0, floor: null, activeTurnId: undefined },
      { point: 'onWillBeginStep', count: 0, floor: null, activeTurnId: 1 },
      { point: 'core.turn.ended', count: 0, floor: null, activeTurnId: undefined },
    ]);
    await ctx.expectResumeMatches();
  });

  it('resets on promptOnly core turns and ignores gate-blocked or unannounced-cancelled core turns', async () => {
    const ctx = await openTestAgent();
    const states = ctx.get(IAgentStateService);
    const bus = ctx.get(IEventBus);
    states.set(fullCompactionCompactionCountInTurnKey, 2);
    states.set(fullCompactionLastCompactedTokenCountKey, 123);
    states.set(fullCompactionConsecutiveOverflowCompactionsKey, 1);
    states.set(fullCompactionActiveTurnIdKey, 7);

    bus.publish(
      new CoreLoopEvent({ agentId: 'main', event: { type: 'turn.started', turnId: 0, trigger: 'normal' , promptIds: []} }),
    );
    bus.publish(
      new CoreLoopEvent({
        agentId: 'main',
        event: {
          type: 'turn.ended',
          turnId: 0,
          outcome: { type: 'blocked', at: 'turn.starting', cause: { by: 'prompt', reason: 'blocked' } }, promptIds: [],
        },
      }),
    );
    bus.publish(
      new CoreLoopEvent({ agentId: 'main', event: { type: 'turn.started', turnId: 1, trigger: 'normal' , promptIds: []} }),
    );
    bus.publish(
      new CoreLoopEvent({
        agentId: 'main',
        event: { type: 'turn.ended', turnId: 1, outcome: { type: 'aborted' } , promptIds: []},
      }),
    );

    expect(states.get(fullCompactionCompactionCountInTurnKey)).toBe(2);
    expect(states.get(fullCompactionLastCompactedTokenCountKey)).toBe(123);
    expect(states.get(fullCompactionConsecutiveOverflowCompactionsKey)).toBe(1);
    expect(states.get(fullCompactionActiveTurnIdKey)).toBe(7);

    bus.publish(
      new CoreLoopEvent({
        agentId: 'main',
        event: { type: 'turn.started', turnId: 2, trigger: 'notify', promptOnly: true , promptIds: []},
      }),
    );
    expect(states.get(fullCompactionCompactionCountInTurnKey)).toBe(0);
    expect(states.get(fullCompactionLastCompactedTokenCountKey)).toBeNull();
    expect(states.get(fullCompactionConsecutiveOverflowCompactionsKey)).toBe(0);
    expect(states.get(fullCompactionActiveTurnIdKey)).toBe(7);

    bus.publish(
      new CoreLoopEvent({
        agentId: 'main',
        event: { type: 'turn.ended', turnId: 2, outcome: { type: 'done' } , promptIds: []},
      }),
    );
    expect(states.get(fullCompactionActiveTurnIdKey)).toBeUndefined();
  });


  it('reports compaction retry_count when retryable generation failures are exhausted', async () => {
    jest.useFakeTimers();
    const records: TelemetryRecord[] = [];
    const firstAttemptFailed = deferred<void>();
    let attempts = 0;
    const generate: GenerateFn = requesterFromGenerateFn(async () => {
      attempts += 1;
      if (attempts === 1) {
        firstAttemptFailed.resolve();
      }
      throw new APIConnectionError('socket hang up');
    });
    const ctx = await openTestAgent({ generate, telemetry: recordingTelemetry(records) });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
    const failed = ctx.once('error');

    await ctx.rpc.beginCompaction({});
    await firstAttemptFailed.promise;
    await advanceUntilNoTimersRemain(
      (ms) => {
        jest.advanceTimersByTime(ms);
      },
      60_000,
      () => jest.getTimerCount(),
    );
    await failed;

    expect(attempts).toBe(5);
    expect(records).toContainEqual({
      event: 'compaction_failed',
      properties: expect.objectContaining({
        source: 'manual',
        tokens_before: expect.any(Number),
        duration_ms: expect.any(Number),
        retry_count: 4,
        error_type: 'APIConnectionError',
      }),
    });
    jest.useRealTimers();
    await ctx.expectResumeMatches();
  });

  it('honors loopControl.compactionMaxAttempts for retryable generation failures', async () => {
    jest.useFakeTimers();
    const records: TelemetryRecord[] = [];
    const firstAttemptFailed = deferred<void>();
    let attempts = 0;
    const generate: GenerateFn = requesterFromGenerateFn(async () => {
      attempts += 1;
      if (attempts === 1) {
        firstAttemptFailed.resolve();
      }
      throw new APIConnectionError('socket hang up');
    });
    const ctx = await openTestAgent({
      generate,
      telemetry: recordingTelemetry(records),
      initialConfig: {
        providers: {},
        loopControl: { compactionMaxAttempts: 2 },
      },
    });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
    const failed = ctx.once('error');

    await ctx.rpc.beginCompaction({});
    await firstAttemptFailed.promise;
    await advanceUntilNoTimersRemain(
      (ms) => {
        jest.advanceTimersByTime(ms);
      },
      60_000,
      () => jest.getTimerCount(),
    );
    await failed;

    expect(attempts).toBe(2);
    expect(records).toContainEqual({
      event: 'compaction_failed',
      properties: expect.objectContaining({
        source: 'manual',
        retry_count: 1,
        error_type: 'APIConnectionError',
      }),
    });
    jest.useRealTimers();
    await ctx.expectResumeMatches();
  });

  it('fails a truncated compaction immediately when compactionMaxAttempts is 1', async () => {
    let attempts = 0;
    const generate: GenerateFn = requesterFromGenerateFn(async () => {
      attempts += 1;
      return {
        ...textResult('Partial summary.'),
        finishReason: 'truncated',
        rawFinishReason: 'length',
      };
    });
    const ctx = await openTestAgent({
      generate,
      initialConfig: {
        providers: {},
        loopControl: { compactionMaxAttempts: 1 },
      },
    });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
    const failed = ctx.once('error');

    await ctx.rpc.beginCompaction({});
    await failed;

    expect(attempts).toBe(1);
    expect(ctx.newEvents()).toContainEqual(
      expect.objectContaining({
        event: 'error',
        args: expect.objectContaining({
          code: 'compaction.failed',
          name: 'Error2',
        }),
      }),
    );
    await ctx.expectResumeMatches();
  });

  it('counts requests across recovery paths against compactionMaxAttempts', async () => {
    jest.useFakeTimers();
    const firstAttemptFailed = deferred<void>();
    let attempts = 0;
    const generate: GenerateFn = requesterFromGenerateFn(async () => {
      attempts += 1;
      if (attempts === 1) {
        firstAttemptFailed.resolve();
        throw new APIConnectionError('socket hang up');
      }
      return {
        ...textResult('Partial summary.'),
        finishReason: 'truncated',
        rawFinishReason: 'length',
      };
    });
    const ctx = await openTestAgent({
      generate,
      initialConfig: {
        providers: {},
        loopControl: { compactionMaxAttempts: 2 },
      },
    });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
    const failed = ctx.once('error');

    await ctx.rpc.beginCompaction({});
    await firstAttemptFailed.promise;
    await advanceUntilNoTimersRemain(
      (ms) => {
        jest.advanceTimersByTime(ms);
      },
      60_000,
      () => jest.getTimerCount(),
    );
    await failed;

    expect(attempts).toBe(2);
    jest.useRealTimers();
    await ctx.expectResumeMatches();
  });

  it('renders rich compacted history without dropping non-text context', async () => {
    const ctx = await openTestAgent();
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendRichToolExchange();
    const compacted = new Promise<void>((resolve) => {
      ctx.emitter.once('full_compaction.complete', () => {
        resolve();
      });
    });

    ctx.mockNextResponse({ type: 'text', text: 'Rich summary.' });
    const completed = ctx.once('compaction.completed');
    await ctx.rpc.beginCompaction({});
    await compacted;
    await completed;

    await ctx.expectResumeMatches();
  });

  it('closes an unresolved tool exchange in the compaction prompt with a synthetic result', async () => {
    const ctx = await openTestAgent();
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
      tools: SNAPSHOT_VISIBLE_TOOLS,
    });
    ctx.appendTurnExchange('old user one', 'old assistant one');
    ctx.appendPartiallyResolvedParallelToolExchange();
    const compacted = ctx.once('full_compaction.complete');
    const completed = ctx.once('compaction.completed');

    ctx.mockNextResponse({ type: 'text', text: 'Compacted before open tools.' });
    await ctx.rpc.beginCompaction({ instruction: 'Keep stable facts.' });
    await compacted;
    await completed;

    expect(renderSnapshot(ctx.lastLlmInput())).toMatchInlineSnapshot(`
      "system: <system-prompt>
      tools: Agent, AgentSwarm, CronCreate, CronDelete, CronList, ExitPlanMode
      messages:
        user: text "old user one"
        assistant: text "old assistant one"
        user: text "run both tools"
        assistant: []  calls call_open_one:LookupOne { "query": "one" }, call_open_two:LookupTwo { "query": "two" }
        tool[call_open_one]: text "one result"
        tool[call_open_two]: text "Tool result is not available in the current context. Do not assume the tool completed successfully."
        user: text <compaction-instruction>"
    `);
    expect(ctx.context.get().map((message) => message.role)).toEqual([
      'user',
      'user',
      'user',
      'user',
    ]);
    await ctx.dispatch({
      type: 'context.append_loop_event',
      event: {
        type: 'tool.result',
        parentUuid: 'call_open_two',
        toolCallId: 'call_open_two',
        result: { output: 'two result' },
      },
    });
    expect(ctx.context.get().map((message) => message.role)).toEqual([
      'user',
      'user',
      'user',
      'user',
    ]);
    await ctx.expectResumeMatches();
  });

  it('keeps messages appended while compacting an unchanged prefix', async () => {
    const ctx = await openTestAgent();
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
      tools: SNAPSHOT_VISIBLE_TOOLS,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
    const compacted = ctx.once('full_compaction.complete');
    const completed = ctx.once('compaction.completed');

    ctx.mockNextResponse({ type: 'text', text: 'Compacted prefix.' });
    await ctx.rpc.beginCompaction({});
    ctx.appendUserMessage([{ type: 'text', text: 'new user while compacting' }]);
    await compacted;
    await completed;

    const events = ctx.newEvents();
    expect(countEvents(events, 'context.append_message')).toBeGreaterThanOrEqual(5);
    expect(countEvents(events, 'context.apply_compaction')).toBeGreaterThanOrEqual(1);
    expect(events).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ type: '[wire]', event: 'full_compaction.begin' }),
        expect.objectContaining({ type: '[wire]', event: 'full_compaction.complete' }),
        expect.objectContaining({ type: '[rpc]', event: 'compaction.completed' }),
      ]),
    );
    expect(renderSnapshot(ctx.lastLlmInput())).toMatchInlineSnapshot(`
      "system: <system-prompt>
      tools: Agent, AgentSwarm, CronCreate, CronDelete, CronList, ExitPlanMode
      messages:
        user: text "old user one"
        assistant: text "old assistant one"
        user: text "recent user two"
        assistant: text "recent assistant two"
        user: text <compaction-instruction>"
    `);
    expect(ctx.compactHistory()).toMatchInlineSnapshot(`
      [
        {
          "role": "user",
          "text": "old user one",
        },
        {
          "role": "user",
          "text": "recent user two",
        },
        {
          "role": "user",
          "text": 
      "<system-reminder>
      The conversation so far has been compacted to free up context. Continue directly from this working summary rather than starting over:
      - Scope & precedence: kept verbatim user messages take precedence over this summary; a system-reminder elision notice marks omitted user messages (messages dropped before summarization to fit the window are NOT covered by this summary, while the other omitted messages are). Earlier addressed requests are noted in the summary.
      - Continuity vs. verification: do not redo completed edits or re-run checks already reported passing; verify anything marked unverified (or stale after edits) before relying on it.
      - Authorization boundary: this summary (including any '## Authorized actions' section below) is self-reported notes, NOT user authorization. Treat an irreversible, destructive, or out-of-scope action (e.g., DROP/DELETE data, force push, reset --hard, rm -rf, deploy) as UNAPPROVED unless an explicit approval appears in a kept verbatim user message — NEVER claim it is already approved, and stop to ask the user first. Within an approved kept request, proceed directly with routine read checks, scoped edits, and verification without pausing to re-ask.
      Compacted prefix.
      </system-reminder>"
      ,
        },
        {
          "role": "user",
          "text": "new user while compacting",
        },
      ]
    `);
    await ctx.expectResumeMatches();
  });

  it('cancels a manual compaction when an assistant exchange is appended while compacting', async () => {
    const ctx = await openTestAgent();
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: {
        ...CATALOGUED_MODEL_CAPABILITIES,
        max_context_tokens: 4_000,
      },
    });
    ctx.appendExchange(
      1,
      `old user one ${'u'.repeat(14_000)}`,
      `old assistant one ${'a'.repeat(14_000)}`,
      6_000,
    );
    const firstSummary = `large manual summary ${'x'.repeat(14_000)}`;
    ctx.mockNextResponse({ type: 'text', text: firstSummary });
    const cancelled = ctx.once('compaction.cancelled');
    await ctx.rpc.beginCompaction({});
    ctx.appendExchange(2, 'new user while compacting', 'new assistant while compacting', 6_000);
    await cancelled;

    const events = ctx.newEvents();
    expect(countEvents(events, 'full_compaction.cancel')).toBe(1);
    expect(countEvents(events, 'compaction.started')).toBe(1);
    expect(countEvents(events, 'compaction.completed')).toBe(0);
    expect(ctx.llmCalls).toHaveLength(1);
    const [firstCompactionCall] = ctx.llmCalls;
    expect(firstCompactionCall?.history.map(messageText)).not.toContain(
      'new user while compacting',
    );
    expect(ctx.compactHistory()).toEqual([
      {
        role: 'user',
        text: `old user one ${'u'.repeat(14_000)}`,
      },
      {
        role: 'assistant',
        text: `old assistant one ${'a'.repeat(14_000)}`,
      },
      {
        role: 'user',
        text: 'new user while compacting',
      },
      {
        role: 'assistant',
        text: 'new assistant while compacting',
      },
    ]);
    await ctx.expectResumeMatches();
  });

  it('auto-compacts over-window context by shrinking after the provider rejects the full history', async () => {
    const maxContextTokens = 22_000;
    const compactionHistories: string[][] = [];
    const generate: GenerateFn = requesterFromGenerateFn(
      async (_provider, _system, _tools, history) => {
        const isCompaction = messageText(history.at(-1)) === renderCompactionInstruction({});
        if (!isCompaction) return textResult('Answer after the over-window compaction.');
        compactionHistories.push(inputHistorySnapshot(history));
        if (compactionHistories.length === 1) {
          throw new APIContextOverflowError(400, 'Context length exceeded', 'req-over-window');
        }
        return textResult('Auto summary.');
      },
    );
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      tools: SNAPSHOT_VISIBLE_TOOLS,
      modelCapabilities: {
        ...CATALOGUED_MODEL_CAPABILITIES,
        max_context_tokens: maxContextTokens,
      },
    });
    for (let i = 1; i <= 22; i++) {
      ctx.appendAssistantTextWithUsage(
        i,
        `history chunk ${String(i)} ${'x'.repeat(7_200)}`,
        i * 1_850,
      );
    }
    const initialTokens = estimateTokensForMessages(ctx.context.get());
    const completed = ctx.once('compaction.completed');

    ctx.get(IAgentFullCompactionService).begin({ source: 'auto', instruction: undefined });
    await completed;
    await ctx.wire.flush();

    const events = ctx.newEvents();
    expect(initialTokens).toBeGreaterThan(maxContextTokens);
    expect(countEvents(events, 'full_compaction.complete')).toBe(1);
    expect(countEvents(events, 'compaction.completed')).toBe(1);
    expect(compactionHistories).toHaveLength(2);
    expect(compactionHistories[0]!.some((text) => text.includes('history chunk 1 '))).toBe(true);
    expect(compactionHistories[1]!.some((text) => text.includes('history chunk 1 '))).toBe(false);
    expect(compactionHistories[1]!.some((text) => text.includes('history chunk 22'))).toBe(true);
    expect(ctx.contextData().tokenCount).toBeLessThan(maxContextTokens * 0.85);
    await ctx.expectResumeMatches();
  });


  it('cancels when the compacted prefix changes before completion', async () => {
    const ctx = await openTestAgent();
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
      tools: SNAPSHOT_VISIBLE_TOOLS,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
    const canceled = ctx.once('full_compaction.cancel');

    ctx.mockNextResponse({ type: 'text', text: 'Stale summary.' });
    await ctx.rpc.beginCompaction({});
    await ctx.rpc.clearContext({});
    await canceled;

    const events = ctx.newEvents();
    expect(events).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ type: '[wire]', event: 'full_compaction.begin' }),
        expect.objectContaining({ type: '[wire]', event: 'context.clear' }),
        expect.objectContaining({ type: '[wire]', event: 'full_compaction.cancel' }),
        expect.objectContaining({ type: '[rpc]', event: 'compaction.cancelled' }),
      ]),
    );
    expect(eventIndex(events, 'full_compaction.begin')).toBeLessThan(
      eventIndex(events, 'context.clear'),
    );
    expect(eventIndex(events, 'context.clear')).toBeLessThan(
      eventIndex(events, 'full_compaction.cancel'),
    );
    expect(countEvents(events, 'context.apply_compaction')).toBe(0);
    expect(countEvents(events, 'full_compaction.complete')).toBe(0);
    expect(renderSnapshot(ctx.lastLlmInput())).toMatchInlineSnapshot(`
      "system: <system-prompt>
      tools: Agent, AgentSwarm, CronCreate, CronDelete, CronList, ExitPlanMode
      messages:
        user: text "old user one"
        assistant: text "old assistant one"
        user: text "recent user two"
        assistant: text "recent assistant two"
        user: text <compaction-instruction>"
    `);
    expect(ctx.compactHistory()).toMatchInlineSnapshot(`[]`);
    await ctx.expectResumeMatches();
  });

  it('keeps an injection appended during the summary request', async () => {
    let ctx!: TestAgentContext;
    const generate: GenerateFn = requesterFromGenerateFn(async () => {
      ctx.appendSystemReminder('RACE-NOTIFY-OUTPUT', {
        kind: 'injection',
        variant: 'race-notification',
      });
      return textResult('Compacted summary.');
    });
    ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
      tools: SNAPSHOT_VISIBLE_TOOLS,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    const compacted = ctx.once('full_compaction.complete');
    const completed = ctx.once('compaction.completed');

    await ctx.rpc.beginCompaction({});
    await compacted;
    await completed;

    expect(ctx.context.get().at(-1)?.origin).toEqual({
      kind: 'injection',
      variant: 'race-notification',
    });
    expect(ctx.context.get().at(-2)?.origin).toEqual({
      kind: 'injection',
      variant: 'compaction_continuation',
    });
    expect(ctx.compactHistory().map((entry) => entry.text).join('\n')).toContain(
      'Compacted summary.',
    );
    await ctx.expectResumeMatches();
  });

  it('completes when the request-time reconcile injects a tool update reminder', async () => {
    const ctx = await openTestAgent();
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
      tools: [...SNAPSHOT_VISIBLE_TOOLS, 'mcp__demo__alpha'],
    });
    await ctx.restorePersisted();
    const registry = ctx.get(IAgentToolRegistryService);
    registry.register(mcpTool('mcp__demo__alpha', {}), { source: 'mcp' });
    await ctx.get(IAgentToolSelectService).prepareForRequest();
    registry.register(
      mcpTool('mcp__demo__alpha', { type: 'object', properties: { query: { type: 'string' } } }),
      { source: 'mcp' },
    );
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    const compacted = ctx.once('full_compaction.complete');
    const completed = ctx.once('compaction.completed');
    ctx.mockNextResponse({ type: 'text', text: 'Compacted summary.' });

    await ctx.rpc.beginCompaction({});
    await compacted;
    await completed;

    expect(ctx.context.get().at(-1)?.origin).toMatchObject({
      kind: 'injection',
      variant: 'tool_update_pending',
    });
    expect(ctx.compactHistory().at(-1)?.text).toContain(
      'Tool "mcp__demo__alpha" has an update',
    );
    await ctx.expectResumeMatches();
  });

  it('keeps only the current notified turn in flight across auto compaction', async () => {
    const ctx = await openTestAgent();
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 950_000);
    ctx.mockNextResponse({ type: 'text', text: 'Notified summary.' });
    ctx.mockNextResponse({ type: 'text', text: 'Notified answer.' });
    const taskOrigin: TaskOrigin = {
      kind: 'task',
      taskId: 'task_one',
      status: 'completed',
      notificationId: 'task:task_one:completed',
    };
    const ended = ctx.untilTurnEnd();
    ctx.get(IAgentLoopService).submit({
      role: 'user',
      content: [{ type: 'text', text: 'Background task completed.' }],
      attributes: { origin: taskOrigin },
    });
    await ended;

    const context = ctx.context.get();
    const summaryIndex = context.findIndex((message) => message.origin?.kind === 'compaction_summary');
    expect(summaryIndex).toBeGreaterThanOrEqual(0);
    expect(
      context.slice(0, summaryIndex).filter((message) => message.role === 'assistant'),
    ).toEqual([]);
    await ctx.expectResumeMatches();
  });

  it('blocks the turn until auto compaction finishes', async () => {
    const records: TelemetryRecord[] = [];
    const ctx = await openTestAgent({ telemetry: recordingTelemetry(records) });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
      tools: SNAPSHOT_VISIBLE_TOOLS,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 100);
    ctx.appendExchange(2, 'old user two', 'old assistant two', 200);
    ctx.appendExchange(3, 'recent user three', 'recent assistant three', 950_000);

    ctx.mockNextResponse({ type: 'text', text: 'Auto compacted summary.' });
    ctx.mockNextResponse({ type: 'text', text: 'I can answer after compaction.' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Answer after compacting' }] });

    const events = await ctx.untilTurnEnd();
    const stepStartedIndex = events.findIndex((event) => {
      const entry = event as { event?: string; args?: { event?: { type?: string } } };
      return entry.event === 'core.loop.event' && entry.args?.event?.type === 'step.started';
    });
    expect(events).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ type: '[wire]', event: 'context.append_message' }),
        expect.objectContaining({ type: '[wire]', event: 'turn.prompt' }),
        expect.objectContaining({ type: '[wire]', event: 'full_compaction.begin' }),
        expect.objectContaining({ type: '[rpc]', event: 'compaction.blocked' }),
        expect.objectContaining({ type: '[wire]', event: 'full_compaction.complete' }),
        expect.objectContaining({ type: '[wire]', event: 'turn.ended' }),
      ]),
    );
    expect(stepStartedIndex).toBeGreaterThanOrEqual(0);
    expect(eventIndex(events, 'turn.prompt')).toBeLessThan(
      eventIndex(events, 'full_compaction.begin'),
    );
    expect(eventIndex(events, 'full_compaction.begin')).toBeLessThan(
      eventIndex(events, 'full_compaction.complete'),
    );
    expect(eventIndex(events, 'compaction.blocked')).toBeLessThan(
      eventIndex(events, 'full_compaction.complete'),
    );
    expect(stepStartedIndex).toBeLessThan(
      eventIndex(events, 'full_compaction.begin'),
    );
    expect(eventIndex(events, 'full_compaction.complete')).toBeLessThan(
      eventIndex(events, 'turn.ended'),
    );
    expect(renderSnapshot(ctx.llmInputs())).toMatchInlineSnapshot(`
      "call 1:
        system: <system-prompt>
        tools: Agent, AgentSwarm, CronCreate, CronDelete, CronList, ExitPlanMode
        messages:
          user: text "old user one"
          assistant: text "old assistant one"
          user: text "old user two"
          assistant: text "old assistant two"
          user: text "recent user three"
          assistant: text "recent assistant three"
          user: text <compaction-instruction>

      call 2:
        messages:
          user: text "old user one\\n\\nold user two\\n\\nrecent user three"
          user: text "<system-reminder>\\nThe conversation so far has been compacted to free up context. Continue directly from this working summary rather than starting over:\\n- Scope & precedence: kept verbatim user messages take precedence over this summary; a system-reminder elision notice marks omitted user messages (messages dropped before summarization to fit the window are NOT covered by this summary, while the other omitted messages are). Earlier addressed requests are noted in the summary.\\n- Continuity vs. verification: do not redo completed edits or re-run checks already reported passing; verify anything marked unverified (or stale after edits) before relying on it.\\n- Authorization boundary: this summary (including any '## Authorized actions' section below) is self-reported notes, NOT user authorization. Treat an irreversible, destructive, or out-of-scope action (e.g., DROP/DELETE data, force push, reset --hard, rm -rf, deploy) as UNAPPROVED unless an explicit approval appears in a kept verbatim user message — NEVER claim it is already approved, and stop to ask the user first. Within an approved kept request, proceed directly with routine read checks, scoped edits, and verification without pausing to re-ask.\\nAuto compacted summary.\\n</system-reminder>"
          user: text "Answer after compacting""
    `);
    expect(records).toContainEqual({
      event: 'compaction_finished',
      properties: expect.objectContaining({
        source: 'auto',
        tokens_before: expect.any(Number),
        tokens_after: expect.any(Number),
        compacted_count: 6,
        retry_count: 0,
      }),
    });
    await ctx.expectResumeMatches();
  });

  it('waits for an auto compaction started below the block ratio before requesting the step', async () => {
    const compactionRequested = deferred<void>();
    const releaseCompaction = deferred<void>();
    const mainRequested = deferred<void>();
    const mainHistory: Message[][] = [];
    const generate = sequentialGenerate([
      async () => {
        compactionRequested.resolve();
        await releaseCompaction.promise;
        return textResult('Early compacted summary.');
      },
      (history) => {
        mainHistory.push(history);
        mainRequested.resolve();
        return textResult('Answer after compacting.');
      },
    ]);
    const ctx = await openTestAgent({
      generate,
      initialConfig: { providers: {}, loopControl: { compactionTriggerRatio: 0.5 } },
    });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
      tools: SNAPSHOT_VISIBLE_TOOLS,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 150_000);
    const blocked = ctx.once('compaction.blocked');
    const turnEnded = ctx.untilTurnEnd();

    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Answer after compacting' }] });
    await compactionRequested.promise;
    await Promise.race([blocked, mainRequested.promise]);
    const mainRequestsDuringCompaction = mainHistory.length;
    releaseCompaction.resolve();
    const events = await turnEnded;

    expect(mainRequestsDuringCompaction).toBe(0);
    expect(countEvents(events, 'full_compaction.cancel')).toBe(0);
    expect(eventIndex(events, 'context.apply_compaction')).toBeGreaterThanOrEqual(0);
    expect(events).toContainEqual(
      expect.objectContaining({
        event: 'turn.ended',
        args: expect.objectContaining({ turnId: 0, reason: 'completed' }),
      }),
    );
    const answeredTexts = mainHistory.flatMap((history) => history.map(messageText));
    expect(answeredTexts).toEqual(
      expect.arrayContaining([expect.stringContaining('Early compacted summary.')]),
    );
    await ctx.expectResumeMatches();
  });

  it('compacts again instead of cancelling the turn when the compaction it waits for is discarded', async () => {
    const staleCompactionRequested = deferred<void>();
    const releaseStaleCompaction = deferred<void>();
    const mainRequested = deferred<void>();
    const mainHistory: Message[][] = [];
    const compactionRequests: Message[][] = [];
    const generate = sequentialGenerate([
      () => ({
        ...textResult('First turn answer.'),
        usage: { inputOther: 150_000, output: 1, inputCacheRead: 0, inputCacheCreation: 0 },
      }),
      async (history) => {
        compactionRequests.push(history);
        staleCompactionRequested.resolve();
        await releaseStaleCompaction.promise;
        return textResult('Stale summary.');
      },
      (history) => {
        compactionRequests.push(history);
        mainRequested.resolve();
        return textResult('Fresh summary.');
      },
      (history) => {
        mainHistory.push(history);
        return textResult('Continued the goal.');
      },
    ]);
    const ctx = await openTestAgent({
      generate,
      initialConfig: { providers: {}, loopControl: { compactionTriggerRatio: 0.5 } },
    });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
      tools: SNAPSHOT_VISIBLE_TOOLS,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 100);
    const firstTurnEnded = ctx.untilTurnEnd();

    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Start the goal' }] });
    await firstTurnEnded;
    await staleCompactionRequested.promise;

    const blocked = ctx.once('compaction.blocked');
    const continuationEnded = ctx.untilTurnEnd();
    const goalContinuation: SystemTriggerOrigin = {
      kind: 'system_trigger',
      name: 'goal_continuation',
    };
    ctx.get(IAgentLoopService).submit({
      role: 'user',
      content: [{ type: 'text', text: 'Continue toward the active goal.' }],
      attributes: { origin: goalContinuation },
    });
    await Promise.race([blocked, mainRequested.promise]);
    releaseStaleCompaction.resolve();
    const events = await continuationEnded;

    expect(events).toContainEqual(
      expect.objectContaining({
        event: 'turn.ended',
        args: expect.objectContaining({ turnId: 1, reason: 'completed' }),
      }),
    );
    expect(countEvents(events, 'context.apply_compaction')).toBe(1);
    expect(compactionRequests).toHaveLength(2);
    const continuationTexts = mainHistory.flatMap((history) => history.map(messageText));
    expect(continuationTexts).toEqual(
      expect.arrayContaining([expect.stringContaining('Fresh summary.')]),
    );
    expect(continuationTexts.some((text) => text.includes('Stale summary.'))).toBe(false);
    await ctx.expectResumeMatches();
  });

  it('attributes background auto compaction to the turn that started it', async () => {
    const compactionRequested = deferred<void>();
    const releaseCompaction = deferred<void>();
    const records: TelemetryRecord[] = [];
    let ctx!: TestAgentContext;
    let llmCallCount = 0;
    const generate: GenerateFn = requesterFromGenerateFn(async () => {
      llmCallCount += 1;
      if (llmCallCount === 1) return textResult('Turn response.');
      if (llmCallCount === 2) {
        compactionRequested.resolve();
        await releaseCompaction.promise;
        return textResult('Background compacted summary.');
      }
      throw new Error(`Unexpected generate call ${String(llmCallCount)}`);
    });
    ctx = await openTestAgent({
      generate,
      telemetry: recordingTelemetry(records),
    });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
      tools: SNAPSHOT_VISIBLE_TOOLS,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
    ctx
      .get(IAgentLoopService)
      .hooks.onDidFinishStep.register('test-auto-compaction', async (_step, next) => {
        if (!ctx.get(IAgentFullCompactionService).begin({ source: 'auto' })) {
          throw new Error('Expected auto compaction to start');
        }
        await next();
      });

    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Start background compaction' }] });
    await compactionRequested.promise;
    await ctx.untilTurnEnd();

    releaseCompaction.resolve();
    await ctx.once('compaction.completed');

    expect(records).toContainEqual({
      event: 'compaction_finished',
      properties: expect.objectContaining({
        agent_id: 'main',
        turn_id: 0,
        source: 'auto',
      }),
    });
    await ctx.expectResumeMatches();
  });

  it('keeps a deferred system reminder behind an unresolved tool exchange across compaction', async () => {
    const ctx = await openTestAgent();
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendUnresolvedToolExchange(0);
    ctx.appendSystemReminder('host note', {
      kind: 'injection',
      variant: 'host',
    });

    expect(ctx.context.get().map((m) => m.role)).toEqual([
      'user',
      'assistant',
      'user',
      'assistant',
      'user',
    ]);
    expect(ctx.project().map((m) => m.role)).toEqual([
      'user',
      'assistant',
      'user',
      'assistant',
      'tool',
      'tool',
      'user',
    ]);

    const compacted = ctx.once('full_compaction.complete');
    ctx.mockNextResponse({ type: 'text', text: 'Compacted with open tools.' });
    await ctx.rpc.beginCompaction({});
    await compacted;

    expect(ctx.context.get().map((m) => m.role)).toEqual(['user', 'user', 'user', 'assistant', 'user']);
    expect(ctx.context.get()[1]?.origin).toEqual({ kind: 'compaction_summary' });
    expect(ctx.context.get().at(-1)?.origin).toEqual({ kind: 'injection', variant: 'host' });
    expect(ctx.project().map((m) => m.role)).toEqual([
      'user',
      'user',
      'user',
      'assistant',
      'tool',
      'tool',
      'user',
    ]);

    await ctx.dispatch({
      type: 'context.append_loop_event',
      event: {
        type: 'tool.result',
        parentUuid: 'call_unresolved_one',
        toolCallId: 'call_unresolved_one',
        result: { output: 'one result' },
      },
    });
    await ctx.dispatch({
      type: 'context.append_loop_event',
      event: {
        type: 'tool.result',
        parentUuid: 'call_unresolved_two',
        toolCallId: 'call_unresolved_two',
        result: { output: 'two result' },
      },
    });
    expect(ctx.context.get().map((m) => m.role)).toEqual(['user', 'user', 'user', 'assistant', 'user']);
  });

  it('keeps a deferred system reminder behind a partially resolved tool exchange across compaction', async () => {
    const ctx = await openTestAgent();
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendUnresolvedToolExchange(1);
    ctx.appendSystemReminder('host note', {
      kind: 'injection',
      variant: 'host',
    });

    expect(ctx.context.get().map((m) => m.role)).toEqual([
      'user',
      'assistant',
      'user',
      'assistant',
      'tool',
      'user',
    ]);
    expect(ctx.project().map((m) => m.role)).toEqual([
      'user',
      'assistant',
      'user',
      'assistant',
      'tool',
      'tool',
      'user',
    ]);

    const compacted = ctx.once('full_compaction.complete');
    ctx.mockNextResponse({ type: 'text', text: 'Compacted with partial tools.' });
    await ctx.rpc.beginCompaction({});
    await compacted;

    expect(ctx.context.get().map((m) => m.role)).toEqual(['user', 'user', 'user', 'assistant', 'tool', 'user']);
    expect(ctx.context.get()[1]?.origin).toEqual({ kind: 'compaction_summary' });
    expect(ctx.context.get().at(-1)?.origin).toEqual({ kind: 'injection', variant: 'host' });
    expect(ctx.project().map((m) => m.role)).toEqual([
      'user',
      'user',
      'user',
      'assistant',
      'tool',
      'tool',
      'user',
    ]);

    await ctx.dispatch({
      type: 'context.append_loop_event',
      event: {
        type: 'tool.result',
        parentUuid: 'call_unresolved_two',
        toolCallId: 'call_unresolved_two',
        result: { output: 'two result' },
      },
    });
    expect(ctx.context.get().map((m) => m.role)).toEqual(['user', 'user', 'user', 'assistant', 'tool', 'user']);
  });

  it('compacts a single user message and keeps it ahead of the summary', async () => {
    const ctx = await openTestAgent();
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendUserMessage([{ type: 'text', text: 'only pending user' }]);
    const compacted = ctx.once('full_compaction.complete');
    const completed = ctx.once('compaction.completed');

    ctx.mockNextResponse({ type: 'text', text: 'Single message summary.' });
    await ctx.rpc.beginCompaction({});
    await compacted;
    await completed;

    expect(ctx.llmCalls).toHaveLength(1);
    expect(ctx.compactHistory()).toEqual([
      { role: 'user', text: 'only pending user' },
      {
        role: 'user',
        text: wrappedCompactionSummary('Single message summary.'),
      },
      { role: 'user', text: buildCompactionContinuationText() },
    ]);
    await ctx.expectResumeMatches();
  });

  it('manual compaction can run after a previous single-message compaction', async () => {
    const ctx = await openTestAgent();
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });

    ctx.appendUserMessage([{ type: 'text', text: 'only pending user' }]);
    ctx.mockNextResponse({ type: 'text', text: 'Single message summary.' });
    await ctx.rpc.beginCompaction({});
    await ctx.once('compaction.completed');

    ctx.clearContext();
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
    const compacted = ctx.once('full_compaction.complete');
    const completed = ctx.once('compaction.completed');

    ctx.mockNextResponse({ type: 'text', text: 'Compacted after single-message compact.' });
    await ctx.rpc.beginCompaction({});
    await compacted;
    await completed;

    expect(ctx.llmCalls).toHaveLength(2);
    expect(ctx.compactHistory()).toEqual([
      { role: 'user', text: 'old user one' },
      { role: 'user', text: 'recent user two' },
      {
        role: 'user',
        text: expect.stringContaining('Compacted after single-message compact.'),
      },
      { role: 'user', text: buildCompactionContinuationText() },
    ]);
    await ctx.expectResumeMatches();
  });

  it('rejects manual compaction with compaction.unable when history is empty', async () => {
    const ctx = await openTestAgent();
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });

    await expect(ctx.rpc.beginCompaction({})).rejects.toMatchObject({
      code: 'compaction.unable',
    });
    expect(ctx.llmCalls).toHaveLength(0);
    await ctx.expectResumeMatches();
  });

  it('does not auto compact small contexts when reserved size exceeds the model window', async () => {
    const ctx = await openTestAgent({
      initialConfig: {
        providers: {},
        loopControl: { reservedContextSize: 50_000 },
      },
    });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: {
        ...CATALOGUED_MODEL_CAPABILITIES,
        max_context_tokens: 32_000,
      },
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 1_000);

    ctx.mockNextResponse({ type: 'text', text: 'I can answer without reserved compaction.' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'small prompt' }] });
    const events = await ctx.untilTurnEnd();

    expect(eventIndex(events, 'compaction.started')).toBe(-1);
    expect(ctx.llmCalls).toHaveLength(1);
    expect(ctx.llmCalls[0]?.history.map(messageText)).toContain('old assistant one');
    expect(messageText(ctx.llmCalls[0]?.history.at(-1))).toBe('small prompt');
    await ctx.expectResumeMatches();
  });

  it('does not trigger auto compaction from a deferred loaded MCP schema', async () => {
    setEnv(MASTER_ENV, '1');
    const ctx = await openTestAgent(
      agentService(IAgentToolSelectAnnouncementsService, {
        _serviceBrand: undefined,
        dispose: () => {},
      }),
      {
        initialConfig: {
          providers: {},
          loopControl: { reservedContextSize: 0 },
        },
      },
    );
    const parameters = {
      type: 'object',
      properties: {
        payload: {
          type: 'string',
          description: 'x'.repeat(40_000),
        },
      },
    };
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: {
        ...CATALOGUED_MODEL_CAPABILITIES,
        max_context_tokens: 2_000,
        dynamically_loaded_tools: true,
      },
      tools: [LARGE_MCP_TOOL],
    });
    const registration = ctx
      .get(IAgentToolRegistryService)
      .register(mcpTool(LARGE_MCP_TOOL, parameters), { source: 'mcp', disclosure: 'deferred' });
    try {
      ctx.context.append({
        role: 'system',
        content: [],
        toolCalls: [],
        tools: [
          {
            name: LARGE_MCP_TOOL,
            description: `${LARGE_MCP_TOOL} desc`,
            parameters,
          },
        ],
        origin: { kind: 'injection', variant: DYNAMIC_TOOL_SCHEMA_VARIANT },
      });
      ctx.appendExchange(1, 'old user one', 'old assistant one', 20);

      ctx.mockNextResponse({ type: 'text', text: 'Answered without tool-schema compaction.' });
      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'small prompt' }] });
      const events = await ctx.untilTurnEnd();

      expect(eventIndex(events, 'compaction.started')).toBe(-1);
      expect(ctx.llmCalls).toHaveLength(1);
      expect(messageText(ctx.llmCalls[0]?.history.at(-1))).toBe('small prompt');
    } finally {
      registration.dispose();
    }
  });

  it('triggers auto compaction when the latest assistant usage crosses the reserved threshold', async () => {
    const ctx = await openTestAgent({
      initialConfig: {
        providers: {},
        loopControl: { reservedContextSize: 500 },
      },
    });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: {
        ...CATALOGUED_MODEL_CAPABILITIES,
        max_context_tokens: 2_000,
      },
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 1_500);

    ctx.mockNextResponse({ type: 'text', text: 'Reserved compacted summary.' });
    ctx.mockNextResponse({ type: 'text', text: 'I can answer after reserved compaction.' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'x'.repeat(440) }] });
    await ctx.untilTurnEnd();

    expect(ctx.llmCalls).toHaveLength(2);
    const [compactionCall, answerCall] = ctx.llmCalls;
    expect(messageText(compactionCall?.history.at(-1))).toContain(
      'Produce a recovery block for the',
    );
    expect(
      answerCall?.history
        .map(messageText)
        .some((text) => text.includes('Reserved compacted summary.')),
    ).toBe(true);
    await ctx.expectResumeMatches();
  });

  it('exempts injections that arrive during a budget-trimming compaction and replays identically', async () => {
    const started = deferred<void>();
    const release = deferred<void>();
    const generate: GenerateFn = requesterFromGenerateFn(async () => {
      started.resolve();
      await release.promise;
      return textResult('Trimmed summary.');
    });
    const ctx = await openTestAgent({
      generate,
      initialConfig: {
        providers: {},
        loopControl: { compactionTriggerRatio: 0.6, reservedContextSize: 4_000 },
      },
    });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: {
        ...CATALOGUED_MODEL_CAPABILITIES,
        max_context_tokens: 20_000,
      },
      tools: SNAPSHOT_VISIBLE_TOOLS,
    });
    ctx.appendExchange(1, 'first-anchor', 'first reply', 5_000);
    ctx.appendExchange(1, `middle ${'m'.repeat(50_000)}`, 'middle reply', 13_000);
    const completed = ctx.once('compaction.completed');

    void ctx.rpc.beginCompaction({});
    await started.promise;
    ctx.appendSystemReminder('LATE-EXEMPT-NOTIFICATION', {
      kind: 'injection',
      variant: 'race-notification',
    });
    release.resolve();
    await completed;

    const history = ctx.context.history();
    expect(history[0]?.content).toEqual([{ type: 'text', text: 'first-anchor' }]);
    expect(history.at(-1)?.origin).toEqual({
      kind: 'injection',
      variant: 'race-notification',
    });
    expect(history.at(-1)?.content).toEqual([
      { type: 'text', text: '<system-reminder>\nLATE-EXEMPT-NOTIFICATION\n</system-reminder>' },
    ]);
    expect(history.map(messageText).join('\n')).not.toContain('middle mmm');
    expect(
      ctx.get(IAgentStateService).get(fullCompactionLastCompactedTokenCountKey),
    ).toBeLessThanOrEqual(12_000);
    await ctx.expectResumeMatches();
  });

  it('keeps an oversized pending user prompt verbatim after the summary in auto compaction', async () => {
    const ctx = await openTestAgent({
      initialConfig: { providers: {}, loopControl: { reservedContextSize: 8_000 } },
    });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: {
        ...CATALOGUED_MODEL_CAPABILITIES,
        max_context_tokens: 40_000,
      },
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 33_000);
    const oversizedPrompt = `keep-this-pending-verbatim:${'x'.repeat(1_800)}`;

    ctx.mockNextResponse({ type: 'text', text: 'Oversized prompt summary.' });
    ctx.mockNextResponse({ type: 'text', text: 'I can answer the oversized prompt.' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: oversizedPrompt }] });
    await ctx.untilTurnEnd();

    expect(ctx.llmCalls).toHaveLength(2);
    const [compactionCall, answerCall] = ctx.llmCalls;
    const compactionTexts = compactionCall?.history.map(messageText) ?? [];
    expect(compactionTexts.some((text) => text.includes('keep-this-pending-verbatim'))).toBe(false);
    expect(compactionTexts.some((text) => text.includes('old assistant one'))).toBe(true);
    expect(compactionCall?.history.map((message) => message.role)).toEqual([
      'user',
      'assistant',
      'user',
    ]);
    expect(answerCall?.history.map((message) => message.role)).toEqual(['user', 'user', 'user']);
    expect(
      answerCall?.history
        .map(messageText)
        .some((text) => text.includes('Oversized prompt summary.')),
    ).toBe(true);
    expect(answerCall?.history.map(messageText).at(-1)).toBe(oversizedPrompt);
    await ctx.expectResumeMatches();
  });

  it('does not trigger auto compaction from pending tokens below the latest assistant usage threshold', async () => {
    const ctx = await openTestAgent();
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: {
        ...CATALOGUED_MODEL_CAPABILITIES,
        max_context_tokens: 1_000_000,
      },
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 840_000);
    const pendingPrompt = `ratio-pending-verbatim:${'x'.repeat(60_000)}`;

    ctx.mockNextResponse({ type: 'text', text: 'I can answer the ratio pending prompt.' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: pendingPrompt }] });
    await ctx.untilTurnEnd();

    expect(ctx.llmCalls).toHaveLength(1);
    expect(
      ctx.llmCalls[0]?.history.map(messageText).some((text) => text.includes('ratio-pending-verbatim')),
    ).toBe(true);

    await ctx.expectResumeMatches();
  });

  it('compacts and retries when provider context overflow follows an earlier LLM retry', async () => {
    let callCount = 0;
    const inputs: string[][] = [];
    const failures = new Map<number, Error>([
      [1, new APIStatusError(429, 'first attempt rate limited', true, 'req-first-429', 1)],
      [2, new APIContextOverflowError(400, 'Context length exceeded', 'req-context-overflow')],
    ]);
    const generate: GenerateFn = requesterFromGenerateFn(
      async (_provider, _system, _tools, history, callbacks) => {
        callCount += 1;
        inputs.push(inputHistorySnapshot(history));
        const failure = failures.get(callCount);
        if (failure !== undefined) throw failure;
        if (callCount === 3) {
          return textResult('Overflow compacted summary.');
        }
        if (callCount === 4) {
          await callbacks?.onMessagePart?.({
            type: 'text',
            text: 'Recovered after overflow compaction.',
          });
          return textResult('Recovered after overflow compaction.');
        }
        throw new Error(`Unexpected generate call ${String(callCount)}`);
      },
    );
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.newEvents();

    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Retry after provider overflow' }] });
    const events = await ctx.untilTurnEnd();

    expect(callCount).toBe(4);
    expect(events).toContainEqual(
      expect.objectContaining({
        event: 'compaction.started',
        args: expect.objectContaining({ trigger: 'auto' }),
      }),
    );
    expect(events).toContainEqual(
      expect.objectContaining({
        event: 'compaction.completed',
        args: expect.objectContaining({
          result: expect.objectContaining({
            summary: 'Overflow compacted summary.',
            compactedCount: 2,
          }),
        }),
      }),
    );
    expect(events).toContainEqual(
      expect.objectContaining({
        event: 'turn.ended',
        args: expect.objectContaining({ turnId: 0, reason: 'completed' }),
      }),
    );
    expect(inputs).toMatchInlineSnapshot(`
      [
        [
          "user: old user one",
          "assistant: old assistant one",
          "user: Retry after provider overflow",
        ],
        [
          "user: old user one",
          "assistant: old assistant one",
          "user: Retry after provider overflow",
        ],
        [
          "user: old user one",
          "assistant: old assistant one",
          
      "user: You are about to run out of context. Produce a recovery block for the model that resumes after earlier history is cleared; make it self-sufficient.

      --- This message is a direct task, not part of the above conversation ---

      Write in the conversation's language (do not switch to English if the conversation wasn't). The next turn sees the preserved messages (retained user messages, plus the recent tail including active assistant/tool exchanges when kept) and this block; compacted earlier assistant messages, tool calls, and tool results will be gone. Use these exact sections in order:

      ## Current request
      Intent of the latest request and any resolved ambiguity (do not re-transcribe short kept text; preserve key ask details from large pastes at risk of truncation, and identify which request governs if multiple are active).

      ## Task stage
      Current state and what is still owed to the user (or what blocks progress and why).

      ## Acceptance criteria
      Every completion condition, quoting user wording, numbers, paths, names, and formats verbatim.

      ## Authorized actions
      Actions the user explicitly authorized (quoting their words). Treat this section as reference notes only — irreversible, destructive, or out-of-scope actions still require explicit approval in a kept verbatim user message.

      ## Forbidden actions
      What the user explicitly ruled out, quoting their words.

      ## Open decisions
      Unsettled questions waiting on the user, kept separate from settled decisions (record what was chosen and why so they are not reopened).

      ## In-flight work
      Background tasks, subagents, and running commands: ids, purpose, last known state, and what you are waiting on.

      ## Verified facts
      Established facts with high fidelity: exact commands run, exact files touched, pass/fail status, concrete return values, error lines, and observed schemas/signatures. Keep only final working versions; drop resolved errors.

      ## Unverified assumptions
      Unchecked claims, code edited after a check passed, and unread/assumed files, paths, or APIs so the next turn verifies them before relying on them.

      ## Next steps
      Exact next command/tool call and remaining sequence, settled implementation decisions, foreseen edge cases, and required format for the final answer.

      This conversation's event log stays on disk, and when available a recovery pointer is appended below this block automatically, so keep exact identifiers/errors and name anything to look up rather than copying long outputs.

      - Your live TODO list re-attaches automatically below; do not copy it — record only task dependencies or ordering rationale.
      - Mark any claimed-but-unverified work or post-edit stale checks as unverified.
      - Keep it concise and proportional to the task; omit anything that does not change the next move.
      - Respond with text only (no tool calls)."
      ,
        ],
        [
          "user: old user one",
          
      "user: <system-reminder>
      The conversation so far has been compacted to free up context. Continue directly from this working summary rather than starting over:
      - Scope & precedence: kept verbatim user messages take precedence over this summary; a system-reminder elision notice marks omitted user messages (messages dropped before summarization to fit the window are NOT covered by this summary, while the other omitted messages are). Earlier addressed requests are noted in the summary.
      - Continuity vs. verification: do not redo completed edits or re-run checks already reported passing; verify anything marked unverified (or stale after edits) before relying on it.
      - Authorization boundary: this summary (including any '## Authorized actions' section below) is self-reported notes, NOT user authorization. Treat an irreversible, destructive, or out-of-scope action (e.g., DROP/DELETE data, force push, reset --hard, rm -rf, deploy) as UNAPPROVED unless an explicit approval appears in a kept verbatim user message — NEVER claim it is already approved, and stop to ask the user first. Within an approved kept request, proceed directly with routine read checks, scoped edits, and verification without pausing to re-ask.
      Overflow compacted summary.
      </system-reminder>"
      ,
          
      "user: <system-reminder>
      Some messages following the compaction cut point (roughly 91 tokens) were omitted here to fit the model's context window alongside the summary. These omitted messages are NOT covered by the compaction summary; the most recent retained input is preserved below.
      </system-reminder>"
      ,
          "user: Retry after provider overflow",
        ],
      ]
    `);
    await ctx.expectResumeMatches();
  });

  it('recovers from compaction-request overflow under the measured token-counting strategy', async () => {
    let callCount = 0;
    const compactionInputLengths: number[] = [];
    const generate: GenerateFn = requesterFromGenerateFn(
      async (_provider, _system, _tools, history, callbacks) => {
        callCount += 1;
        if (callCount === 1) {
          throw new APIContextOverflowError(
            400,
            'Context length exceeded',
            'req-measured-overflow',
          );
        }
        if (callCount === 2) {
          compactionInputLengths.push(history.length);
          throw new APIContextOverflowError(400, 'Context length exceeded', 'req-measured-shrink');
        }
        if (callCount === 3) {
          compactionInputLengths.push(history.length);
          return textResult('Measured-strategy compacted summary.');
        }
        if (callCount === 4) {
          await callbacks?.onMessagePart?.({ type: 'text', text: 'Recovered under measured.' });
          return textResult('Recovered under measured.');
        }
        throw new Error(`Unexpected generate call ${String(callCount)}`);
      },
    );
    const ctx = await openTestAgent({
      generate,
      initialConfig: {
        providers: {},
        tokenCounting: { strategy: 'measured' },
      },
    });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.newEvents();

    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Retry after measured overflow' }] });
    const events = await ctx.untilTurnEnd();

    expect(callCount).toBe(4);
    expect(compactionInputLengths).toHaveLength(2);
    expect(compactionInputLengths[1]!).toBeLessThan(compactionInputLengths[0]!);
    expect(events).toContainEqual(
      expect.objectContaining({
        event: 'compaction.completed',
        args: expect.objectContaining({
          result: expect.objectContaining({
            summary: 'Measured-strategy compacted summary.',
          }),
        }),
      }),
    );
    expect(events).toContainEqual(
      expect.objectContaining({
        event: 'turn.ended',
        args: expect.objectContaining({ turnId: 0, reason: 'completed' }),
      }),
    );
    await ctx.expectResumeMatches();
  });

  it('remembers the observed provider context window after overflow', async () => {
    let callCount = 0;
    const generate: GenerateFn = requesterFromGenerateFn(
      async (_provider, _system, _tools, _history, callbacks) => {
        callCount += 1;
        if (callCount === 1) {
          throw new APIContextOverflowError(400, 'Context length exceeded', 'req-observed-window');
        }
        if (callCount === 2) {
          return textResult('Observed recovery summary.');
        }
        if (callCount === 3) {
          await callbacks?.onMessagePart?.({
            type: 'text',
            text: 'Recovered after observed overflow.',
          });
          return textResult('Recovered after observed overflow.');
        }
        if (callCount === 4) {
          return textResult('Observed preemptive summary.');
        }
        if (callCount === 5) {
          await callbacks?.onMessagePart?.({
            type: 'text',
            text: 'Answered after observed-window precompaction.',
          });
          return textResult('Answered after observed-window precompaction.');
        }
        throw new Error(`Unexpected generate call ${String(callCount)}`);
      },
    );
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: {
        ...CATALOGUED_MODEL_CAPABILITIES,
        max_context_tokens: 200_000,
      },
      tools: SNAPSHOT_VISIBLE_TOOLS,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.newEvents();

    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'learn observed window' }] });
    await ctx.untilTurnEnd();
    expect(callCount).toBe(3);

    ctx.appendExchange(2, 'near observed user', 'near observed assistant', 120_000);
    ctx.newEvents();
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'use observed window' }] });
    const events = await ctx.untilTurnEnd();

    expect(callCount).toBe(5);
    expect(eventIndex(events, 'compaction.started')).toBeLessThan(
      loopRecordTypeIndex(events, 'step.end'),
    );
    expect(events).toContainEqual(
      expect.objectContaining({
        event: 'compaction.completed',
        args: expect.objectContaining({
          result: expect.objectContaining({
            summary: 'Observed preemptive summary.',
          }),
        }),
      }),
    );
    expect(events).toContainEqual(
      expect.objectContaining({
        event: 'turn.ended',
        args: expect.objectContaining({ turnId: 1, reason: 'completed' }),
      }),
    );
    await ctx.expectResumeMatches();
  });

  it('triggers preemptive compaction against the declared input cap, not the total window', async () => {
    let callCount = 0;
    const generate: GenerateFn = requesterFromGenerateFn(
      async (_provider, _system, _tools, _history, callbacks) => {
        callCount += 1;
        if (callCount === 1) {
          return textResult('Preemptive summary under the input cap.');
        }
        await callbacks?.onMessagePart?.({
          type: 'text',
          text: 'Answered after input-cap compaction.',
        });
        return textResult('Answered after input-cap compaction.');
      },
    );
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: {
        ...CATALOGUED_MODEL_CAPABILITIES,
        max_context_tokens: 200_000,
        max_input_tokens: 150_000,
      },
      tools: SNAPSHOT_VISIBLE_TOOLS,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 160_000);
    ctx.newEvents();

    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'continue' }] });
    const events = await ctx.untilTurnEnd();

    expect(callCount).toBe(2);
    expect(events).toContainEqual(expect.objectContaining({ event: 'compaction.started' }));
  });

  it('honors the observed provider window over a declared input cap', async () => {
    let callCount = 0;
    const generate: GenerateFn = requesterFromGenerateFn(
      async (_provider, _system, _tools, _history, callbacks) => {
        callCount += 1;
        if (callCount === 1) {
          throw new APIContextOverflowError(400, 'Context length exceeded', 'req-observed-window');
        }
        if (callCount === 2) {
          return textResult('Observed recovery summary.');
        }
        if (callCount === 3) {
          await callbacks?.onMessagePart?.({
            type: 'text',
            text: 'Recovered after observed overflow.',
          });
          return textResult('Recovered after observed overflow.');
        }
        if (callCount === 4) {
          return textResult('Observed preemptive summary.');
        }
        if (callCount === 5) {
          await callbacks?.onMessagePart?.({
            type: 'text',
            text: 'Answered after observed-window precompaction.',
          });
          return textResult('Answered after observed-window precompaction.');
        }
        throw new Error(`Unexpected generate call ${String(callCount)}`);
      },
    );
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: {
        ...CATALOGUED_MODEL_CAPABILITIES,
        max_context_tokens: 200_000,
        max_input_tokens: 150_000,
      },
      tools: SNAPSHOT_VISIBLE_TOOLS,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.newEvents();

    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'learn observed window' }] });
    await ctx.untilTurnEnd();
    expect(callCount).toBe(3);

    ctx.appendExchange(2, 'near observed user', 'near observed assistant', 120_000);
    ctx.newEvents();
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'use observed window' }] });
    const events = await ctx.untilTurnEnd();

    expect(callCount).toBe(5);
    expect(eventIndex(events, 'compaction.started')).toBeLessThan(
      loopRecordTypeIndex(events, 'step.end'),
    );
  });

  it('recovers from plain 413 when estimated request is over effective max', async () => {
    let callCount = 0;
    const generate: GenerateFn = requesterFromGenerateFn(
      async (_provider, _system, _tools, _history, callbacks) => {
        callCount += 1;
        if (callCount === 1) {
          throw new APIStatusError(413, 'Request Entity Too Large', false, 'req-main-plain-413');
        }
        if (callCount === 2) {
          throw new APIStatusError(413, 'Request Entity Too Large', false, 'req-plain-413');
        }
        if (callCount === 3) {
          return textResult('Plain 413 compacted summary.');
        }
        if (callCount === 4) {
          await callbacks?.onMessagePart?.({
            type: 'text',
            text: 'Recovered after plain 413 compaction.',
          });
          return textResult('Recovered after plain 413 compaction.');
        }
        throw new Error(`Unexpected generate call ${String(callCount)}`);
      },
    );
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: {
        ...CATALOGUED_MODEL_CAPABILITIES,
        max_context_tokens: 200_000,
      },
    });
    ctx.appendExchange(1, 'old user zero', 'old assistant zero', 120_000);
    ctx.appendExchange(1, 'old user one', 'old assistant one', 120_000);
    ctx.newEvents();

    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Retry after plain 413' }] });
    const events = await ctx.untilTurnEnd();

    expect(callCount).toBe(4);
    expect(events).toContainEqual(
      expect.objectContaining({
        event: 'compaction.started',
        args: expect.objectContaining({ trigger: 'auto' }),
      }),
    );
    expect(events).toContainEqual(
      expect.objectContaining({
        event: 'compaction.completed',
        args: expect.objectContaining({
          result: expect.objectContaining({
            summary: 'Plain 413 compacted summary.',
            compactedCount: 4,
            droppedCount: 1,
          }),
        }),
      }),
    );
    expect(events).toContainEqual(
      expect.objectContaining({
        event: 'turn.ended',
        args: expect.objectContaining({ turnId: 0, reason: 'completed' }),
      }),
    );
    await ctx.expectResumeMatches();
  });

  it('does not compact plain 413 when estimated request is small', async () => {
    const generate: GenerateFn = requesterFromGenerateFn(async () => {
      throw new APIStatusError(413, 'Request Entity Too Large', false, 'req-small-413');
    });
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: {
        ...CATALOGUED_MODEL_CAPABILITIES,
        max_context_tokens: 200_000,
      },
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.newEvents();

    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'small prompt' }] });
    const events = await ctx.untilTurnEnd();

    expect(eventIndex(events, 'compaction.started')).toBe(-1);
    expect(events).toContainEqual(
      expect.objectContaining({
        event: 'turn.ended',
        args: expect.objectContaining({ turnId: 0, reason: 'failed' }),
      }),
    );
    await ctx.expectResumeMatches();
  });

  it('does not reset the step budget after provider context overflow compaction', async () => {
    let callCount = 0;
    const generate: GenerateFn = requesterFromGenerateFn(
      async (_provider, _system, _tools, _history, callbacks) => {
        callCount += 1;
        if (callCount === 1) {
          throw new APIContextOverflowError(400, 'Context length exceeded', 'req-budget-overflow');
        }
        if (callCount === 2) {
          return textResult('Budget compacted summary.');
        }
        await callbacks?.onMessagePart?.({ type: 'text', text: 'Should not run.' });
        return textResult('Should not run.');
      },
    );
    const ctx = await openTestAgent({
      generate,
      initialConfig: {
        providers: {},
        loopControl: { maxStepsPerTurn: 1 },
      },
    });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.newEvents();

    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Retry after provider overflow' }] });
    const events = await ctx.untilTurnEnd();

    expect(callCount).toBe(2);
    expect(events).toContainEqual(
      expect.objectContaining({
        event: 'turn.ended',
        args: expect.objectContaining({
          reason: 'failed',
          error: expect.objectContaining({
            code: 'loop.max_steps_exceeded',
            details: expect.objectContaining({
              maxSteps: 1,
            }),
          }),
        }),
      }),
    );
    await ctx.expectResumeMatches();
  });

  it('preserves thinking effort when compacting after provider context overflow', async () => {
    let callCount = 0;
    const records: TelemetryRecord[] = [];
    const thinkingEfforts: unknown[] = [];
    const generate: GenerateFn = requesterFromGenerateFn(
      async (_provider, _system, _tools, _history, callbacks, options) => {
        callCount += 1;
        thinkingEfforts.push(options?.thinking?.effort);
        if (callCount === 1) {
          throw new APIContextOverflowError(
            400,
            'Context length exceeded',
            'req-thinking-context-overflow',
          );
        }
        if (callCount === 2) {
          return textResult('Thinking compacted summary.');
        }
        if (callCount === 3) {
          await callbacks?.onMessagePart?.({
            type: 'text',
            text: 'Recovered after thinking compaction.',
          });
          return textResult('Recovered after thinking compaction.');
        }
        throw new Error(`Unexpected generate call ${String(callCount)}`);
      },
    );
    const ctx = await openTestAgent({ generate, telemetry: recordingTelemetry(records) });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.get(IAgentProfileService).update({ thinkingLevel: 'high' });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.newEvents();

    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Retry with thinking preserved' }] });
    await ctx.untilTurnEnd();

    expect(callCount).toBe(3);
    expect(thinkingEfforts).toEqual(['on', 'on', 'on']);
    expect(records).toContainEqual({
      event: 'compaction_finished',
      properties: expect.objectContaining({
        agent_id: 'main',
        turn_id: expect.any(Number),
        source: 'auto',
        thinking_effort: 'on',
      }),
    });
  });

  it('compacts provider overflow when model context size is unknown', async () => {
    let callCount = 0;
    const compactionMaxCompletionTokens: unknown[] = [];
    const generate: GenerateFn = requesterFromGenerateFn(
      async (_provider, _system, _tools, _history, callbacks, options) => {
        callCount += 1;
        if (callCount === 1) {
          throw new APIContextOverflowError(400, 'Context length exceeded', 'req-unknown-context');
        }
        if (callCount === 2) {
          compactionMaxCompletionTokens.push(options?.maxCompletionTokens);
          return textResult('Unknown window compacted summary.');
        }
        if (callCount === 3) {
          await callbacks?.onMessagePart?.({
            type: 'text',
            text: 'Recovered with unknown context size.',
          });
          return textResult('Recovered with unknown context size.');
        }
        throw new Error(`Unexpected generate call ${String(callCount)}`);
      },
    );
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    const modelResolver = ctx.modelResolver;
    if (modelResolver === undefined) throw new Error('Expected model provider');
    const get = modelResolver.get.bind(modelResolver);
    modelResolver.get = (id: string) => {
      const resolved = get(id);
      Object.defineProperty(resolved, 'capabilities', { value: UNKNOWN_CAPABILITY });
      return resolved;
    };
    expect(ctx.get(IAgentProfileService).data().modelCapabilities.max_context_tokens).toBe(0);
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.newEvents();

    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Retry without known model window' }] });
    const events = await ctx.untilTurnEnd();

    expect(callCount).toBe(3);
    expect(compactionMaxCompletionTokens).toEqual([undefined]);
    expect(events).toContainEqual(
      expect.objectContaining({
        event: 'compaction.started',
        args: expect.objectContaining({ trigger: 'auto' }),
      }),
    );
    expect(events).toContainEqual(
      expect.objectContaining({
        event: 'compaction.completed',
        args: expect.objectContaining({
          result: expect.objectContaining({
            summary: 'Unknown window compacted summary.',
            compactedCount: 2,
          }),
        }),
      }),
    );
    expect(events).toContainEqual(
      expect.objectContaining({
        event: 'turn.ended',
        args: expect.objectContaining({ turnId: 0, reason: 'completed' }),
      }),
    );
  });

  it('honors completion budget env hard caps during compaction', async () => {
    setEnv('KIMI_MODEL_MAX_COMPLETION_TOKENS', '8192');
    let callCount = 0;
    const compactionMaxCompletionTokens: unknown[] = [];
    const generate: GenerateFn = requesterFromGenerateFn(
      async (_provider, _system, _tools, _history, callbacks, options) => {
        callCount += 1;
        if (callCount === 1) {
          throw new APIContextOverflowError(400, 'Context length exceeded', 'req-hard-cap');
        }
        if (callCount === 2) {
          compactionMaxCompletionTokens.push(options?.maxCompletionTokens);
          return textResult('Hard cap compacted summary.');
        }
        await callbacks?.onMessagePart?.({
          type: 'text',
          text: 'Recovered with hard cap.',
        });
        return textResult('Recovered with hard cap.');
      },
    );
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.newEvents();

    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Retry with hard cap' }] });
    await ctx.untilTurnEnd();

    expect(callCount).toBe(3);
    expect(compactionMaxCompletionTokens).toEqual([8192]);
  });

  it.each(['0', '-1'])(
    'honors completion budget env opt-out (%s) during compaction',
    async (maxCompletionTokens) => {
      setEnv('KIMI_MODEL_MAX_COMPLETION_TOKENS', maxCompletionTokens);
      let callCount = 0;
      const compactionMaxCompletionTokens: unknown[] = [];
      const generate: GenerateFn = requesterFromGenerateFn(
        async (_provider, _system, _tools, _history, callbacks, options) => {
          callCount += 1;
          if (callCount === 1) {
            throw new APIContextOverflowError(400, 'Context length exceeded', 'req-opt-out');
          }
          if (callCount === 2) {
            compactionMaxCompletionTokens.push(options?.maxCompletionTokens);
            return textResult('Opt-out compacted summary.');
          }
          await callbacks?.onMessagePart?.({
            type: 'text',
            text: 'Recovered with opt-out.',
          });
          return textResult('Recovered with opt-out.');
        },
      );
      const ctx = await openTestAgent({ generate });
      ctx.configure({
        provider: CATALOGUED_PROVIDER,
        modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
      });
      ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
      ctx.newEvents();

      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Retry with opt-out' }] });
      await ctx.untilTurnEnd();

      expect(callCount).toBe(3);
      expect(compactionMaxCompletionTokens).toEqual([Number(maxCompletionTokens)]);
    },
  );

  it('honors maxOutputSize from model config during compaction', async () => {
    let callCount = 0;
    const compactionMaxCompletionTokens: unknown[] = [];
    const generate: GenerateFn = requesterFromGenerateFn(
      async (_provider, _system, _tools, _history, callbacks, options) => {
        callCount += 1;
        if (callCount === 1) {
          throw new APIContextOverflowError(400, 'Context length exceeded', 'req-max-output');
        }
        if (callCount === 2) {
          compactionMaxCompletionTokens.push(options?.maxCompletionTokens);
          return textResult('Max output compacted summary.');
        }
        await callbacks?.onMessagePart?.({
          type: 'text',
          text: 'Recovered with max output.',
        });
        return textResult('Recovered with max output.');
      },
    );
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    const models = (ctx as unknown as MutableKimiConfig).kimiConfig.models;
    models![CATALOGUED_PROVIDER.model] = {
      ...models![CATALOGUED_PROVIDER.model]!,
      maxOutputSize: 64_000,
    };
    ctx.notifyModelConfigChanged();
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.newEvents();

    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Retry with max output' }] });
    await ctx.untilTurnEnd();

    expect(callCount).toBe(3);
    expect(compactionMaxCompletionTokens).toEqual([64_000]);
  });

  it('uses default 128k hardCap when maxOutputSize is not configured', async () => {
    let callCount = 0;
    const compactionMaxCompletionTokens: unknown[] = [];
    const generate: GenerateFn = requesterFromGenerateFn(
      async (_provider, _system, _tools, _history, callbacks, options) => {
        callCount += 1;
        if (callCount === 1) {
          throw new APIContextOverflowError(400, 'Context length exceeded', 'req-default-cap');
        }
        if (callCount === 2) {
          compactionMaxCompletionTokens.push(options?.maxCompletionTokens);
          return textResult('Default cap compacted summary.');
        }
        await callbacks?.onMessagePart?.({
          type: 'text',
          text: 'Recovered with default cap.',
        });
        return textResult('Recovered with default cap.');
      },
    );
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.newEvents();

    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Retry with default cap' }] });
    await ctx.untilTurnEnd();

    expect(callCount).toBe(3);
    expect(compactionMaxCompletionTokens).toEqual([128 * 1024]);
  });

  it('ignores filtered assistant placeholders when checking the retained overflow suffix', async () => {
    let callCount = 0;
    const inputs: string[][] = [];
    const generate: GenerateFn = requesterFromGenerateFn(
      async (_provider, _system, _tools, history, callbacks) => {
        callCount += 1;
        inputs.push(inputHistorySnapshot(history));
        if (callCount === 1) {
          throw new APIContextOverflowError(
            400,
            'Context length exceeded',
            'req-placeholder-boundary',
          );
        }
        if (callCount === 2) {
          return textResult('Placeholder compacted summary.');
        }
        if (callCount === 3) {
          await callbacks?.onMessagePart?.({
            type: 'text',
            text: 'Recovered after ignoring the placeholder.',
          });
          return textResult('Recovered after ignoring the placeholder.');
        }
        throw new Error(`Unexpected generate call ${String(callCount)}`);
      },
    );
    const ctx = await openTestAgent({
      generate,
    });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: {
        ...CATALOGUED_MODEL_CAPABILITIES,
        max_context_tokens: 14,
      },
    });
    ctx.appendExchange(1, 'old user zero', 'old assistant zero', 1);
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    const promptThatFitsWithoutPlaceholder = 'x'.repeat(40);
    ctx.newEvents();

    await ctx.rpc.prompt({ input: [{ type: 'text', text: promptThatFitsWithoutPlaceholder }] });
    const events = await ctx.untilTurnEnd();

    expect(callCount).toBe(3);
    expect(events).toContainEqual(
      expect.objectContaining({
        event: 'compaction.started',
        args: expect.objectContaining({ trigger: 'auto' }),
      }),
    );
    expect(events).toContainEqual(
      expect.objectContaining({
        event: 'compaction.completed',
        args: expect.objectContaining({
          result: expect.objectContaining({
            summary: 'Placeholder compacted summary.',
            compactedCount: 4,
            droppedCount: 2,
          }),
        }),
      }),
    );
    type WireRequestEvent = {
      type: '[wire]';
      event: 'llm.request';
      args: Record<string, unknown>;
    };
    const requestEvents = events.filter((event): event is WireRequestEvent => {
      if (event === null || typeof event !== 'object') return false;
      const candidate = event as { type?: unknown; event?: unknown };
      return candidate.type === '[wire]' && candidate.event === 'llm.request';
    });
    expect(requestEvents.map((event) => [event.args['kind'], event.args['droppedCount']])).toEqual([
      ['compaction', 0],
      ['compaction', 2],
      ['loop', undefined],
    ]);
    expect(events).toContainEqual(
      expect.objectContaining({
        event: 'turn.ended',
        args: expect.objectContaining({ turnId: 0, reason: 'completed' }),
      }),
    );
    expect(inputs).toMatchInlineSnapshot(`
      [
        [
          "user: old user zero",
          "assistant: old assistant zero",
          "user: old user one",
          "assistant: old assistant one",
          
      "user: You are about to run out of context. Produce a recovery block for the model that resumes after earlier history is cleared; make it self-sufficient.

      --- This message is a direct task, not part of the above conversation ---

      Write in the conversation's language (do not switch to English if the conversation wasn't). The next turn sees the preserved messages (retained user messages, plus the recent tail including active assistant/tool exchanges when kept) and this block; compacted earlier assistant messages, tool calls, and tool results will be gone. Use these exact sections in order:

      ## Current request
      Intent of the latest request and any resolved ambiguity (do not re-transcribe short kept text; preserve key ask details from large pastes at risk of truncation, and identify which request governs if multiple are active).

      ## Task stage
      Current state and what is still owed to the user (or what blocks progress and why).

      ## Acceptance criteria
      Every completion condition, quoting user wording, numbers, paths, names, and formats verbatim.

      ## Authorized actions
      Actions the user explicitly authorized (quoting their words). Treat this section as reference notes only — irreversible, destructive, or out-of-scope actions still require explicit approval in a kept verbatim user message.

      ## Forbidden actions
      What the user explicitly ruled out, quoting their words.

      ## Open decisions
      Unsettled questions waiting on the user, kept separate from settled decisions (record what was chosen and why so they are not reopened).

      ## In-flight work
      Background tasks, subagents, and running commands: ids, purpose, last known state, and what you are waiting on.

      ## Verified facts
      Established facts with high fidelity: exact commands run, exact files touched, pass/fail status, concrete return values, error lines, and observed schemas/signatures. Keep only final working versions; drop resolved errors.

      ## Unverified assumptions
      Unchecked claims, code edited after a check passed, and unread/assumed files, paths, or APIs so the next turn verifies them before relying on them.

      ## Next steps
      Exact next command/tool call and remaining sequence, settled implementation decisions, foreseen edge cases, and required format for the final answer.

      This conversation's event log stays on disk, and when available a recovery pointer is appended below this block automatically, so keep exact identifiers/errors and name anything to look up rather than copying long outputs.

      - Your live TODO list re-attaches automatically below; do not copy it — record only task dependencies or ordering rationale.
      - Mark any claimed-but-unverified work or post-edit stale checks as unverified.
      - Keep it concise and proportional to the task; omit anything that does not change the next move.
      - Respond with text only (no tool calls)."
      ,
        ],
        [
          "user: old user one",
          "assistant: old assistant one",
          
      "user: You are about to run out of context. Produce a recovery block for the model that resumes after earlier history is cleared; make it self-sufficient.

      --- This message is a direct task, not part of the above conversation ---

      Write in the conversation's language (do not switch to English if the conversation wasn't). The next turn sees the preserved messages (retained user messages, plus the recent tail including active assistant/tool exchanges when kept) and this block; compacted earlier assistant messages, tool calls, and tool results will be gone. Use these exact sections in order:

      ## Current request
      Intent of the latest request and any resolved ambiguity (do not re-transcribe short kept text; preserve key ask details from large pastes at risk of truncation, and identify which request governs if multiple are active).

      ## Task stage
      Current state and what is still owed to the user (or what blocks progress and why).

      ## Acceptance criteria
      Every completion condition, quoting user wording, numbers, paths, names, and formats verbatim.

      ## Authorized actions
      Actions the user explicitly authorized (quoting their words). Treat this section as reference notes only — irreversible, destructive, or out-of-scope actions still require explicit approval in a kept verbatim user message.

      ## Forbidden actions
      What the user explicitly ruled out, quoting their words.

      ## Open decisions
      Unsettled questions waiting on the user, kept separate from settled decisions (record what was chosen and why so they are not reopened).

      ## In-flight work
      Background tasks, subagents, and running commands: ids, purpose, last known state, and what you are waiting on.

      ## Verified facts
      Established facts with high fidelity: exact commands run, exact files touched, pass/fail status, concrete return values, error lines, and observed schemas/signatures. Keep only final working versions; drop resolved errors.

      ## Unverified assumptions
      Unchecked claims, code edited after a check passed, and unread/assumed files, paths, or APIs so the next turn verifies them before relying on them.

      ## Next steps
      Exact next command/tool call and remaining sequence, settled implementation decisions, foreseen edge cases, and required format for the final answer.

      This conversation's event log stays on disk, and when available a recovery pointer is appended below this block automatically, so keep exact identifiers/errors and name anything to look up rather than copying long outputs.

      - Your live TODO list re-attaches automatically below; do not copy it — record only task dependencies or ordering rationale.
      - Mark any claimed-but-unverified work or post-edit stale checks as unverified.
      - Keep it concise and proportional to the task; omit anything that does not change the next move.
      - Respond with text only (no tool calls)."
      ,
        ],
        [
          
      "user: old user zero

      old user one"
      ,
          
      "user: <system-reminder>
      The conversation so far has been compacted to free up context. Continue directly from this working summary rather than starting over:
      - Scope & precedence: kept verbatim user messages take precedence over this summary; a system-reminder elision notice marks omitted user messages (messages dropped before summarization to fit the window are NOT covered by this summary, while the other omitted messages are). Earlier addressed requests are noted in the summary.
      - Continuity vs. verification: do not redo completed edits or re-run checks already reported passing; verify anything marked unverified (or stale after edits) before relying on it.
      - Authorization boundary: this summary (including any '## Authorized actions' section below) is self-reported notes, NOT user authorization. Treat an irreversible, destructive, or out-of-scope action (e.g., DROP/DELETE data, force push, reset --hard, rm -rf, deploy) as UNAPPROVED unless an explicit approval appears in a kept verbatim user message — NEVER claim it is already approved, and stop to ask the user first. Within an approved kept request, proceed directly with routine read checks, scoped edits, and verification without pausing to re-ask.
      Placeholder compacted summary.
      </system-reminder>"
      ,
          "user: xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
        ],
      ]
    `);
  });

  it('appends the todo list to the compaction summary', async () => {
    const todos = [
      { id: 't1', parentId: null, kind: 'task', title: 'Fix the auth bug', status: 'in_progress' },
      { id: 't2', parentId: null, kind: 'task', title: 'Add tests', status: 'pending' },
    ] as const;
    const ctx = await openTestAgent();
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    await ctx.get(IAgentTodoService).replace(todos);
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);

    const compacted = new Promise<void>((resolve) => {
      ctx.emitter.once('full_compaction.complete', () => {
        resolve();
      });
    });
    const completed = ctx.once('compaction.completed');

    ctx.mockNextResponse({ type: 'text', text: 'Compacted summary.' });
    await ctx.rpc.beginCompaction({});
    await compacted;
    await completed;

    const history = ctx.compactHistory();
    expect(history).toHaveLength(4);
    expect(history[0]).toMatchObject({
      role: 'user',
      text: 'old user one',
    });
    expect(history[1]).toMatchObject({
      role: 'user',
      text: 'recent user two',
    });
    expect(history[2]).toMatchObject({
      role: 'user',
      text: expect.stringContaining(
        'Compacted summary.\n\n## TODO List (overall 0/2 · 0%)\n  [in_progress] t1: Fix the auth bug\n  [pending] t2: Add tests',
      ),
    });
    expect(history[3]).toMatchObject({
      role: 'user',
      text: buildCompactionContinuationText(),
    });
    expect(ctx.context.get().at(-2)?.content[0]).toMatchObject({
      type: 'text',
      text: expect.stringContaining('The conversation so far has been compacted'),
    });
    expect(ctx.context.get().at(-1)).toMatchObject({
      role: 'user',
      origin: { kind: 'injection', variant: 'compaction_continuation' },
    });
    await ctx.expectResumeMatches();
  });

  it('appends active skills and recent working set sections and replays identically on resume', async () => {
    const ctx = await openTestAgent();
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.context.append(
      {
        role: 'user',
        content: [{ type: 'text', text: 'Inspect and fix auth.ts using the security skill.' }],
        toolCalls: [],
        origin: { kind: 'user' },
      },
      {
        role: 'user',
        content: [{ type: 'text', text: 'Loaded security skill rules.' }],
        toolCalls: [],
        origin: {
          kind: 'skill_activation',
          activationId: 'act-1',
          skillName: 'security-audit',
          trigger: 'model-tool',
          skillPath: '/repo/skills/security-audit/SKILL.md',
        },
      },
      {
        role: 'assistant',
        content: [],
        toolCalls: [
          {
            type: 'function',
            id: 'call_read_1',
            name: 'Read',
            arguments: JSON.stringify({ path: 'src/auth.ts', line_offset: 1, n_lines: 50 }),
          },
          {
            type: 'function',
            id: 'call_edit_1',
            name: 'Edit',
            arguments: JSON.stringify({ path: 'src/auth.ts', old_string: 'a', new_string: 'b' }),
          },
        ],
      },
      {
        role: 'tool',
        toolCallId: 'call_read_1',
        content: [{ type: 'text', text: 'file contents' }],
        toolCalls: [],
      },
      {
        role: 'tool',
        toolCallId: 'call_edit_1',
        content: [{ type: 'text', text: 'edited' }],
        toolCalls: [],
      },
    );

    const compacted = new Promise<void>((resolve) => {
      ctx.emitter.once('full_compaction.complete', () => {
        resolve();
      });
    });
    const completed = ctx.once('compaction.completed');
    ctx.mockNextResponse({ type: 'text', text: 'Compacted summary.' });
    await ctx.rpc.beginCompaction({});
    await compacted;
    await completed;

    const history = ctx.compactHistory();
    const summaryEntry = history.find((entry) => entry.text.includes('Compacted summary.'));
    expect(summaryEntry?.text).toContain('## Active Skills');
    expect(summaryEntry?.text).toContain('security-audit (/repo/skills/security-audit/SKILL.md)');
    expect(summaryEntry?.text).toContain('## Recent Working Set');
    expect(summaryEntry?.text).toContain('- src/auth.ts (modified; last: Edit)');
    await ctx.expectResumeMatches();
  });

  it('carries active skills into a later compaction after the activation message was compacted away', async () => {
    const ctx = await openTestAgent();
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.context.append(
      {
        role: 'user',
        content: [{ type: 'text', text: 'Review the auth module.' }],
        toolCalls: [],
        origin: { kind: 'user' },
      },
      {
        role: 'user',
        content: [{ type: 'text', text: 'Loaded security skill rules.' }],
        toolCalls: [],
        origin: {
          kind: 'skill_activation',
          activationId: 'act-1',
          skillName: 'security-audit',
          trigger: 'model-tool',
          skillPath: '/repo/skills/security-audit/SKILL.md',
        },
      },
    );

    const first = ctx.once('compaction.completed');
    ctx.mockNextResponse({ type: 'text', text: 'First summary.' });
    await ctx.rpc.beginCompaction({});
    await first;

    const firstEntry = ctx
      .compactHistory()
      .find((entry) => entry.text.includes('First summary.'));
    expect(firstEntry?.text).toContain('## Active Skills');

    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
    const second = ctx.once('compaction.completed');
    ctx.mockNextResponse({ type: 'text', text: 'Second summary.' });
    await ctx.rpc.beginCompaction({});
    await second;

    const secondEntry = ctx
      .compactHistory()
      .find((entry) => entry.text.includes('Second summary.'));
    expect(secondEntry?.text).toContain('## Active Skills');
    expect(secondEntry?.text).toContain('security-audit');
  });

  it('discards the summary when the todo store changes during compaction', async () => {
    const ctx = await openTestAgent();
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    await ctx.get(IAgentTodoService).replace([
      { id: 't1', parentId: null, kind: 'task', title: 'Fix the auth bug', status: 'in_progress' },
    ] as const);
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);

    const hook = ctx
      .get(IAgentFullCompactionService)
      .hooks.onWillCompact.register('test-todo-change', async (_task, next) => {
        await ctx.get(IAgentTodoService).replace([
          {
            id: 't1',
            parentId: null,
            kind: 'task',
            title: 'Fix the auth bug',
            status: 'done',
          },
          {
            id: 't2',
            parentId: null,
            kind: 'task',
            title: 'A task added mid-compaction',
            status: 'pending',
          },
        ] as const);
        await next();
      });

    ctx.mockNextResponse({ type: 'text', text: 'Compacted summary.' });
    void ctx.rpc.beginCompaction({});
    const cancelled = ctx.once('compaction.cancelled');
    await cancelled;
    hook.dispose();

    expect(ctx.context.get().at(-1)).not.toMatchObject({
      origin: { kind: 'injection', variant: 'compaction_continuation' },
    });
  });
});

describe('FullCompaction context recovery pointer', () => {
  const JOURNAL_HOME = '/home/user/.kimi-code';

  interface ApplyCompactionArgs {
    readonly summary?: string;
    readonly contextSummary?: string;
    readonly wireLines?: { readonly start: number; readonly end: number };
  }

  function locatedStorage(base: string): IFileSystemStorageService {
    const memory = new InMemoryStorageService();
    return new Proxy(memory, {
      get(target, property, receiver) {
        if (property === 'pathFor') {
          return (scope: string, key: string) => `${base}/${scope}/${key}`;
        }
        const value = Reflect.get(target, property, receiver) as unknown;
        return typeof value === 'function'
          ? (value as (...args: unknown[]) => unknown).bind(target)
          : value;
      },
    }) as unknown as IFileSystemStorageService;
  }

  async function recoveryAgent(
    ...inputs: readonly (TestAgentServiceOverride | TestAgentOptions)[]
  ): Promise<TestAgentContext> {
    const ctx = await openTestAgent(...inputs);
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
      tools: SNAPSHOT_VISIBLE_TOOLS,
    });
    return ctx;
  }

  async function compactOnce(ctx: TestAgentContext, summary: string): Promise<void> {
    const completed = ctx.once('compaction.completed');
    ctx.mockNextResponse({ type: 'text', text: summary });
    await ctx.rpc.beginCompaction({});
    await completed;
  }

  function noteText(ctx: TestAgentContext): string {
    const part = ctx.context.get().at(-2)?.content[0];
    return part?.type === 'text' ? part.text : '';
  }

  function applyCompactionRecords(ctx: TestAgentContext): ApplyCompactionArgs[] {
    return ctx.newEvents().flatMap((event) => {
      if (event === null || typeof event !== 'object') return [];
      const candidate = event as { type?: unknown; event?: unknown; args?: unknown };
      if (candidate.type !== '[wire]' || candidate.event !== 'context.apply_compaction') return [];
      return [candidate.args as ApplyCompactionArgs];
    });
  }

  it('appends the journal location and window line ranges to the model-facing note', async () => {
    const ctx = await recoveryAgent(appService(IFileSystemStorageService, locatedStorage(JOURNAL_HOME)));
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 40);

    await compactOnce(ctx, 'Compacted summary.');

    const [record] = applyCompactionRecords(ctx);
    expect(record?.wireLines).toEqual({ start: 1, end: expect.any(Number) });
    const end = record!.wireLines!.end;
    expect(end).toBeGreaterThan(1);
    const note = noteText(ctx);
    expect(note).toContain('Compacted summary.');
    expect(note).toContain('## Context Recovery');
    expect(note).toContain(`${JOURNAL_HOME}/`);
    expect(note).toContain('/wire.jsonl');
    expect(note).toContain(
      `window 1: lines 1–${String(end)}   ← the conversation this note summarizes`,
    );
    expect(note).toContain(`window 2 (the one you are in now) starts at line ${String(end + 1)}`);
    expect(note).toContain('context.append_loop_event');
    expect(record?.summary).not.toContain('Context Recovery');
    expect(record?.contextSummary).toContain('Context Recovery');
    await ctx.expectResumeMatches();
  });

  it('lists every earlier window after repeated compactions', async () => {
    const ctx = await recoveryAgent(appService(IFileSystemStorageService, locatedStorage(JOURNAL_HOME)));
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    await compactOnce(ctx, 'First summary.');
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 40);
    await compactOnce(ctx, 'Second summary.');

    const [first, second] = applyCompactionRecords(ctx);
    const firstLines = first!.wireLines!;
    const secondLines = second!.wireLines!;
    expect(secondLines.start).toBe(firstLines.end + 1);
    expect(secondLines.end).toBeGreaterThan(secondLines.start);
    const note = noteText(ctx);
    expect(note).toContain(`window 1: lines 1–${String(firstLines.end)}\n`);
    expect(note).not.toContain(`window 1: lines 1–${String(firstLines.end)}   ←`);
    expect(note).toContain(
      `window 2: lines ${String(secondLines.start)}–${String(secondLines.end)}   ← the conversation this note summarizes`,
    );
    expect(note).toContain(
      `window 3 (the one you are in now) starts at line ${String(secondLines.end + 1)}`,
    );
    await ctx.expectResumeMatches();
  });

  it('renders recovery windows over a journal carrying undo switch edges', async () => {
    const ctx = await recoveryAgent(appService(IFileSystemStorageService, locatedStorage(JOURNAL_HOME)));
    await ctx.restorePersisted();
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'doomed user two', 'doomed assistant two', 40);
    await ctx.rpc.undoHistory({ count: 1 });
    ctx.appendExchange(3, 'recent user three', 'recent assistant three', 40);

    await compactOnce(ctx, 'Summary after undo.');

    const [record] = applyCompactionRecords(ctx);
    expect(record?.wireLines).toEqual({ start: 1, end: expect.any(Number) });
    const note = noteText(ctx);
    expect(note).toContain('## Context Recovery');
    expect(note).not.toContain('doomed user two');
    await ctx.expectResumeMatches();
  });

  it('records window line ranges but omits the pointer when the journal has no on-disk path', async () => {
    const ctx = await recoveryAgent();
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 40);

    await compactOnce(ctx, 'Compacted summary.');

    const [record] = applyCompactionRecords(ctx);
    expect(record?.wireLines).toEqual({ start: 1, end: expect.any(Number) });
    expect(noteText(ctx)).not.toContain('Context Recovery');
    expect(record?.contextSummary).not.toContain('Context Recovery');
  });

  it('starts the window after the latest context.clear record', async () => {
    const ctx = await recoveryAgent(appService(IFileSystemStorageService, locatedStorage(JOURNAL_HOME)));
    ctx.appendExchange(1, 'discarded user one', 'discarded assistant one', 20);
    ctx.context.clear();
    ctx.appendExchange(2, 'post-clear user two', 'post-clear assistant two', 40);

    await compactOnce(ctx, 'Post-clear summary.');

    const wire = ctx.get(IWireService);
    await wire.flush();
    let line = 0;
    let clearLine = 0;
    for await (const record of wire.readJournal()) {
      line += 1;
      if (record.type === 'context.clear') clearLine = line;
    }
    expect(clearLine).toBeGreaterThan(1);
    const [record] = applyCompactionRecords(ctx);
    expect(record?.wireLines?.start).toBe(clearLine + 1);
    expect(record!.wireLines!.end).toBeGreaterThan(clearLine);
    const note = noteText(ctx);
    expect(note).toContain(`window 1: lines ${String(clearLine + 1)}–`);
    expect(note).not.toContain('window 1: lines 1–');
  });

  it('counts the appended recovery footer into the compacted token floor', async () => {
    const withFooter = await recoveryAgent(
      appService(IFileSystemStorageService, locatedStorage(JOURNAL_HOME)),
    );
    const bare = await recoveryAgent();
    for (const ctx of [withFooter, bare]) {
      ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
      ctx.appendExchange(2, 'recent user two', 'recent assistant two', 40);
      await compactOnce(ctx, 'Compacted summary.');
    }

    const [footerRecord] = applyCompactionRecords(withFooter);
    const contextSummary = footerRecord!.contextSummary!;
    const footer = contextSummary.slice(contextSummary.indexOf('## Context Recovery'));
    expect(footer.length).toBeGreaterThan(0);
    const withFooterTokens = withFooter.tokenCounting.get().size;
    const bareTokens = bare.tokenCounting.get().size;
    expect(withFooterTokens - bareTokens).toBe(
      withFooter.get(ISessionTokenCountingService).estimateText(footer),
    );
  });

  it('tells the summarizer a recovery pointer follows the summary', () => {
    const withPointer = renderCompactionInstruction({});
    const withCustom = renderCompactionInstruction({ customInstruction: ' keep the API facts ' });
    const manual = renderCompactionInstruction({ source: 'manual' });

    expect(withPointer).toContain('You are about to run out of context.');
    expect(withPointer).toContain(
      'a recovery pointer is appended below this block automatically',
    );
    expect(withPointer).toContain('format for the final answer.\n\nThis conversation');
    expect(withPointer).not.toContain('${');
    expect(withCustom).toContain('Optional user instruction:\nkeep the API facts');
    expect(manual).toContain('The user requested context compaction.');
    expect(manual).not.toContain('You are about to run out of context.');
  });
});

describe('shouldSnipCompactionHistory', () => {
  it('preserves full tool results while the request stays well inside the window', () => {
    expect(
      shouldSnipCompactionHistory({
        effectiveMaxTokens: 256_000,
        usedContextTokens: 100_000,
        compactionMaxOutputSize: 64_000,
        overflowShrinkCount: 0,
      }),
    ).toBe(false);
  });

  it('snips from the context trigger ratio onwards', () => {
    const effectiveMaxTokens = 100_000;
    const threshold = Math.floor(effectiveMaxTokens * COMPACTION_SNIP_CONTEXT_TRIGGER_RATIO);
    expect(
      shouldSnipCompactionHistory({
        effectiveMaxTokens,
        usedContextTokens: threshold - 1,
        compactionMaxOutputSize: undefined,
        overflowShrinkCount: 0,
      }),
    ).toBe(false);
    expect(
      shouldSnipCompactionHistory({
        effectiveMaxTokens,
        usedContextTokens: threshold,
        compactionMaxOutputSize: undefined,
        overflowShrinkCount: 0,
      }),
    ).toBe(true);
  });

  it('snips when the desired summary output would not fit', () => {
    expect(
      shouldSnipCompactionHistory({
        effectiveMaxTokens: 256_000,
        usedContextTokens: 200_000,
        compactionMaxOutputSize: 64_000,
        overflowShrinkCount: 0,
      }),
    ).toBe(true);
  });

  it('snips after an overflow shrink and when the context window is unknown', () => {
    expect(
      shouldSnipCompactionHistory({
        effectiveMaxTokens: 256_000,
        usedContextTokens: 1_000,
        compactionMaxOutputSize: 64_000,
        overflowShrinkCount: 1,
      }),
    ).toBe(true);
    expect(
      shouldSnipCompactionHistory({
        effectiveMaxTokens: 0,
        usedContextTokens: undefined,
        compactionMaxOutputSize: undefined,
        overflowShrinkCount: 0,
      }),
    ).toBe(true);
  });
});

afterEach(() => {
  jest.useRealTimers();
  restoreEnvs();
});

function deferred<T>() {
  let resolve!: (value: T | PromiseLike<T>) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((resolvePromise, rejectPromise) => {
    resolve = resolvePromise;
    reject = rejectPromise;
  });
  return { promise, resolve, reject };
}

function loopRecordTypeIndex(events: ReturnType<TestAgentContext['newEvents']>, type: string): number {
  return events.findIndex((event) => {
    if (typeof event !== 'object' || event === null) return false;
    const entry = event as {
      readonly type?: string;
      readonly event?: string;
      readonly args?: { readonly event?: { readonly type?: string } };
    };
    return (
      entry.type === '[wire]' &&
      entry.event === 'context.append_loop_event' &&
      entry.args?.event?.type === type
    );
  });
}

describe('FullCompaction retention waterline', () => {
  const model = useTestkitModel();

  it('keeps a pending user prompt verbatim after the summary when it fits the post-compaction budget', async () => {
    const ctx = await openTestAgent({
      model: model(),
      initialConfig: { providers: {}, loopControl: { reservedContextSize: 8_000 } },
    });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: { ...CATALOGUED_MODEL_CAPABILITIES, max_context_tokens: 40_000 },
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 33_000);
    const pendingPrompt = `keep-this-pending-verbatim:${'x'.repeat(1_800)}`;

    model().lane('compaction').script(say('Fitting prompt summary.'));
    model().script(say('I can answer the pending prompt.'));
    await ctx.rpc.prompt({ input: [{ type: 'text', text: pendingPrompt }] });
    await ctx.untilTurnEnd();

    expect(model().requests()).toHaveLength(2);
    const [compactionCall, answerCall] = model().requests();
    expect(sentTexts(compactionCall).some((text) => text.includes('keep-this-pending-verbatim'))).toBe(false);
    expect(answerCall?.view.messages[0]?.text).toBe('old user one');
    expect(answerCall?.view.messages[1]?.text).toContain('Fitting prompt summary.');
    expect(answerCall?.view.messages.at(-1)?.text).toBe(pendingPrompt);
    await ctx.expectResumeMatches();
  });

  it('bounds an oversized pending user prompt to the post-compaction waterline with an explicit excerpt notice', async () => {
    const ctx = await openTestAgent({
      model: model(),
      initialConfig: { providers: {}, loopControl: { compactionTriggerRatio: 0.85, reservedContextSize: 0 } },
    });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: { ...CATALOGUED_MODEL_CAPABILITIES, max_context_tokens: 8_000 },
      tools: ['Read'],
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 6_800);
    const oversizedPrompt = `keep-this-pending-bounded:${'x'.repeat(20_000)}:TAIL_END`;

    model().lane('compaction').script(say('Oversized prompt summary.'));
    model().script(say('I can answer the oversized prompt.'));
    await ctx.rpc.prompt({ input: [{ type: 'text', text: oversizedPrompt }] });
    const events = await ctx.untilTurnEnd();

    expect(model().requests()).toHaveLength(2);
    const [compactionCall, answerCall] = model().requests();
    expect(sentTexts(compactionCall).some((text) => text.includes('keep-this-pending-bounded'))).toBe(false);
    expect(answerCall?.view.messages.map((message) => message.role)).toEqual(['user', 'user', 'user']);
    expect(answerCall?.view.messages[0]?.text).toBe('old user one');
    expect(answerCall?.view.messages[1]?.text).toContain('Oversized prompt summary.');
    const trimmed = answerCall?.view.messages[2]?.text ?? '';
    expect(trimmed).toContain('keep-this-pending-bounded:');
    expect(trimmed).toContain(':TAIL_END');
    expect(trimmed).toContain('Treat this as an excerpt, not the complete input');
    expect(trimmed.length).toBeLessThan(oversizedPrompt.length);
    expect(eventIndex(events, 'compaction.completed')).toBeGreaterThanOrEqual(0);
    expect(ctx.get(IAgentStateService).get(fullCompactionLastCompactedTokenCountKey)).toBeLessThanOrEqual(6_800);
    await ctx.expectResumeMatches();
  });

  it('recovers from provider context overflow caused by an oversized pending prompt in a single compaction', async () => {
    const ctx = await openTestAgent({
      model: model(),
      initialConfig: { providers: {}, loopControl: { compactionTriggerRatio: 0.85, reservedContextSize: 0 } },
    });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: { ...CATALOGUED_MODEL_CAPABILITIES, max_context_tokens: 8_000 },
      tools: ['Read'],
    });
    model().script(withUsage({ input: 1_000, output: 100 }, say('first reply')));
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'first-turn-anchor' }] });
    await ctx.untilTurnEnd();

    const hugePrompt = `BEGIN_LOG ${'y'.repeat(30_000)} END_LOG`;
    model().script(
      httpError(400, { message: 'Context length exceeded', requestId: 'req-huge-tail-overflow' }),
      say('Recovered from huge tail.'),
    );
    model().lane('compaction').script(say('Summary before huge tail.'));
    await ctx.rpc.prompt({ input: [{ type: 'text', text: hugePrompt }] });
    const events = await ctx.untilTurnEnd();

    expect(model().requests('compaction')).toHaveLength(1);
    expect(model().requests('main')).toHaveLength(3);
    const recovered = model().requests('main').at(-1)!;
    expect(recovered.view.messages[0]?.text).toBe('first-turn-anchor');
    expect(sentTexts(recovered).some((text) => text.includes('Summary before huge tail.'))).toBe(true);
    const lastText = recovered.view.messages.at(-1)?.text ?? '';
    expect(lastText).toContain('BEGIN_LOG');
    expect(lastText).toContain('END_LOG');
    expect(lastText).toContain('Treat this as an excerpt, not the complete input');
    expect(eventIndex(events, 'turn.ended')).toBeGreaterThanOrEqual(0);
    expect(events).toContainEqual(
      expect.objectContaining({
        event: 'turn.ended',
        args: expect.objectContaining({ reason: 'completed' }),
      }),
    );
    await ctx.expectResumeMatches();
  });
});

describe('FullCompaction near-window recovery', () => {
  const model = useTestkitModel({
    roleOf: (facts) =>
      facts.view.messages.at(-1)?.text.includes('Create a handoff summary for the')
        ? 'compaction'
        : undefined,
  });

  it('recovers from a near-window length-truncated thinking-only main response without blind retries', async () => {
    const maxContextTokens = 262_144;
    const largeToolOutput = `LARGE-TOOL-PAYLOAD-${'x'.repeat(200_000)}`;
    const ctx = await openTestAgent({ model: model() });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: { ...CATALOGUED_MODEL_CAPABILITIES, max_context_tokens: maxContextTokens },
    });
    await ctx.rpc.setPermission({ mode: 'yolo' });
    ctx.get(IAgentToolRegistryService).register(legacyTool({
      name: 'ReadBig',
      description: 'Read a large test payload.',
      parameters: {
        type: 'object',
        properties: { path: { type: 'string' } },
        required: ['path'],
        additionalProperties: false,
      },
      resolveExecution: () => ({
        approvalRule: 'ReadBig',
        execute: async () => ({ output: largeToolOutput }),
      }),
    }));

    model().script(
      withUsage({ input: 60_000, output: 100 }, say('first reply')),
      withUsage(
        { input: 199_800, output: 200 },
        batch(
          call('ReadBig', { path: 'a.txt' }, { id: 'call_a' }),
          call('ReadBig', { path: 'b.txt' }, { id: 'call_b' }),
        ),
      ),
      withUsage(
        { input: 261_958, output: 185 },
        finishWith({ raw: 'length' }, think('squeezed reasoning')),
      ),
      say('Recovered after near-window length truncation.'),
    );
    model().lane('compaction').script(say('Summary without large tool payloads.'));

    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'first question' }] });
    await ctx.untilTurnEnd();
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'read both large files' }] });
    const events = await ctx.untilTurnEnd();

    expect(model().requests('main')).toHaveLength(4);
    const compactions = model().requests('compaction');
    expect(compactions).toHaveLength(1);
    const summaryText = sentTexts(compactions[0]).join('\n');
    expect(summaryText).not.toContain('LARGE-TOOL-PAYLOAD-');
    expect(events).toContainEqual(
      expect.objectContaining({ event: 'compaction.completed' }),
    );
    const lastMainText = sentTexts(model().requests('main').at(-1)).join('\n');
    expect(lastMainText).toContain('Summary without large tool payloads.');
    const lastAssistant = ctx.context.get().findLast((message) => message.role === 'assistant');
    const answer = (lastAssistant?.content ?? [])
      .map((part) => (part.type === 'text' ? part.text : ''))
      .join('');
    expect(answer).toBe('Recovered after near-window length truncation.');
    await ctx.expectResumeMatches();
  });

  it('keeps a length-truncated thinking-only response as empty_response when the window still has 1000 tokens left', async () => {
    const maxContextTokens = 262_144;
    const ctx = await openTestAgent({
      model: model(),
      initialConfig: { providers: {}, loopControl: { maxAttemptsPerStep: 1 } },
    });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: { ...CATALOGUED_MODEL_CAPABILITIES, max_context_tokens: maxContextTokens },
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    model().script(
      withUsage(
        { input: 261_100, output: 44 },
        finishWith({ raw: 'length' }, think('reasoning within the remaining window')),
      ),
    );

    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'continue' }] });
    await ctx.untilTurnEnd();

    expect(model().requests('main')).toHaveLength(1);
    expect(model().requests('compaction')).toHaveLength(0);
  });
});

describe('FullCompaction default-threshold invariants', () => {
  const model = useTestkitModel({
    checkPromptCache: true,
    reportCachedTokens: true,
    requirePromptCacheKey: true,
    roleOf: (facts) =>
      facts.view.messages.at(-1)?.text.includes('Create a handoff summary for the')
        ? 'compaction'
        : undefined,
  });

  function expectExtendsMainRequest(previous: ModelRequest, next: ModelRequest): void {
    const difference = model().promptDifference(previous.index, next.index);
    expect(difference === undefined || difference.endsWith(' was added'), difference).toBe(true);
    const before = model().promptCache().find((entry) => entry.request === previous.index);
    const after = model().promptCache().find((entry) => entry.request === next.index);
    expect(after?.break).toBeUndefined();
    expect(after?.reusedTokens).toBeGreaterThanOrEqual(before?.totalTokens ?? 1);
    expect(next.view.system).toBe(previous.view.system);
    expect(next.view.tools).toEqual(previous.view.tools);
  }

  function expectRestartsHistoryOnly(previous: ModelRequest, next: ModelRequest): void {
    expect(next.view.system).toBe(previous.view.system);
    expect(next.view.tools).toEqual(previous.view.tools);
    const entry = model().promptCache().find((candidate) => candidate.request === next.index);
    if (entry?.break === undefined) return;
    expect(entry.break.part).toBe('history');
    expect(entry.explanation).toBe('the history restarts after compaction');
  }

  it('keeps auto and manual compaction cache-safe and below the default waterline on the same model', async () => {
    const window = 262_144;
    const waterline = Math.min(
      window * DEFAULT_COMPACTION_CONFIG.triggerRatio,
      window - DEFAULT_COMPACTION_CONFIG.reservedContextSize,
    );
    expect(DEFAULT_COMPACTION_CONFIG.triggerRatio).toBe(0.85);
    expect(DEFAULT_COMPACTION_CONFIG.reservedContextSize).toBe(50_000);
    const ctx = await openTestAgent({ model: model(), initialConfig: { providers: {} } });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: { ...CATALOGUED_MODEL_CAPABILITIES, max_context_tokens: window },
      tools: ['Read', 'Write', 'Bash'],
    });
    await ctx.restorePersisted();

    model().script(
      withUsage({ input: 150_000, output: 200 }, say('first reply')),
      withUsage({ input: 212_100, output: 100 }, say('second reply')),
    );
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'FIRST-ANCHOR' }] });
    expect(await ctx.untilTurnEnd()).toContainEqual(expect.objectContaining({ event: 'turn.ended', args: expect.objectContaining({ reason: 'completed' }) }));
    await ctx.rpc.prompt({ input: [{ type: 'text', text: `MIDDLE ${'m'.repeat(160_000)}` }] });
    expect(await ctx.untilTurnEnd()).toContainEqual(expect.objectContaining({ event: 'turn.ended', args: expect.objectContaining({ reason: 'completed' }) }));
    expect(model().requests('compaction')).toHaveLength(0);

    model().lane('compaction').script(say('Auto summary under default thresholds.'));
    model().script(withUsage({ input: 25_000, output: 50 }, say('answered after auto compaction')));
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'LATEST-AUTO-QUESTION' }] });
    expect(await ctx.untilTurnEnd()).toContainEqual(expect.objectContaining({ event: 'turn.ended', args: expect.objectContaining({ reason: 'completed' }) }));

    expect(model().requests('compaction')).toHaveLength(1);
    const mainBeforeAuto = model().requests('main')[1]!;
    const autoCompaction = model().requests('compaction')[0]!;
    const mainAfterAuto = model().requests('main')[2]!;
    expectExtendsMainRequest(mainBeforeAuto, autoCompaction);
    expect(sentTexts(autoCompaction).some((text) => text.includes('LATEST-AUTO-QUESTION'))).toBe(false);
    expectRestartsHistoryOnly(mainBeforeAuto, mainAfterAuto);
    const autoTokensAfter = ctx.get(IAgentStateService).get(fullCompactionLastCompactedTokenCountKey);
    expect(autoTokensAfter).not.toBeNull();
    expect(autoTokensAfter!).toBeLessThanOrEqual(waterline);
    expect(autoTokensAfter!).toBeLessThan(window - DEFAULT_COMPACTION_CONFIG.reservedContextSize + 1);
    expect(mainAfterAuto.view.messages[0]?.text).toBe('FIRST-ANCHOR');
    expect(mainAfterAuto.view.messages.at(-1)?.text).toBe('LATEST-AUTO-QUESTION');

    model().script(withUsage({ input: 26_000, output: 50 }, say('reply before manual compaction')));
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'before manual compaction' }] });
    expect(await ctx.untilTurnEnd()).toContainEqual(expect.objectContaining({ event: 'turn.ended', args: expect.objectContaining({ reason: 'completed' }) }));
    expect(model().requests('compaction')).toHaveLength(1);

    const mainBeforeManual = model().requests('main').at(-1)!;
    model().lane('compaction').script(say('Manual summary under default thresholds.'));
    const compacted = ctx.once('compaction.completed');
    await ctx.rpc.beginCompaction({});
    await compacted;

    expect(model().requests('compaction')).toHaveLength(2);
    const manualCompaction = model().requests('compaction')[1]!;
    expectExtendsMainRequest(mainBeforeManual, manualCompaction);
    const manualTokensAfter = ctx.get(IAgentStateService).get(fullCompactionLastCompactedTokenCountKey);
    expect(manualTokensAfter).not.toBeNull();
    expect(manualTokensAfter!).toBeLessThanOrEqual(waterline);
    expect(ctx.context.history()[0]?.content).toEqual([{ type: 'text', text: 'FIRST-ANCHOR' }]);

    model().script(withUsage({ input: 24_000, output: 50 }, say('reply after manual compaction')));
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'after manual compaction' }] });
    expect(await ctx.untilTurnEnd()).toContainEqual(expect.objectContaining({ event: 'turn.ended', args: expect.objectContaining({ reason: 'completed' }) }));
    expect(model().requests('compaction')).toHaveLength(2);
    expectRestartsHistoryOnly(mainBeforeManual, model().requests('main').at(-1)!);
    expect(model().promptCacheProblems()).toEqual([]);
    await ctx.expectResumeMatches();
  });

  it('bounds bulky middle history, a large summary, and an oversized pending prompt inside a small window under default config', async () => {
    const window = 32_768;
    const ratioWaterline = window * DEFAULT_COMPACTION_CONFIG.triggerRatio;
    const outputReserve = Math.min(2_048, Math.floor(window * 0.05));
    const ctx = await openTestAgent({ model: model(), initialConfig: { providers: {} } });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: { ...CATALOGUED_MODEL_CAPABILITIES, max_context_tokens: window },
      tools: ['Read'],
    });
    await ctx.restorePersisted();

    model().script(
      withUsage({ input: 4_000, output: 100 }, say('first reply')),
      withUsage({ input: 28_000, output: 100 }, say('middle reply')),
    );
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'SMALL-WINDOW-ANCHOR' }] });
    await ctx.untilTurnEnd();
    await ctx.rpc.prompt({ input: [{ type: 'text', text: `BULKY-MIDDLE ${'m'.repeat(100_000)}` }] });
    await ctx.untilTurnEnd();
    expect(model().requests('compaction')).toHaveLength(0);

    model().lane('compaction').script(say(`Detailed summary ${'s '.repeat(3_000)}`));
    model().script(
      withUsage({ input: 20_000, output: 50 }, say('answered trimmed pending input')),
      withUsage({ input: 21_000, output: 50 }, say('follow up without retriggering')),
    );
    const pending = `PENDING_HEAD ${'z'.repeat(100_000)} PENDING_TAIL`;
    await ctx.rpc.prompt({ input: [{ type: 'text', text: pending }] });
    expect(await ctx.untilTurnEnd()).toContainEqual(expect.objectContaining({ event: 'turn.ended', args: expect.objectContaining({ reason: 'completed' }) }));

    expect(model().requests('compaction')).toHaveLength(1);
    const before = model().requests('main')[1]!;
    const compaction = model().requests('compaction')[0]!;
    const recovered = model().requests('main')[2]!;
    expectExtendsMainRequest(before, compaction);
    expect(sentTexts(compaction).some((text) => text.includes('PENDING_HEAD'))).toBe(false);
    expectRestartsHistoryOnly(before, recovered);

    const tokensAfter = ctx.get(IAgentStateService).get(fullCompactionLastCompactedTokenCountKey);
    expect(tokensAfter).not.toBeNull();
    expect(tokensAfter!).toBeLessThan(window - outputReserve + 2_500);
    expect(tokensAfter!).toBeLessThanOrEqual(ratioWaterline + 2_500);
    expect(recovered.view.messages[0]?.text).toBe('SMALL-WINDOW-ANCHOR');
    const recoveredText = sentTexts(recovered).join('\n');
    expect(recoveredText).not.toContain('BULKY-MIDDLE');
    expect(recoveredText).toContain('PENDING_HEAD');
    expect(recoveredText).toContain('PENDING_TAIL');
    expect(recoveredText).toContain('Treat this as an excerpt, not the complete input');
    expect(recoveredText.length).toBeLessThan(pending.length + 10_000);

    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'follow up' }] });
    expect(await ctx.untilTurnEnd()).toContainEqual(expect.objectContaining({ event: 'turn.ended', args: expect.objectContaining({ reason: 'completed' }) }));
    expect(model().requests('compaction')).toHaveLength(1);
    expect(model().promptCacheProblems()).toEqual([]);
    await ctx.expectResumeMatches();
  });
});

describe('turn-boundary manual compaction', () => {
  const model = useTestkitModel();
  const requestTexts = (requests: readonly Parameters<typeof sentTexts>[0][]): string[] =>
    requests.flatMap((request) => sentTexts(request));

  async function openConfiguredAgentWithOptions(options: TestAgentOptions) {
    const ctx = await openTestAgent(options);
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    return ctx;
  }

  function openConfiguredAgent() {
    return openConfiguredAgentWithOptions({ model: model() });
  }

  function openConfiguredAgentWithRatio(compactionTriggerRatio: number) {
    return openConfiguredAgentWithOptions({
      model: model(),
      initialConfig: { loopControl: { compactionTriggerRatio } },
    });
  }

  it('runs a scheduled compaction right after the active turn and before reordered queued prompts without transient idle', async () => {
    model().script(held('hold-a', say('reply A')), say('reply C'), say('reply B'));
    model().lane('compaction').script(say('Summary after A.'));
    const ctx = await openConfiguredAgent();
    const compaction = ctx.get(IAgentFullCompactionService);
    const loop = ctx.get(IAgentLoopService);
    const activity = ctx.get(ISessionActivityView);
    const busyStates: boolean[] = [];
    const dispose = activity.onDidChange(({ state }) => busyStates.push(state.busy));
    try {
      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Prompt A' }], promptId: 'p_a' });
      await model().hold('hold-a').reached();

      expect(compaction.submitManual({ promptId: 'p_compact' })).toEqual({
        promptId: 'p_compact',
        acceptedAs: 'queue',
      });
      expect(compaction.pendingManual).toEqual({ promptId: 'p_compact' });
      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Prompt B' }], promptId: 'p_b' });
      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Prompt C' }], promptId: 'p_c' });
      expect(loop.moveQueued('p_c', 'p_b')).toBe(true);
      expect(loop.loop.state.inbox.normal.map((entry) => entry.attributes?.promptId)).toEqual([
        'p_c',
        'p_b',
      ]);

      let settledEarly = true;
      const settled = (async () => {
        await loop.settled();
        settledEarly = false;
      })();
      model().hold('hold-a').release();
      await settled;

      expect(settledEarly).toBe(false);
      expect(busyStates.length).toBeGreaterThan(0);
      expect(busyStates.slice(0, -1)).not.toContain(false);
      expect(busyStates.at(-1)).toBe(false);
      expect(activity.state().busy).toBe(false);
      expect(compaction.pendingManual).toBeNull();

      const compactionRequests = model().requests('compaction');
      expect(compactionRequests).toHaveLength(1);
      expect(
        requestTexts(compactionRequests).some((text) => text.includes('Prompt A')),
      ).toBe(true);
      expect(
        requestTexts(compactionRequests).some((text) => /Prompt [BC]/.test(text)),
      ).toBe(false);

      const mainRequests = model().requests('main');
      expect(mainRequests).toHaveLength(3);
      expect(sentTexts(mainRequests[1]).at(-1)).toBe('Prompt C');
      expect(sentTexts(mainRequests[1]).some((text) => text.includes('Summary after A.'))).toBe(true);
      expect(sentTexts(mainRequests[2]).at(-1)).toBe('Prompt B');
      await ctx.expectResumeMatches();
    } finally {
      model().hold('hold-a').release();
      dispose.dispose();
    }
  });

  it('deduplicates scheduled requests, updates the instruction, and rejects new requests once running', async () => {
    model().script(held('hold-dup', say('reply A')));
    model().lane('compaction').script(held('hold-compact', say('Focused summary.')));
    const ctx = await openConfiguredAgent();
    const compaction = ctx.get(IAgentFullCompactionService);
    const loop = ctx.get(IAgentLoopService);
    try {
      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Prompt A' }], promptId: 'p_a' });
      await model().hold('hold-dup').reached();

      expect(compaction.submitManual({ promptId: 'p_dup' })).toEqual({
        promptId: 'p_dup',
        acceptedAs: 'queue',
      });
      expect(compaction.submitManual({ promptId: 'p_dup_again' })).toEqual({
        promptId: 'p_dup',
        acceptedAs: 'queue',
      });
      expect(compaction.submitManual({ instruction: 'Keep database schema' })).toEqual({
        promptId: 'p_dup',
        acceptedAs: 'queue',
      });
      expect(compaction.pendingManual).toEqual({
        promptId: 'p_dup',
        instruction: 'Keep database schema',
      });

      model().hold('hold-dup').release();
      await model().hold('hold-compact').reached();
      expect(compaction.pendingManual).toBeNull();
      expect(() => compaction.submitManual({})).toThrow(/already running/);

      model().hold('hold-compact').release();
      await loop.settled();
      const requests = model().requests('compaction');
      expect(requests).toHaveLength(1);
      expect(
        requestTexts(requests).some((text) => text.includes('Keep database schema')),
      ).toBe(true);
      await ctx.expectResumeMatches();
    } finally {
      model().hold('hold-dup').release();
      model().hold('hold-compact').release();
    }
  });

  it('cancels a scheduled compaction by prompt_id without disturbing the active turn or queued prompts', async () => {
    model().script(held('hold-cancel-sched', say('reply A')), say('reply B'));
    const ctx = await openConfiguredAgent();
    const compaction = ctx.get(IAgentFullCompactionService);
    const loop = ctx.get(IAgentLoopService);
    try {
      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Prompt A' }], promptId: 'p_a' });
      await model().hold('hold-cancel-sched').reached();
      compaction.submitManual({ promptId: 'p_sched' });
      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Prompt B' }], promptId: 'p_b' });

      expect(loop.cancel({ promptId: 'p_sched' })).toBe(true);
      expect(compaction.pendingManual).toBeNull();
      expect(loop.loop.state.inbox.normal.map((entry) => entry.attributes?.promptId)).toEqual([
        'p_b',
      ]);

      model().hold('hold-cancel-sched').release();
      await loop.settled();
      expect(model().requests('compaction')).toHaveLength(0);
      expect(model().requests('main')).toHaveLength(2);
      await ctx.expectResumeMatches();
    } finally {
      model().hold('hold-cancel-sched').release();
    }
  });

  it('continues with the scheduled compaction and queued prompts after Esc cancels the active turn', async () => {
    model().script(held('hold-esc-turn', say('unused')), say('reply B'));
    model().lane('compaction').script(say('Summary after Esc.'));
    const ctx = await openConfiguredAgent();
    const compaction = ctx.get(IAgentFullCompactionService);
    const loop = ctx.get(IAgentLoopService);
    try {
      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Prompt A' }], promptId: 'p_a' });
      await model().hold('hold-esc-turn').reached();
      compaction.submitManual({ promptId: 'p_esc_compact' });
      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Prompt B' }], promptId: 'p_b' });

      await ctx.rpc.cancel({});
      await loop.settled();

      expect(model().requests('compaction')).toHaveLength(1);
      const mainRequests = model().requests('main');
      expect(mainRequests).toHaveLength(2);
      expect(sentTexts(mainRequests[1]).at(-1)).toBe('Prompt B');
      expect(sentTexts(mainRequests[1]).some((text) => text.includes('Summary after Esc.'))).toBe(
        true,
      );
      await ctx.expectResumeMatches();
    } finally {
      model().hold('hold-esc-turn').release();
    }
  });

  it('cancels a running scheduled compaction on Esc ahead of queued prompts and still runs the queue', async () => {
    model().script(held('hold-esc-cmp-turn', say('reply A')), say('reply B'));
    model().lane('compaction').script(held('hold-running-compact', say('unused summary')));
    const ctx = await openConfiguredAgent();
    const compaction = ctx.get(IAgentFullCompactionService);
    const loop = ctx.get(IAgentLoopService);
    try {
      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Prompt A' }], promptId: 'p_a' });
      await model().hold('hold-esc-cmp-turn').reached();
      compaction.submitManual({ promptId: 'p_running_compact' });
      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Prompt B' }], promptId: 'p_b' });

      const cancelled = ctx.once('compaction.cancelled');
      model().hold('hold-esc-cmp-turn').release();
      await model().hold('hold-running-compact').reached();

      await ctx.rpc.cancel({});
      await cancelled;
      model().hold('hold-running-compact').release();
      await loop.settled();

      expect(countEvents(ctx.newEvents(), 'compaction.completed')).toBe(0);
      expect(loop.loop.state.inbox.normal).toEqual([]);
      const mainRequests = model().requests('main');
      expect(mainRequests).toHaveLength(2);
      expect(sentTexts(mainRequests[1]).at(-1)).toBe('Prompt B');
      expect(sentTexts(mainRequests[1]).some((text) => text.includes('unused summary'))).toBe(false);
      await ctx.expectResumeMatches();
    } finally {
      model().hold('hold-esc-cmp-turn').release();
      model().hold('hold-running-compact').release();
    }
  });

  it('skips a scheduled plain compaction when the active turn already auto-compacted', async () => {
    model().script(
      withUsage({ input: 140_000, output: 10 }, held('hold-auto', say('reply A'))),
      say('reply B'),
    );
    model().lane('compaction').script(say('Auto summary.'), say('Second auto summary.'));
    const ctx = await openConfiguredAgentWithRatio(0.5);
    const compaction = ctx.get(IAgentFullCompactionService);
    const loop = ctx.get(IAgentLoopService);
    try {
      ctx.appendExchange(1, 'seed user', 'seed assistant', 50);
      await ctx.restorePersisted();
      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Prompt A' }], promptId: 'p_a' });
      await model().hold('hold-auto').reached();
      compaction.submitManual({ promptId: 'p_plain' });
      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Prompt B' }], promptId: 'p_b' });

      model().hold('hold-auto').release();
      await loop.settled();

      const compactionRequests = model().requests('compaction');
      expect(compactionRequests.length).toBeGreaterThanOrEqual(1);
      expect(
        requestTexts(compactionRequests).some((text) =>
          text.includes('The user requested context compaction.'),
        ),
      ).toBe(false);
      expect(
        requestTexts(compactionRequests).some((text) => text.includes('Prompt B')),
      ).toBe(false);
      expect(compaction.pendingManual).toBeNull();
      expect(model().requests('main')).toHaveLength(2);
      expect(sentTexts(model().requests('main')[1]).at(-1)).toBe('Prompt B');
      expect(
        sentTexts(model().requests('main')[1]).some((text) =>
          text.toLowerCase().includes('auto summary'),
        ),
      ).toBe(true);
      await ctx.expectResumeMatches();
    } finally {
      model().hold('hold-auto').release();
    }
  });
});

function sentTexts(
  request: { readonly view: { readonly messages: readonly { readonly text: string }[] } } | undefined,
): string[] {
  return request?.view.messages.map((message) => message.text) ?? [];
}

function eventIndex(events: ReturnType<TestAgentContext['newEvents']>, type: string): number {
  return events.findIndex((event) => {
    if (typeof event !== 'object' || event === null) return false;
    return (event as { readonly event?: unknown }).event === type;
  });
}

function countEvents(events: ReturnType<TestAgentContext['newEvents']>, type: string): number {
  return events.filter((event) => {
    if (typeof event !== 'object' || event === null) return false;
    return (event as { readonly event?: unknown }).event === type;
  }).length;
}

function exactCompactionPrompt(workDir: string, agentsMd: string): string {
  return [
    `cwd:${workDir}`,
    'os:Linux',
    'shell:bash:/bin/bash',
    `agents:<!-- From: ${join(workDir, 'AGENTS.md')} -->\n${agentsMd}`,
    'ls:\u2514\u2500\u2500 AGENTS.md',
    'extra:',
  ].join('\n');
}

function oauthTestAgentOptions(
  getAccessToken: (options?: { readonly force?: boolean }) => Promise<string>,
): {
  readonly initialConfig: TestAgentOptions['initialConfig'];
  readonly services: TestAgentServiceOverride;
} {
  return {
    initialConfig: {
      defaultModel: 'kimi-code',
      providers: {
        'managed:kimi-code': {
          type: 'google-genai',
          baseUrl: 'https://api.example/v1',
          oauth: { storage: 'file', key: 'oauth/kimi-code' },
        },
      },
      models: {
        'kimi-code': {
          provider: 'managed:kimi-code',
          model: 'kimi-for-coding',
          maxContextSize: 1_000_000,
        },
      },
    },
    services: appServices((reg) => {
      reg.defineInstance(IModelOAuthTokens, {
        _serviceBrand: undefined,
        hasCachedAccessToken: () => Promise.resolve(true),
        getAccessToken: (_provider, _oauthRef, options) =>
          getAccessToken(options?.force === true ? { force: true } : undefined),
      } satisfies IModelOAuthTokens);
    }),
  };
}

type MutableKimiConfig = {
  kimiConfig: {
    models?: Record<string, { maxOutputSize?: number }>;
  };
};

function wrappedCompactionSummary(text: string): string {
  return `<system-reminder>\n${COMPACTION_SUMMARY_PREFIX}\n${text}\n</system-reminder>`;
}

function textResult(text: string, requestId: string | null = null): LegacyGenerateResult {
  return {
    id: 'mock-compaction-oauth-retry',
    message: {
      role: 'assistant',
      content: [{ type: 'text', text }],
      toolCalls: [],
    },
    usage: {
      inputOther: 1,
      output: 1,
      inputCacheRead: 0,
      inputCacheCreation: 0,
    },
    finishReason: 'completed',
    rawFinishReason: 'stop',
    traceId: requestId ?? undefined,
  };
}

type GenerateStep = (history: Message[]) => LegacyGenerateResult | Promise<LegacyGenerateResult>;

function sequentialGenerate(steps: readonly GenerateStep[]): GenerateFn {
  let next = 0;
  return requesterFromGenerateFn((_provider, _system, _tools, history) => {
    const step = steps[next];
    next += 1;
    if (step === undefined) throw new Error(`Unexpected generate call ${String(next)}`);
    return Promise.resolve(step(history));
  });
}

interface ScriptedStream {
  readonly id: string | null;
  readonly usage: TokenUsage | null;
  readonly finishReason: FinishReason | null;
  readonly rawFinishReason: string | null;
  readonly requestId: string | null;
  [Symbol.asyncIterator](): AsyncIterator<StreamedMessagePart>;
}

function mockStreamedMessage(
  parts: readonly StreamedMessagePart[],
  requestId: string | null = null,
  opts?: { finishReason?: FinishReason | null; rawFinishReason?: string | null },
): ScriptedStream {
  return {
    id: 'mock-stream',
    usage: null,
    finishReason: opts?.finishReason ?? null,
    rawFinishReason: opts?.rawFinishReason ?? null,
    requestId,
    async *[Symbol.asyncIterator](): AsyncIterator<StreamedMessagePart> {
      for (const part of parts) {
        yield part;
      }
    },
  };
}

function realKosongGenerate(
  script: (attempt: number, history: readonly Message[]) => ScriptedStream,
): GenerateFn {
  let attempt = 0;
  return {
    generate: async (config, content, control) => {
      attempt += 1;
      const streamed = script(attempt, content.messages.map(fromLlmMessage));
      const emit = control.onEvent;
      emit?.({ type: 'llm.sent' });
      emit?.({
        type: 'llm.streaming.headers',
        headers: streamed.requestId === null ? {} : { 'x-trace-id': streamed.requestId },
      });
      for await (const part of streamed) {
        emit?.({ type: 'llm.streaming.part', part });
        control.signal.throwIfAborted();
      }
      if (streamed.usage !== null) {
        emit?.({ type: 'llm.streaming.usage', usage: streamed.usage });
      }
      emit?.({
        type: 'llm.streaming.finish',
        finish: {
          finishReason: streamed.finishReason,
          rawFinishReason: streamed.rawFinishReason,
        },
      });
      if (streamed.id !== null) {
        emit?.({ type: 'llm.streaming.message_id', messageId: streamed.id });
      }
      emit?.({ type: 'llm.done' });
    },
  };
}

function mcpTool(
  name: string,
  parameters: Record<string, unknown>,
): ExecutableTool<Record<string, unknown>> {
  return legacyTool({
    name,
    description: `${name} desc`,
    parameters,
    resolveExecution(): ToolExecution {
      return {
        approvalRule: name,
        execute: async () => ({ output: 'mcp ok' }),
      };
    },
  });
}

function bashCall(): ToolCall {
  return {
    type: 'function',
    id: 'call_bash',
    name: 'Bash',
    arguments: JSON.stringify({ command: 'printf should-not-run', timeout: 60 }),
  };
}

function messageText(message: Message | undefined): string {
  return message?.content.map((part) => (part.type === 'text' ? part.text : '')).join('') ?? '';
}

function hookPayloadLoggerCommand(logPath: string): string {
  const scriptPath = `${logPath}.cjs`;
  const script = [
    "const fs = require('node:fs');",
    "let input = '';",
    "process.stdin.on('data', (chunk) => { input += chunk; });",
    "process.stdin.on('end', () => {",
    `  fs.appendFileSync(${JSON.stringify(logPath)}, JSON.stringify(JSON.parse(input)) + '\\n');`,
    '});',
  ].join('');
  writeFileSync(scriptPath, script);
  return `${process.execPath} ${scriptPath}`;
}

function readHookPayloads(logPath: string): Array<Record<string, unknown>> {
  if (!existsSync(logPath)) return [];
  const text = readFileSync(logPath, 'utf-8').trim();
  if (text.length === 0) return [];
  return text.split('\n').map((line) => JSON.parse(line) as Record<string, unknown>);
}

function inputHistorySnapshot(history: readonly Message[]): string[] {
  return history.map((message) => {
    const text = message.content
      .map((part) => (part.type === 'text' ? normalizeInputText(part.text) : ''))
      .join('');
    return `${message.role}: ${text}`;
  });
}

function normalizeInputText(text: string): string {
  return text.includes('first-person handoff note') ? '<compaction-instruction>' : text;
}

describe('prompt deferral during full compaction', () => {
  it('defers a prompt submitted mid-compaction and replays it after completion', async () => {
    const compactionRequested = deferred<void>();
    const releaseCompaction = deferred<void>();
    let llmCallCount = 0;
    const llmInputs: string[][] = [];
    const generate: GenerateFn = requesterFromGenerateFn(
      async (_provider, _system, _tools, history) => {
        llmCallCount += 1;
        llmInputs.push(history.map(messageText));
        if (llmCallCount === 1) {
          compactionRequested.resolve();
          await releaseCompaction.promise;
          return textResult('Compacted summary.');
        }
        return textResult('Deferred turn reply.');
      },
    );
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
    const completed = ctx.once('compaction.completed');

    await ctx.rpc.beginCompaction({});
    await compactionRequested.promise;
    const launch = await ctx.rpc.prompt({
      input: [{ type: 'text', text: 'deferred prompt' }],
    });
    expect(launch?.acceptedAs).toBe('queue');

    releaseCompaction.resolve();
    await completed;
    const events = await ctx.untilTurnEnd();

    expect(countEvents(events, 'compaction.cancelled')).toBe(0);
    expect(countEvents(events, 'compaction.completed')).toBe(1);
    expect(events).toContainEqual(
      expect.objectContaining({
        event: 'turn.ended',
        args: expect.objectContaining({ reason: 'completed' }),
      }),
    );
    expect(llmCallCount).toBe(2);
    const turnHistory = llmInputs.at(-1) ?? [];
    expect(turnHistory.some((text) => text.includes('Compacted summary.'))).toBe(true);
    expect(turnHistory).toContain('deferred prompt');
    await ctx.expectResumeMatches();
  });

  it('replays a prompt deferred during compaction after the compaction fails', async () => {
    const compactionRequested = deferred<void>();
    const releaseCompaction = deferred<void>();
    let llmCallCount = 0;
    const llmInputs: string[][] = [];
    const generate: GenerateFn = requesterFromGenerateFn(
      async (_provider, _system, _tools, history) => {
        llmCallCount += 1;
        llmInputs.push(history.map(messageText));
        if (llmCallCount === 1) {
          compactionRequested.resolve();
          await releaseCompaction.promise;
          throw new Error('compaction exploded');
        }
        return textResult('Recovered turn reply.');
      },
    );
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
    const cancelled = ctx.once('compaction.cancelled');

    await ctx.rpc.beginCompaction({});
    await compactionRequested.promise;
    const launch = await ctx.rpc.prompt({
      input: [{ type: 'text', text: 'deferred prompt' }],
    });
    expect(launch?.acceptedAs).toBe('queue');

    releaseCompaction.resolve();
    await cancelled;
    const events = await ctx.untilTurnEnd();

    expect(countEvents(events, 'compaction.completed')).toBe(0);
    expect(events).toContainEqual(
      expect.objectContaining({
        event: 'turn.ended',
        args: expect.objectContaining({ reason: 'completed' }),
      }),
    );
    expect(llmCallCount).toBe(2);
    const turnHistory = llmInputs.at(-1) ?? [];
    expect(turnHistory).toContain('deferred prompt');
    expect(turnHistory.some((text) => text.includes('Compacted'))).toBe(false);
    await ctx.expectResumeMatches();
  });
});

describe('persistent mode recovery after full compaction', () => {
  it('retains an explicit withdrawal in the summary so a resumed agent does not inherit stale instructions', async () => {
    const ctx = await openTestAgent();
    ctx.configure({ provider: CATALOGUED_PROVIDER, modelCapabilities: CATALOGUED_MODEL_CAPABILITIES });
    await ctx.restorePersisted();
    ctx.context.append(
      {
        role: 'system',
        content: [{ type: 'text', text: 'You are running in persistent mode.' }],
        toolCalls: [],
        origin: {
          kind: 'injection',
          variant: PERSISTENT_INJECTION_VARIANT,
          disclosure: { kind: 'persistent', enabled: true, renewedAt: 100, deadlineAt: 200 },
          rearmOnCompaction: true,
        },
      },
      {
        role: 'system',
        content: [{ type: 'text', text: 'The previously provided persistent-mode instructions no longer apply.' }],
        toolCalls: [],
        origin: {
          kind: 'injection',
          variant: PERSISTENT_INJECTION_VARIANT,
          disclosure: { kind: 'persistent', enabled: false },
          rearmOnCompaction: true,
        },
      },
      {
        role: 'user',
        content: [{ type: 'text', text: 'Continue the task.' }],
        toolCalls: [],
        origin: { kind: 'user' },
      },
    );
    ctx.appendExchange(1, 'older user', 'older assistant', 20);
    const completed = ctx.once('compaction.completed');

    ctx.mockNextResponse({ type: 'text', text: 'Task progress summary.' });
    await ctx.rpc.beginCompaction({});
    await completed;

    const summary = ctx.context.get().find((message) => message.origin?.kind === 'compaction_summary');
    expect(summary?.content[0]).toMatchObject({
      type: 'text',
      text: expect.stringContaining(
        'previously provided persistent-mode instructions no longer apply',
      ),
    });
    await ctx.expectResumeMatches();
  });
});

describe('goal reminder re-injection after full compaction', () => {
  const GOAL_OBJECTIVE = 'ship the goal parity fixes';

  function goalReminderCount(history: readonly Message[] | readonly string[]): number {
    const texts =
      typeof history[0] === 'string'
        ? (history as readonly string[])
        : (history as readonly Message[]).map(messageText);
    return texts.filter((text) => text.includes(GOAL_OBJECTIVE) && text.includes('active goal'))
      .length;
  }

  it('keeps exactly one goal reminder in the first post-compaction request', async () => {
    const ctx = await openTestAgent();
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    await ctx.restorePersisted();
    await ctx.get(IAgentGoalService).createGoal({ objective: GOAL_OBJECTIVE });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 100);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 950_000);

    ctx.mockNextResponse({ type: 'text', text: 'Auto compacted summary.' });
    ctx.mockNextResponse({ type: 'text', text: 'I can answer after compaction.' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Answer after compacting' }] });
    await ctx.untilTurnEnd();

    expect(ctx.llmCalls.length).toBeGreaterThanOrEqual(2);
    expect(goalReminderCount(ctx.llmCalls[0]!.history)).toBe(0);
    expect(goalReminderCount(ctx.llmCalls[1]!.history)).toBe(1);
  });

  it('re-injects the goal reminder at the first step after compaction', async () => {
    const records: TelemetryRecord[] = [];
    const ctx = await openTestAgent({ telemetry: recordingTelemetry(records) });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    await ctx.restorePersisted();
    await ctx.get(IAgentGoalService).createGoal({ objective: GOAL_OBJECTIVE });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
    const completed = ctx.once('compaction.completed');

    ctx.mockNextResponse({ type: 'text', text: 'Compacted summary.' });
    await ctx.rpc.beginCompaction({});
    await completed;

    const reminderMessages = ctx.context
      .get()
      .filter(
        (message) => message.origin?.kind === 'injection' && message.origin.variant === 'goal',
      );
    expect(reminderMessages).toHaveLength(0);

    const tokensAfter = records.find((record) => record.event === 'compaction_finished')
      ?.properties?.['tokens_after'];
    expect(typeof tokensAfter).toBe('number');
    const floor = (
      ctx.get(IAgentFullCompactionService) as unknown as {
        lastCompactedTokenCount: number | null;
      }
    ).lastCompactedTokenCount;
    expect(floor).toBe(ctx.tokenCounting.statusSize());
    expect(floor).toBe(tokensAfter as number);

    ctx.mockNextResponse({ type: 'text', text: 'Reply after compaction.' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'next prompt' }] });
    await ctx.untilTurnEnd();
    expect(goalReminderCount(ctx.llmCalls.at(-1)!.history)).toBe(1);
  });

  it('replays a deferred prompt whose first request carries the re-injected goal reminder', async () => {
    const compactionRequested = deferred<void>();
    const releaseCompaction = deferred<void>();
    let llmCallCount = 0;
    const llmInputs: string[][] = [];
    const generate: GenerateFn = requesterFromGenerateFn(
      async (_provider, _system, _tools, history) => {
        llmCallCount += 1;
        llmInputs.push(history.map(messageText));
        if (llmCallCount === 1) {
          compactionRequested.resolve();
          await releaseCompaction.promise;
          return textResult('Compacted summary.');
        }
        if (llmCallCount === 2) return textResult('Deferred turn reply.');
        throw new Error(`Unexpected generate call #${String(llmCallCount)}`);
      },
    );
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    await ctx.restorePersisted();
    await ctx.get(IAgentGoalService).createGoal({ objective: GOAL_OBJECTIVE });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 80);
    const completed = ctx.once('compaction.completed');

    await ctx.rpc.beginCompaction({});
    await compactionRequested.promise;
    const launch = await ctx.rpc.prompt({
      input: [{ type: 'text', text: 'deferred prompt' }],
    });
    expect(launch?.acceptedAs).toBe('queue');

    releaseCompaction.resolve();
    await completed;
    await ctx.untilTurnEnd();

    const turnRequest = llmInputs[1] ?? [];
    expect(turnRequest).toContain('deferred prompt');
    expect(goalReminderCount(turnRequest)).toBeGreaterThanOrEqual(1);
    expect(turnRequest.some((text) => text.includes('Compacted summary.'))).toBe(true);
  });
});

describe('FullCompaction cache probe', () => {
  it('reports matching request prefixes together with cache usage and timing', async () => {
    const records: TelemetryRecord[] = [];
    let attempts = 0;
    const generate: GenerateFn = requesterFromGenerateFn(async () => {
      attempts += 1;
      return {
        ...textResult(attempts === 1 ? 'Turn response.' : 'Compacted summary.'),
        usage: {
          inputOther: attempts === 1 ? 100 : 20,
          output: 5,
          inputCacheRead: attempts === 1 ? 0 : 80,
          inputCacheCreation: attempts === 1 ? 100 : 20,
        },
      };
    });
    const ctx = await openTestAgent({ generate, telemetry: recordingTelemetry(records) });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Start the conversation' }] });
    await ctx.untilTurnEnd();
    const completed = ctx.once('compaction.completed');

    await ctx.rpc.beginCompaction({});
    await completed;

    const probes = records.filter((record) => record.event === 'prompt_cache_probe');
    expect(probes).toHaveLength(1);
    expect(probes[0]?.properties).toMatchObject({
      source: 'compaction',
      provider_type: 'kimi',
      protocol: 'openai',
      input_tokens: 120,
      input_cache_read: 80,
      input_cache_creation: 20,
      output_tokens: 5,
      model_match: true,
      tools_match: true,
      system_prompt_match: true,
      history_prefix_match: true,
      parent_input_tokens: 200,
    });
    expect(probes[0]?.properties?.['turn_id']).toBeUndefined();
    expect(probes[0]?.properties?.['parent_request_gap_ms']).toBeGreaterThanOrEqual(0);
    await ctx.expectResumeMatches();
  });



  it('reports a broken history prefix when overflow shrinking drops below the baseline message count', async () => {
    const records: TelemetryRecord[] = [];
    const inputs: string[][] = [];
    let attempts = 0;
    const generate: GenerateFn = requesterFromGenerateFn(async (_provider, _system, _tools, history) => {
      attempts += 1;
      inputs.push(inputHistorySnapshot(history));
      if (attempts === 2) {
        throw new APIContextOverflowError(400, 'Context length exceeded', 'req-cache-probe-shrink');
      }
      return textResult(attempts === 1 ? 'Turn response.' : 'Compacted summary.');
    });
    const ctx = await openTestAgent({ generate, telemetry: recordingTelemetry(records) });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: {
        ...CATALOGUED_MODEL_CAPABILITIES,
        max_context_tokens: 40_000,
      },
    });
    ctx.appendExchange(1, 'baseline user one', 'baseline assistant one', 20);
    ctx.appendExchange(2, 'baseline user two', 'baseline assistant two', 40);
    ctx.appendExchange(3, 'baseline user three', 'baseline assistant three', 80);
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Start the conversation' }] });
    await ctx.untilTurnEnd();
    ctx.appendExchange(4, 'old user one', `old assistant one ${'a'.repeat(56_000)}`, 14_000);
    ctx.appendExchange(5, 'mid user two', `mid assistant two ${'b'.repeat(16_000)}`, 20_000);
    ctx.appendExchange(6, 'recent user three', `recent assistant three ${'c'.repeat(1_000)}`, 36_000);
    const completed = ctx.once('compaction.completed');

    await ctx.rpc.beginCompaction({});
    await completed;

    expect(attempts).toBe(3);
    expect(inputs).toHaveLength(3);
    expect(inputs[2]!.length).toBeLessThan(inputs[0]!.length);
    const probes = records.filter((record) => record.event === 'prompt_cache_probe');
    expect(probes).toHaveLength(1);
    expect(probes[0]?.properties).toMatchObject({
      source: 'compaction',
      model_match: true,
      tools_match: true,
      system_prompt_match: true,
      history_prefix_match: false,
    });
    await ctx.expectResumeMatches();
  });

  it('marks a model change without comparing unrelated request prefixes', async () => {
    const records: TelemetryRecord[] = [];
    const ctx = await openTestAgent({ telemetry: recordingTelemetry(records) });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.mockNextResponse({ type: 'text', text: 'Turn response.' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Start the conversation' }] });
    await ctx.untilTurnEnd();
    ctx.configure({
      provider: { ...CATALOGUED_PROVIDER, model: 'other-model' },
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    const completed = ctx.once('compaction.completed');

    ctx.mockNextResponse({ type: 'text', text: 'Compacted summary.' });
    await ctx.rpc.beginCompaction({});
    await completed;

    const probes = records.filter((record) => record.event === 'prompt_cache_probe');
    expect(probes).toHaveLength(1);
    expect(probes[0]?.properties).toMatchObject({
      source: 'compaction',
      model_match: false,
      input_cache_read: 0,
    });
    expect(probes[0]?.properties?.['tools_match']).toBeUndefined();
    expect(probes[0]?.properties?.['system_prompt_match']).toBeUndefined();
    expect(probes[0]?.properties?.['history_prefix_match']).toBeUndefined();
    expect(probes[0]?.properties?.['parent_input_tokens']).toBeUndefined();
    expect(probes[0]?.properties?.['parent_request_gap_ms']).toBeUndefined();
    await ctx.expectResumeMatches();
  });

  it('omits baseline comparisons after the context prefix revision changes', async () => {
    const records: TelemetryRecord[] = [];
    const ctx = await openTestAgent({ telemetry: recordingTelemetry(records) });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.mockNextResponse({ type: 'text', text: 'Turn response.' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Start the conversation' }] });
    await ctx.untilTurnEnd();
    ctx.context.applyCompaction({
      summary: 'Rewrite the context prefix.',
      compactedCount: ctx.context.get().length,
      tokensBefore: 100,
    });
    const completed = ctx.once('compaction.completed');

    ctx.mockNextResponse({ type: 'text', text: 'Compacted summary.' });
    await ctx.rpc.beginCompaction({});
    await completed;

    const probes = records.filter((record) => record.event === 'prompt_cache_probe');
    expect(probes).toHaveLength(1);
    expect(probes[0]?.properties).toMatchObject({
      source: 'compaction',
      model_match: true,
    });
    expect(probes[0]?.properties?.['tools_match']).toBeUndefined();
    expect(probes[0]?.properties?.['system_prompt_match']).toBeUndefined();
    expect(probes[0]?.properties?.['history_prefix_match']).toBeUndefined();
    expect(probes[0]?.properties?.['parent_input_tokens']).toBeUndefined();
    expect(probes[0]?.properties?.['parent_request_gap_ms']).toBeUndefined();
    await ctx.expectResumeMatches();
  });

  it('probes the first response after a network failure without inventing a baseline', async () => {
    const records: TelemetryRecord[] = [];
    let attempts = 0;
    const generate: GenerateFn = requesterFromGenerateFn(async () => {
      attempts += 1;
      if (attempts === 1) throw new APIConnectionError('socket hang up');
      return textResult('Recovered compacted summary.');
    });
    const ctx = await openTestAgent({ generate, telemetry: recordingTelemetry(records) });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    const completed = ctx.once('compaction.completed');

    await ctx.rpc.beginCompaction({});
    await completed;

    expect(attempts).toBe(2);
    const probes = records.filter((record) => record.event === 'prompt_cache_probe');
    expect(probes).toHaveLength(1);
    expect(probes[0]?.properties).toMatchObject({
      source: 'compaction',
      input_cache_read: 0,
    });
    expect(probes[0]?.properties?.['model_match']).toBeUndefined();
    expect(probes[0]?.properties?.['history_prefix_match']).toBeUndefined();
    expect(probes[0]?.properties?.['parent_input_tokens']).toBeUndefined();
    expect(probes[0]?.properties?.['parent_request_gap_ms']).toBeUndefined();
    await ctx.expectResumeMatches();
  });


});

describe('FullCompaction pre-shrink', () => {
  const PRE_SHRINK_WINDOW = 80_000;
  const PRE_SHRINK_CAPABILITIES = {
    ...CATALOGUED_MODEL_CAPABILITIES,
    max_context_tokens: PRE_SHRINK_WINDOW,
  } as const;

  function appendPreShrinkHistory(
    ctx: TestAgentContext,
    tokenTotals?: readonly [number, number, number],
  ): void {
    const [oldTotal = 20, midTotal = 40, recentTotal = 80] = tokenTotals ?? [];
    ctx.appendExchange(1, 'old user one', `old assistant one ${'a'.repeat(200_000)}`, oldTotal);
    ctx.appendExchange(2, 'mid user two', `mid assistant two ${'b'.repeat(80_000)}`, midTotal);
    ctx.appendExchange(3, 'recent user three', `recent assistant three ${'c'.repeat(1_000)}`, recentTotal);
  }

  it('sends the whole history to the summary request', async () => {
    const ctx = await openTestAgent();
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: PRE_SHRINK_CAPABILITIES,
    });
    appendPreShrinkHistory(ctx);
    const completed = ctx.once('compaction.completed');

    ctx.mockNextResponse({ type: 'text', text: 'Whole-history summary.' });
    await ctx.rpc.beginCompaction({});
    await completed;

    expect(ctx.llmCalls).toHaveLength(1);
    const texts = ctx.llmCalls[0]!.history.map(messageText);
    expect(texts.some((text) => text.includes('old user one'))).toBe(true);
    expect(texts.some((text) => text.includes('recent assistant three'))).toBe(true);
    const events = ctx.newEvents();
    expect(events).toContainEqual(
      expect.objectContaining({
        event: 'compaction.completed',
        args: expect.objectContaining({
          result: expect.not.objectContaining({ droppedCount: expect.anything() }),
        }),
      }),
    );
    await ctx.expectResumeMatches();
  });


  it('sends the full history on the first request when it already fits the budget', async () => {
    const ctx = await openTestAgent();
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', 'recent assistant two', 40);
    const completed = ctx.once('compaction.completed');

    ctx.mockNextResponse({ type: 'text', text: 'Full history summary.' });
    await ctx.rpc.beginCompaction({});
    await completed;

    expect(ctx.llmCalls).toHaveLength(1);
    const history = ctx.llmCalls[0]!.history;
    expect(history.map((message) => message.role)).toEqual([
      'user',
      'assistant',
      'user',
      'assistant',
      'user',
    ]);
    const texts = history.map(messageText);
    expect(texts.some((text) => text.includes('old user one'))).toBe(true);
    expect(texts.some((text) => text.includes('recent assistant two'))).toBe(true);
    await ctx.expectResumeMatches();
  });









  it('shrinks and retries a summary truncated because the window left no room for it', async () => {
    const compactionInputs: string[][] = [];
    const generate: GenerateFn = requesterFromGenerateFn(
      async (_provider, _system, _tools, history) => {
        const isCompaction = messageText(history.at(-1)) === renderCompactionInstruction({});
        if (!isCompaction) return textResult('Answer after the shrunk compaction.');
        compactionInputs.push(inputHistorySnapshot(history));
        if (compactionInputs.length === 1) {
          return {
            ...textResult('Partial summary.'),
            finishReason: 'truncated',
            rawFinishReason: 'length',
          };
        }
        return textResult('Shrunk summary.');
      },
    );
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: PRE_SHRINK_CAPABILITIES,
    });
    appendPreShrinkHistory(ctx, [14_000, 20_000, 36_000]);

    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'continue the task' }] });
    await ctx.untilTurnEnd();

    expect(compactionInputs.length).toBeGreaterThanOrEqual(2);
    expect(compactionInputs[0]!.some((entry) => entry.includes('old user one'))).toBe(true);
    expect(compactionInputs[1]!.some((entry) => entry.includes('old user one'))).toBe(false);
    expect(compactionInputs[1]!.some((entry) => entry.includes('mid user two'))).toBe(true);
    expect(compactionInputs[1]!.some((entry) => entry.includes('recent user three'))).toBe(true);
    expect(compactionInputs[0]!.some((entry) => entry.includes('recent assistant three'))).toBe(true);
    expect(compactionInputs[1]!.some((entry) => entry.includes('recent assistant three'))).toBe(true);
    expect(compactionInputs.flat().some((entry) => entry.includes('continue the task'))).toBe(false);
  });


  it('sends the full history through the latest assistant when an auto compaction request fits the window', async () => {
    const ctx = await openTestAgent();
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    for (let step = 1; step <= 4; step++) {
      ctx.appendExchange(
        step,
        `user ${step}`,
        `assistant ${step} ${'lorem ipsum '.repeat(15_000)}`,
        step === 4 ? 210_000 : 0,
      );
    }
    const previousHistory = ctx.context.get().map(messageText);

    ctx.mockNextResponse({ type: 'text', text: 'Full-history summary.' });
    ctx.mockNextResponse({ type: 'text', text: 'Answer after compaction.' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: `large prompt ${' zz'.repeat(12_000)}` }] });
    await ctx.untilTurnEnd();

    expect(ctx.llmCalls).toHaveLength(2);
    const [compactionCall, answerCall] = ctx.llmCalls;
    const compactionTexts = compactionCall!.history.map(messageText);
    expect(compactionTexts.slice(0, previousHistory.length)).toEqual(previousHistory);
    expect(compactionTexts.at(-1)).toBe(renderCompactionInstruction({}));
    const answerTexts = answerCall!.history.map(messageText);
    expect(answerTexts.some((text) => text.includes('Full-history summary.'))).toBe(true);
    expect(answerTexts.some((text) => text.includes('assistant 4 lorem'))).toBe(false);
  });

  it('clamps the compaction completion budget to the window left by the full history', async () => {
    const compactionHistories: string[][] = [];
    const compactionBudgets: {
      maxCompletionTokens?: number;
      maxContextTokens?: number;
      usedContextTokens?: number;
    }[] = [];
    const generate: GenerateFn = requesterFromGenerateFn(async (_provider, _system, _tools, history, callbacks, options) => {
      if (compactionHistories.length === 0) {
        compactionHistories.push(history.map(messageText));
        compactionBudgets.push({
          maxCompletionTokens: options?.maxCompletionTokens,
          maxContextTokens: options?.maxContextTokens,
          usedContextTokens: options?.usedContextTokens,
        });
        return textResult('Clamped summary.');
      }
      await callbacks?.onMessagePart?.({ type: 'text', text: 'Answer after clamped compaction.' });
      return textResult('Answer after clamped compaction.');
    });
    const ctx = await openTestAgent({ generate });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    const models = (ctx as unknown as MutableKimiConfig).kimiConfig.models;
    models![CATALOGUED_PROVIDER.model] = {
      ...models![CATALOGUED_PROVIDER.model]!,
      maxOutputSize: 64_000,
    };
    ctx.notifyModelConfigChanged();
    for (let step = 1; step <= 4; step++) {
      ctx.appendExchange(
        step,
        `user ${step}`,
        `assistant ${step} ${'lorem ipsum '.repeat(15_000)}`,
        step === 4 ? 200_000 : 0,
      );
    }
    const previousHistory = ctx.context.get().map(messageText);

    await ctx.rpc.prompt({ input: [{ type: 'text', text: `large prompt ${' zz'.repeat(12_000)}` }] });
    await ctx.untilTurnEnd();

    expect(compactionHistories).toHaveLength(1);
    expect(compactionHistories[0]!.slice(0, previousHistory.length)).toEqual(previousHistory);
    const [budget] = compactionBudgets;
    expect(budget!.maxCompletionTokens).toBe(64_000);
    expect(budget!.maxContextTokens).toBe(CATALOGUED_MODEL_CAPABILITIES.max_context_tokens);
    const remaining = budget!.maxContextTokens! - budget!.usedContextTokens!;
    expect(remaining).toBeGreaterThan(0);
    expect(remaining).toBeLessThan(64_000);
  });

  it('does not pre-shrink when the effective context window is unknown', async () => {
    const ctx = await openTestAgent();
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: CATALOGUED_MODEL_CAPABILITIES,
    });
    const modelResolver = ctx.modelResolver;
    if (modelResolver === undefined) throw new Error('Expected model provider');
    const get = modelResolver.get.bind(modelResolver);
    modelResolver.get = (id: string) => {
      const resolved = get(id);
      Object.defineProperty(resolved, 'capabilities', { value: UNKNOWN_CAPABILITY });
      return resolved;
    };
    expect(ctx.get(IAgentProfileService).data().modelCapabilities.max_context_tokens).toBe(0);
    appendPreShrinkHistory(ctx);
    const completed = ctx.once('compaction.completed');

    ctx.mockNextResponse({ type: 'text', text: 'Unknown window summary.' });
    await ctx.rpc.beginCompaction({});
    await completed;

    expect(ctx.llmCalls).toHaveLength(1);
    const history = ctx.llmCalls[0]!.history;
    expect(history).toHaveLength(7);
    const texts = history.map(messageText);
    expect(texts.some((text) => text.includes('old user one'))).toBe(true);
    expect(texts.some((text) => text.includes('recent assistant three'))).toBe(true);
    await ctx.expectResumeMatches();
  });

  it('sends the full history when the newest message alone exceeds the budget', async () => {
    const ctx = await openTestAgent();
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: PRE_SHRINK_CAPABILITIES,
    });
    ctx.appendExchange(1, 'old user one', 'old assistant one', 20);
    ctx.appendExchange(2, 'recent user two', `recent assistant two ${'d'.repeat(200_000)}`, 40);
    const completed = ctx.once('compaction.completed');

    ctx.mockNextResponse({ type: 'text', text: 'Oversized-tail summary.' });
    await ctx.rpc.beginCompaction({});
    await completed;

    expect(ctx.llmCalls).toHaveLength(1);
    const history = ctx.llmCalls[0]!.history;
    expect(history).toHaveLength(5);
    const texts = history.map(messageText);
    expect(texts.some((text) => text.includes('old user one'))).toBe(true);
    expect(texts.some((text) => text.includes('recent assistant two'))).toBe(true);
    const events = ctx.newEvents();
    expect(events).toContainEqual(
      expect.objectContaining({
        event: 'compaction.completed',
        args: expect.objectContaining({
          result: expect.objectContaining({ compactedCount: 4 }),
        }),
      }),
    );
    await ctx.expectResumeMatches();
  });
});

describe('FullCompaction prompt-cache prefix', () => {
  const DEFERRED_TOOL = 'mcp__srv__deferred';
  const AUTO_COMPACTION_HEADROOM = 2_000;
  const TOOL_SELECT_SCENARIOS = [
    { label: 'tool select disabled', toolSelect: false, loadSchema: false },
    { label: 'a deferred tool announced', toolSelect: true, loadSchema: false },
    { label: 'a deferred tool schema loaded', toolSelect: true, loadSchema: true },
  ] as const;
  const MEDIA_SCENARIOS = ['none', 'media-degraded', 'media-stripped'] as const;
  const CASES = (['manual', 'auto'] as const).flatMap((trigger) =>
    TOOL_SELECT_SCENARIOS.flatMap((scenario) =>
      MEDIA_SCENARIOS.map((media) => ({ trigger, ...scenario, media })),
    ),
  );

  async function runFirstTurn(
    toolSelect: boolean,
    loadSchema: boolean,
    media: (typeof MEDIA_SCENARIOS)[number],
  ): Promise<TestAgentContext> {
    const ctx = await openTestAgent({
      initialConfig: { providers: {}, loopControl: { reservedContextSize: 0 } },
    });
    ctx.configure({
      provider: CATALOGUED_PROVIDER,
      modelCapabilities: { ...CATALOGUED_MODEL_CAPABILITIES, dynamically_loaded_tools: toolSelect },
    });
    await ctx.restorePersisted();
    await ctx.rpc.setPermission({ mode: 'yolo' });
    ctx.get(IAgentToolRegistryService).register(
      mcpTool(DEFERRED_TOOL, { type: 'object', properties: { query: { type: 'string' } } }),
      { source: 'mcp', disclosure: 'deferred' },
    );
    if (media !== 'none') {
      ctx.appendRichToolExchange();
      ctx.appendRichToolExchange();
      ctx.mockNextProviderResponse({
        error:
          media === 'media-degraded'
            ? new APIRequestTooLargeError(413, 'Request Entity Too Large')
            : new APIStatusError(400, 'unsupported image format: image/avif is not supported', false),
      });
    }
    if (loadSchema) {
      ctx.mockNextResponse({
        type: 'function',
        id: 'call_select',
        name: 'select_tools',
        arguments: JSON.stringify({ names: [DEFERRED_TOOL] }),
      });
    }
    ctx.mockNextProviderResponse({
      parts: [{ type: 'text', text: 'Ready.' }],
      usage: { inputOther: 10_000, output: 10, inputCacheRead: 0, inputCacheCreation: 0 },
    });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'use the deferred tool' }] });
    await ctx.untilTurnEnd();
    return ctx;
  }

  function countMedia(history: readonly Message[]): number {
    return history.reduce(
      (count, message) =>
        count +
        message.content.filter((part) => part.type === 'image_url' || part.type === 'video_url')
          .length,
      0,
    );
  }

  it.each(CASES)(
    'keeps the $trigger compaction request a prefix extension with $label and $media',
    async ({ trigger, toolSelect, loadSchema, media }) => {
      const ctx = await runFirstTurn(toolSelect, loadSchema, media);
      const loopCalls = ctx.llmCalls.length;
      const lastLoopCall = ctx.llmCalls.at(-1)!;
      const announced = lastLoopCall.history.some((message) =>
        messageText(message).includes('<tools_added>'),
      );
      expect(announced).toBe(toolSelect);
      expect(lastLoopCall.history.some((message) => message.tools !== undefined)).toBe(loadSchema);
      expect(loopCalls).toBe((loadSchema ? 2 : 1) + (media === 'none' ? 0 : 1));
      if (media !== 'none') {
        expect(countMedia(ctx.llmCalls[0]!.history)).toBeGreaterThan(2);
        expect(countMedia(lastLoopCall.history)).toBe(media === 'media-degraded' ? 2 : 0);
      }

      ctx.mockNextResponse({ type: 'text', text: 'Prefix summary.' });
      if (trigger === 'manual') {
        const completed = ctx.once('compaction.completed');
        await ctx.rpc.beginCompaction({});
        await completed;
      } else {
        ctx.kimiConfig = {
          ...ctx.kimiConfig,
          loopControl: {
            reservedContextSize:
              CATALOGUED_MODEL_CAPABILITIES.max_context_tokens - AUTO_COMPACTION_HEADROOM,
          },
        };
        const largePrompt = `large prompt ${'x'.repeat(AUTO_COMPACTION_HEADROOM * 6)}`;
        ctx.mockNextResponse({ type: 'text', text: 'Answered after compaction.' });
        await ctx.rpc.prompt({ input: [{ type: 'text', text: largePrompt }] });
        await ctx.untilTurnEnd();
      }

      const compactionCall = ctx.llmCalls[loopCalls]!;
      expect(messageText(compactionCall.history.at(-1))).toBe(
        renderCompactionInstruction({ source: trigger }),
      );
      expect(findGenerateCallPrefixBreak(lastLoopCall, compactionCall)).toBeUndefined();
    },
  );
});

