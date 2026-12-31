import { afterEach, beforeEach, describe, expect, it } from 'bun:test';

import { IAgentToolSelectAnnouncementsService } from '#/features/toolSelect/toolSelectAnnouncements';

import {
  buildContextCompactionShape,
  COMPACT_USER_MESSAGE_HEAD_TOKENS,
  COMPACT_USER_MESSAGE_MAX_TOKENS,
  COMPACTION_ELISION_VARIANT,
  COMPACTION_SUFFIX_ELISION_VARIANT,
  HEAD_TAIL_RETENTION_STRATEGY_ID,
  IN_FLIGHT_TURN_MAX_TOKENS,
  selectCompactionUserMessages,
  selectRecentUserMessages,
  truncatePendingUserMessage,
  type CompactionRetentionInput,
  type CompactionRetentionStrategy,
  type TokenEstimate,
} from '#/agent/contextMemory/compactionHandoff';
import {
  applyContextCompactionRecord,
  readContextCompactionShapeInput,
} from '#/agent/contextMemory/contextOps';
import {
  closeTrailingOpenToolExchange,
  INHERITED_IN_FLIGHT_TOOL_OUTPUT,
} from '#/agent/contextMemory/openToolExchange';
import { renderToolResultForModel } from '#/agent/contextMemory/toolResultRender';
import { type ContextMessage } from '#/agent/contextMemory/types';
import { buildImageCompressionCaption } from '#/agent/media/image-compress';
import { ErrorCodes, isError2 } from '#/errors';
import { IAgentContextMemoryService, IAgentProfileService } from '#/index';
import { userPromptSubmitHookPart } from '#/llm-adapter/contract/compaction';
import { contextFromHistoryEntry, historyFromContextPreservingToolNotes } from '#/agent/loop/history';
import type { Message } from '#/llm-adapter/contract/message';
import {
  createUserMessage,
  type AssistantMessage as CoreAssistantMessage,
  type Message as CoreMessage,
  type UserMessage as CoreUserMessage,
} from '@moonshot-ai/core/llm/message';
import {
  estimateMessagesTokens as estimateTokensForMessagesCore,
  estimateMessageTokens as estimateTokensForMessageCore,
  estimateTextTokens as estimateTokens,
} from '@moonshot-ai/core/llm/context-usage';
import { IWireService } from '#/wire/wire';
import type { ToolCall } from '#/llm-adapter/contract/message';
import { skillActivationPart } from '#human/agent/origin';

import { createTestAgent, type TestAgentContext } from '../../harness';
import { renderSnapshot } from '../../harness/snapshots';

describe('Agent context', () => {
  let ctx: TestAgentContext;
  let context: IAgentContextMemoryService;
  let tokenCounting: TestAgentContext['tokenCounting'];
  let profile: IAgentProfileService;
  let wire: IWireService;

  beforeEach(async () => {
    ctx = createTestAgent({ initialConfig: { experimental: { tool_select: false } } });
    await ctx.open();
    ctx.get(IAgentToolSelectAnnouncementsService).dispose();
    context = ctx.get(IAgentContextMemoryService);
    tokenCounting = ctx.tokenCounting;
    profile = ctx.get(IAgentProfileService);
    wire = ctx.get(IWireService);
    await ctx.restorePersisted();
  });

  afterEach(async () => {
    try {
      await ctx.expectResumeMatches();
    } finally {
      await ctx.dispose();
    }
  });

  it('stores prompt origins without leaking them to LLM projection', () => {
    ctx.appendUserMessage([{ type: 'text', text: 'hello' }]);
    ctx.appendSystemReminder('Remember this.', { kind: 'injection', variant: 'host' });
    context.append({
      role: 'assistant',
      content: [],
      toolCalls: [{ type: 'function', id: 'call_origin', name: 'Run', arguments: '{}' }],
    });
    context.append({
      role: 'tool',
      content: [{ type: 'text', text: 'tool output' }],
      toolCalls: [],
      toolCallId: 'call_origin',
    });

    expect(context.get().map(({ role, origin }) => ({ role, origin }))).toEqual([
      { role: 'user', origin: { kind: 'user' } },
      { role: 'user', origin: { kind: 'injection', variant: 'host' } },
      { role: 'assistant', origin: undefined },
      { role: 'tool', origin: undefined },
    ]);
    expect(ctx.project().some((message) => 'origin' in message)).toBe(false);
  });

  it('renders tool error and empty-output status as model-visible text', () => {
    context.append({
      role: 'assistant',
      content: [],
      toolCalls: [
        { type: 'function', id: 'call_error', name: 'Run', arguments: '{}' },
        { type: 'function', id: 'call_empty', name: 'Run', arguments: '{}' },
      ],
    });
    context.append({
      role: 'tool',
      content: [
        {
          type: 'text',
          text: '<system>ERROR: Tool execution failed.</system>\npermission denied',
        },
      ],
      toolCalls: [],
      toolCallId: 'call_error',
    });
    context.append({
      role: 'tool',
      content: [{ type: 'text', text: '<system>Tool output is empty.</system>' }],
      toolCalls: [],
      toolCallId: 'call_empty',
    });

    expect(ctx.project()).toMatchObject([
      { role: 'assistant', toolCalls: [{ id: 'call_error' }, { id: 'call_empty' }] },
      {
        role: 'tool',
        content: [
          {
            type: 'text',
            text: '<system>ERROR: Tool execution failed.</system>\npermission denied',
          },
        ],
        toolCallId: 'call_error',
      },
      {
        role: 'tool',
        content: [{ type: 'text', text: '<system>Tool output is empty.</system>' }],
        toolCallId: 'call_empty',
      },
    ]);
  });

  it('treats a whitespace-only error output as empty', () => {
    expect(renderToolResultForModel({ output: '   \n\t ', isError: true })).toEqual([
      { type: 'text', text: '<system>ERROR: Tool execution failed. Tool output is empty.</system>' },
    ]);
  });

  it('drops empty text parts only in LLM projection', () => {
    const history: ContextMessage[] = [
      {
        role: 'user',
        content: [
          { type: 'text', text: '' },
          { type: 'text', text: 'Run the tool' },
        ],
        toolCalls: [],
      },
      {
        role: 'assistant',
        content: [{ type: 'text', text: '' }],
        toolCalls: [],
      },
      {
        role: 'assistant',
        content: [{ type: 'text', text: '' }],
        toolCalls: [{ type: 'function', id: 'call_empty', name: 'empty', arguments: '{}' }],
      },
      {
        role: 'tool',
        content: [{ type: 'text', text: 'done' }],
        toolCalls: [],
        toolCallId: 'call_empty',
      },
      {
        role: 'assistant',
        content: [{ type: 'think', think: '', encrypted: 'enc_empty_thinking' }],
        toolCalls: [],
      },
      {
        role: 'user',
        content: [{ type: 'text', text: '   ' }],
        toolCalls: [],
      },
    ];

    expect(ctx.project(history) as unknown as CoreMessage[]).toEqual([
      {
        role: 'user',
        content: [{ type: 'text', text: 'Run the tool' }],
      },
      {
        role: 'assistant',
        content: [],
        toolCalls: [{ type: 'function', id: 'call_empty', name: 'empty', arguments: '{}' }],
      },
      {
        role: 'tool',
        content: [{ type: 'text', text: 'done' }],
        toolCallId: 'call_empty',
      },
      {
        role: 'assistant',
        content: [{ type: 'think', think: '', encrypted: 'enc_empty_thinking' }],
        toolCalls: [],
      },
    ]);
    expect(history[0]?.content).toEqual([
      { type: 'text', text: '' },
      { type: 'text', text: 'Run the tool' },
    ]);
    expect(history[1]?.content).toEqual([{ type: 'text', text: '' }]);
  });

  it('renders tool result messages left empty by LLM projection cleanup as empty output', () => {
    const history: ContextMessage[] = [
      {
        role: 'assistant',
        content: [],
        toolCalls: [{ type: 'function', id: 'call_empty', name: 'empty', arguments: '{}' }],
      },
      {
        role: 'tool',
        content: [{ type: 'text', text: '' }],
        toolCallId: 'call_empty',
        toolCalls: [],
      },
    ];

    expect(ctx.project(history) as unknown as CoreMessage[]).toEqual([
      {
        role: 'assistant',
        content: [],
        toolCalls: [{ type: 'function', id: 'call_empty', name: 'empty', arguments: '{}' }],
      },
      {
        role: 'tool',
        content: [{ type: 'text', text: '<system>Tool output is empty.</system>' }],
        toolCallId: 'call_empty',
      },
    ]);
  });

  it('projects hook result messages into LLM projection', async () => {
    ctx.appendUserMessage([{ type: 'text', text: 'hooked input' }]);
    context.append({
      role: 'user',
      content: [
        {
          type: 'text',
          text: '<hook_result hook_event="UserPromptSubmit">\nhook response\n</hook_result>',
        },
      ],
      toolCalls: [],
      origin: { kind: 'hook_result', event: 'UserPromptSubmit' },
    });
    context.append({
      role: 'assistant',
      content: [
        {
          type: 'text',
          text: '<hook_result hook_event="UserPromptSubmit">\nblocked reason\n</hook_result>',
        },
      ],
      toolCalls: [],
      origin: { kind: 'hook_result', event: 'UserPromptSubmit', blocked: true },
    });
    context.append({
      role: 'user',
      content: [{ type: 'text', text: 'continue from stop hook' }],
      toolCalls: [],
      origin: { kind: 'hook_result', event: 'Stop' },
    });

    expect(context.get()).toHaveLength(4);
    expect(ctx.project() as unknown as CoreMessage[]).toEqual([
      {
        role: 'user',
        content: [{ type: 'text', text: 'hooked input' }],
      },
      {
        role: 'user',
        content: [
          {
            type: 'text',
            text: '<hook_result hook_event="UserPromptSubmit">\nhook response\n</hook_result>',
          },
        ],
      },
      {
        role: 'assistant',
        content: [
          {
            type: 'text',
            text: '<hook_result hook_event="UserPromptSubmit">\nblocked reason\n</hook_result>',
          },
        ],
        toolCalls: [],
      },
      {
        role: 'user',
        content: [{ type: 'text', text: 'continue from stop hook' }],
      },
    ]);
  });

  it('projects blocked UserPromptSubmit prompts into LLM projection', async () => {
    ctx.appendUserMessage([{ type: 'text', text: 'blocked prompt' }]);
    context.append({
      role: 'assistant',
      content: [
        {
          type: 'text',
          text: '<hook_result hook_event="UserPromptSubmit">\nblocked reason\n</hook_result>',
        },
      ],
      toolCalls: [],
      origin: { kind: 'hook_result', event: 'UserPromptSubmit', blocked: true },
    });
    ctx.appendUserMessage([{ type: 'text', text: 'safe followup' }]);

    expect(context.get()).toHaveLength(3);
    expect(ctx.project() as unknown as CoreMessage[]).toEqual([
      {
        role: 'user',
        content: [{ type: 'text', text: 'blocked prompt' }],
      },
      {
        role: 'assistant',
        content: [
          {
            type: 'text',
            text: '<hook_result hook_event="UserPromptSubmit">\nblocked reason\n</hook_result>',
          },
        ],
        toolCalls: [],
      },
      {
        role: 'user',
        content: [{ type: 'text', text: 'safe followup' }],
      },
    ]);
  });

  it('projects user, assistant, tool call, and tool result records into LLM history', async () => {
    profile.update({ activeToolNames: [] });
    ctx.appendAssistantText(1, 'earlier assistant');
    ctx.appendToolExchange();

    ctx.mockNextResponse({ type: 'text', text: 'done' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'continue' }] });

    await ctx.untilTurnEnd();
    expect(renderSnapshot(ctx.lastLlmInput())).toMatchInlineSnapshot(`
      "system: <system-prompt>
      tools: Agent, AgentSwarm, AskUserQuestion, Bash, CreateGoal, CronCreate, CronDelete, CronList, Edit, EnterSpecMode, ExitPlanMode, ExitSpecMode, FetchURL, GetGoal, Glob, Grep, Knowledge, Memory, Read, run_code, session_query, SetGoalBudget, Skill, SnapshotList, SpecRequestInstall, SpecSubmitForReview, TaskList, TaskOutput, TaskStop, TodoList, UpdateGoal, WebSearch, Workflow, Write
      messages:
        user: text "user before step 1"
        assistant: text "earlier assistant"
        user: text "lookup something"
        assistant: text "I will call Lookup."  calls call_lookup:Lookup { "query": "moon" }
        tool[call_lookup]: text "lookup result"
        user: text "continue""
    `);
  });

  it('keeps system reminders separate from real user prompts', async () => {
    profile.update({ activeToolNames: [] });
    ctx.appendSystemReminder('Remember the host note.', {
      kind: 'injection',
      variant: 'host',
    });

    ctx.mockNextResponse({ type: 'text', text: 'noted' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Real user prompt' }] });

    await ctx.untilTurnEnd();
    expect(renderSnapshot(ctx.lastLlmInput())).toMatchInlineSnapshot(`
      "system: <system-prompt>
      tools: Agent, AgentSwarm, AskUserQuestion, Bash, CreateGoal, CronCreate, CronDelete, CronList, Edit, EnterSpecMode, ExitPlanMode, ExitSpecMode, FetchURL, GetGoal, Glob, Grep, Knowledge, Memory, Read, run_code, session_query, SetGoalBudget, Skill, SnapshotList, SpecRequestInstall, SpecSubmitForReview, TaskList, TaskOutput, TaskStop, TodoList, UpdateGoal, WebSearch, Workflow, Write
      messages:
        user: text "<system-reminder>\\nRemember the host note.\\n</system-reminder>"
        user: text "Real user prompt""
    `);
  });

  it('defers system reminders until pending tool results are recorded and resumed', async () => {
    ctx.appendUserMessage([{ type: 'text', text: 'load a skill' }]);
    context.append({
      role: 'assistant',
      content: [],
      toolCalls: [
        { type: 'function', id: 'call_write', name: 'Write', arguments: '{}' },
        { type: 'function', id: 'call_skill', name: 'Skill', arguments: '{}' },
      ],
    });
    context.append({
      role: 'user',
      content: [{ type: 'text', text: '<system-reminder>\nskill body\n</system-reminder>' }],
      toolCalls: [],
      origin: {
        kind: 'skill_activation',
        activationId: 'act_skill',
        skillName: 'demo',
        trigger: 'model-tool',
      },
    });

    expect(context.get().map((message) => message.role)).toEqual(['user', 'assistant', 'user']);
    expect(ctx.project().map((message) => message.role)).toEqual([
      'user',
      'assistant',
      'tool',
      'tool',
      'user',
    ]);

    context.append({
      role: 'tool',
      content: [{ type: 'text', text: 'wrote file' }],
      toolCalls: [],
      toolCallId: 'call_write',
    });
    expect(ctx.project().map((message) => message.role)).toEqual([
      'user',
      'assistant',
      'tool',
      'tool',
      'user',
    ]);

    context.append({
      role: 'tool',
      content: [{ type: 'text', text: 'skill loaded' }],
      toolCalls: [],
      toolCallId: 'call_skill',
    });

    expect(ctx.project().map((message) => message.role)).toEqual([
      'user',
      'assistant',
      'tool',
      'tool',
      'user',
    ]);
    expect(ctx.project()[4]?.content).toEqual([
      { type: 'text', text: '<system-reminder>\nskill body\n</system-reminder>' },
    ]);
  });

  it('clears context before the next LLM request', async () => {
    profile.update({ activeToolNames: [] });
    ctx.appendUserMessage([{ type: 'text', text: 'stale user message' }]);
    await ctx.rpc.clearContext({});

    ctx.mockNextResponse({ type: 'text', text: 'fresh' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'fresh prompt' }] });

    await ctx.untilTurnEnd();
    expect(renderSnapshot(ctx.lastLlmInput())).toMatchInlineSnapshot(`
      "system: <system-prompt>
      tools: Agent, AgentSwarm, AskUserQuestion, Bash, CreateGoal, CronCreate, CronDelete, CronList, Edit, EnterSpecMode, ExitPlanMode, ExitSpecMode, FetchURL, GetGoal, Glob, Grep, Knowledge, Memory, Read, run_code, session_query, SetGoalBudget, Skill, SnapshotList, SpecRequestInstall, SpecSubmitForReview, TaskList, TaskOutput, TaskStop, TodoList, UpdateGoal, WebSearch, Workflow, Write
      messages:
        user: text "stale user message\\n\\nfresh prompt""
    `);
  });

  it('includes new user messages as pending until the next usage update', () => {
    ctx.appendAssistantTextWithUsage(1, 'previous answer', 1_000);
    expect(tokenCounting.get().measured).toBe(1_000);

    ctx.appendUserMessage([{ type: 'text', text: 'next user prompt'.repeat(20) }]);

    const pendingMessages = context.get().slice(-1);
    expect(tokenCounting.get().size).toBe(
      tokenCounting.get().measured + estimateTokensForMessages(pendingMessages),
    );
  });

  it('keeps tool results pending when step usage covers only through the assistant message', () => {
    ctx.appendUserMessage([{ type: 'text', text: 'lookup pending tokens' }]);
    context.append({
      role: 'assistant',
      content: [],
      toolCalls: [{ type: 'function', id: 'call_pending_tokens', name: 'Lookup', arguments: '{}' }],
      usage: {
        inputCacheRead: 0,
        inputCacheCreation: 0,
        inputOther: 1_280,
        output: 0,
      },
    });
    context.append({
      role: 'tool',
      content: [{ type: 'text', text: 'large tool result '.repeat(50) }],
      toolCalls: [],
      toolCallId: 'call_pending_tokens',
    });

    const pendingMessages = context.get().slice(-1);
    expect(tokenCounting.get().measured).toBe(1_280);
    expect(tokenCounting.get().size).toBe(1_280 + estimateTokensForMessages(pendingMessages));
  });

  it('keeps zero-usage steps pending instead of zeroing tokenCount', () => {
    ctx.appendAssistantTextWithUsage(1, 'previous answer', 1_000);
    expect(tokenCounting.get().measured).toBe(1_000);

    ctx.appendUserMessage([{ type: 'text', text: 'next prompt' }]);

    expect(tokenCounting.get().measured).toBe(1_000);
    expect(tokenCounting.get().size).toBeGreaterThanOrEqual(tokenCounting.get().measured);
  });

  it('get(start, end) returns the size of a context-message range', () => {
    ctx.appendAssistantTextWithUsage(1, 'previous answer', 1_000);
    expect(tokenCounting.get()).toEqual({ size: 1_000, measured: 1_000, estimated: 0 });

    ctx.appendUserMessage([{ type: 'text', text: 'pending one'.repeat(20) }]);
    ctx.appendUserMessage([{ type: 'text', text: 'pending two'.repeat(20) }]);

    const messages = context.get();
    const tailEstimate = estimateTokensForMessages(messages.slice(2));

    expect(tokenCounting.get()).toEqual({
      size: 1_000 + tailEstimate,
      measured: 1_000,
      estimated: tailEstimate,
    });

    const firstPending = estimateTokensForMessages(messages.slice(2, 3));
    expect(tokenCounting.get(2, 3)).toEqual({
      size: firstPending,
      measured: 0,
      estimated: firstPending,
    });

    expect(tokenCounting.get(0, 2)).toEqual({ size: 1_000, measured: 1_000, estimated: 0 });

    const prefixHead = estimateTokensForMessages(messages.slice(0, 1));
    expect(tokenCounting.get(0, 1)).toEqual({
      size: prefixHead,
      measured: prefixHead,
      estimated: 0,
    });

    const assistant = estimateTokensForMessages(messages.slice(1, 2));
    expect(tokenCounting.get(1, 3)).toEqual({
      size: assistant + firstPending,
      measured: assistant,
      estimated: firstPending,
    });

    expect(tokenCounting.get(-2)).toEqual({
      size: tailEstimate,
      measured: 0,
      estimated: tailEstimate,
    });
    expect(tokenCounting.get(0, -2)).toEqual({ size: 1_000, measured: 1_000, estimated: 0 });
    expect(tokenCounting.get(-3, -1)).toEqual({
      size: assistant + firstPending,
      measured: assistant,
      estimated: firstPending,
    });

    expect(tokenCounting.get(-1, -3)).toEqual({ size: 0, measured: 0, estimated: 0 });
  });

  it('resets the measured context size when the context is cleared', () => {
    ctx.appendAssistantTextWithUsage(1, 'answer', 1_000);
    expect(tokenCounting.get().measured).toBe(1_000);

    ctx.clearContext();

    expect(tokenCounting.get()).toEqual({ size: 0, measured: 0, estimated: 0 });
  });

  it('restores the real measured anchor when undo truncates the ledger', async () => {
    ctx.appendTurnExchange('u1', 'a1', 1_000);
    ctx.appendTurnExchange('u2', 'a2', 2_000);
    expect(tokenCounting.get().measured).toBe(2_000);

    await ctx.undoHistory(1);

    const surviving = context.get();
    expect(surviving.map((m) => m.role)).toEqual(['user', 'assistant']);
    expect(tokenCounting.get()).toEqual({ size: 1_000, measured: 1_000, estimated: 0 });
  });

  it('keeps the measured prefix when undo removes only the unmeasured tail', async () => {
    ctx.appendTurnExchange('u1', 'a1', 1_000);
    ctx.appendTurnExchange('u2', 'a2');
    expect(tokenCounting.get().measured).toBe(1_000);

    await ctx.undoHistory(1);

    expect(context.get().map((m) => m.role)).toEqual(['user', 'assistant']);
    expect(tokenCounting.get()).toEqual({ size: 1_000, measured: 1_000, estimated: 0 });
  });

  it('undo only counts real user prompts, skipping task notifications', async () => {
    ctx.appendTurnExchange('u1', 'first response');
    ctx.appendTurnExchange('u2', 'second response');

    context.append({
      role: 'user',
      content: [{ type: 'text', text: 'background task completed' }],
      toolCalls: [],
      origin: {
        kind: 'task',
        taskId: 'bash-001',
        status: 'completed',
        notificationId: 'task:bash-001:completed',
      },
    });

    expect(context.get().map((m) => m.role)).toEqual([
      'user',
      'assistant',
      'user',
      'assistant',
      'user',
    ]);

    await ctx.undoHistory(1);

    expect(context.get().map((m) => m.role)).toEqual(['user', 'assistant']);
  });

  it('keeps un-owned injection messages from the undone turn in the rebuilt context', async () => {
    ctx.appendUserTurn('earlier question');
    ctx.appendUserTurn('do the work');
    context.append(
      userMessage('Plan mode is active', {
        kind: 'injection',
        variant: 'plan_mode',
      }),
    );
    context.append({
      role: 'assistant',
      content: [{ type: 'text', text: 'work done' }],
      toolCalls: [],
      origin: undefined,
    });

    await ctx.undoHistory(1);

    expect(context.get()).toEqual([
      expect.objectContaining({
        role: 'user',
        content: [{ type: 'text', text: 'earlier question' }],
        origin: { kind: 'user' },
      }),
      expect.objectContaining({
        role: 'user',
        content: [{ type: 'text', text: 'Plan mode is active' }],
        origin: { kind: 'injection', variant: 'plan_mode' },
      }),
    ]);
  });

  it('keeps the image compression caption inline and removes it with its prompt on undo', async () => {
    profile.update({ activeToolNames: [] });
    const caption = buildImageCompressionCaption({
      original: { width: 3264, height: 666, byteLength: 344 * 1024, mimeType: 'image/png' },
      final: { width: 2000, height: 408, byteLength: 282 * 1024, mimeType: 'image/png' },
      originalPath: '/tmp/originals/shot.png',
    });
    ctx.mockNextResponse({ type: 'text', text: 'done' });
    await ctx.rpc.prompt({
      input: [{ type: 'text', text: `inspect this image ${caption}` }],
    });
    await ctx.untilTurnEnd();

    expect(context.get()).toMatchObject([
      {
        origin: { kind: 'user' },
        id: expect.any(String),
        content: [{ type: 'text', text: `inspect this image ${caption}` }],
      },
      { role: 'assistant' },
    ]);

    await ctx.undoHistory(1);

    expect(context.get()).toEqual([]);
  });

  describe('notification projection', () => {
    it('does not merge a cron-fire envelope into an adjacent user message', () => {
      const cronEnvelope =
        '<cron-fire jobId="deadbeef" cron="*/5 * * * *" recurring="true" coalescedCount="1" stale="false">\n<prompt>\ncheck the deploy\n</prompt>\n</cron-fire>';
      const messages = ctx.project([
        userMessage(cronEnvelope, {
          kind: 'cron_job',
          jobId: 'deadbeef',
          cron: '*/5 * * * *',
          recurring: true,
          coalescedCount: 1,
          stale: false,
        }),
        userMessage('Actual follow-up from the user', { kind: 'user' }),
      ]);
      expect(messages).toHaveLength(2);
      expect(textOf(messages[0]!)).toBe(cronEnvelope);
      expect(textOf(messages[1]!)).toBe('Actual follow-up from the user');
    });

    it('uses message origin to keep non-user-origin messages separate', () => {
      const messages = ctx.project([
        userMessage('Host reminder without an XML prefix', {
          kind: 'injection',
          variant: 'host',
        }),
        userMessage('Actual follow-up from the user', { kind: 'user' }),
      ]);

      expect(messages).toHaveLength(2);
      expect(textOf(messages[0]!)).toBe('Host reminder without an XML prefix');
      expect(textOf(messages[1]!)).toBe('Actual follow-up from the user');
    });

    it('only merges user-role messages with user origin', () => {
      const messages = ctx.project([
        userMessage('First real prompt', { kind: 'user' }),
        userMessage('Second real prompt', { kind: 'user' }),
        userMessage('No origin prompt'),
        userMessage('Third real prompt', { kind: 'user' }),
      ]);

      expect(messages).toHaveLength(3);
      expect(textOf(messages[0]!)).toBe('First real prompt\n\nSecond real prompt');
      expect(textOf(messages[1]!)).toBe('No origin prompt');
      expect(textOf(messages[2]!)).toBe('Third real prompt');
    });
  });

  describe('compaction handoff under a zero estimator', () => {
    const zero: TokenEstimate = { text: () => 0, message: () => 0, messages: () => 0 };
    const coreUser = (text: string, origin?: ContextMessage['origin']): CoreUserMessage =>
      createUserMessage(text, origin === undefined ? undefined : { origin });
    const originOf = (message: CoreMessage | ContextMessage): ContextMessage['origin'] =>
      (message.attributes?.origin as ContextMessage['origin']) ?? (message as ContextMessage).origin;
    const usageOf = (message: CoreMessage | undefined) =>
      message?.role === 'assistant' ? message.attributes?.usage : undefined;

    it('keeps every user message without elision', () => {
      const messages = Array.from({ length: 300 }, (_, i) =>
        coreUser(`user ${i} ${'x'.repeat(400)}`),
      );

      const zeroed = selectCompactionUserMessages(
        messages,
        COMPACT_USER_MESSAGE_MAX_TOKENS,
        COMPACT_USER_MESSAGE_HEAD_TOKENS,
        zero.message,
      );
      expect(zeroed.elided).toBe(false);
      expect(zeroed.head).toHaveLength(0);
      expect(zeroed.tail).toHaveLength(messages.length);

      expect(selectCompactionUserMessages(messages).elided).toBe(true);

      const hooked: CoreUserMessage = {
        role: 'user',
        content: [
          {
            type: 'text',
            text: '<hook_result hook_event="UserPromptSubmit">\nhook note\n</hook_result>',
            meta: { contentType: 'text/xml', source: 'user prompt submit hook' },
          },
          { type: 'text', text: 'x'.repeat(4000) },
        ],
      };
      const truncated = selectRecentUserMessages([hooked], 10);
      expect(truncated[0]?.content[0]).toMatchObject({
        type: 'text',
        text: '<hook_result hook_event="UserPromptSubmit">\nhook note\n</hook_result>',
        meta: { contentType: 'text/xml', source: 'user prompt submit hook' },
      });
      expect(truncated[0]?.content).toHaveLength(2);

      const selection = selectCompactionUserMessages([hooked], 10, 10);
      expect(selection.head).toEqual([]);
      expect(selection.tail).toEqual([]);
      expect(selection.elided).toBe(true);
      expect(selection.omittedTokens).toBeGreaterThan(0);
      expect(hooked.content).toHaveLength(2);
    });

    it('keeps the in-flight turn ahead of the summary', () => {
      const inFlight: CoreAssistantMessage = {
        role: 'assistant',
        content: [{ type: 'text', text: 'in-flight reply' }],
        toolCalls: [],
      };
      const history: CoreMessage[] = [
        coreUser('u1'),
        {
          role: 'assistant',
          content: [{ type: 'text', text: 'a1' }],
          toolCalls: [],
        },
        coreUser('u2'),
        inFlight,
      ];

      const shape = buildContextCompactionShape(
        history,
        { summary: 'summary', compactedCount: 4, tokensBefore: 0, inFlightTurn: [inFlight] },
        zero,
      );

      expect(shape.messages.map((m) => m.role)).toEqual(['user', 'user', 'assistant', 'user', 'user']);
      expect(shape.messages[2]).toBe(inFlight);
      expect(originOf(shape.messages[3]!)?.kind).toBe('compaction_summary');
      expect(originOf(shape.messages[4]!)).toEqual({
        kind: 'injection',
        variant: 'compaction_continuation',
      });
    });

    it('bounds an oversized in-flight turn to its most recent complete exchanges', () => {
      const inFlight: CoreMessage[] = [];
      for (let index = 0; index < 24; index++) {
        inFlight.push({
          role: 'assistant',
          content: [{ type: 'text', text: `step ${String(index)} ${'s'.repeat(3_000)}` }],
          toolCalls: [{ type: 'function', id: `call_${String(index)}`, name: 'Run', arguments: '{}' }],
        });
        inFlight.push({
          role: 'tool',
          content: [{ type: 'text', text: `result ${String(index)} ${'r'.repeat(3_000)}` }],
          toolCallId: `call_${String(index)}`,
        });
      }
      const history: CoreMessage[] = [coreUser('u1'), ...inFlight];
      const input = {
        summary: 'summary',
        compactedCount: history.length,
        tokensBefore: 100_000,
        inFlightTurn: inFlight,
        postCompactionBudget: 80_000,
      };

      const shape = buildContextCompactionShape(history, input);

      expect(shape.inFlightTurn?.length).toBeGreaterThan(0);
      expect(shape.inFlightTurn?.length).toBeLessThan(inFlight.length);
      expect(shape.inFlightTurn?.at(-1)).toBe(inFlight.at(-1));
      expect(shape.inFlightTurn?.[0]?.role).toBe('assistant');
      expect(
        estimateCoreMessages(shape.inFlightTurn ?? []),
      ).toBeLessThanOrEqual(IN_FLIGHT_TURN_MAX_TOKENS);
      expect(shape.tokensAfter).toBeLessThan(input.tokensBefore);

      const record = {
        type: 'context.apply_compaction',
        agentId: 'main',
        summary: shape.summary,
        contextSummary: shape.contextSummary,
        inFlightTurn: shape.inFlightTurn?.map((message) => contextFromHistoryEntry(message)),
        compactedCount: shape.compactedCount,
        tokensBefore: shape.tokensBefore,
        tokensAfter: shape.tokensAfter,
        keptUserMessageCount: shape.keptUserMessageCount,
        keptHeadUserMessageCount: shape.keptHeadUserMessageCount,
        postCompactionBudget: shape.postCompactionBudget,
        protectedTailStart: shape.protectedTailStart,
        retentionStrategy: shape.retentionStrategy,
      };
      expect(applyContextCompactionRecord(history.map((m) => contextFromHistoryEntry(m)), record)).toEqual(
        shape.messages.map((m) => contextFromHistoryEntry(m)),
      );
    });

    it('falls back to a zero tokensAfter', () => {
      const history: CoreMessage[] = [
        coreUser('u1'),
        {
          role: 'assistant',
          content: [{ type: 'text', text: 'a1' }],
          toolCalls: [],
        },
      ];

      const shape = buildContextCompactionShape(
        history,
        { summary: 'summary', compactedCount: 2, tokensBefore: 0 },
        zero,
      );

      expect(shape.tokensAfter).toBe(0);
      expect(shape.messages.map((m) => m.role)).toEqual(['user', 'user', 'user']);
      expect(originOf(shape.messages[1]!)?.kind).toBe('compaction_summary');
      expect(originOf(shape.messages[2]!)).toEqual({
        kind: 'injection',
        variant: 'compaction_continuation',
      });
    });

    it('keeps injections appended after the compacted prefix and drops those inside it', () => {
      const history: CoreMessage[] = [
        coreUser('u1'),
        coreUser('old reminder', { kind: 'injection', variant: 'host' }),
        {
          role: 'assistant',
          content: [{ type: 'text', text: 'a1' }],
          toolCalls: [],
        },
        coreUser('new reminder', { kind: 'injection', variant: 'tool_update_pending' }),
        coreUser('new user'),
      ];

      const shape = buildContextCompactionShape(history, {
        summary: 'summary',
        compactedCount: 3,
        tokensBefore: 0,
      });

      expect(shape.messages).toHaveLength(4);
      expect(textOfCore(shape.messages[0]!)).toBe('u1');
      expect(originOf(shape.messages[1]!)?.kind).toBe('compaction_summary');
      expect(shape.messages[2]).toBe(history[3]);
      expect(textOfCore(shape.messages[3]!)).toBe('new user');
      expect(shape.messages.map(textOfCore)).not.toContain('old reminder');
      expect(shape.appendedInjectionCount).toBe(1);
    });

    it('counts injections appended after the compacted prefix into tokensAfter', () => {
      const base: CoreMessage[] = [coreUser('u1'), {
        role: 'assistant',
        content: [{ type: 'text', text: 'a1' }],
        toolCalls: [],
      }];
      const appended = coreUser('new reminder', { kind: 'injection', variant: 'host' });

      const without = buildContextCompactionShape(base, {
        summary: 'summary',
        compactedCount: 2,
        tokensBefore: 0,
      });
      const withInjection = buildContextCompactionShape([...base, appended], {
        summary: 'summary',
        compactedCount: 2,
        tokensBefore: 0,
      });

      expect(withInjection.tokensAfter).toBe(
        without.tokensAfter + estimateCoreMessages([appended]),
      );
    });
  });

  describe('legacy compaction layout', () => {
    const coreUser = (text: string, origin?: ContextMessage['origin']): CoreUserMessage =>
      createUserMessage(text, origin === undefined ? undefined : { origin });
    it('keeps the verbatim summary followed by the uncompacted tail', () => {
      const history: CoreMessage[] = [coreUser('old'), coreUser('tail')];
      const legacySummary: CoreAssistantMessage = {
        role: 'assistant',
        content: [{ type: 'text', text: 'legacy summary' }],
        toolCalls: [],
        attributes: { origin: { kind: 'compaction_summary' } },
      };
      const input = {
        summary: 'legacy summary',
        legacySummaryMessage: legacySummary,
        compactedCount: 1,
        tokensBefore: 100,
        tokensAfter: 20,
        legacyTail: true,
      };

      const shape = buildContextCompactionShape(history, input);

      expect(shape.messages[0]).toBe(legacySummary);
      expect(shape.messages[1]).toBe(history[1]);
      expect(shape.messages.map(textOfCore)).toEqual(['legacy summary', 'tail']);
    });
  });

  it('preserves surrogate pairs and marks omitted text when truncating an oversized pending input', () => {
    const original = createUserMessage(`start ${'x😀'.repeat(2_000)} end`);
    const truncated = truncatePendingUserMessage(original, 600);

    expect(truncated).toBeDefined();
    expect(estimateCoreMessage(truncated!)).toBeLessThanOrEqual(600);
    const text = textOfCore(truncated!);
    expect(text).toContain('start ');
    expect(text).toContain(' end');
    expect(text).toContain('Treat this as an excerpt, not the complete input');
    expect(text).not.toMatch(/[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]/u);
  });

  describe('compaction retention strategy', () => {
    const summary = 'condensed work';
    const coreUser = (text: string, origin?: ContextMessage['origin']): CoreUserMessage =>
      createUserMessage(text, origin === undefined ? undefined : { origin });
    const originOf = (message: CoreMessage | ContextMessage): ContextMessage['origin'] =>
      (message.attributes?.origin as ContextMessage['origin']) ?? (message as ContextMessage).origin;
    const summaryTokens = (s: ReturnType<typeof buildContextCompactionShape>) =>
      estimateCoreMessages(s.messages.filter((message) => originOf(message)?.kind === 'compaction_summary'));
    const nonExemptTokens = (messages: readonly CoreMessage[], protectedTailStart?: number) => {
      const committed = messages.filter((message) => message.attributes?.partial !== true);
      const end = protectedTailStart ?? committed.length;
      return estimateCoreMessages(committed.slice(0, end));
    };
    const anchor = (tokens: number): CoreAssistantMessage => ({
      role: 'assistant',
      content: [{ type: 'text', text: 'reply' }],
      toolCalls: [],
      attributes: {
        usage: { inputOther: tokens - 50, output: 50, inputCacheRead: 0, inputCacheCreation: 0 },
      },
    });

    it('separates retained tool exchanges from the previous context usage on apply and replay', () => {
      const step: CoreAssistantMessage = {
        ...anchor(315_000),
        toolCalls: [{ type: 'function' as const, id: 'read', name: 'Read', arguments: '{}' }],
      };
      const result: CoreMessage = {
        role: 'tool', toolCallId: 'read', content: [{ type: 'text', text: 'result' }],
      };
      const history: CoreMessage[] = [coreUser('do the work'), step, result, coreUser('continue')];
      const input = { summary, compactedCount: 3, tokensBefore: 315_000, inFlightTurn: [step, result] };
      const shape = buildContextCompactionShape(history, input);
      expect(shape.tokensAfter).toBe(estimateCoreMessages(shape.messages));
      expect(shape.messages.find((m) => m.role === 'assistant')?.attributes?.usage).toBeUndefined();
      expect(shape.messages.map((m) => m.role)).toEqual(['user', 'assistant', 'tool', 'user', 'user']);
      expect(step.attributes?.usage?.inputOther).toBe(314_950);
      const replayed = applyContextCompactionRecord(history.map((m) => contextFromHistoryEntry(m)), {
        ...input,
        inFlightTurn: input.inFlightTurn.map((m) => contextFromHistoryEntry(m)),
        keptUserMessageCount: 1,
      });
      expect(replayed).toEqual(shape.messages.map((m) => contextFromHistoryEntry(m)));
    });

    it('matches the unbounded shape when the budget comfortably fits the kept prefix and suffix', () => {
      const history: CoreMessage[] = [coreUser('u1'), anchor(10_000), coreUser('pending')];
      const input = { summary, compactedCount: 2, tokensBefore: 10_000 };
      const unbounded = buildContextCompactionShape(history, input);
      const bounded = buildContextCompactionShape(history, {
        ...input,
        postCompactionBudget: 60_000,
        protectedTailStart: 3,
        retentionStrategy: HEAD_TAIL_RETENTION_STRATEGY_ID,
      });

      expect(bounded.messages).toEqual(unbounded.messages);
    });

    it('keeps the first user message pinned while trimming the tail and older post-cut inputs', () => {
      const first = coreUser(`first ${'a'.repeat(2_000)}`, { kind: 'user' });
      const mid = coreUser(`mid ${'b'.repeat(12_000)}`, { kind: 'user' });
      const tailUser = coreUser(`tail ${'c'.repeat(12_000)}`, { kind: 'user' });
      const oldPending = coreUser(`older pending ${'d'.repeat(16_000)}`, { kind: 'user' });
      const newPending = coreUser('newest pending question', { kind: 'user' });
      const history: CoreMessage[] = [first, anchor(10_000), mid, anchor(30_000), tailUser, anchor(60_000), oldPending, newPending];
      const budget = 4_000;

      const shape = buildContextCompactionShape(history, {
        summary,
        compactedCount: 6,
        tokensBefore: 60_000,
        postCompactionBudget: budget,
        protectedTailStart: history.length,
        retentionStrategy: HEAD_TAIL_RETENTION_STRATEGY_ID,
      });

      expect(shape.messages[0]).toBe(first);
      expect(shape.messages.map(textOfCore)).toContain('newest pending question');
      expect(shape.messages.map(textOfCore).join('\n')).not.toContain('older pending');
      expect(shape.messages.map(textOfCore).join('\n')).not.toContain('mid bbb');
      expect(shape.messages.some((message) => hasCoreInjectionVariant(message, COMPACTION_ELISION_VARIANT))).toBe(true);
      expect(shape.messages.some((message) => hasCoreInjectionVariant(message, COMPACTION_SUFFIX_ELISION_VARIANT))).toBe(true);
      expect(nonExemptTokens(shape.messages)).toBeLessThanOrEqual(budget);
      expect(summaryTokens(shape)).toBeGreaterThan(0);
    });

    it('omits an oversized first user message whole rather than slicing a prefix fragment', () => {
      const hugeFirst = coreUser(`huge-first-marker ${'x'.repeat(20_000)}`, { kind: 'user' });
      const recent = coreUser('recent short question', { kind: 'user' });
      const shape = buildContextCompactionShape([hugeFirst, anchor(30_000), recent, anchor(40_000)], {
        summary,
        compactedCount: 4,
        tokensBefore: 40_000,
        postCompactionBudget: 5_000,
        retentionStrategy: HEAD_TAIL_RETENTION_STRATEGY_ID,
      });

      expect(shape.messages.map(textOfCore).join('\n')).not.toContain('huge-first-marker');
      expect(shape.messages.map(textOfCore)).toContain('recent short question');
      const elision = shape.messages.find((message) => hasCoreInjectionVariant(message, COMPACTION_ELISION_VARIANT));
      expect(textOfCore(elision!)).not.toContain('the messages above this note are the oldest user input');
      expect(textOfCore(elision!)).toContain('covered by the compaction summary');
    });

    it('prioritizes user messages dropped before summarization over summarized tail messages', () => {
      const unsummarizedFirst = coreUser(`unsummarized-first ${'u'.repeat(2_000)}`, { kind: 'user' });
      const summarizedLater = coreUser(`summarized-later ${'s'.repeat(10_000)}`, { kind: 'user' });
      const history: CoreMessage[] = [unsummarizedFirst, anchor(10_000), summarizedLater, anchor(30_000)];
      const shape = buildContextCompactionShape(history, {
        summary,
        compactedCount: 4,
        droppedCount: 2,
        tokensBefore: 30_000,
        postCompactionBudget: 3_000,
        retentionStrategy: HEAD_TAIL_RETENTION_STRATEGY_ID,
      });

      expect(shape.messages[0]).toBe(unsummarizedFirst);
      expect(shape.messages.map(textOfCore).join('\n')).not.toContain('summarized-later');
      const elision = shape.messages.find((message) => hasCoreInjectionVariant(message, COMPACTION_ELISION_VARIANT));
      expect(textOfCore(elision!)).toContain('covered by the compaction summary');
    });

    it('drops legacy post-cut tool exchanges as atomic units without leaving orphan tool results', () => {
      const calls: ToolCall[] = [
        { type: 'function', id: 'call_1', name: 'Read', arguments: '{}' },
        { type: 'function', id: 'call_2', name: 'Read', arguments: '{}' },
      ];
      const legacyAssistant: CoreAssistantMessage = { role: 'assistant', content: [], toolCalls: calls };
      const legacyTools: CoreMessage[] = calls.map((call) => ({
        role: 'tool',
        toolCallId: call.id,
        content: [{ type: 'text', text: 'y'.repeat(8_000) }],
      }));
      const pending = coreUser('continue after legacy tools', { kind: 'user' });
      const first = coreUser('first prompt', { kind: 'user' });
      const shape = buildContextCompactionShape([first, anchor(50_000), legacyAssistant, ...legacyTools, pending], {
        summary,
        compactedCount: 2,
        tokensBefore: 50_000,
        postCompactionBudget: 3_000,
        retentionStrategy: HEAD_TAIL_RETENTION_STRATEGY_ID,
      });

      expect(shape.messages[0]).toBe(first);
      expect(shape.messages.some((message) => message.role === 'assistant')).toBe(false);
      expect(shape.messages.some((message) => message.role === 'tool')).toBe(false);
      expect(shape.messages.at(-1)).toBe(pending);
      expect(nonExemptTokens(shape.messages)).toBeLessThanOrEqual(3_000);
    });

    it('drops a trailing legacy tool exchange whole when no pending user input exists and budget is tight', () => {
      const call: ToolCall = { type: 'function', id: 'call_only', name: 'Read', arguments: '{}' };
      const legacyAssistant: CoreAssistantMessage = { role: 'assistant', content: [{ type: 'text', text: 'reading file' }], toolCalls: [call] };
      const legacyTool: CoreMessage = { role: 'tool', toolCallId: 'call_only', content: [{ type: 'text', text: 'w'.repeat(8_000) }] };
      const first = coreUser('first prompt', { kind: 'user' });
      const shape = buildContextCompactionShape([first, anchor(50_000), legacyAssistant, legacyTool], {
        summary,
        compactedCount: 2,
        tokensBefore: 50_000,
        postCompactionBudget: 2_000,
        retentionStrategy: HEAD_TAIL_RETENTION_STRATEGY_ID,
      });

      expect(shape.messages[0]).toBe(first);
      expect(shape.messages.some((message) => message.role === 'assistant')).toBe(false);
      expect(shape.messages.some((message) => message.role === 'tool')).toBe(false);
      const suffixElision = shape.messages.find((message) => hasCoreInjectionVariant(message, COMPACTION_SUFFIX_ELISION_VARIANT));
      expect(textOfCore(suffixElision!)).toContain('no post-cut messages could be retained');
    });

    it('bounds a single oversized pending input with an explicit notice and media placeholders', () => {
      const pending: CoreUserMessage = {
        role: 'user',
        attributes: { origin: { kind: 'user' } },
        content: [
          { type: 'image_url', imageUrl: { url: 'data:image/png;base64,AAAA' } },
          { type: 'text', text: `analyze this log: ${'z'.repeat(60_000)} END_OF_LOG` },
        ],
      };
      const first = coreUser('first prompt', { kind: 'user' });
      const shape = buildContextCompactionShape([first, anchor(80_000), pending], {
        summary,
        compactedCount: 2,
        tokensBefore: 80_000,
        postCompactionBudget: 3_000,
        retentionStrategy: HEAD_TAIL_RETENTION_STRATEGY_ID,
      });

      const trimmed = shape.messages.at(-1)!;
      expect(trimmed).not.toBe(pending);
      const text = textOfCore(trimmed);
      expect(text).toContain('[image omitted: dropped to fit the request media budget]');
      expect(text).toContain('analyze this log:');
      expect(text).toContain('END_OF_LOG');
      expect(text).toContain('Treat this as an excerpt, not the complete input');
      expect(nonExemptTokens(shape.messages)).toBeLessThanOrEqual(3_000);
    });

    it('exempts in-flight arrivals after protectedTailStart and replays the exact same shape', () => {
      const first = coreUser('first prompt', { kind: 'user' });
      const pending = coreUser(`pending ${'p'.repeat(30_000)}`, { kind: 'user' });
      const steer = coreUser('steer arrived mid-compaction', { kind: 'user' });
      const lateNote = coreUser('late background note', { kind: 'injection', variant: 'host' });
      const history: CoreMessage[] = [first, anchor(80_000), pending, steer, lateNote];
      const input = {
        summary,
        compactedCount: 2,
        tokensBefore: 80_000,
        postCompactionBudget: 2_500,
        protectedTailStart: 3,
        retentionStrategy: HEAD_TAIL_RETENTION_STRATEGY_ID,
      };

      const live = buildContextCompactionShape(history, input);
      expect(live.messages.at(-2)).toBe(steer);
      expect(live.messages.at(-1)).toBe(lateNote);
      expect(nonExemptTokens(live.messages, live.protectedTailStart)).toBeLessThanOrEqual(2_500);

      const record = {
        type: 'context.apply_compaction',
        agentId: 'main',
        summary: live.summary,
        contextSummary: live.contextSummary,
        compactedCount: live.compactedCount,
        tokensBefore: live.tokensBefore,
        tokensAfter: live.tokensAfter,
        keptUserMessageCount: live.keptUserMessageCount,
        keptHeadUserMessageCount: live.keptHeadUserMessageCount,
        postCompactionBudget: live.postCompactionBudget,
        protectedTailStart: live.protectedTailStart,
        retentionStrategy: live.retentionStrategy,
      };
      expect(readContextCompactionShapeInput(record)).toMatchObject(input);
      const placeholder: ContextMessage = { role: 'assistant', content: [], toolCalls: [], partial: true };
      expect(
        applyContextCompactionRecord([...history.map((m) => contextFromHistoryEntry(m)), placeholder], record),
      ).toEqual(live.messages.map((m) => contextFromHistoryEntry(m)));
    });

    it('delegates retention to the injected strategy with the full committed history', () => {
      const first = coreUser('first', { kind: 'user' });
      const pending = coreUser('pending', { kind: 'user' });
      let seen: CompactionRetentionInput | undefined;
      const custom: CompactionRetentionStrategy = {
        id: 'custom-test',
        retain: (input) => {
          seen = input;
          return { beforeSummary: [], afterSummary: [], keptUserMessageCount: 0 };
        },
      };
      const shape = buildContextCompactionShape([first, anchor(10_000), pending], {
        summary,
        compactedCount: 2,
        droppedCount: 1,
        tokensBefore: 10_000,
        postCompactionBudget: 1_234,
      }, undefined, custom);

      expect(seen?.history).toHaveLength(3);
      expect(seen?.compactedCount).toBe(2);
      expect(seen?.droppedCount).toBe(1);
      expect(seen?.maxTokens).toBe(1_234);
      expect(shape.messages.map((message) => originOf(message)?.kind)).toEqual(['compaction_summary', 'injection']);
    });

    it('replays unversioned pre-strategy records with the original truncated fragments so later cut points stay aligned', () => {
      const first = userMessage(`FIRST ${'a'.repeat(4_000)}`, { kind: 'user' });
      const middle = userMessage('b'.repeat(88_000), { kind: 'user' });
      const last = userMessage(`LAST ${'c'.repeat(4_000)}`, { kind: 'user' });
      const history = [first, middle, last];
      const unversionedRecord = {
        type: 'context.apply_compaction',
        agentId: 'main',
        summary: 'sum',
        compactedCount: 3,
        tokensBefore: 40_000,
        tokensAfter: 20_000,
        keptUserMessageCount: 4,
        keptHeadUserMessageCount: 2,
      };

      const replayed = applyContextCompactionRecord(history, unversionedRecord);
      const texts = replayed.map(textOf);
      expect(replayed).toHaveLength(7);
      expect(texts[0]).toBe(textOf(first));
      expect(/^b+$/.test(texts[1]!)).toBe(true);
      expect(textOf(middle).startsWith(texts[1]!)).toBe(true);
      expect(replayed[2]?.origin).toEqual({ kind: 'injection', variant: COMPACTION_ELISION_VARIANT });
      expect(/^b+$/.test(texts[3]!)).toBe(true);
      expect(textOf(middle).endsWith(texts[3]!)).toBe(true);
      expect(texts[4]).toBe(textOf(last));
      expect(replayed[5]?.origin?.kind).toBe('compaction_summary');

      const laterUser = userMessage('follow-up after upgrade', { kind: 'user' });
      const laterAnchor: ContextMessage = contextFromHistoryEntry(anchor(25_000));
      const afterSecond = applyContextCompactionRecord([...replayed, laterUser, laterAnchor], {
        type: 'context.apply_compaction',
        agentId: 'main',
        summary: 'second sum',
        compactedCount: replayed.length + 2,
        keptUserMessageCount: 2,
        retentionStrategy: HEAD_TAIL_RETENTION_STRATEGY_ID,
      });
      expect(afterSecond.map(textOf)).toContain('follow-up after upgrade');
      expect(afterSecond.some((message) => message.role === 'assistant')).toBe(false);
    });

    it('retains unsummarized user messages above the 2k head cap when they fit the available budget', () => {
      const originalTask = coreUser(`original-task ${'t'.repeat(8_000)}`, { kind: 'user' });
      expect(estimateCoreMessage(originalTask)).toBeGreaterThan(COMPACT_USER_MESSAGE_HEAD_TOKENS);
      const later = coreUser('later summarized question', { kind: 'user' });
      const shape = buildContextCompactionShape([originalTask, anchor(10_000), later, anchor(20_000)], {
        summary,
        compactedCount: 4,
        droppedCount: 2,
        tokensBefore: 20_000,
        postCompactionBudget: 20_000,
        retentionStrategy: HEAD_TAIL_RETENTION_STRATEGY_ID,
      });

      expect(shape.messages[0]).toBe(originalTask);
      expect(shape.messages.some((message) => hasCoreInjectionVariant(message, COMPACTION_ELISION_VARIANT))).toBe(false);
    });

    it('spends the pending-input excerpt budget on user text instead of repeating preserved hook and skill parts', () => {
      const skill = skillActivationPart(`SKILL-BLOCK ${'s'.repeat(2_000)}`, 'act-1');
      const hook = userPromptSubmitHookPart('<hook_result hook_event="UserPromptSubmit">\nhook note\n</hook_result>');
      const pending: CoreUserMessage = {
        role: 'user',
        attributes: { origin: { kind: 'user' } },
        content: [skill, hook, { type: 'text', text: `ACTUAL-QUESTION ${'q'.repeat(8_000)} QUESTION-END` }],
      };

      const truncated = truncatePendingUserMessage(pending, 1_200);
      expect(truncated).toBeDefined();
      expect(estimateCoreMessage(truncated!)).toBeLessThanOrEqual(1_200);
      expect(truncated!.content[0]).toBe(skill);
      expect(truncated!.content[1]).toBe(hook);
      expect(truncated!.content).toHaveLength(3);
      const excerptPart = truncated!.content[2]!;
      const excerpt = partTextOf(excerptPart);
      expect(excerpt).toContain('ACTUAL-QUESTION');
      expect(excerpt).toContain('QUESTION-END');
      expect(excerpt).not.toContain('SKILL-BLOCK');
      expect(excerpt).not.toContain('hook note');
    });

    it('rejects unknown persisted retention strategies instead of silently diverging on replay', () => {
      const record = {
        type: 'context.apply_compaction',
        agentId: 'main',
        summary,
        compactedCount: 1,
        keptUserMessageCount: 0,
        retentionStrategy: 'missing-strategy',
      };
      let caught: unknown;
      try {
        applyContextCompactionRecord([userMessage('u1')], record);
      } catch (error) {
        caught = error;
      }
      expect(isError2(caught)).toBe(true);
      expect(caught).toMatchObject({ code: ErrorCodes.STORAGE_DECODE_FAILED });
    });

    it('returns undefined from truncatePendingUserMessage when the secondary estimate still exceeds maxTokens', () => {
      const pending = coreUser(`start ${'x'.repeat(2_000)} end`);
      const oversizedEstimate = {
        text: () => 50,
        message: () => 200,
        messages: () => 10,
      };
      expect(truncatePendingUserMessage(pending, 100, oversizedEstimate)).toBeUndefined();
    });

    it('subtracts unsummarized tokens from the latest fallback budget when suffix is empty', () => {
      const unsummarizedMessage = coreUser('unsummarized-lead');
      const summarizedHead = coreUser('summarized-head');
      const summarizedTail = coreUser('summarized-tail');
      const estimate = {
        text: (text: string) => (text.includes('unsummarized-lead') ? 1_900 : text.length),
        message: (message: CoreMessage) => {
          const text = textOfCore(message);
          if (text.includes('unsummarized-lead')) return 1_900;
          if (text.includes('summarized-head')) return 50;
          if (text.includes('summarized-tail')) return 150;
          return 100;
        },
        messages: (messages: readonly CoreMessage[]) =>
          messages.reduce((sum, message) => sum + estimate.message(message), 0),
      };
      const shape = buildContextCompactionShape(
        [unsummarizedMessage, summarizedHead, summarizedTail],
        {
          summary,
          compactedCount: 3,
          droppedCount: 1,
          tokensBefore: 2_100,
          postCompactionBudget: 2_000,
          retentionStrategy: HEAD_TAIL_RETENTION_STRATEGY_ID,
        },
        estimate,
      );
      expect(shape.messages.some((message) => textOfCore(message).includes('unsummarized-lead'))).toBe(true);
      expect(shape.messages.some((message) => textOfCore(message).includes('summarized-head'))).toBe(true);
      expect(shape.messages.some((message) => textOfCore(message).includes('summarized-tail'))).toBe(false);
    });
  });
});

function estimateTokensForMessages(messages: readonly ContextMessage[]): number {
  return estimateTokensForMessagesCore(messages as never);
}

function estimateCoreMessages(messages: readonly CoreMessage[]): number {
  return estimateTokensForMessagesCore(messages as never);
}

function estimateCoreMessage(message: CoreMessage): number {
  return estimateTokensForMessageCore(message as never);
}

function hasCoreInjectionVariant(message: CoreMessage, variant: string): boolean {
  const origin = message.attributes?.origin as ContextMessage['origin'];
  return origin?.kind === 'injection' && origin.variant === variant;
}

function partTextOf(part: ContextMessage['content'][number]): string {
  return part.type === 'text' ? part.text : '';
}

function userMessage(text: string, origin?: ContextMessage['origin']): ContextMessage {
  return {
    role: 'user',
    content: [{ type: 'text', text }],
    toolCalls: [],
    origin,
  };
}

function textOf(message: Message): string {
  return message.content
    .filter((part): part is { type: 'text'; text: string } => part.type === 'text')
    .map((part) => part.text)
    .join('');
}

function textOfCore(message: CoreMessage): string {
  return message.content
    .filter((part): part is { type: 'text'; text: string } => part.type === 'text')
    .map((part) => part.text)
    .join('');
}

describe('closeTrailingOpenToolExchange', () => {
  const user = createUserMessage('hi');
  const readCall: ToolCall = { type: 'function', id: 'call_read', name: 'Read', arguments: '{}' };
  const agentCall: ToolCall = {
    type: 'function',
    id: 'call_agent',
    name: 'Agent',
    arguments: '{}',
  };

  it('returns an empty seed for an empty history', () => {
    expect(closeTrailingOpenToolExchange([])).toEqual([]);
  });

  it('keeps a history without tool calls unchanged', () => {
    const history: CoreMessage[] = [user];
    expect(closeTrailingOpenToolExchange(history)).toEqual(history);
  });

  it('keeps a fully answered trailing exchange unchanged', () => {
    const history: CoreMessage[] = [
      user,
      { role: 'assistant', content: [], toolCalls: [readCall] },
      {
        role: 'tool',
        toolCallId: 'call_read',
        content: [{ type: 'text', text: 'contents' }],
      },
    ];
    expect(closeTrailingOpenToolExchange(history)).toEqual(history);
  });

  it('closes an unanswered trailing call with a synthetic in-flight result', () => {
    const assistant: CoreAssistantMessage = {
      role: 'assistant',
      content: [{ type: 'text', text: 'delegating the follow-up' }],
      toolCalls: [agentCall],
    };
    const seed = closeTrailingOpenToolExchange([user, assistant]);

    expect(seed).toHaveLength(3);
    expect(seed.slice(0, 2)).toEqual([user, assistant]);
    expect(seed[2]).toEqual({
      role: 'tool',
      toolCallId: 'call_agent',
      content: [{ type: 'text', text: INHERITED_IN_FLIGHT_TOOL_OUTPUT }],
    });
  });

  it('seals a partial assistant when closing an unanswered trailing call', () => {
    const assistant: CoreAssistantMessage = {
      role: 'assistant',
      content: [{ type: 'text', text: 'delegating the follow-up' }],
      toolCalls: [agentCall],
      attributes: { partial: true },
    };
    const seed = closeTrailingOpenToolExchange([user, assistant]);

    expect(seed[1]).toEqual({
      role: 'assistant',
      content: [{ type: 'text', text: 'delegating the follow-up' }],
      toolCalls: [agentCall],
    });
    expect(seed[2]).toMatchObject({
      role: 'tool',
      toolCallId: 'call_agent',
      content: [{ type: 'text', text: INHERITED_IN_FLIGHT_TOOL_OUTPUT }],
    });
  });

  it('preserves other assistant attributes when sealing a partial assistant', () => {
    const assistant: CoreAssistantMessage = {
      role: 'assistant',
      content: [],
      toolCalls: [agentCall],
      attributes: { partial: true, messageId: 'msg-1' },
    };
    const seed = closeTrailingOpenToolExchange([assistant]);

    expect(seed[0]).toEqual({
      role: 'assistant',
      content: [],
      toolCalls: [agentCall],
      attributes: { messageId: 'msg-1' },
    });
  });

  it('fills only the unanswered calls of a partially answered parallel batch', () => {
    const assistant: CoreAssistantMessage = {
      role: 'assistant',
      content: [],
      toolCalls: [readCall, agentCall],
    };
    const answered: CoreMessage = {
      role: 'tool',
      toolCallId: 'call_read',
      content: [{ type: 'text', text: 'contents' }],
    };
    const seed = closeTrailingOpenToolExchange([user, assistant, answered]);

    expect(seed).toHaveLength(4);
    expect(seed.slice(0, 3)).toEqual([user, assistant, answered]);
    expect(seed[3]).toMatchObject({
      role: 'tool',
      toolCallId: 'call_agent',
      content: [{ type: 'text', text: INHERITED_IN_FLIGHT_TOOL_OUTPUT }],
    });
  });
});
