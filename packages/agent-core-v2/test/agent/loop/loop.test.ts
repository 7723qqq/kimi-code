import { registerLegacyBeforeExecute } from '#test/harness/legacyHookCompat';
import { legacyTool } from '#test/tools/fixtures/execute-tool';
import { afterEach, beforeEach, describe, expect, it, spyOn } from 'bun:test';
import { getMaxListeners } from 'node:events';

import { contentsOf } from '@moonshot-ai/core/llm/requester';
import { type IDisposable } from '#/_base/di/lifecycle';
import { Event } from '#/_base/event';
import { toErrorMessage } from '#/_base/errors/errorMessage';
import { isUserCancellation, userCancellationReason } from '#/_base/utils/abort';
import { type AgentContext } from '#/agent/agentContext/agentContext';
import { type LoopRecordedEvent } from '#/agent/contextMemory/loopEventFold';
import { type ContextMessage, type PromptOrigin } from '#/agent/contextMemory/types';
import { IAgentFullCompactionService } from '#/features/compaction/fullCompaction';
import { type Turn } from '#/agent/loop/loop';
import { IAgentLoopService } from '#/agent/loop/loop';
import { IAgentPromptChannel } from '#/agent/loop/promptChannel';
import { CoreLoopEvent, lastUserMessage, onCoreTurnLifecycle } from '#/agent/loop/coreLoopEvent';
import { subscribeLegacyTurnEvents, type ProjectedTurnEvent } from '#/agent/loop/legacyTurnEventProjector';
import type { LoopEmitted } from '@moonshot-ai/core/loop/index';
import type { AgentLoopService } from '#/agent/loop/loopService';
import type { TurnStartedPayload, TurnStepInterruptedPayload } from '#/agent/loop/turnEvents';
import type { CacheBreakObservation } from '#/features/usage/agent/cacheBreak';
import type { TurnEndedPayload } from '#/agent/loop/turnOps';
import { agentContextOf } from '#/agent/scopeContext/scopeContext';
import { IAgentToolExecutorService } from '#/agent/toolExecutor/toolExecutor';
import { IAgentToolRegistryService } from '#/agent/toolRegistry/toolRegistry';
import { IEventBus } from '#/app/event/eventBus';
import { ProviderCatalogService } from '#/features/providerCatalog/catalog/providerCatalogService';
import { IPluginService } from '#/features/plugin/app/plugin';
import { ITelemetryService } from '#/app/telemetry/telemetry';
import { IAgentGoalService } from '#/features/goal/goalService';
import { IAgentProfileService } from '#/index';
import { APIProviderRateLimitError } from '#/llm-adapter/contract/errors';
import { type ModelRequestTiming } from '#/llm-adapter/model/model-requester';
import { type ExecutableTool } from '#/tool/toolContract';

import { loopUserAttributes, loopUserEntry } from '#/agent/loop/userEntry';
import { type ToolCall } from '#human/llm/message';
import { emptyUsage } from '#human/llm/usage';
import { waitForAssertion } from '#test/helpers/waitFor';

import { type AgentScopeCreatedEvent } from '../../../src/session/agentLifecycle/agentLifecycle';
import { IAgentLifecycleService } from '../../../src/session/agentLifecycle/agentLifecycle';
import { ISessionMetadata } from '../../../src/session/sessionMetadata/sessionMetadata';
import { drainSessionMetadataWrites } from '../../../src/session/sessionMetadata/sessionMetadataService';
import { stubPluginService } from '../../features/plugin/app/stubs';
import { type TelemetryRecord, recordingTelemetry } from '../../app/telemetry/stubs';
import {
  createTestAgent,
  openTestAgent,
  InMemoryWireRecordPersistence,
  providerHttpError,
  wireRecordPersistenceServices,
  type LegacyGenerateResult,
  type TestAgentContext,
  type TestAgentOptions,
} from '../../harness';
import { agentService } from '../../harness/agent';
import { appService } from '../../harness/agent';
import { sessionService } from '../../harness/agent';
import { permissionModeServices } from '../../harness/agent';
import { requesterFromGenerateFn } from '../../harness/index';
import { renderSnapshot } from '../../harness/snapshots';
import { turnEndedPayload, wireStepEnds } from './helpers';
import { submitPromptTurn } from './stubs';

type ProjectedOf<T extends ProjectedTurnEvent['type']> = Extract<ProjectedTurnEvent, { type: T }>;

function onProjected<T extends ProjectedTurnEvent['type']>(
  ctx: TestAgentContext,
  type: T,
  handler: (event: ProjectedOf<T>) => void,
): IDisposable {
  const loop = ctx.get(IAgentLoopService);
  return subscribeLegacyTurnEvents(ctx.get(IEventBus), {
    agentId: 'main',
    fallbackMessage: () => lastUserMessage(loop.rawHistory()),
    isTurnEnding: () => loop.snapshot().turn?.ending === true,
    snapshot: () => loop.snapshot(),
    onEvent: (event) => {
      if (event.type === type) handler(event as ProjectedOf<T>);
    },
  });
}

function collectProjected<T extends ProjectedTurnEvent['type']>(
  ctx: TestAgentContext,
  type: T,
): ProjectedOf<T>[] {
  const events: ProjectedOf<T>[] = [];
  onProjected(ctx, type, (event) => events.push(event));
  return events;
}

function onDelta(ctx: TestAgentContext, type: 'assistant.delta' | 'thinking.delta', handler: () => void): IDisposable {
  return onProjected(ctx, type, () =>{  handler(); });
}

type GenerateFn = NonNullable<TestAgentOptions['generate']>;

describe('Agent loop', () => {
  let ctx: TestAgentContext;
  let loop: IAgentLoopService;
  let profile: IAgentProfileService;

  beforeEach(async () => {
    ctx = createTestAgent();
    await ctx.open();
    await ctx.restorePersisted();
    loop = ctx.get(IAgentLoopService);
    profile = ctx.get(IAgentProfileService);
  });

  afterEach(async () => {
    try {
      await ctx.expectResumeMatches();
    } finally {
      await ctx.dispose();
    }
  });

  it('runs a text-only agent turn from prompt to completion', async () => {
    profile.update({ activeToolNames: [] });

    ctx.mockNextResponse(
      { type: 'think', think: '<think-1>' },
      { type: 'text', text: '<text-1>' },
      { type: 'think', think: '' },
      { type: 'text', text: '<text-2>' },
    );
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Hello' }] });

    expect(renderSnapshot(await ctx.untilTurnEnd())).toMatchInlineSnapshot(`
      "[emit] agent.status.updated        { "time": "<time>", "agentId": "main", "model": "mock-model", "thinkingEffort": "off", "persistent": false, "maxContextTokens": 1000000 }
      [wire] tools.set_active_tools      { "agentId": "main", "names": [], "time": "<time>" }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "system_prompt.settled", "systemPrompt": "You are a deterministic test agent." } }
      [emit] prompt.submitted            { "time": "<time>", "agentId": "main", "promptId": "<msg-1>", "userMessageId": "<msg-1>", "status": "running", "content": [ { "type": "text", "text": "Hello" } ], "origin": { "kind": "user" }, "createdAt": "<time>" }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "prompt.submitted", "message": { "role": "user", "content": [ { "type": "text", "text": "Hello" } ], "attributes": { "origin": { "kind": "user" }, "tracked": true, "promptId": "<msg-1>", "createdAt": "<time>", "userMessageId": "<msg-1>" } } } }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "turn.started", "turnId": 0, "trigger": "normal", "message": { "role": "user", "content": [ { "type": "text", "text": "Hello" } ], "attributes": { "origin": { "kind": "user" }, "tracked": true, "promptId": "<msg-1>", "createdAt": "<time>", "userMessageId": "<msg-1>" } }, "origin": { "kind": "user" }, "promptId": "<msg-1>", "promptIds": [ "<msg-1>" ] } }
      [wire] turn.prompt                 { "agentId": "main", "input": [ { "type": "text", "text": "Hello" } ], "origin": { "kind": "user" }, "promptId": "<msg-1>", "turnId": 0, "trigger": "normal", "time": "<time>" }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "message.appended", "turnId": 0, "source": "normal", "promptId": "<msg-1>", "message": { "role": "user", "content": [ { "type": "text", "text": "Hello" } ], "attributes": { "origin": { "kind": "user" }, "tracked": true, "promptId": "<msg-1>", "createdAt": "<time>", "userMessageId": "<msg-1>" } } } }
      [emit] context.spliced             { "time": "<time>", "agentId": "main", "start": 0, "deleteCount": 0, "messages": [ { "role": "user", "content": [ { "type": "text", "text": "Hello" } ], "id": "<msg-1>", "origin": { "kind": "user" } } ] }
      [wire] context.append_message      { "agentId": "main", "message": { "role": "user", "content": [ { "type": "text", "text": "Hello" } ], "id": "<msg-1>", "origin": { "kind": "user" } }, "time": "<time>" }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "step.started", "turnId": 0, "step": 1, "stepId": "<uuid-1>" } }
      [emit] prompt.started              { "time": "<time>", "agentId": "main", "promptId": "<msg-1>" }
      [wire] plugin.session_start        { "agentId": "main", "content": null, "time": "<time>" }
      [wire] tool_select.initialized     { "agentId": "main", "tools": [ "Agent", "AgentSwarm", "AskUserQuestion", "Bash", "CreateGoal", "CronCreate", "CronDelete", "CronList", "Edit", "EnterSpecMode", "ExitPlanMode", "ExitSpecMode", "FetchURL", "GetGoal", "Glob", "Grep", "Knowledge", "Memory", "Read", "run_code", "select_tools", "session_query", "SetGoalBudget", "Skill", "SnapshotList", "SpecRequestInstall", "SpecSubmitForReview", "TaskList", "TaskOutput", "TaskStop", "TodoList", "UpdateGoal", "WebSearch", "Workflow", "Write" ], "time": "<time>" }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "prompt.reminded", "message": { "role": "user", "content": [ { "type": "text", "text": "No tools are currently available for dynamic loading in this session. Do not call select_tools or guess tool names; use the tools you already have. Only a later <tools_added> announcement can make new tools loadable." } ], "attributes": { "origin": { "kind": "injection", "variant": "loadable-tools", "disclosure": { "kind": "snapshot", "revision": 0, "tools": [] }, "ownerPromptId": "<msg-1>" } } } } }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "message.appended", "turnId": 0, "step": 1, "source": "remind", "message": { "role": "user", "content": [ { "type": "text", "text": "No tools are currently available for dynamic loading in this session. Do not call select_tools or guess tool names; use the tools you already have. Only a later <tools_added> announcement can make new tools loadable." } ], "attributes": { "origin": { "kind": "injection", "variant": "loadable-tools", "disclosure": { "kind": "snapshot", "revision": 0, "tools": [] }, "ownerPromptId": "<msg-1>" } } } } }
      [emit] context.spliced             { "time": "<time>", "agentId": "main", "start": 1, "deleteCount": 0, "messages": [ { "role": "user", "content": [ { "type": "text", "text": "No tools are currently available for dynamic loading in this session. Do not call select_tools or guess tool names; use the tools you already have. Only a later <tools_added> announcement can make new tools loadable." } ], "origin": { "kind": "injection", "variant": "loadable-tools", "disclosure": { "kind": "snapshot", "revision": 0, "tools": [] }, "ownerPromptId": "<msg-1>" } } ] }
      [wire] context.append_message      { "agentId": "main", "message": { "role": "user", "content": [ { "type": "text", "text": "No tools are currently available for dynamic loading in this session. Do not call select_tools or guess tool names; use the tools you already have. Only a later <tools_added> announcement can make new tools loadable." } ], "origin": { "kind": "injection", "variant": "loadable-tools", "disclosure": { "kind": "snapshot", "revision": 0, "tools": [] }, "ownerPromptId": "<msg-1>" } }, "time": "<time>" }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "tools.settled", "tools": [ "Agent", "AgentSwarm", "AskUserQuestion", "Bash", "CreateGoal", "CronCreate", "CronDelete", "CronList", "Edit", "EnterSpecMode", "ExitPlanMode", "ExitSpecMode", "FetchURL", "GetGoal", "Glob", "Grep", "Knowledge", "Memory", "PowerShell", "Read", "run_code", "select_tools", "session_query", "SetGoalBudget", "Skill", "SnapshotList", "SpecRequestInstall", "SpecSubmitForReview", "TaskList", "TaskOutput", "TaskStop", "TodoList", "UpdateGoal", "WebSearch", "Workflow", "Write" ] } }
      [wire] tools.settled               { "agentId": "main", "tools": [ "Agent", "AgentSwarm", "AskUserQuestion", "Bash", "CreateGoal", "CronCreate", "CronDelete", "CronList", "Edit", "EnterSpecMode", "ExitPlanMode", "ExitSpecMode", "FetchURL", "GetGoal", "Glob", "Grep", "Knowledge", "Memory", "Read", "run_code", "select_tools", "session_query", "SetGoalBudget", "Skill", "SnapshotList", "SpecRequestInstall", "SpecSubmitForReview", "TaskList", "TaskOutput", "TaskStop", "TodoList", "UpdateGoal", "WebSearch", "Workflow", "Write" ], "time": "<time>" }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "llm.started", "provider": "openai", "model": "mock-model", "thinkingEffort": "off", "systemPromptHash": "ec9c34379c88babbc468ef2f3e0e08cd2f422c8c4a910664fb8bb394d703a575", "toolsHash": "<tools-hash>", "messageCount": 2, "turnId": 0, "step": 1 } }
      [wire] context.append_loop_event   { "agentId": "main", "event": { "type": "step.begin", "uuid": "<uuid-1>", "turnId": "0", "step": 1 }, "time": "<time>" }
      [wire] llm.tools_snapshot          { "agentId": "main", "hash": "<tools-hash>", "tools": [ "Agent", "AgentSwarm", "AskUserQuestion", "Bash", "CreateGoal", "CronCreate", "CronDelete", "CronList", "Edit", "EnterSpecMode", "ExitPlanMode", "ExitSpecMode", "FetchURL", "GetGoal", "Glob", "Grep", "Knowledge", "Memory", "Read", "run_code", "session_query", "SetGoalBudget", "Skill", "SnapshotList", "SpecRequestInstall", "SpecSubmitForReview", "TaskList", "TaskOutput", "TaskStop", "TodoList", "UpdateGoal", "WebSearch", "Workflow", "Write" ], "time": "<time>" }
      [wire] llm.request                 { "agentId": "main", "kind": "loop", "provider": "openai", "model": "mock-model", "modelAlias": "mock-model", "thinkingEffort": "off", "toolSelect": false, "systemPromptHash": "ec9c34379c88babbc468ef2f3e0e08cd2f422c8c4a910664fb8bb394d703a575", "toolsHash": "<tools-hash>", "messageCount": 1, "turnStep": "0.1", "time": "<time>" }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "llm.requested", "provider": "openai", "model": "mock-model", "thinkingEffort": "off", "systemPromptHash": "ec9c34379c88babbc468ef2f3e0e08cd2f422c8c4a910664fb8bb394d703a575", "toolsHash": "<tools-hash>", "messageCount": 1, "kind": "loop", "modelAlias": "mock-model", "turnStep": "0.1", "attempt": "1", "turnId": 0, "step": 1 } }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "llm.delta.response_header", "headers": { "content-type": "text/event-stream" }, "turnId": 0, "step": 1 } }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "llm.delta.message_id", "messageId": "mock-1", "turnId": 0, "step": 1 } }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "llm.delta.part", "part": { "type": "think", "think": "<think-1>", "reasoningKey": "reasoning_content" }, "block": 0, "turnId": 0, "step": 1 } }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "llm.delta.part", "part": { "type": "text", "text": "<text-1>" }, "block": 1, "turnId": 0, "step": 1 } }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "llm.delta.part", "part": { "type": "think", "think": "", "reasoningKey": "reasoning_content" }, "turnId": 0, "step": 1 } }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "llm.delta.part", "part": { "type": "text", "text": "<text-2>" }, "block": 1, "turnId": 0, "step": 1 } }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "llm.delta.usage", "usage": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>", "raw": { "prompt_tokens": "<tokens>", "completion_tokens": "<tokens>", "total_tokens": "<tokens>", "prompt_tokens_details": { "cached_tokens": "<tokens>" }, "completion_tokens_details": { "reasoning_tokens": 0 } } }, "turnId": 0, "step": 1 } }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "llm.delta.finish", "finish": { "finishReason": "completed", "rawFinishReason": "stop" }, "turnId": 0, "step": 1 } }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "llm.delta.timing", "turnId": 0, "step": 1 } }
      [wire] usage.record                { "agentId": "main", "model": "mock-model", "usage": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" }, "usageScope": "turn", "time": "<time>" }
      [emit] agent.status.updated        { "time": "<time>", "agentId": "main", "usage": { "byModel": { "mock-model": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" } }, "total": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" }, "currentTurn": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" } } }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "llm.ended", "turnId": 0, "step": 1, "outcome": { "type": "done", "message": { "role": "assistant", "content": [ { "type": "think", "think": "<think-1>", "reasoningKey": "reasoning_content" }, { "type": "text", "text": "<text-1><text-2>" } ], "toolCalls": [], "attributes": { "source": "llm", "model": { "provider": "openai", "model": "mock-model" }, "usage": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" }, "headers": { "content-type": "text/event-stream" }, "finish": { "finishReason": "completed", "rawFinishReason": "stop" }, "messageId": "mock-1" } }, "usage": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" }, "headers": { "content-type": "text/event-stream" }, "finish": { "finishReason": "completed", "rawFinishReason": "stop" }, "messageId": "mock-1", "timing": {} } }, "cache": { "modelAlias": "mock-model", "protocol": "openai", "providerType": "kimi", "messageCount": 1, "historyHash": "<fingerprint>", "thinkingEffort": "off", "inputTokens": 3, "cacheRead": 0, "cacheCreation": 0, "outputTokens": 10 } }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "message.appended", "turnId": 0, "step": 1, "source": "llm", "message": { "role": "assistant", "content": [ { "type": "think", "think": "<think-1>", "reasoningKey": "reasoning_content" }, { "type": "text", "text": "<text-1><text-2>" } ], "toolCalls": [], "attributes": { "source": "llm", "model": { "provider": "openai", "model": "mock-model" }, "usage": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" }, "headers": { "content-type": "text/event-stream" }, "finish": { "finishReason": "completed", "rawFinishReason": "stop" }, "messageId": "mock-1" } } } }
      [emit] context.spliced             { "time": "<time>", "agentId": "main", "start": 2, "deleteCount": 0, "messages": [ { "role": "assistant", "content": [ { "type": "think", "think": "<think-1>", "reasoningKey": "reasoning_content" }, { "type": "text", "text": "<text-1><text-2>" } ], "toolCalls": [], "providerMessageId": "mock-1", "usage": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" } } ] }
      [wire] context.append_loop_event   { "agentId": "main", "event": { "type": "content.part", "uuid": "<uuid-2>", "turnId": "0", "step": 1, "stepUuid": "<uuid-1>", "block": 0, "part": { "type": "think", "think": "<think-1>", "reasoningKey": "reasoning_content" }, "startedAt": "<time>" }, "time": "<time>" }
      [wire] context.append_loop_event   { "agentId": "main", "event": { "type": "content.part", "uuid": "<uuid-3>", "turnId": "0", "step": 1, "stepUuid": "<uuid-1>", "block": 1, "part": { "type": "text", "text": "<text-1><text-2>" }, "startedAt": "<time>" }, "time": "<time>" }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "step.ended", "turnId": 0, "step": 1, "outcome": { "type": "done" }, "timing": {}, "llmTiming": {} } }
      [wire] context.append_loop_event   { "agentId": "main", "event": { "type": "step.end", "uuid": "<uuid-1>", "turnId": "0", "step": 1, "finishReason": "end_turn", "usage": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" }, "messageId": "mock-1", "providerFinishReason": "completed", "rawFinishReason": "stop", "provider": "openai", "model": "mock-model" }, "time": "<time>" }
      [wire] turn.ended                  { "agentId": "main", "turnId": 0, "reason": "completed", "replyModel": { "provider": "openai", "model": "mock-model" }, "modelSteps": [ { "model": "mock-model", "provider": "openai", "isKfc": false, "step": 1, "role": "step" } ], "continuation": "none", "time": "<time>" }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "turn.ended", "turnId": 0, "outcome": { "type": "done" }, "promptId": "<msg-1>", "promptIds": [ "<msg-1>" ], "origin": { "kind": "user" }, "stopReason": "completed", "continuation": "none" }, "committed": { "type": "turn.ended", "time": "<time>", "agentId": "main", "turnId": 0, "reason": "completed", "replyModel": { "provider": "openai", "model": "mock-model" }, "modelSteps": [ { "model": "mock-model", "provider": "openai", "isKfc": false, "step": 1, "role": "step" } ], "continuation": "none" } }"
    `);
    expect(renderSnapshot(ctx.lastLlmInput())).toMatchInlineSnapshot(`
    "system: <system-prompt>
    tools: Agent, AgentSwarm, AskUserQuestion, Bash, CreateGoal, CronCreate, CronDelete, CronList, Edit, EnterSpecMode, ExitPlanMode, ExitSpecMode, FetchURL, GetGoal, Glob, Grep, Knowledge, Memory, Read, run_code, session_query, SetGoalBudget, Skill, SnapshotList, SpecRequestInstall, SpecSubmitForReview, TaskList, TaskOutput, TaskStop, TodoList, UpdateGoal, WebSearch, Workflow, Write
    messages:
      user: text "Hello""
  `);
  });

  it('persists a turn.ended wire record with the end reason and duration', async () => {
    profile.update({ activeToolNames: [] });

    ctx.mockNextResponse({ type: 'text', text: 'done' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Hello' }] });
    await ctx.untilTurnEnd();

    const record = (await ctx.persistedWireRecords()).find((entry) => entry.type === 'turn.ended');
    expect(record).toMatchObject({ turnId: 0, reason: 'completed' });
    expect(record?.['durationMs']).toEqual(expect.any(Number));
    expect(record?.['time']).toEqual(expect.any(Number));
  });

  it('restores the engine turn clock from the machine journal on resume', async () => {
    profile.update({ activeToolNames: [] });
    ctx.mockNextResponse({ type: 'text', text: 'first answer' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'first prompt' }] });
    await ctx.untilTurnEnd();

    const records = await ctx.persistedWireRecords();
    expect(records.some((record) => record.type === 'turn.ended')).toBe(true);

    const resumed = createTestAgent(
      wireRecordPersistenceServices(new InMemoryWireRecordPersistence(records)),
    );
    try {
      await resumed.restorePersisted();
      const turnIds: number[] = [];
      const subscription = onProjected(resumed, 'turn.started', (event) => turnIds.push(event.turnId));
      resumed.mockNextResponse({ type: 'text', text: 'second answer' });
      await resumed.rpc.prompt({ input: [{ type: 'text', text: 'second prompt' }] });
      await resumed.untilTurnEnd();
      subscription.dispose();

      expect(turnIds).toEqual([1]);
      const persisted = await resumed.persistedWireRecords();
      expect(
        persisted
          .filter((record) => record.type === 'turn.ended')
          .map((record) => record['turnId']),
      ).toEqual([0, 1]);
    } finally {
      await resumed.dispose();
    }
  });

  it('fails the turn after a filtered step completes', async () => {
    const coreEnds: LoopEmitted[] = [];
    const subscription = ctx.get(IEventBus).subscribe(CoreLoopEvent, (envelope) => {
      if (envelope.event.type === 'step.ended' || envelope.event.type === 'turn.ended') {
        coreEnds.push(envelope.event);
      }
    });
    ctx.mockNextProviderResponse({
      parts: [{ type: 'text', text: 'blocked' }],
      finishReason: 'filtered',
    });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Hello' }] });

    expect(renderSnapshot(await ctx.untilTurnEnd())).toMatchInlineSnapshot(`
      "[emit] agent.status.updated        { "time": "<time>", "agentId": "main", "model": "mock-model", "thinkingEffort": "off", "persistent": false, "maxContextTokens": 1000000 }
      [emit] prompt.submitted            { "time": "<time>", "agentId": "main", "promptId": "<msg-1>", "userMessageId": "<msg-1>", "status": "running", "content": [ { "type": "text", "text": "Hello" } ], "origin": { "kind": "user" }, "createdAt": "<time>" }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "prompt.submitted", "message": { "role": "user", "content": [ { "type": "text", "text": "Hello" } ], "attributes": { "origin": { "kind": "user" }, "tracked": true, "promptId": "<msg-1>", "createdAt": "<time>", "userMessageId": "<msg-1>" } } } }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "turn.started", "turnId": 0, "trigger": "normal", "message": { "role": "user", "content": [ { "type": "text", "text": "Hello" } ], "attributes": { "origin": { "kind": "user" }, "tracked": true, "promptId": "<msg-1>", "createdAt": "<time>", "userMessageId": "<msg-1>" } }, "origin": { "kind": "user" }, "promptId": "<msg-1>", "promptIds": [ "<msg-1>" ] } }
      [wire] turn.prompt                 { "agentId": "main", "input": [ { "type": "text", "text": "Hello" } ], "origin": { "kind": "user" }, "promptId": "<msg-1>", "turnId": 0, "trigger": "normal", "time": "<time>" }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "message.appended", "turnId": 0, "source": "normal", "promptId": "<msg-1>", "message": { "role": "user", "content": [ { "type": "text", "text": "Hello" } ], "attributes": { "origin": { "kind": "user" }, "tracked": true, "promptId": "<msg-1>", "createdAt": "<time>", "userMessageId": "<msg-1>" } } } }
      [emit] context.spliced             { "time": "<time>", "agentId": "main", "start": 0, "deleteCount": 0, "messages": [ { "role": "user", "content": [ { "type": "text", "text": "Hello" } ], "id": "<msg-1>", "origin": { "kind": "user" } } ] }
      [wire] context.append_message      { "agentId": "main", "message": { "role": "user", "content": [ { "type": "text", "text": "Hello" } ], "id": "<msg-1>", "origin": { "kind": "user" } }, "time": "<time>" }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "step.started", "turnId": 0, "step": 1, "stepId": "<uuid-1>" } }
      [emit] prompt.started              { "time": "<time>", "agentId": "main", "promptId": "<msg-1>" }
      [wire] plugin.session_start        { "agentId": "main", "content": null, "time": "<time>" }
      [wire] tool_select.initialized     { "agentId": "main", "tools": [ "Agent", "AgentSwarm", "AskUserQuestion", "Bash", "CreateGoal", "CronCreate", "CronDelete", "CronList", "Edit", "EnterSpecMode", "ExitPlanMode", "ExitSpecMode", "FetchURL", "GetGoal", "Glob", "Grep", "Knowledge", "Memory", "Read", "run_code", "select_tools", "session_query", "SetGoalBudget", "Skill", "SnapshotList", "SpecRequestInstall", "SpecSubmitForReview", "TaskList", "TaskOutput", "TaskStop", "TodoList", "UpdateGoal", "WebSearch", "Workflow", "Write" ], "time": "<time>" }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "prompt.reminded", "message": { "role": "user", "content": [ { "type": "text", "text": "No tools are currently available for dynamic loading in this session. Do not call select_tools or guess tool names; use the tools you already have. Only a later <tools_added> announcement can make new tools loadable." } ], "attributes": { "origin": { "kind": "injection", "variant": "loadable-tools", "disclosure": { "kind": "snapshot", "revision": 0, "tools": [] }, "ownerPromptId": "<msg-1>" } } } } }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "message.appended", "turnId": 0, "step": 1, "source": "remind", "message": { "role": "user", "content": [ { "type": "text", "text": "No tools are currently available for dynamic loading in this session. Do not call select_tools or guess tool names; use the tools you already have. Only a later <tools_added> announcement can make new tools loadable." } ], "attributes": { "origin": { "kind": "injection", "variant": "loadable-tools", "disclosure": { "kind": "snapshot", "revision": 0, "tools": [] }, "ownerPromptId": "<msg-1>" } } } } }
      [emit] context.spliced             { "time": "<time>", "agentId": "main", "start": 1, "deleteCount": 0, "messages": [ { "role": "user", "content": [ { "type": "text", "text": "No tools are currently available for dynamic loading in this session. Do not call select_tools or guess tool names; use the tools you already have. Only a later <tools_added> announcement can make new tools loadable." } ], "origin": { "kind": "injection", "variant": "loadable-tools", "disclosure": { "kind": "snapshot", "revision": 0, "tools": [] }, "ownerPromptId": "<msg-1>" } } ] }
      [wire] context.append_message      { "agentId": "main", "message": { "role": "user", "content": [ { "type": "text", "text": "No tools are currently available for dynamic loading in this session. Do not call select_tools or guess tool names; use the tools you already have. Only a later <tools_added> announcement can make new tools loadable." } ], "origin": { "kind": "injection", "variant": "loadable-tools", "disclosure": { "kind": "snapshot", "revision": 0, "tools": [] }, "ownerPromptId": "<msg-1>" } }, "time": "<time>" }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "tools.settled", "tools": [ "Agent", "AgentSwarm", "AskUserQuestion", "Bash", "CreateGoal", "CronCreate", "CronDelete", "CronList", "Edit", "EnterSpecMode", "ExitPlanMode", "ExitSpecMode", "FetchURL", "GetGoal", "Glob", "Grep", "Knowledge", "Memory", "PowerShell", "Read", "run_code", "select_tools", "session_query", "SetGoalBudget", "Skill", "SnapshotList", "SpecRequestInstall", "SpecSubmitForReview", "TaskList", "TaskOutput", "TaskStop", "TodoList", "UpdateGoal", "WebSearch", "Workflow", "Write" ] } }
      [wire] tools.settled               { "agentId": "main", "tools": [ "Agent", "AgentSwarm", "AskUserQuestion", "Bash", "CreateGoal", "CronCreate", "CronDelete", "CronList", "Edit", "EnterSpecMode", "ExitPlanMode", "ExitSpecMode", "FetchURL", "GetGoal", "Glob", "Grep", "Knowledge", "Memory", "Read", "run_code", "select_tools", "session_query", "SetGoalBudget", "Skill", "SnapshotList", "SpecRequestInstall", "SpecSubmitForReview", "TaskList", "TaskOutput", "TaskStop", "TodoList", "UpdateGoal", "WebSearch", "Workflow", "Write" ], "time": "<time>" }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "llm.started", "provider": "openai", "model": "mock-model", "thinkingEffort": "off", "systemPromptHash": "ec9c34379c88babbc468ef2f3e0e08cd2f422c8c4a910664fb8bb394d703a575", "toolsHash": "<tools-hash>", "messageCount": 2, "turnId": 0, "step": 1 } }
      [wire] context.append_loop_event   { "agentId": "main", "event": { "type": "step.begin", "uuid": "<uuid-1>", "turnId": "0", "step": 1 }, "time": "<time>" }
      [wire] llm.tools_snapshot          { "agentId": "main", "hash": "<tools-hash>", "tools": [ "Agent", "AgentSwarm", "AskUserQuestion", "Bash", "CreateGoal", "CronCreate", "CronDelete", "CronList", "Edit", "EnterSpecMode", "ExitPlanMode", "ExitSpecMode", "FetchURL", "GetGoal", "Glob", "Grep", "Knowledge", "Memory", "Read", "run_code", "session_query", "SetGoalBudget", "Skill", "SnapshotList", "SpecRequestInstall", "SpecSubmitForReview", "TaskList", "TaskOutput", "TaskStop", "TodoList", "UpdateGoal", "WebSearch", "Workflow", "Write" ], "time": "<time>" }
      [wire] llm.request                 { "agentId": "main", "kind": "loop", "provider": "openai", "model": "mock-model", "modelAlias": "mock-model", "thinkingEffort": "off", "toolSelect": false, "systemPromptHash": "ec9c34379c88babbc468ef2f3e0e08cd2f422c8c4a910664fb8bb394d703a575", "toolsHash": "<tools-hash>", "messageCount": 1, "turnStep": "0.1", "time": "<time>" }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "llm.requested", "provider": "openai", "model": "mock-model", "thinkingEffort": "off", "systemPromptHash": "ec9c34379c88babbc468ef2f3e0e08cd2f422c8c4a910664fb8bb394d703a575", "toolsHash": "<tools-hash>", "messageCount": 1, "kind": "loop", "modelAlias": "mock-model", "turnStep": "0.1", "attempt": "1", "turnId": 0, "step": 1 } }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "llm.delta.response_header", "headers": { "content-type": "text/event-stream" }, "turnId": 0, "step": 1 } }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "llm.delta.message_id", "messageId": "mock-1", "turnId": 0, "step": 1 } }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "llm.delta.part", "part": { "type": "text", "text": "blocked" }, "block": 0, "turnId": 0, "step": 1 } }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "llm.delta.usage", "usage": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>", "raw": { "prompt_tokens": "<tokens>", "completion_tokens": "<tokens>", "total_tokens": "<tokens>", "prompt_tokens_details": { "cached_tokens": "<tokens>" }, "completion_tokens_details": { "reasoning_tokens": 0 } } }, "turnId": 0, "step": 1 } }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "llm.delta.finish", "finish": { "finishReason": "filtered", "rawFinishReason": "content_filter" }, "turnId": 0, "step": 1 } }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "llm.delta.timing", "turnId": 0, "step": 1 } }
      [wire] usage.record                { "agentId": "main", "model": "mock-model", "usage": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" }, "usageScope": "turn", "time": "<time>" }
      [emit] agent.status.updated        { "time": "<time>", "agentId": "main", "usage": { "byModel": { "mock-model": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" } }, "total": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" }, "currentTurn": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" } } }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "llm.ended", "turnId": 0, "step": 1, "outcome": { "type": "done", "message": { "role": "assistant", "content": [ { "type": "text", "text": "blocked" } ], "toolCalls": [], "attributes": { "source": "llm", "model": { "provider": "openai", "model": "mock-model" }, "usage": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" }, "headers": { "content-type": "text/event-stream" }, "finish": { "finishReason": "filtered", "rawFinishReason": "content_filter" }, "messageId": "mock-1" } }, "usage": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" }, "headers": { "content-type": "text/event-stream" }, "finish": { "finishReason": "filtered", "rawFinishReason": "content_filter" }, "messageId": "mock-1", "timing": {} } }, "cache": { "modelAlias": "mock-model", "protocol": "openai", "providerType": "kimi", "messageCount": 1, "historyHash": "<fingerprint>", "thinkingEffort": "off", "inputTokens": 3, "cacheRead": 0, "cacheCreation": 0, "outputTokens": 5 } }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "message.appended", "turnId": 0, "step": 1, "source": "llm", "message": { "role": "assistant", "content": [ { "type": "text", "text": "blocked" } ], "toolCalls": [], "attributes": { "source": "llm", "model": { "provider": "openai", "model": "mock-model" }, "usage": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" }, "headers": { "content-type": "text/event-stream" }, "finish": { "finishReason": "filtered", "rawFinishReason": "content_filter" }, "messageId": "mock-1" } } } }
      [emit] context.spliced             { "time": "<time>", "agentId": "main", "start": 2, "deleteCount": 0, "messages": [ { "role": "assistant", "content": [ { "type": "text", "text": "blocked" } ], "toolCalls": [], "providerMessageId": "mock-1", "usage": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" } } ] }
      [wire] context.append_loop_event   { "agentId": "main", "event": { "type": "content.part", "uuid": "<uuid-2>", "turnId": "0", "step": 1, "stepUuid": "<uuid-1>", "block": 0, "part": { "type": "text", "text": "blocked" }, "startedAt": "<time>" }, "time": "<time>" }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "step.ended", "turnId": 0, "step": 1, "outcome": { "type": "done" }, "timing": {}, "llmTiming": {} } }
      [wire] context.append_loop_event   { "agentId": "main", "event": { "type": "step.end", "uuid": "<uuid-1>", "turnId": "0", "step": 1, "finishReason": "filtered", "usage": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" }, "messageId": "mock-1", "providerFinishReason": "filtered", "rawFinishReason": "content_filter", "provider": "openai", "model": "mock-model" }, "time": "<time>" }
      [wire] turn.ended                  { "agentId": "main", "turnId": 0, "reason": "failed", "error": { "code": "provider.filtered", "message": "Provider safety policy blocked the response.", "name": "ProviderFilteredError", "details": { "finishReason": "filtered" }, "retryable": false }, "interruptReason": "filtered", "replyModel": { "provider": "openai", "model": "mock-model" }, "modelSteps": [ { "model": "mock-model", "provider": "openai", "isKfc": false, "step": 1, "role": "step" } ], "continuation": "none", "time": "<time>" }
      [emit] core.loop.event             { "time": "<time>", "agentId": "main", "event": { "type": "turn.ended", "turnId": 0, "outcome": { "type": "failed", "error": { "code": "provider.filtered", "details": { "finishReason": "filtered" }, "retryable": false, "name": "ProviderFilteredError" } }, "promptId": "<msg-1>", "promptIds": [ "<msg-1>" ], "origin": { "kind": "user" }, "stopReason": "filtered", "continuation": "none" }, "committed": { "type": "turn.ended", "time": "<time>", "agentId": "main", "turnId": 0, "reason": "failed", "error": { "code": "provider.filtered", "message": "Provider safety policy blocked the response.", "name": "ProviderFilteredError", "details": { "finishReason": "filtered" }, "retryable": false }, "interruptReason": "filtered", "replyModel": { "provider": "openai", "model": "mock-model" }, "modelSteps": [ { "model": "mock-model", "provider": "openai", "isKfc": false, "step": 1, "role": "step" } ], "continuation": "none" } }"
    `);

    const stepCompleted = wireStepEnds(ctx).at(-1);

    expect(stepCompleted).toMatchObject({
      finishReason: 'filtered',
    });
    subscription.dispose();
    expect(coreEnds).toMatchObject([
      { type: 'step.ended', outcome: { type: 'done' } },
      {
        type: 'turn.ended',
        promptIds: [expect.any(String)],
        outcome: {
          type: 'failed',
          error: {
            code: 'provider.filtered',
            name: 'ProviderFilteredError',
            message: 'Provider safety policy blocked the response.',
            details: { finishReason: 'filtered' },
            retryable: false,
          },
        },
        stopReason: 'filtered',
      },
    ]);
  });

  it('keeps afterStep stopTurn ahead of a provider filtered finish', async () => {
    const hook = loop.hooks.onDidFinishStep.register('stop-filtered', async (hookCtx, next) => {
      hookCtx.stopTurn = true;
      hookCtx.stopReason = 'guard_stop';
      await next();
    });
    ctx.mockNextProviderResponse({
      parts: [{ type: 'text', text: 'partial' }],
      finishReason: 'filtered',
    });
    try {
      const { turn } = submitTurn(loop, 'Hello');
      await expect(turn.result).resolves.toEqual({
        type: 'completed',
        steps: 1,
        truncated: false,
        stopReason: 'guard_stop',
      });
    } finally {
      hook.dispose();
    }
  });

  it('keeps afterStep hook failures ahead of a provider filtered finish', async () => {
    const hookError = new Error('afterStep exploded');
    const hook = loop.hooks.onDidFinishStep.register('fail-filtered', async () => {
      throw hookError;
    });
    ctx.mockNextProviderResponse({
      parts: [{ type: 'text', text: 'partial' }],
      finishReason: 'filtered',
    });
    try {
      const { turn } = submitTurn(loop, 'Hello');
      await expect(turn.result).resolves.toEqual({
        type: 'failed',
        steps: 1,
        error: hookError,
      });
    } finally {
      hook.dispose();
    }
  });

  it('marks a completed turn as truncated when the provider stops at max tokens', async () => {
    profile.update({ activeToolNames: [] });
    ctx.mockNextProviderResponse({
      parts: [{ type: 'text', text: 'partial answer' }],
      finishReason: 'truncated',
      rawFinishReason: 'length',
    });

    const { turn } = submitTurn(loop, 'Hello');
    expect(turn).toBeDefined();

    await ctx.untilTurnEnd();
    await expect(turn.result).resolves.toEqual({
      type: 'completed',
      steps: 1,
      truncated: true,
    });

    const stepCompleted = wireStepEnds(ctx).at(-1);
    expect(stepCompleted).toMatchObject({
      finishReason: 'max_tokens',
      providerFinishReason: 'truncated',
      rawFinishReason: 'length',
    });
    expect(turnEndedPayload(ctx)).toMatchObject({ reason: 'completed' });
  });

  it('stops the turn when provider reports tool_calls without any tool call structure', async () => {
    profile.update({ activeToolNames: [] });
    ctx.mockNextProviderResponse({
      parts: [{ type: 'text', text: 'done' }],
      finishReason: 'tool_calls',
    });

    const { turn } = submitTurn(loop, 'Hello');
    expect(turn).toBeDefined();

    await ctx.untilTurnEnd();
    await expect(turn.result).resolves.toEqual({
      type: 'completed',
      steps: 1,
      truncated: false,
    });

    const stepCompleted = wireStepEnds(ctx).at(-1);
    expect(stepCompleted).toMatchObject({
      finishReason: 'other',
      providerFinishReason: 'tool_calls',
      rawFinishReason: 'tool_calls',
    });
  });

  it('lets a loop error handler recover a non-context loop error by retrying', async () => {
    profile.update({ activeToolNames: [] });
    const workTool: ExecutableTool = legacyTool({
      name: 'Work',
      description: 'Pretend to work.',
      parameters: { type: 'object', properties: {}, additionalProperties: false },
      resolveExecution: () => ({
        approvalRule: 'Work',
        execute: async () => ({ output: 'should never run' }),
      }),
    });
    ctx.get(IAgentToolRegistryService).register(workTool);
    const seenErrors: Array<{ readonly step: number | undefined; readonly message: string }> = [];

    loop.registerLoopErrorHandler({
      id: 'test-recover-generate-error',
      match: () => true,
      handle: async (hookCtx) => {
        seenErrors.push({
          step: hookCtx.step,
          message: toErrorMessage(hookCtx.error),
        });
        if (seenErrors.length === 1) {
          ctx.mockNextResponse({ type: 'text', text: 'Recovered.' });
          hookCtx.retry();
          return true;
        }
        return;
      },
    });

    ctx.mockNextProviderResponse(providerHttpError(400, 'Unexpected generate call #1'));
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Hello' }] });
    await ctx.untilTurnEnd();

    expect(seenErrors).toEqual([{ step: 1, message: 'Unexpected generate call #1' }]);
    expect(turnEndedPayload(ctx)).toMatchObject({ reason: 'completed' });

    profile.update({ activeToolNames: ['Work'] });
    const beforeExecuteError = new Error('beforeExecute blew up');
    const subscription = registerLegacyBeforeExecute(ctx.get(IAgentToolExecutorService), () => {
      throw beforeExecuteError;
    });
    ctx.mockNextResponse(
      { type: 'text', text: 'working' },
      { type: 'function', id: 'call-work-1', name: 'Work', arguments: '{}' },
    );

    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'use the tool' }] });
    await ctx.untilTurnEnd();
    subscription.dispose();

    expect(seenErrors).toEqual([
      { step: 1, message: 'Unexpected generate call #1' },
      { step: 1, message: 'beforeExecute blew up' },
    ]);
    expect(turnEndedPayload(ctx)).toMatchObject({
      reason: 'failed',
      error: expect.objectContaining({ message: 'beforeExecute blew up' }),
    });
    await waitForAssertion(() => {
      expect(ctx.allEvents).toContainEqual(
        expect.objectContaining({
          type: '[wire]',
          event: 'context.append_loop_event',
          args: expect.objectContaining({
            event: expect.objectContaining({ type: 'step.end', finishReason: 'error' }),
          }),
        }),
      );
    });
    expect(
      ctx.allEvents.filter(
        (entry) =>
          entry.type === '[wire]' &&
          entry.event === 'context.append_loop_event' &&
          (entry.args as { event?: { type?: string } }).event?.type === 'tool.result',
      ),
    ).toHaveLength(0);
    expect(ctx.llmCalls).toHaveLength(3);
  });

  it('resets streamed output for backoff retries', async () => {
    const local = await openTestAgent({
      initialConfig: { providers: {}, loopControl: { maxAttemptsPerStep: 2 } },
    });
    try {
      const resets = collectProjected(local, 'turn.step.stream_reset');
      local.mockNextProviderResponse({
        parts: [{ type: 'text', text: 'partial before retry' }],
        error: new APIProviderRateLimitError('retry', null, 1),
      });
      local.mockNextResponse({ type: 'text', text: 'completed after retry' });
      await local.rpc.prompt({ input: [{ type: 'text', text: 'Hello' }] });
      await local.untilTurnEnd();

      expect(local.llmCalls).toHaveLength(2);
      expect(resets).toMatchObject([{ turnId: 0, step: 1 }]);
    } finally {
      await local.dispose();
    }
  });

  it('reports an untyped LLM error message without an internal-code prefix', async () => {
    profile.update({ activeToolNames: [] });
    const interrupted = collectProjected(ctx, 'turn.step.interrupted');

    ctx.mockNextProviderResponse(providerHttpError(400, 'Unexpected generate call #1'));
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Hello' }] });
    await ctx.untilTurnEnd();

    expect(interrupted).toContainEqual(
      expect.objectContaining({
        reason: 'error',
        message: 'Unexpected generate call #1',
      }),
    );
  });

  it('appends streamed partial content to the wire when the request fails mid-stream', async () => {
    profile.update({ activeToolNames: [] });
    const interrupted = collectProjected(ctx, 'turn.step.interrupted');
    ctx.mockNextProviderResponse({
      parts: [{ type: 'text', text: 'partial before error' }],
      error: new Error('stream broke mid-flight'),
    });

    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Hello' }] });
    await ctx.untilTurnEnd();

    await waitForAssertion(() => {
      expect(ctx.allEvents).toContainEqual(
        expect.objectContaining({
          type: '[wire]',
          event: 'context.append_loop_event',
          args: expect.objectContaining({
            event: expect.objectContaining({
              type: 'content.part',
              part: { type: 'text', text: 'partial before error' },
            }),
          }),
        }),
      );
    });
    expect(interrupted).toContainEqual(
      expect.objectContaining({ reason: 'error', message: 'stream broke mid-flight' }),
    );
  });

  it('keeps retried partial content under one logical wire step and records the final step end', async () => {
    profile.update({ activeToolNames: [] });
    ctx.mockNextProviderResponse({
      parts: [{ type: 'text', text: 'first attempt partial' }],
      usage: { inputOther: 7, output: 3 },
      messageId: 'msg-first',
      error: new APIProviderRateLimitError('retry', null, 1),
    });
    ctx.mockNextProviderResponse({
      parts: [{ type: 'text', text: 'final attempt partial' }],
      usage: { inputOther: 11, output: 5 },
      error: new Error('stream broke mid-flight'),
    });

    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Hello' }] });
    await ctx.untilTurnEnd();

    const records = await ctx.persistedWireRecords();
    const loopEvents = records
      .filter((record) => record.type === 'context.append_loop_event')
      .map((record) => record['event'] as LoopRecordedEvent)
      .filter((event) => event.type === 'step.begin' || event.type === 'step.end' || event.type === 'content.part');

    const partialTexts = loopEvents.flatMap((event) =>
      event.type === 'content.part' && event.part.type === 'text' ? [event.part.text] : [],
    );
    expect(partialTexts).toEqual(['first attempt partial', 'final attempt partial']);

    const stepEnds = loopEvents.filter(
      (event): event is Extract<LoopRecordedEvent, { type: 'step.end' }> =>
        event.type === 'step.end',
    );
    expect(stepEnds).toHaveLength(1);
    expect(stepEnds[0]).toMatchObject({
      step: 1,
      finishReason: 'error',
      usage: { inputOther: 11, output: 5, inputCacheCreation: 0 },
    });
    const begunSteps = loopEvents.filter(
      (event): event is Extract<LoopRecordedEvent, { type: 'step.begin' }> =>
        event.type === 'step.begin',
    );
    expect(begunSteps).toHaveLength(1);
    expect(begunSteps[0]!.uuid).toBe(stepEnds[0]!.uuid);
    expect(
      loopEvents
        .filter((event) => event.type === 'content.part')
        .every((event) => event.stepUuid === begunSteps[0]!.uuid),
    ).toBe(true);

    const assistantTexts = ctx
      .contextData()
      .history.filter((message) => message.role === 'assistant')
      .map((message) =>
        message.content.map((part) => (part.type === 'text' ? part.text : '')).join(''),
      );
    expect(assistantTexts).toEqual(['first attempt partialfinal attempt partial']);

    const local = await openTestAgent({
      initialConfig: { providers: {}, loopControl: { maxAttemptsPerStep: 2 } },
    });
    try {
      local.mockNextProviderResponse({
        parts: [{ type: 'text', text: 'cancel partial' }],
        error: new APIProviderRateLimitError('retry', null, 60_000),
      });
      let markRetrying!: () => void;
      const retrying = new Promise<void>((resolve) => {
        markRetrying = resolve;
      });
      const retryingSubscription = onProjected(local, 'turn.step.retrying', () =>{  markRetrying(); });
      const { turn } = submitTurn(local.get(IAgentLoopService), 'Cancel during backoff');
      await retrying;
      retryingSubscription.dispose();
      expect(local.get(IAgentLoopService).snapshot().turn?.retry).toMatchObject({ nextAttempt: 2 });
      turn.cancel(new Error('stop during backoff'));
      await expect(turn.result).resolves.toMatchObject({ type: 'cancelled' });
      const partials = local
        .contextData()
        .history.filter(
          (message) =>
            message.role === 'assistant' &&
            message.content.some(
              (part) => part.type === 'text' && part.text.includes('cancel partial'),
            ),
        );
      expect(partials).toHaveLength(1);
    } finally {
      await local.dispose();
    }
  });

  it('does not run loop error handlers for aborted turns', async () => {
    let called = false;
    loop.registerLoopErrorHandler({
      id: 'test-abort-not-recoverable',
      match: () => {
        called = true;
        return true;
      },
      handle: async () => {},
    });
    const { turn } = submitTurn(loop, 'go');
    turn.cancel(new Error('stop'));

    const result = await turn.result;

    expect(result.type).toBe('cancelled');
    expect(called).toBe(false);
  });

  it('fails with the error handler error when recovery throws', async () => {
    const recoveryError = new Error('recovery failed');
    loop.registerLoopErrorHandler({
      id: 'test-throw-recovery-error',
      match: () => true,
      handle: async () => {
        throw recoveryError;
      },
    });

    const { turn } = submitTurn(loop, 'go');
    const result = await turn.result;

    expect(result.type).toBe('failed');
    if (result.type === 'failed') {
      expect(result.error).toBe(recoveryError);
    }
  });

  it('runs an agent turn through registered tool approval and execution', async () => {
    const lookupCall: ToolCall = {
      type: 'function',
      id: 'call_lookup',
      name: 'Lookup',
      arguments: '{"query":"moon"}',
    };
    const lookupTool: ExecutableTool<{ query: string }> = legacyTool({
      name: 'Lookup',
      description: 'Look up a short test value.',
      parameters: {
        type: 'object',
        properties: {
          query: { type: 'string' },
        },
        required: ['query'],
        additionalProperties: false,
      },
      resolveExecution: () => ({
        approvalRule: 'Lookup',
        execute: async () => ({ output: 'lookup-result' }),
      }),
    });

    profile.update({ activeToolNames: ['Lookup'] });
    ctx.get(IAgentToolRegistryService).register(lookupTool);

    ctx.mockNextResponse({ type: 'text', text: 'I will look it up.' }, lookupCall);
    await ctx.rpc.prompt({
      input: [{ type: 'text', text: 'Look up moon' }],
    });
    ctx.mockNextResponse({ type: 'text', text: 'The lookup result is lookup-result.' });
    expect(renderSnapshot(await ctx.untilApproval(true))).toMatchInlineSnapshot(`
      "[emit] agent.status.updated            { "time": "<time>", "agentId": "main", "model": "mock-model", "thinkingEffort": "off", "persistent": false, "maxContextTokens": 1000000 }
      [wire] tools.set_active_tools          { "agentId": "main", "names": [ "Lookup" ], "time": "<time>" }
      [emit] core.loop.event                 { "time": "<time>", "agentId": "main", "event": { "type": "system_prompt.settled", "systemPrompt": "You are a deterministic test agent." } }
      [emit] prompt.submitted                { "time": "<time>", "agentId": "main", "promptId": "<msg-1>", "userMessageId": "<msg-1>", "status": "running", "content": [ { "type": "text", "text": "Look up moon" } ], "origin": { "kind": "user" }, "createdAt": "<time>" }
      [emit] core.loop.event                 { "time": "<time>", "agentId": "main", "event": { "type": "prompt.submitted", "message": { "role": "user", "content": [ { "type": "text", "text": "Look up moon" } ], "attributes": { "origin": { "kind": "user" }, "tracked": true, "promptId": "<msg-1>", "createdAt": "<time>", "userMessageId": "<msg-1>" } } } }
      [emit] core.loop.event                 { "time": "<time>", "agentId": "main", "event": { "type": "turn.started", "turnId": 0, "trigger": "normal", "message": { "role": "user", "content": [ { "type": "text", "text": "Look up moon" } ], "attributes": { "origin": { "kind": "user" }, "tracked": true, "promptId": "<msg-1>", "createdAt": "<time>", "userMessageId": "<msg-1>" } }, "origin": { "kind": "user" }, "promptId": "<msg-1>", "promptIds": [ "<msg-1>" ] } }
      [wire] turn.prompt                     { "agentId": "main", "input": [ { "type": "text", "text": "Look up moon" } ], "origin": { "kind": "user" }, "promptId": "<msg-1>", "turnId": 0, "trigger": "normal", "time": "<time>" }
      [emit] core.loop.event                 { "time": "<time>", "agentId": "main", "event": { "type": "message.appended", "turnId": 0, "source": "normal", "promptId": "<msg-1>", "message": { "role": "user", "content": [ { "type": "text", "text": "Look up moon" } ], "attributes": { "origin": { "kind": "user" }, "tracked": true, "promptId": "<msg-1>", "createdAt": "<time>", "userMessageId": "<msg-1>" } } } }
      [emit] context.spliced                 { "time": "<time>", "agentId": "main", "start": 0, "deleteCount": 0, "messages": [ { "role": "user", "content": [ { "type": "text", "text": "Look up moon" } ], "id": "<msg-1>", "origin": { "kind": "user" } } ] }
      [wire] context.append_message          { "agentId": "main", "message": { "role": "user", "content": [ { "type": "text", "text": "Look up moon" } ], "id": "<msg-1>", "origin": { "kind": "user" } }, "time": "<time>" }
      [emit] core.loop.event                 { "time": "<time>", "agentId": "main", "event": { "type": "step.started", "turnId": 0, "step": 1, "stepId": "<uuid-1>" } }
      [emit] prompt.started                  { "time": "<time>", "agentId": "main", "promptId": "<msg-1>" }
      [wire] plugin.session_start            { "agentId": "main", "content": null, "time": "<time>" }
      [wire] tool_select.initialized         { "agentId": "main", "tools": [ "Agent", "AgentSwarm", "AskUserQuestion", "Bash", "CreateGoal", "CronCreate", "CronDelete", "CronList", "Edit", "EnterSpecMode", "ExitPlanMode", "ExitSpecMode", "FetchURL", "GetGoal", "Glob", "Grep", "Knowledge", "Lookup", "Memory", "Read", "run_code", "select_tools", "session_query", "SetGoalBudget", "Skill", "SnapshotList", "SpecRequestInstall", "SpecSubmitForReview", "TaskList", "TaskOutput", "TaskStop", "TodoList", "UpdateGoal", "WebSearch", "Workflow", "Write" ], "time": "<time>" }
      [emit] core.loop.event                 { "time": "<time>", "agentId": "main", "event": { "type": "prompt.reminded", "message": { "role": "user", "content": [ { "type": "text", "text": "No tools are currently available for dynamic loading in this session. Do not call select_tools or guess tool names; use the tools you already have. Only a later <tools_added> announcement can make new tools loadable." } ], "attributes": { "origin": { "kind": "injection", "variant": "loadable-tools", "disclosure": { "kind": "snapshot", "revision": 0, "tools": [] }, "ownerPromptId": "<msg-1>" } } } } }
      [emit] core.loop.event                 { "time": "<time>", "agentId": "main", "event": { "type": "message.appended", "turnId": 0, "step": 1, "source": "remind", "message": { "role": "user", "content": [ { "type": "text", "text": "No tools are currently available for dynamic loading in this session. Do not call select_tools or guess tool names; use the tools you already have. Only a later <tools_added> announcement can make new tools loadable." } ], "attributes": { "origin": { "kind": "injection", "variant": "loadable-tools", "disclosure": { "kind": "snapshot", "revision": 0, "tools": [] }, "ownerPromptId": "<msg-1>" } } } } }
      [emit] context.spliced                 { "time": "<time>", "agentId": "main", "start": 1, "deleteCount": 0, "messages": [ { "role": "user", "content": [ { "type": "text", "text": "No tools are currently available for dynamic loading in this session. Do not call select_tools or guess tool names; use the tools you already have. Only a later <tools_added> announcement can make new tools loadable." } ], "origin": { "kind": "injection", "variant": "loadable-tools", "disclosure": { "kind": "snapshot", "revision": 0, "tools": [] }, "ownerPromptId": "<msg-1>" } } ] }
      [wire] context.append_message          { "agentId": "main", "message": { "role": "user", "content": [ { "type": "text", "text": "No tools are currently available for dynamic loading in this session. Do not call select_tools or guess tool names; use the tools you already have. Only a later <tools_added> announcement can make new tools loadable." } ], "origin": { "kind": "injection", "variant": "loadable-tools", "disclosure": { "kind": "snapshot", "revision": 0, "tools": [] }, "ownerPromptId": "<msg-1>" } }, "time": "<time>" }
      [emit] core.loop.event                 { "time": "<time>", "agentId": "main", "event": { "type": "tools.settled", "tools": [ "Agent", "AgentSwarm", "AskUserQuestion", "Bash", "CreateGoal", "CronCreate", "CronDelete", "CronList", "Edit", "EnterSpecMode", "ExitPlanMode", "ExitSpecMode", "FetchURL", "GetGoal", "Glob", "Grep", "Knowledge", "Memory", "PowerShell", "Read", "run_code", "select_tools", "session_query", "SetGoalBudget", "Skill", "SnapshotList", "SpecRequestInstall", "SpecSubmitForReview", "TaskList", "TaskOutput", "TaskStop", "TodoList", "UpdateGoal", "WebSearch", "Workflow", "Write" ] } }
      [wire] tools.settled                   { "agentId": "main", "tools": [ "Agent", "AgentSwarm", "AskUserQuestion", "Bash", "CreateGoal", "CronCreate", "CronDelete", "CronList", "Edit", "EnterSpecMode", "ExitPlanMode", "ExitSpecMode", "FetchURL", "GetGoal", "Glob", "Grep", "Knowledge", "Memory", "Read", "run_code", "select_tools", "session_query", "SetGoalBudget", "Skill", "SnapshotList", "SpecRequestInstall", "SpecSubmitForReview", "TaskList", "TaskOutput", "TaskStop", "TodoList", "UpdateGoal", "WebSearch", "Workflow", "Write" ], "time": "<time>" }
      [emit] core.loop.event                 { "time": "<time>", "agentId": "main", "event": { "type": "llm.started", "provider": "openai", "model": "mock-model", "thinkingEffort": "off", "systemPromptHash": "ec9c34379c88babbc468ef2f3e0e08cd2f422c8c4a910664fb8bb394d703a575", "toolsHash": "<tools-hash>", "messageCount": 2, "turnId": 0, "step": 1 } }
      [wire] context.append_loop_event       { "agentId": "main", "event": { "type": "step.begin", "uuid": "<uuid-1>", "turnId": "0", "step": 1 }, "time": "<time>" }
      [wire] llm.tools_snapshot              { "agentId": "main", "hash": "<tools-hash>", "tools": [ "Agent", "AgentSwarm", "AskUserQuestion", "Bash", "CreateGoal", "CronCreate", "CronDelete", "CronList", "Edit", "EnterSpecMode", "ExitPlanMode", "ExitSpecMode", "FetchURL", "GetGoal", "Glob", "Grep", "Knowledge", "Memory", "Read", "run_code", "session_query", "SetGoalBudget", "Skill", "SnapshotList", "SpecRequestInstall", "SpecSubmitForReview", "TaskList", "TaskOutput", "TaskStop", "TodoList", "UpdateGoal", "WebSearch", "Workflow", "Write" ], "time": "<time>" }
      [wire] llm.request                     { "agentId": "main", "kind": "loop", "provider": "openai", "model": "mock-model", "modelAlias": "mock-model", "thinkingEffort": "off", "toolSelect": false, "systemPromptHash": "ec9c34379c88babbc468ef2f3e0e08cd2f422c8c4a910664fb8bb394d703a575", "toolsHash": "<tools-hash>", "messageCount": 1, "turnStep": "0.1", "time": "<time>" }
      [emit] core.loop.event                 { "time": "<time>", "agentId": "main", "event": { "type": "llm.requested", "provider": "openai", "model": "mock-model", "thinkingEffort": "off", "systemPromptHash": "ec9c34379c88babbc468ef2f3e0e08cd2f422c8c4a910664fb8bb394d703a575", "toolsHash": "<tools-hash>", "messageCount": 1, "kind": "loop", "modelAlias": "mock-model", "turnStep": "0.1", "attempt": "1", "turnId": 0, "step": 1 } }
      [emit] core.loop.event                 { "time": "<time>", "agentId": "main", "event": { "type": "llm.delta.response_header", "headers": { "content-type": "text/event-stream" }, "turnId": 0, "step": 1 } }
      [emit] core.loop.event                 { "time": "<time>", "agentId": "main", "event": { "type": "llm.delta.message_id", "messageId": "mock-1", "turnId": 0, "step": 1 } }
      [emit] core.loop.event                 { "time": "<time>", "agentId": "main", "event": { "type": "llm.delta.part", "part": { "type": "text", "text": "I will look it up." }, "block": 0, "turnId": 0, "step": 1 } }
      [emit] core.loop.event                 { "time": "<time>", "agentId": "main", "event": { "type": "llm.delta.part", "part": { "type": "function", "id": "call_lookup", "name": "Lookup", "arguments": "{\\"query\\":\\"moon\\"}", "_streamIndex": 0 }, "turnId": 0, "step": 1 } }
      [emit] core.loop.event                 { "time": "<time>", "agentId": "main", "event": { "type": "llm.delta.usage", "usage": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>", "raw": { "prompt_tokens": "<tokens>", "completion_tokens": "<tokens>", "total_tokens": "<tokens>", "prompt_tokens_details": { "cached_tokens": "<tokens>" }, "completion_tokens_details": { "reasoning_tokens": 0 } } }, "turnId": 0, "step": 1 } }
      [emit] core.loop.event                 { "time": "<time>", "agentId": "main", "event": { "type": "llm.delta.tool_call_end", "index": 0, "toolCall": { "type": "function", "id": "call_lookup", "name": "Lookup", "arguments": "{\\"query\\":\\"moon\\"}" }, "turnId": 0, "step": 1 } }
      [emit] core.loop.event                 { "time": "<time>", "agentId": "main", "event": { "type": "llm.delta.finish", "finish": { "finishReason": "tool_calls", "rawFinishReason": "tool_calls" }, "turnId": 0, "step": 1 } }
      [emit] core.loop.event                 { "time": "<time>", "agentId": "main", "event": { "type": "llm.delta.timing", "turnId": 0, "step": 1 } }
      [wire] usage.record                    { "agentId": "main", "model": "mock-model", "usage": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" }, "usageScope": "turn", "time": "<time>" }
      [emit] agent.status.updated            { "time": "<time>", "agentId": "main", "usage": { "byModel": { "mock-model": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" } }, "total": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" }, "currentTurn": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" } } }
      [emit] core.loop.event                 { "time": "<time>", "agentId": "main", "event": { "type": "llm.ended", "turnId": 0, "step": 1, "outcome": { "type": "done", "message": { "role": "assistant", "content": [ { "type": "text", "text": "I will look it up." } ], "toolCalls": [ { "type": "function", "id": "call_lookup", "name": "Lookup", "arguments": "{\\"query\\":\\"moon\\"}" } ], "attributes": { "source": "llm", "model": { "provider": "openai", "model": "mock-model" }, "usage": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" }, "headers": { "content-type": "text/event-stream" }, "finish": { "finishReason": "tool_calls", "rawFinishReason": "tool_calls" }, "messageId": "mock-1" } }, "usage": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" }, "headers": { "content-type": "text/event-stream" }, "finish": { "finishReason": "tool_calls", "rawFinishReason": "tool_calls" }, "messageId": "mock-1", "timing": {} } }, "cache": { "modelAlias": "mock-model", "protocol": "openai", "providerType": "kimi", "messageCount": 1, "historyHash": "<fingerprint>", "thinkingEffort": "off", "inputTokens": 4, "cacheRead": 0, "cacheCreation": 0, "outputTokens": 16 } }
      [emit] core.loop.event                 { "time": "<time>", "agentId": "main", "event": { "type": "message.appended", "turnId": 0, "step": 1, "source": "llm", "message": { "role": "assistant", "content": [ { "type": "text", "text": "I will look it up." } ], "toolCalls": [ { "type": "function", "id": "call_lookup", "name": "Lookup", "arguments": "{\\"query\\":\\"moon\\"}" } ], "attributes": { "source": "llm", "model": { "provider": "openai", "model": "mock-model" }, "usage": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" }, "headers": { "content-type": "text/event-stream" }, "finish": { "finishReason": "tool_calls", "rawFinishReason": "tool_calls" }, "messageId": "mock-1" } } } }
      [emit] context.spliced                 { "time": "<time>", "agentId": "main", "start": 2, "deleteCount": 0, "messages": [ { "role": "assistant", "content": [ { "type": "text", "text": "I will look it up." } ], "toolCalls": [ { "type": "function", "id": "call_lookup", "name": "Lookup", "arguments": "{\\"query\\":\\"moon\\"}" } ], "providerMessageId": "mock-1", "usage": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" } } ] }
      [wire] context.append_loop_event       { "agentId": "main", "event": { "type": "content.part", "uuid": "<uuid-2>", "turnId": "0", "step": 1, "stepUuid": "<uuid-1>", "block": 0, "part": { "type": "text", "text": "I will look it up." }, "startedAt": "<time>" }, "time": "<time>" }
      [emit] permission.approval.requested   { "time": "<time>", "id": "<approval-1>", "sessionId": "test-session", "agentId": "main", "turnId": 0, "toolCallId": "call_lookup", "toolName": "Lookup", "action": "Approve Lookup", "display": { "kind": "generic", "summary": "Approve Lookup", "detail": { "query": "moon" } }, "toolInput": { "query": "moon" } }
      [wire] interaction.request             { "agentId": "main", "id": "<approval-1>", "kind": "approval", "toolCallId": "call_lookup", "request": { "id": "<approval-1>", "sessionId": "test-session", "agentId": "main", "turnId": 0, "toolCallId": "call_lookup", "toolName": "Lookup", "action": "Approve Lookup", "display": { "kind": "generic", "summary": "Approve Lookup", "detail": { "query": "moon" } } }, "time": "<time>" }
      [emit] requestApproval                 { "id": "<approval-1>", "turnId": 0, "toolCallId": "call_lookup", "toolName": "Lookup", "action": "Approve Lookup", "display": { "kind": "generic", "summary": "Approve Lookup", "detail": { "query": "moon" } } }"
    `);
    expect(renderSnapshot(ctx.lastLlmInput())).toMatchInlineSnapshot(`
    "system: <system-prompt>
    tools: Agent, AgentSwarm, AskUserQuestion, Bash, CreateGoal, CronCreate, CronDelete, CronList, Edit, EnterSpecMode, ExitPlanMode, ExitSpecMode, FetchURL, GetGoal, Glob, Grep, Knowledge, Memory, Read, run_code, session_query, SetGoalBudget, Skill, SnapshotList, SpecRequestInstall, SpecSubmitForReview, TaskList, TaskOutput, TaskStop, TodoList, UpdateGoal, WebSearch, Workflow, Write
    messages:
      user: text "Look up moon""
  `);

    expect(renderSnapshot(await ctx.untilTurnEnd())).toMatchInlineSnapshot(`
      "[wire] interaction.resolved                { "agentId": "main", "id": "<approval-1>", "response": { "decision": "approved", "selectedLabel": "approve" }, "time": "<time>" }
      [emit] permission.approval.resolved        { "time": "<time>", "id": "<approval-1>", "sessionId": "test-session", "agentId": "main", "turnId": 0, "toolCallId": "call_lookup", "toolName": "Lookup", "action": "Approve Lookup", "display": { "kind": "generic", "summary": "Approve Lookup", "detail": { "query": "moon" } }, "toolInput": { "query": "moon" }, "decision": "approved", "selectedLabel": "approve" }
      [wire] permission.record_approval_result   { "turnId": 0, "toolCallId": "call_lookup", "toolName": "Lookup", "action": "Approve Lookup", "result": { "decision": "approved", "selectedLabel": "approve" }, "agentId": "main", "time": "<time>" }
      [emit] tool.call.started                   { "time": "<time>", "agentId": "main", "origin": "loop", "turnId": 0, "toolCallId": "call_lookup", "name": "Lookup", "args": { "query": "moon" } }
      [emit] tool.updated                        { "time": "<time>", "agentId": "main", "origin": "loop", "turnId": 0, "toolCallId": "call_lookup", "taskId": "<task-1>", "status": "running", "detached": false, "fields": {} }
      [emit] core.loop.event                     { "time": "<time>", "agentId": "main", "event": { "type": "tool.started", "taskId": "<taskId>", "turnId": 0, "step": 1, "toolCall": { "type": "function", "id": "call_lookup", "name": "Lookup", "arguments": "{\\"query\\":\\"moon\\"}" }, "args": { "query": "moon" } } }
      [wire] context.append_loop_event           { "agentId": "main", "event": { "type": "tool.call", "uuid": "<uuid-3>", "turnId": "0", "step": 1, "stepUuid": "<uuid-1>", "toolCallId": "call_lookup", "callIndex": 0, "name": "Lookup", "args": { "query": "moon" }, "argsRaw": "{\\"query\\":\\"moon\\"}" }, "time": "<time>" }
      [emit] tool.updated                        { "time": "<time>", "agentId": "main", "origin": "loop", "turnId": 0, "toolCallId": "call_lookup", "taskId": "<task-1>", "status": "running", "detached": false, "fields": {} }
      [emit] tool.updated                        { "time": "<time>", "agentId": "main", "origin": "loop", "turnId": 0, "toolCallId": "call_lookup", "taskId": "<task-1>", "status": "success", "detached": false, "fields": {} }
      [emit] tool.result                         { "time": "<time>", "agentId": "main", "origin": "loop", "turnId": 0, "toolCallId": "call_lookup", "output": "lookup-result" }
      [emit] core.loop.event                     { "time": "<time>", "agentId": "main", "event": { "type": "tool.ended", "taskId": "<taskId>", "turnId": 0, "step": 1, "toolCallId": "call_lookup", "outcome": { "type": "succeeded", "message": { "role": "tool", "content": [ { "type": "text", "text": "lookup-result" } ], "toolCallId": "call_lookup", "attributes": { "source": "tool" } } }, "detached": false, "result": { "output": "lookup-result" } } }
      [wire] context.append_loop_event           { "agentId": "main", "event": { "type": "tool.result", "parentUuid": "<uuid-3>", "toolCallId": "call_lookup", "result": { "output": "lookup-result" } }, "time": "<time>" }
      [emit] core.loop.event                     { "time": "<time>", "agentId": "main", "event": { "type": "message.appended", "turnId": 0, "step": 1, "source": "tool", "message": { "role": "tool", "content": [ { "type": "text", "text": "lookup-result" } ], "toolCallId": "call_lookup", "attributes": { "source": "tool" } } } }
      [emit] context.spliced                     { "time": "<time>", "agentId": "main", "start": 3, "deleteCount": 0, "messages": [ { "role": "tool", "content": [ { "type": "text", "text": "lookup-result" } ], "toolCallId": "call_lookup" } ] }
      [emit] core.loop.event                     { "time": "<time>", "agentId": "main", "event": { "type": "step.ended", "turnId": 0, "step": 1, "outcome": { "type": "continue" }, "timing": {}, "llmTiming": {} } }
      [wire] context.append_loop_event           { "agentId": "main", "event": { "type": "step.end", "uuid": "<uuid-1>", "turnId": "0", "step": 1, "finishReason": "tool_use", "usage": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" }, "messageId": "mock-1", "providerFinishReason": "tool_calls", "rawFinishReason": "tool_calls", "provider": "openai", "model": "mock-model" }, "time": "<time>" }
      [emit] core.loop.event                     { "time": "<time>", "agentId": "main", "event": { "type": "step.started", "turnId": 0, "step": 2, "stepId": "<uuid-4>" } }
      [wire] tool_select.tools_changed           { "agentId": "main", "added": [ { "name": "ReadMediaFile", "description": "Read media content from a file.\\n\\nAny reported local attachment path belongs to the server; external converters must be able to access that filesystem.\\n\\n- Read multiple files in parallel when possible.\\n- After generating or editing media via commands or scripts, read the result back before continuing.\\n- Maximum size: 100MB.\\n\\n**Capabilities**\\n\\n- This tool supports image and video files.", "parameters": { "$schema": "http://json-schema.org/draft-07/schema#", "type": "object", "properties": { "path": { "type": "string", "description": "Path to an image or video file, or a kimi-file:// attachment reference in the current session. Relative filesystem paths resolve against the working directory; a path outside the working directory must be absolute. Directories and text files are not supported." }, "region": { "description": "Images only: view just this rectangle of the image (original-image pixel coordinates). Use after a downsampled or re-encoded full view to inspect fine detail; combine with full_resolution: true to skip default fitting and guarantee native-resolution fidelity.", "type": "object", "properties": { "x": { "type": "integer", "minimum": 0, "maximum": 9007199254740991, "description": "Left edge of the crop, in original-image pixels." }, "y": { "type": "integer", "minimum": 0, "maximum": 9007199254740991, "description": "Top edge of the crop, in original-image pixels." }, "width": { "type": "integer", "minimum": 1, "maximum": 9007199254740991, "description": "Crop width, in original-image pixels." }, "height": { "type": "integer", "minimum": 1, "maximum": 9007199254740991, "description": "Crop height, in original-image pixels." } }, "required": [ "x", "y", "width", "height" ], "additionalProperties": false }, "full_resolution": { "description": "Images only: skip the default downscaling and re-encoding and view the original image at native resolution. When sent inline, images over the provider byte limit are omitted with guidance to read a smaller crop or copy.", "type": "boolean" } }, "required": [ "path" ], "additionalProperties": false }, "source": "builtin", "origin": "runtime" } ], "removed": [], "time": "<time>" }
      [emit] core.loop.event                     { "time": "<time>", "agentId": "main", "event": { "type": "llm.started", "provider": "openai", "model": "mock-model", "thinkingEffort": "off", "systemPromptHash": "ec9c34379c88babbc468ef2f3e0e08cd2f422c8c4a910664fb8bb394d703a575", "toolsHash": "<tools-hash>", "messageCount": 4, "turnId": 0, "step": 2 } }
      [wire] context.append_loop_event           { "agentId": "main", "event": { "type": "step.begin", "uuid": "<uuid-4>", "turnId": "0", "step": 2 }, "time": "<time>" }
      [wire] llm.request                         { "agentId": "main", "kind": "loop", "provider": "openai", "model": "mock-model", "modelAlias": "mock-model", "thinkingEffort": "off", "toolSelect": false, "systemPromptHash": "ec9c34379c88babbc468ef2f3e0e08cd2f422c8c4a910664fb8bb394d703a575", "toolsHash": "<tools-hash>", "messageCount": 3, "turnStep": "0.2", "time": "<time>" }
      [emit] core.loop.event                     { "time": "<time>", "agentId": "main", "event": { "type": "llm.requested", "provider": "openai", "model": "mock-model", "thinkingEffort": "off", "systemPromptHash": "ec9c34379c88babbc468ef2f3e0e08cd2f422c8c4a910664fb8bb394d703a575", "toolsHash": "<tools-hash>", "messageCount": 3, "kind": "loop", "modelAlias": "mock-model", "turnStep": "0.2", "attempt": "1", "turnId": 0, "step": 2 } }
      [emit] core.loop.event                     { "time": "<time>", "agentId": "main", "event": { "type": "llm.delta.response_header", "headers": { "content-type": "text/event-stream" }, "turnId": 0, "step": 2 } }
      [emit] core.loop.event                     { "time": "<time>", "agentId": "main", "event": { "type": "llm.delta.message_id", "messageId": "mock-2", "turnId": 0, "step": 2 } }
      [emit] core.loop.event                     { "time": "<time>", "agentId": "main", "event": { "type": "llm.delta.part", "part": { "type": "text", "text": "The lookup result is lookup-result." }, "block": 0, "turnId": 0, "step": 2 } }
      [emit] core.loop.event                     { "time": "<time>", "agentId": "main", "event": { "type": "llm.delta.usage", "usage": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>", "raw": { "prompt_tokens": "<tokens>", "completion_tokens": "<tokens>", "total_tokens": "<tokens>", "prompt_tokens_details": { "cached_tokens": "<tokens>" }, "completion_tokens_details": { "reasoning_tokens": 0 } } }, "turnId": 0, "step": 2 } }
      [emit] core.loop.event                     { "time": "<time>", "agentId": "main", "event": { "type": "llm.delta.finish", "finish": { "finishReason": "completed", "rawFinishReason": "stop" }, "turnId": 0, "step": 2 } }
      [emit] core.loop.event                     { "time": "<time>", "agentId": "main", "event": { "type": "llm.delta.timing", "turnId": 0, "step": 2 } }
      [wire] usage.record                        { "agentId": "main", "model": "mock-model", "usage": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" }, "usageScope": "turn", "time": "<time>" }
      [emit] agent.status.updated                { "time": "<time>", "agentId": "main", "usage": { "byModel": { "mock-model": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" } }, "total": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" }, "currentTurn": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" } } }
      [emit] core.loop.event                     { "time": "<time>", "agentId": "main", "event": { "type": "llm.ended", "turnId": 0, "step": 2, "outcome": { "type": "done", "message": { "role": "assistant", "content": [ { "type": "text", "text": "The lookup result is lookup-result." } ], "toolCalls": [], "attributes": { "source": "llm", "model": { "provider": "openai", "model": "mock-model" }, "usage": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" }, "headers": { "content-type": "text/event-stream" }, "finish": { "finishReason": "completed", "rawFinishReason": "stop" }, "messageId": "mock-2" } }, "usage": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" }, "headers": { "content-type": "text/event-stream" }, "finish": { "finishReason": "completed", "rawFinishReason": "stop" }, "messageId": "mock-2", "timing": {} } }, "cache": { "modelAlias": "mock-model", "protocol": "openai", "providerType": "kimi", "messageCount": 3, "historyHash": "<fingerprint>", "thinkingEffort": "off", "inputTokens": 25, "cacheRead": 0, "cacheCreation": 0, "outputTokens": 12 } }
      [emit] core.loop.event                     { "time": "<time>", "agentId": "main", "event": { "type": "message.appended", "turnId": 0, "step": 2, "source": "llm", "message": { "role": "assistant", "content": [ { "type": "text", "text": "The lookup result is lookup-result." } ], "toolCalls": [], "attributes": { "source": "llm", "model": { "provider": "openai", "model": "mock-model" }, "usage": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" }, "headers": { "content-type": "text/event-stream" }, "finish": { "finishReason": "completed", "rawFinishReason": "stop" }, "messageId": "mock-2" } } } }
      [emit] context.spliced                     { "time": "<time>", "agentId": "main", "start": 4, "deleteCount": 0, "messages": [ { "role": "assistant", "content": [ { "type": "text", "text": "The lookup result is lookup-result." } ], "toolCalls": [], "providerMessageId": "mock-2", "usage": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" } } ] }
      [wire] context.append_loop_event           { "agentId": "main", "event": { "type": "content.part", "uuid": "<uuid-5>", "turnId": "0", "step": 2, "stepUuid": "<uuid-4>", "block": 0, "part": { "type": "text", "text": "The lookup result is lookup-result." }, "startedAt": "<time>" }, "time": "<time>" }
      [emit] core.loop.event                     { "time": "<time>", "agentId": "main", "event": { "type": "step.ended", "turnId": 0, "step": 2, "outcome": { "type": "done" }, "timing": {}, "llmTiming": {} } }
      [wire] context.append_loop_event           { "agentId": "main", "event": { "type": "step.end", "uuid": "<uuid-4>", "turnId": "0", "step": 2, "finishReason": "end_turn", "usage": { "inputOther": "<tokens>", "output": "<tokens>", "inputCacheRead": "<tokens>", "inputCacheCreation": "<tokens>" }, "messageId": "mock-2", "providerFinishReason": "completed", "rawFinishReason": "stop", "provider": "openai", "model": "mock-model" }, "time": "<time>" }
      [wire] turn.ended                          { "agentId": "main", "turnId": 0, "reason": "completed", "replyModel": { "provider": "openai", "model": "mock-model" }, "modelSteps": [ { "model": "mock-model", "provider": "openai", "isKfc": false, "step": 1, "role": "step" }, { "model": "mock-model", "provider": "openai", "isKfc": false, "step": 2, "role": "step" } ], "continuation": "none", "time": "<time>" }
      [emit] core.loop.event                     { "time": "<time>", "agentId": "main", "event": { "type": "turn.ended", "turnId": 0, "outcome": { "type": "done" }, "promptId": "<msg-1>", "promptIds": [ "<msg-1>" ], "origin": { "kind": "user" }, "stopReason": "completed", "continuation": "none" }, "committed": { "type": "turn.ended", "time": "<time>", "agentId": "main", "turnId": 0, "reason": "completed", "replyModel": { "provider": "openai", "model": "mock-model" }, "modelSteps": [ { "model": "mock-model", "provider": "openai", "isKfc": false, "step": 1, "role": "step" }, { "model": "mock-model", "provider": "openai", "isKfc": false, "step": 2, "role": "step" } ], "continuation": "none" } }"
    `);
    expect(renderSnapshot(ctx.lastLlmInput())).toMatchInlineSnapshot(`
      "messages:
        <last>
        assistant: text "I will look it up."  calls call_lookup:Lookup { "query": "moon" }
        tool[call_lookup]: text "lookup-result""
    `);
  });

  it('does not abort sibling tools when a parallel batch tool completes first', async () => {
    const local = await openTestAgent(permissionModeServices('yolo'));
    const slowGate = deferred();
    try {
      const slowStarted = deferred();
      let slowSawAbort: boolean | undefined;
      const fastTool: ExecutableTool = legacyTool({
        name: 'Fast',
        description: 'Return immediately.',
        parameters: { type: 'object', properties: {}, additionalProperties: false },
        resolveExecution: () => ({
          approvalRule: 'Fast',
          execute: async () => ({ output: 'fast result' }),
        }),
      });
      const slowTool: ExecutableTool = legacyTool({
        name: 'Slow',
        description: 'Wait on a gate before returning.',
        parameters: { type: 'object', properties: {}, additionalProperties: false },
        resolveExecution: () => ({
          approvalRule: 'Slow',
          execute: async ({ signal }) => {
            slowStarted.resolve();
            await slowGate.promise;
            slowSawAbort = signal.aborted;
            return { output: 'slow result' };
          },
        }),
      });
      local.get(IAgentProfileService).update({ activeToolNames: ['Fast', 'Slow'] });
      local.get(IAgentToolRegistryService).register(fastTool);
      local.get(IAgentToolRegistryService).register(slowTool);

      local.mockNextResponse(
        { type: 'text', text: 'working' },
        { type: 'function', id: 'call-fast-1', name: 'Fast', arguments: '{}' },
        { type: 'function', id: 'call-slow-1', name: 'Slow', arguments: '{}' },
      );
      local.mockNextResponse({ type: 'text', text: 'all done' });

      const toolResults = (): Array<Extract<LoopRecordedEvent, { type: 'tool.result' }>> =>
        local.allEvents
          .filter((entry) => entry.type === '[wire]' && entry.event === 'context.append_loop_event')
          .map((entry) => (entry.args as { event: LoopRecordedEvent }).event)
          .filter(
            (event): event is Extract<LoopRecordedEvent, { type: 'tool.result' }> =>
              event.type === 'tool.result',
          );

      const { turn } = submitTurn(local.get(IAgentLoopService), 'use both tools');
      await slowStarted.promise;
      await waitForAssertion(() => {
        expect(toolResults().some((event) => event.toolCallId === 'call-fast-1')).toBe(true);
      });
      slowGate.resolve();
      await expect(turn.result).resolves.toMatchObject({ type: 'completed' });

      expect(slowSawAbort).toBe(false);
      expect(
        toolResults()
          .map((event) => event.toolCallId)
          .toSorted(),
      ).toEqual(['call-fast-1', 'call-slow-1']);
      await local.expectResumeMatches();
    } finally {
      slowGate.resolve();
      await local.dispose();
    }
  });

  it('forwards the cancellation reason to the signals of running tools', async () => {
    const local = await openTestAgent(permissionModeServices('yolo'));
    try {
      const started = deferred();
      const signals: AbortSignal[] = [];
      const hangTool: ExecutableTool = legacyTool({
        name: 'Hang',
        description: 'Wait until aborted.',
        parameters: { type: 'object', properties: {}, additionalProperties: false },
        resolveExecution: () => ({
          approvalRule: 'Hang',
          execute: ({ signal }) => {
            signals.push(signal);
            started.resolve();
            return new Promise((_, reject) => {
              signal.addEventListener('abort', () =>{  reject(signal.reason); }, { once: true });
            });
          },
        }),
      });
      local.get(IAgentProfileService).update({ activeToolNames: ['Hang'] });
      local.get(IAgentToolRegistryService).register(hangTool);
      local.mockNextResponse(
        { type: 'text', text: 'working' },
        { type: 'function', id: 'call-hang-1', name: 'Hang', arguments: '{}' },
      );

      const loop = local.get(IAgentLoopService);
      const { turn } = submitTurn(loop, 'hang until cancelled');
      await started.promise;

      expect(loop.cancel()).toBe(true);
      await expect(turn.result).resolves.toMatchObject({ type: 'cancelled' });

      expect(signals).toHaveLength(1);
      expect(signals[0]?.aborted).toBe(true);
      expect(isUserCancellation(signals[0]?.reason)).toBe(true);
    } finally {
      await local.dispose();
    }
  });

  it('preserves tool call extras (Gemini thought_signature) through to context', async () => {
    const sigCall: ToolCall = {
      type: 'function',
      id: 'call_sig',
      name: 'Lookup',
      arguments: '{"query":"moon"}',
      extras: { thought_signature_b64: 'c2lnbmF0dXJl' },
    };
    const lookupTool: ExecutableTool<{ query: string }> = legacyTool({
      name: 'Lookup',
      description: 'Look up a short test value.',
      parameters: {
        type: 'object',
        properties: {
          query: { type: 'string' },
        },
        required: ['query'],
        additionalProperties: false,
      },
      resolveExecution: () => ({
        approvalRule: 'Lookup',
        execute: async () => ({ output: 'lookup-result' }),
      }),
    });

    profile.update({ activeToolNames: ['Lookup'] });
    ctx.get(IAgentToolRegistryService).register(lookupTool);

    ctx.mockNextResponse({ type: 'text', text: 'I will look it up.' }, sigCall);
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Look up moon' }] });
    ctx.mockNextResponse({ type: 'text', text: 'The lookup result is lookup-result.' });
    await ctx.untilApproval(true);
    await ctx.untilTurnEnd();

    const assistant = ctx.contextData().history.find((m) => m.role === 'assistant');
    expect(assistant?.toolCalls[0]?.extras).toEqual({ thought_signature_b64: 'c2lnbmF0dXJl' });
  });

  it('lets non-external stop hooks continue a turn more than once', async () => {
    profile.update({ activeToolNames: [] });
    let continuations = 0;
    loop.hooks.onDidFinishStep.register('test-repeat-stop-continuation', async (hookCtx, next) => {
      if (continuations < 2) {
        continuations += 1;
        loop.notify({
          message: {
            role: 'user',
            content: [{ type: 'text', text: `continue ${continuations}` }],
            toolCalls: [],
            origin: { kind: 'system_trigger', name: 'stop_hook' },
          },
        });
        return;
      }
      await next();
    });

    ctx.mockNextResponse({ type: 'text', text: 'First answer.' });
    ctx.mockNextResponse({ type: 'text', text: 'Second answer.' });
    ctx.mockNextResponse({ type: 'text', text: 'Third answer.' });

    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'hello' }] });
    await loop.settled();

    expect(continuations).toBe(2);
    expect(ctx.llmCalls).toHaveLength(3);
    const startedSteps = ctx.allEvents
      .filter((event) => event.type === '[rpc]' && event.event === 'core.loop.event')
      .map((event) => (event.args as CoreLoopEvent).event)
      .filter((event) => event.type === 'step.started')
      .map((event) => event.step);
    expect(startedSteps).toEqual([1, 1, 1]);
    const retryingSteps = ctx.allEvents
      .filter((event) => event.type === '[rpc]' && event.event === 'turn.step.retrying')
      .map((event) => (event.args as { step: number }).step);
    expect(retryingSteps).toEqual([]);
    expect(ctx.contextData().history).toContainEqual(
      expect.objectContaining({
        role: 'user',
        content: [{ type: 'text', text: 'continue 1' }],
        origin: { kind: 'system_trigger', name: 'stop_hook' },
      }),
    );
    expect(ctx.contextData().history).toContainEqual(
      expect.objectContaining({
        role: 'user',
        content: [{ type: 'text', text: 'continue 2' }],
        origin: { kind: 'system_trigger', name: 'stop_hook' },
      }),
    );
  });

  it('raises the abort-listener ceiling on the step signal for parallel tool bursts', async () => {
    profile.update({ activeToolNames: [] });
    let observed = 0;
    loop.hooks.onDidFinishStep.register(
      'test-step-signal-listener-ceiling',
      async (hookCtx, next) => {
        observed = getMaxListeners(hookCtx.signal);
        await next();
      },
    );

    ctx.mockNextResponse({ type: 'text', text: 'answer' });

    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'hello' }] });
    await ctx.untilTurnEnd();

    expect(observed).toBe(64);
  });

  it('ends the turn when an afterStep hook sets stopTurn even though the model requested tool calls', async () => {
    const lookupCall: ToolCall = {
      type: 'function',
      id: 'call_lookup',
      name: 'Lookup',
      arguments: '{"query":"moon"}',
    };
    const lookupTool: ExecutableTool<{ query: string }> = legacyTool({
      name: 'Lookup',
      description: 'Look up a short test value.',
      parameters: {
        type: 'object',
        properties: {
          query: { type: 'string' },
        },
        required: ['query'],
        additionalProperties: false,
      },
      resolveExecution: () => ({
        approvalRule: 'Lookup',
        execute: async () => ({ output: 'lookup-result' }),
      }),
    });
    profile.update({ activeToolNames: ['Lookup'] });
    ctx.get(IAgentToolRegistryService).register(lookupTool);

    loop.hooks.onDidFinishStep.register('test-stop-turn', async (hookCtx, next) => {
      hookCtx.stopTurn = true;
      await next();
    });

    ctx.mockNextResponse({ type: 'text', text: 'I will look it up.' }, lookupCall);
    ctx.mockNextResponse({ type: 'text', text: 'This step should not run.' });

    const { turn } = submitTurn(loop, 'Look up moon');
    await ctx.untilApproval(true);
    await ctx.untilTurnEnd();

    expect(ctx.llmCalls).toHaveLength(1);
    await expect(turn.result).resolves.toEqual({
      type: 'completed',
      steps: 1,
      truncated: false,
    });
  });

  it('lets stopTurn take precedence over a queued continuation request', async () => {
    profile.update({ activeToolNames: [] });

    loop.hooks.onDidFinishStep.register('test-continue-like-stop-hook', async (hookCtx, next) => {
      loop.notify();
      await next();
    });
    loop.hooks.onDidFinishStep.register('test-hard-stop', async (hookCtx, next) => {
      hookCtx.stopTurn = true;
      await next();
    });

    ctx.mockNextResponse({ type: 'text', text: 'First answer.' });
    ctx.mockNextResponse({ type: 'text', text: 'This continuation should not run.' });

    const { turn } = submitTurn(loop, 'hello');
    await ctx.untilTurnEnd();

    expect(ctx.llmCalls).toHaveLength(1);
    await expect(turn.result).resolves.toEqual({
      type: 'completed',
      steps: 1,
      truncated: false,
    });
  });

  it('carries a tool stopTurnReason into the completed turn result and turn.ended', async () => {
    const stopCall: ToolCall = {
      type: 'function',
      id: 'call_stop',
      name: 'Stopper',
      arguments: '{}',
    };
    const stopperTool: ExecutableTool<Record<string, never>> = legacyTool({
      name: 'Stopper',
      description: 'Stops the turn with a reason.',
      parameters: { type: 'object', properties: {}, additionalProperties: false },
      resolveExecution: () => ({
        approvalRule: 'Stopper',
        execute: async () => ({ output: 'stopped', stopTurn: true, stopTurnReason: 'demo_reason' }),
      }),
    });
    profile.update({ activeToolNames: ['Stopper'] });
    ctx.get(IAgentToolRegistryService).register(stopperTool);

    ctx.mockNextResponse({ type: 'text', text: 'Stopping.' }, stopCall);
    ctx.mockNextResponse({ type: 'text', text: 'This step should not run.' });

    const { turn } = submitTurn(loop, 'stop');
    await ctx.untilApproval(true);
    await ctx.untilTurnEnd();

    expect(ctx.llmCalls).toHaveLength(1);
    await expect(turn.result).resolves.toEqual({
      type: 'completed',
      steps: 1,
      truncated: false,
      stopReason: 'demo_reason',
    });
    expect(turnEndedPayload(ctx)).toMatchObject({ reason: 'completed', stopReason: 'demo_reason' });
    const record = (await ctx.persistedWireRecords()).find((entry) => entry.type === 'turn.ended');
    expect(record).toMatchObject({ turnId: 0, reason: 'completed', stopReason: 'demo_reason' });
  });

  it('queues consecutive nextTurn requests in FIFO order without overlapping turns', async () => {
    const events: string[] = [];
    const subscription = subscribeLegacyTurnEvents(ctx.get(IEventBus), {
      agentId: 'main',
      fallbackMessage: () => lastUserMessage(loop.rawHistory()),
      onEvent: (event) => {
        if (event.type === 'turn.started' || event.type === 'turn.ended') {
          events.push(`${event.type}:${event.turnId}`);
        }
      },
    });
    ctx.mockNextResponse({ type: 'text', text: 'one' });
    ctx.mockNextResponse({ type: 'text', text: 'two' });
    ctx.mockNextResponse({ type: 'text', text: 'three' });

    const first = submitTurn(loop, 'first').turn;
    const second = submitTurn(loop, 'second').turn;
    const third = submitTurn(loop, 'third').turn;
    loop.notify();

    await Promise.all([first.result, second.result, third.result]);
    await loop.settled();
    subscription.dispose();

    const startedSteps = ctx.allEvents
      .filter((event) => event.type === '[rpc]' && event.event === 'core.loop.event')
      .map((event) => (event.args as CoreLoopEvent).event)
      .filter((event) => event.type === 'step.started')
      .map((event) => ({ turnId: event.turnId, step: event.step }));
    expect(startedSteps).toMatchObject([
      { turnId: 0, step: 1 },
      { turnId: 3, step: 1 },
    ]);
    expect(first.id).toBe(0);
    expect(second.id).toBe(1);
    expect(third.id).toBe(2);
    await expect(first.result).resolves.toMatchObject({ type: 'completed', steps: 1 });
    await expect(second.result).resolves.toMatchObject({ type: 'completed', steps: 0, stopReason: 'prompt_only' });
    await expect(third.result).resolves.toMatchObject({ type: 'completed', steps: 0, stopReason: 'prompt_only' });
    expect(events).toEqual([
      'turn.started:0',
      'turn.ended:0',
      'turn.started:1',
      'turn.ended:1',
      'turn.started:2',
      'turn.ended:2',
      'turn.started:3',
      'turn.ended:3',
    ]);
    expect(ctx.llmCalls).toHaveLength(2);
  });

  it('takes a non-pausing history snapshot while a turn runs to natural completion', async () => {
    let started!: () => void;
    const activeStarted = new Promise<void>((resolve) => {
      started = resolve;
    });
    let release!: () => void;
    const canFinish = new Promise<void>((resolve) => {
      release = resolve;
    });
    const hook = loop.hooks.onWillBeginStep.register('test-quiescence', async (_hookCtx, next) => {
      started();
      await canFinish;
      await next();
    });

    const active = submitTurn(loop, 'active').turn;
    await activeStarted;

    expect(loop.loop.tryAcquireHold('quiescence')).toBeUndefined();
    const snapshot = loop.loop.tryAcquireHold('history');
    expect(snapshot).toBeDefined();
    expect(loop.loop.tryAcquireHold('history')).toBeUndefined();
    expect(loop.snapshot().paused).toBe(false);
    expect(active.signal.aborted).toBe(false);

    ctx.mockNextResponse({ type: 'text', text: 'completed normally' });
    release();
    await expect(active.result).resolves.toMatchObject({ type: 'completed' });
    expect(loop.loop.tryAcquireHold('quiescence')).toBeUndefined();

    snapshot?.dispose();
    const quiescence = loop.loop.tryAcquireHold('quiescence');
    expect(quiescence).toBeDefined();
    quiescence?.dispose();
    hook.dispose();
  });

  it('holds new admissions until an idle quiescence lease is released', async () => {
    const lease = loop.loop.tryAcquireHold('quiescence');
    expect(lease).toBeDefined();
    expect(loop.loop.tryAcquireHold('quiescence')).toBeUndefined();
    const held = submitTurn(loop, 'held').turn;
    let started = false;
    const subscription = onProjected(ctx, 'turn.started', () => {
      started = true;
    });

    await Promise.resolve();
    expect(started).toBe(false);
    expect(held.state).toBe('queued');
    expect(loop.snapshot()).toMatchObject({ state: 'idle', hasPendingRequests: true });

    ctx.mockNextResponse({ type: 'text', text: 'after undo' });
    lease?.dispose();
    await expect(held.result).resolves.toMatchObject({ type: 'completed' });
    subscription.dispose();

    const parked = await openTestAgent(sessionService(IAgentLifecycleService, parkedLifecycleStub()));
    try {
      const parkedLoop = parked.get(IAgentLoopService);
      const early = submitTurn(parkedLoop, 'early').turn;
      expect(parkedLoop.snapshot()).toMatchObject({ state: 'idle', hasPendingRequests: true });
      expect(parked.llmCalls).toHaveLength(0);

      const earlyQueueId = loopUserAttributes(parkedLoop.snapshot().queue[0]!).promptId!;
      expect(parkedLoop.cancel({ promptId: earlyQueueId }, new Error('not wanted'))).toBe(true);
      await expect(early.result).resolves.toMatchObject({ type: 'cancelled' });

      const real = submitTurn(parkedLoop, 'real').turn;
      let nudgeConsumed = 0;
      let announceNudgeConsumed!: () => void;
      const nudgeConsumedEvent = new Promise<void>((resolve) => {
        announceNudgeConsumed = resolve;
      });
      parkedLoop.notify({
        message: { role: 'user', content: [{ type: 'text', text: 'nudge text' }], toolCalls: [] },
        onConsume: () => {
          nudgeConsumed += 1;
          announceNudgeConsumed();
        },
      });
      parked.mockNextResponse({ type: 'text', text: 'real answer' });
      await expect(real.result).resolves.toMatchObject({ type: 'completed' });
      await nudgeConsumedEvent;
      expect(nudgeConsumed).toBe(1);
      expect(parked.llmCalls).toHaveLength(1);
      expect(parked.contextData().history).toContainEqual(
        expect.objectContaining({
          content: [{ type: 'text', text: 'nudge text' }],
        }),
      );
    } finally {
      await parked.dispose();
    }
  });

  it('can abort an admission while quiescence holds it', async () => {
    const lease = loop.loop.tryAcquireHold('quiescence');
    expect(lease).toBeDefined();
    const held = submitTurn(loop, 'held').turn;
    const resumed = submitTurn(loop, 'resumed').turn;

    expect(held.cancel()).toBe(true);
    await expect(held.result).resolves.toMatchObject({ type: 'cancelled', steps: 0 });
    expect(loop.snapshot().hasPendingRequests).toBe(true);

    ctx.mockNextResponse({ type: 'text', text: 'resumed answer' });
    lease?.dispose();
    await expect(resumed.result).resolves.toMatchObject({ type: 'completed', steps: 1 });
    expect(loop.snapshot().hasPendingRequests).toBe(false);
    expect(loop.snapshot().state).toBe('idle');
  });

  it('cancels an in-flight turn while its queued turn continues afterwards', async () => {
    let releaseRunning!: () => void;
    const running = new Promise<void>((resolve) => {
      releaseRunning = resolve;
    });
    let stepStarted!: () => void;
    const started = new Promise<void>((resolve) => {
      stepStarted = resolve;
    });
    let armed = true;
    loop.hooks.onWillBeginStep.register('test-turn-cancel-mid-step', async (hookCtx, next) => {
      if (armed) {
        armed = false;
        stepStarted();
        await Promise.race([
          running,
          new Promise<void>((_, reject) => {
            hookCtx.signal.addEventListener('abort', () =>{  reject(hookCtx.signal.reason); }, {
              once: true,
            });
          }),
        ]);
      }
      await next();
    });
    ctx.mockNextResponse({ type: 'text', text: 'after cancellation' });

    const turn = submitTurn(loop, 'start').turn;
    const queued = submitTurn(loop, 'next').turn;
    await started;

    expect(turn.cancel(new Error('skip this turn'))).toBe(true);
    await expect(turn.result).resolves.toMatchObject({ type: 'cancelled' });
    releaseRunning();
    await expect(queued.result).resolves.toMatchObject({ type: 'completed', steps: 1 });

    expect(queued.state).toBe('completed');
    expect(ctx.llmCalls).toHaveLength(1);
  });

  it('disposes active and queued turns with all turns settled and never pumps again', async () => {
    let stepStarted!: () => void;
    const started = new Promise<void>((resolve) => {
      stepStarted = resolve;
    });
    loop.hooks.onWillBeginStep.register('test-dispose-loop', async (hookCtx, next) => {
      stepStarted();
      await new Promise<void>((_, reject) => {
        hookCtx.signal.addEventListener('abort', () =>{  reject(hookCtx.signal.reason); }, {
          once: true,
        });
      });
      await next();
    });

    const active = submitTurn(loop, 'active').turn;
    const queued = submitTurn(loop, 'queued').turn;
    const queuedExtra = submitTurn(loop, 'queued-extra').turn;
    await started;

    (loop as IAgentLoopService & { dispose(): void }).dispose();

    await expect(active.result).resolves.toMatchObject({ type: 'cancelled' });
    await expect(queued.result).resolves.toMatchObject({ type: 'cancelled', steps: 0 });
    await expect(queuedExtra.result).resolves.toMatchObject({ type: 'cancelled', steps: 0 });
    expect(active.state).toBe('cancelled');
    expect(queued.state).toBe('cancelled');
    expect(ctx.llmCalls).toHaveLength(0);
    expect(() => submitTurn(loop, 'rejected')).toThrow();
  });

  it('cancels a queued turn without starting or materializing its initial request', async () => {
    const started: number[] = [];
    const subscription = onProjected(ctx, 'turn.started', (event) => {
      started.push(event.turnId);
    });
    ctx.mockNextResponse({ type: 'text', text: 'one' });
    ctx.mockNextResponse({ type: 'text', text: 'three' });

    const first = submitTurn(loop, 'first').turn;
    const cancelledTurn = submitTurn(loop, 'cancelled').turn;
    const third = submitTurn(loop, 'third').turn;

    expect(cancelledTurn.cancel()).toBe(true);
    await expect(cancelledTurn.result).resolves.toMatchObject({ type: 'cancelled', steps: 0 });
    await Promise.all([first.result, third.result]);
    subscription.dispose();

    expect(started).toEqual([0, 1]);
    expect(ctx.contextData().history).not.toContainEqual(
      expect.objectContaining({ content: [{ type: 'text', text: 'cancelled' }] }),
    );
  });

  it('carries the turn.started prompt for system-triggered turns', async () => {
    const prompts: Array<string | undefined> = [];
    const subscription = onProjected(ctx, 'turn.started', (event) => {
      prompts.push(event.prompt);
    });
    ctx.mockNextResponse({ type: 'text', text: 'continued' });
    ctx.mockNextResponse({ type: 'text', text: 'hi there' });

    const system = submitPromptTurn(loop, {
      message: { role: 'user', content: [{ type: 'text', text: 'continue the goal' }] },
      meta: { origin: { kind: 'system_trigger', name: 'goal_continuation' } as PromptOrigin },
    }).turn;
    await system.result;
    const user = submitTurn(loop, 'hi').turn;
    await user.result;
    subscription.dispose();

    expect(prompts).toEqual(['continue the goal', 'hi']);
  });

  it('carries the turn.started prompt for subagent system triggers', async () => {
    const prompts: Array<string | undefined> = [];
    const subscription = onProjected(ctx, 'turn.started', (event) => {
      prompts.push(event.prompt);
    });
    ctx.mockNextResponse({ type: 'text', text: 'scanned' });

    const subagent = submitPromptTurn(loop, {
      message: { role: 'user', content: [{ type: 'text', text: 'scan the repo' }] },
      meta: { origin: { kind: 'system_trigger', name: 'subagent' } as PromptOrigin },
    }).turn;
    await subagent.result;
    subscription.dispose();

    expect(prompts).toEqual(['scan the repo']);
  });

  it('carries kimi-file prompt attachments on turn.started, falling back to the URL file id', async () => {
    const payloads: Array<ProjectedOf<'turn.started'>['promptAttachments']> = [];
    const subscription = onProjected(ctx, 'turn.started', (event) => {
      payloads.push(event.promptAttachments);
    });
    ctx.mockNextResponse({ type: 'text', text: 'seen' });

    const turn = submitPromptTurn(loop, {
      message: {
        role: 'user',
        content: [
          {
            type: 'image_url',
            imageUrl: { url: 'kimi-file://file_1', id: 'file_1', name: 'photo.png' },
          },
          {
            type: 'video_url',
            videoUrl: { url: 'kimi-file://file_2', id: 'file_2', name: 'clip.mp4' },
          },
          { type: 'image_url', imageUrl: { url: 'kimi-file://file_3' } },
          { type: 'image_url', imageUrl: { url: 'kimi-file://file_4', id: 'other' } },
          { type: 'image_url', imageUrl: { url: 'data:image/png;base64,AAAA' } },
          { type: 'image_url', imageUrl: { url: 'ms://provider-blob', id: 'prov_1' } },
          { type: 'text', text: 'look' },
        ],
      },
      meta: { origin: { kind: 'user' } },
    }).turn;
    await turn.result;
    subscription.dispose();

    expect(payloads).toEqual([
      [
        { kind: 'image', fileId: 'file_1', name: 'photo.png' },
        { kind: 'video', fileId: 'file_2', name: 'clip.mp4' },
        { kind: 'image', fileId: 'file_3' },
      ],
    ]);
  });

  it('carries origin file attachments on turn.started promptAttachments', async () => {
    const payloads: Array<ProjectedOf<'turn.started'>['promptAttachments']> = [];
    const subscription = onProjected(ctx, 'turn.started', (event) => {
      payloads.push(event.promptAttachments);
    });
    ctx.mockNextResponse({ type: 'text', text: 'seen' });

    const turn = submitPromptTurn(loop, {
      message: {
        role: 'user',
        content: [
          { type: 'image_url', imageUrl: { url: 'kimi-file://file_1', id: 'file_1' } },
          { type: 'text', text: 'summarize' },
        ],
      },
      meta: {
        origin: {
          kind: 'user',
          attachments: [
            {
              name: 'report.pdf',
              mediaType: 'application/pdf',
              size: 42,
              path: '/data/report.pdf',
            },
          ],
        } as PromptOrigin,
      },
    }).turn;
    await turn.result;
    subscription.dispose();

    expect(payloads).toEqual([
      [
        { kind: 'image', fileId: 'file_1' },
        {
          kind: 'file',
          name: 'report.pdf',
          mediaType: 'application/pdf',
          size: 42,
          path: '/data/report.pdf',
        },
      ],
    ]);
  });

  it('carries skill activation file attachments on turn.started promptAttachments', async () => {
    const payloads: Array<ProjectedOf<'turn.started'>['promptAttachments']> = [];
    const subscription = onProjected(ctx, 'turn.started', (event) => {
      payloads.push(event.promptAttachments);
    });
    ctx.mockNextResponse({ type: 'text', text: 'seen' });

    const turn = submitPromptTurn(loop, {
      message: {
        role: 'user',
        content: [{ type: 'text', text: 'User activated the skill "check".' }],
      },
      meta: {
        origin: {
          kind: 'skill_activation',
          activationId: 'act_1',
          skillName: 'check',
          trigger: 'user-slash',
          attachments: [
            {
              name: 'note.txt',
              mediaType: 'text/plain',
              size: 21,
              path: '/data/note.txt',
            },
          ],
        } as PromptOrigin,
      },
    }).turn;
    await turn.result;
    subscription.dispose();

    expect(payloads).toEqual([
      [
        {
          kind: 'file',
          name: 'note.txt',
          mediaType: 'text/plain',
          size: 21,
          path: '/data/note.txt',
        },
      ],
    ]);
  });

  it('settles the waiter of a notification-seeded turn', async () => {
    ctx.mockNextResponse({ type: 'text', text: 'seeded answer' });
    loop.notify({
      message: {
        role: 'user',
        id: 'seed-1',
        content: [{ type: 'text', text: 'wake up' }],
        toolCalls: [],
      },
    });
    await waitForAssertion(() => {
      expect(loop.promptHandle('seed-1')).toBeDefined();
    });
    await expect(loop.promptHandle('seed-1')!.completion).resolves.toMatchObject({
      state: 'completed',
    });
    await loop.settled();
  });

  it('rejects a prompt before admission when the caller opts out of queueing', async () => {
    const metadata = ctx.get(ISessionMetadata);
    const channel = ctx.get(IAgentPromptChannel);
    const started = deferred();
    const release = deferred();
    const hook = loop.hooks.onWillBeginStep.register(
      'test-reject-if-busy',
      async (_hookCtx, next) => {
        started.resolve();
        await release.promise;
        await next();
      },
    );
    ctx.mockNextResponse({ type: 'text', text: 'The first turn finished.' });
    ctx.mockNextResponse({ type: 'text', text: 'The queued turn finished.' });

    try {
      const first = await channel.submit({
        input: [{ type: 'text', text: 'Start the first turn.' }],
        rejectIfBusy: true,
      });
      expect(first).toMatchObject({ submitted: true, accepted_as: 'turn' });
      expect(typeof first.prompt_id).toBe('string');
      await started.promise;
      expect(await metadata.read()).toMatchObject({ lastPrompt: 'Start the first turn.' });

      let rejection: unknown;
      try {
        await channel.submit({
          input: [{ type: 'text', text: 'Reject this prompt.' }],
          rejectIfBusy: true,
        });
      } catch (error) {
        rejection = error;
      }
      expect(rejection).toMatchObject({ code: 'turn.agent_busy' });
      expect(await metadata.read()).toMatchObject({ lastPrompt: 'Start the first turn.' });
      expect(loop.snapshot().queue).toEqual([]);

      const queuedAck = await channel.submit({
        input: [{ type: 'text', text: 'Queue this prompt.' }],
        promptId: 'queued-prompt',
      });
      expect(queuedAck).toEqual({
        prompt_id: 'queued-prompt',
        submitted: true,
        accepted_as: 'queue',
      });
      const queued = loop.promptHandle('queued-prompt');
      expect(queued).toBeDefined();
      release.resolve();
      expect(await queued?.completion).toMatchObject({ state: 'completed' });
      expect(await metadata.read()).toMatchObject({ lastPrompt: 'Queue this prompt.' });
      expect(ctx.llmCalls).toHaveLength(2);
    } finally {
      hook.dispose();
      release.resolve();
    }
  });
  it('cancels a prompt waiting in the core inbox when cancelled without a target', async () => {
    const hold = loop.loop.tryAcquireHold('quiescence');
    expect(hold).toBeDefined();
    ctx.mockNextResponse({ type: 'text', text: 'Here is the reply.' });
    try {
      const queued = submitPromptTurn(loop, {
        message: { role: 'user', content: [{ type: 'text', text: 'Cancel this prompt.' }] },
        meta: { promptId: 'queued-first', origin: { kind: 'user' } },
      }).turn;
      const handle = loop.promptHandle('queued-first')!;
      expect(loop.loop.state.inbox.normal).toHaveLength(1);
      expect(loop.cancel()).toBe(true);
      expect(await handle.launched).toBeUndefined();
      expect(await queued.result).toMatchObject({ type: 'cancelled' });
      expect(await handle.completion).toMatchObject({ state: 'cancelled' });

      const next = submitTurn(loop, 'Keep this prompt.').turn;
      hold?.dispose();
      expect(await next.result).toMatchObject({ type: 'completed' });
      expect(JSON.stringify(ctx.llmCalls)).toContain('Keep this prompt.');
      expect(JSON.stringify(ctx.llmCalls)).not.toContain('Cancel this prompt.');
    } finally {
      hold?.dispose();
    }
  });

  it('cancels a prompt held by the startup gate when cancelled without a target', async () => {
    const fresh = createTestAgent();
    try {
      await fresh.open();
      const freshLoop = fresh.get(IAgentLoopService);
      const releaseStart = deferred();
      freshLoop.beforeStart('gate-test', () => releaseStart.promise);
      const starting = freshLoop.ready();
      fresh.mockNextResponse({ type: 'text', text: 'Here is the reply.' });
      const submitted = freshLoop.submit(loopUserEntry({
        message: { role: 'user', content: [{ type: 'text', text: 'Cancel this prompt.' }] },
        meta: { promptId: 'startup-queued', origin: { kind: 'user' } },
      }));
      expect(freshLoop.loop.state.gated).toBe(true);
      expect(freshLoop.cancel()).toBe(true);
      expect(await freshLoop.promptHandle(submitted.id)!.launched).toBeUndefined();
      expect(await freshLoop.promptHandle(submitted.id)!.completion).toMatchObject({ state: 'cancelled' });

      const next = freshLoop.submit({
        role: 'user',
        content: [{ type: 'text', text: 'Keep this prompt.' }],
        attributes: { promptId: 'after-startup' },
      });
      releaseStart.resolve();
      await starting;
      expect(next).toEqual({ id: 'after-startup', acceptedAs: 'turn' });
      expect(await freshLoop.promptHandle('after-startup')!.completion).toMatchObject({ state: 'completed' });
      expect(JSON.stringify(fresh.llmCalls)).toContain('Keep this prompt.');
      expect(JSON.stringify(fresh.llmCalls)).not.toContain('Cancel this prompt.');
    } finally {
      await fresh.dispose();
    }
  });

  it('withdraws a steer right after it is sent without interrupting the active turn or reaching the next request', async () => {
    const metadata = ctx.get(ISessionMetadata);
    ctx.mockNextResponse({ type: 'text', text: 'Original answer.' });
    ctx.mockNextResponse({ type: 'text', text: 'Fresh answer.' });
    const entered = deferred();
    const release = deferred();
    const hold = holdStepHook(loop, 1, entered, release);
    try {
      const first = loop.submit({
        role: 'user',
        content: [{ type: 'text', text: 'Original question.' }],
        attributes: { promptId: 'active' },
      });
      await entered.promise;
      const steer = loop.notifyClient({
        role: 'user',
        content: [{ type: 'text', text: 'Withdrawn follow-up.' }],
        attributes: { promptId: 'withdrawn', origin: { kind: 'user' } },
      });
      expect(loop.cancel({ promptId: 'withdrawn' })).toBe(true);
      release.resolve();

      expect(first).toEqual({ id: 'active', acceptedAs: 'turn' });
      await steer;
      expect(await loop.promptHandle('active')!.completion).toMatchObject({ state: 'completed' });
      expect(await loop.promptHandle('withdrawn')!.completion).toMatchObject({
        state: 'cancelled',
      });
      const fresh = loop.submit({
        role: 'user',
        content: [{ type: 'text', text: 'Fresh question.' }],
        attributes: { promptId: 'fresh' },
      });
      expect(fresh).toEqual({ id: 'fresh', acceptedAs: 'turn' });
      expect(await loop.promptHandle('fresh')!.completion).toMatchObject({ state: 'completed' });

      expect(ctx.llmCalls).toHaveLength(2);
      expect(JSON.stringify(ctx.llmCalls[1])).toContain('Fresh question.');
      expect(JSON.stringify(ctx.llmCalls[1])).not.toContain('Withdrawn follow-up.');
      await drainSessionMetadataWrites();
      await expect(metadata.read()).resolves.toMatchObject({ lastPrompt: 'Fresh question.' });
    } finally {
      release.resolve();
      hold.dispose();
    }
  });

  it('keeps the consumed prompt as lastPrompt when a queued prompt is withdrawn before it runs', async () => {
    const metadata = ctx.get(ISessionMetadata);
    ctx.mockNextResponse({ type: 'text', text: 'First answer.' });
    const entered = deferred();
    const release = deferred();
    const hold = holdStepHook(loop, 1, entered, release);
    try {
      const first = loop.submit({
        role: 'user',
        content: [{ type: 'text', text: 'First question.' }],
        attributes: { promptId: 'first' },
      });
      await entered.promise;
      const queued = loop.submit({
        role: 'user',
        content: [{ type: 'text', text: 'Withdrawn queued prompt.' }],
        attributes: { promptId: 'queued' },
      });
      expect(loop.cancel({ promptId: 'queued' })).toBe(true);
      release.resolve();

      expect(first).toEqual({ id: 'first', acceptedAs: 'turn' });
      expect(queued).toEqual({ id: 'queued', acceptedAs: 'queue' });
      expect(await loop.promptHandle('first')!.completion).toMatchObject({ state: 'completed' });
      expect(await loop.promptHandle('queued')!.completion).toMatchObject({ state: 'cancelled' });
      await drainSessionMetadataWrites();
      await expect(metadata.read()).resolves.toMatchObject({
        lastPrompt: 'First question.',
        title: 'First question.',
      });
      expect(ctx.llmCalls).toHaveLength(1);
    } finally {
      release.resolve();
      hold.dispose();
    }
  });

  it('keeps the consumed prompt as lastPrompt when a prompt hook blocks the next prompt', async () => {
    const metadata = ctx.get(ISessionMetadata);
    ctx.mockNextResponse({ type: 'text', text: 'Allowed answer.' });
    const allowed = loop.submit({
      role: 'user',
      content: [{ type: 'text', text: 'Allowed prompt.' }],
      attributes: { promptId: 'allowed' },
    });
    expect(allowed).toEqual({ id: 'allowed', acceptedAs: 'turn' });
    expect(await loop.promptHandle('allowed')!.completion).toMatchObject({ state: 'completed' });
    const gate = loop.hooks.onBeforeSubmitPrompt.register('block-the-next-prompt', async (hookCtx, next) => {
      if (hookCtx.promptMessage.content.some((part) => part.type === 'text' && part.text === 'Blocked prompt.')) {
        hookCtx.block = true;
      }
      await next();
    });
    try {
      const blocked = loop.submit({
        role: 'user',
        content: [{ type: 'text', text: 'Blocked prompt.' }],
        attributes: { promptId: 'blocked' },
      });
      expect(blocked).toEqual({ id: 'blocked', acceptedAs: 'turn' });
      expect(await loop.promptHandle('blocked')!.completion).toMatchObject({ state: 'blocked' });
      await drainSessionMetadataWrites();
      await expect(metadata.read()).resolves.toMatchObject({
        lastPrompt: 'Allowed prompt.',
        title: 'Allowed prompt.',
      });
      expect(ctx.llmCalls).toHaveLength(1);
    } finally {
      gate.dispose();
    }
  });

  it('returns false for targetless cancel when idle without affecting later prompts', async () => {
    expect(loop.cancel()).toBe(false);
    ctx.mockNextResponse({ type: 'text', text: 'Here is the reply.' });
    const turn = submitTurn(loop, 'Keep this prompt.').turn;
    expect(await turn.result).toMatchObject({ type: 'completed' });
    expect(JSON.stringify(ctx.llmCalls)).toContain('Keep this prompt.');
  });

  it('stops only the active turn on targetless cancel and keeps queued prompts', async () => {
    const entered = deferred();
    const release = deferred();
    ctx.mockNextResponse({ type: 'text', text: 'Active reply.' });
    ctx.mockNextResponse({ type: 'text', text: 'Queued reply.' });
    const hook = loop.hooks.onWillBeginStep.register('hold-active', async (_hookCtx, next) => {
      entered.resolve();
      await release.promise;
      await next();
    });
    try {
      const active = submitPromptTurn(loop, {
        message: { role: 'user', content: [{ type: 'text', text: 'Start the active turn.' }] },
        meta: { promptId: 'active-prompt', origin: { kind: 'user' } },
      }).turn;
      await entered.promise;
      const queuedPrompt = loop.submit({
        role: 'user',
        content: [{ type: 'text', text: 'Run the queued turn.' }],
        attributes: { promptId: 'queued-prompt' },
      });
      expect(queuedPrompt).toEqual({ id: 'queued-prompt', acceptedAs: 'queue' });

      expect(loop.cancel()).toBe(true);
      release.resolve();
      expect(await active.result).toMatchObject({ type: 'cancelled' });
      expect(await loop.promptHandle('queued-prompt')!.completion).toMatchObject({ state: 'completed' });
      expect(ctx.llmCalls).toHaveLength(1);
      expect(JSON.stringify(ctx.llmCalls[0])).toContain('Run the queued turn.');
    } finally {
      release.resolve();
      hook.dispose();
    }
  });

  it('cancels the turn carrying a materialized steer prompt by promptId', async () => {
    const local = createTestAgent({}, permissionModeServices('yolo'));
    await local.open();
    await local.restorePersisted();
    try {
      const localLoop = local.get(IAgentLoopService);
      const toolStarted = deferred();
      const releaseTool = deferred();
      const enteredSecondStep = deferred();
      const releaseSecondStep = deferred();
      const tool: ExecutableTool<Record<string, never>> = legacyTool({
        name: 'Work',
        description: 'Hold one tool call until released.',
        parameters: { type: 'object', properties: {}, additionalProperties: false },
        resolveExecution: () => ({
          approvalRule: 'Work',
          accesses: [],
          execute: async () => {
            toolStarted.resolve();
            await releaseTool.promise;
            return { output: 'first step finished' };
          },
        }),
      });
      local.get(IAgentProfileService).update({ activeToolNames: ['Work'] });
      local.get(IAgentToolRegistryService).register(tool);
      local.mockNextResponse(
        { type: 'text', text: 'Calling work.' },
        { type: 'function', id: 'call_work', name: 'Work', arguments: '{}' },
      );
      local.mockNextResponse({ type: 'text', text: 'Never sent.' });
      const hook = holdStepHook(localLoop, 2, enteredSecondStep, releaseSecondStep);
      try {
        submitTurn(localLoop, 'Start the turn.');
        await toolStarted.promise;
        const submitting = localLoop.submit({
          role: 'user',
          content: [{ type: 'text', text: 'Steer this in.' }],
          attributes: { promptId: 'steer-prompt' },
        });
        expect(submitting).toEqual({ id: 'steer-prompt', acceptedAs: 'queue' });
        await localLoop.steer(['steer-prompt']);
        releaseTool.resolve();
        await enteredSecondStep.promise;
        expect(localLoop.promptHandle('steer-prompt')?.state).toBe('running');

        expect(localLoop.cancel({ promptId: 'steer-prompt' })).toBe(true);
        releaseSecondStep.resolve();
        expect(await localLoop.settled()).toMatchObject({ type: 'cancelled' });
        expect(await localLoop.promptHandle('steer-prompt')!.completion).toMatchObject({ state: 'cancelled' });
        expect(() => localLoop.cancel({ promptId: 'steer-prompt' })).toThrow(expect.objectContaining({ code: 'prompt.not_found' }));
        expect(() => localLoop.cancel({ promptId: 'unknown-prompt' })).toThrow(expect.objectContaining({ code: 'prompt.not_found' }));
      } finally {
        releaseSecondStep.resolve();
        releaseTool.resolve();
        hook.dispose();
      }
    } finally {
      await local.dispose();
    }
  });
});

describe('turn telemetry', () => {
  it('emits turn_started and turn_ended with mode and protocol on completion', async () => {
    const records: TelemetryRecord[] = [];
    const local = await openTestAgent({ telemetry: recordingTelemetry(records) });
    try {
      local.get(IAgentProfileService).update({ activeToolNames: [] });
      local.mockNextResponse({ type: 'text', text: 'hi' });
      await local.rpc.prompt({ input: [{ type: 'text', text: 'Hello' }] });
      await local.untilTurnEnd();

      expect(records).toContainEqual({
        event: 'turn_started',
        properties: {
          turn_id: 0,
          agent_id: 'main',
          mode: 'agent',
          model: 'mock-model',
          provider_type: 'kimi',
          protocol: 'openai',
          thinking_effort: 'off',
          enabled_plugins: '',
        },
      });
      expect(records).toContainEqual({
        event: 'turn_ended',
        properties: expect.objectContaining({
          turn_id: 0,
          reason: 'completed',
          duration_ms: expect.any(Number),
          mode: 'agent',
          provider_type: 'kimi',
          protocol: 'openai',
          thinking_effort: 'off',
        }),
      });
      expect(records.some((record) => record.event === 'turn_interrupted')).toBe(false);
    } finally {
      await local.dispose();
    }
  });

  it('reports enabled plugins on turn_started and turn_ended', async () => {
    const records: TelemetryRecord[] = [];
    const local = await openTestAgent(
      { telemetry: recordingTelemetry(records) },
      appService(
        IPluginService,
        stubPluginService({ sessionStarts: [], enabledPluginIds: ['alpha', 'zeta'] }),
      ),
    );
    try {
      local.get(IAgentProfileService).update({ activeToolNames: [] });
      local.mockNextResponse({ type: 'text', text: 'hi' });
      await local.rpc.prompt({ input: [{ type: 'text', text: 'Hello' }] });
      await local.untilTurnEnd();

      expect(records).toContainEqual({
        event: 'turn_started',
        properties: expect.objectContaining({
          turn_id: 0,
          enabled_plugins: 'alpha,zeta',
        }),
      });
      expect(records).toContainEqual({
        event: 'turn_ended',
        properties: expect.objectContaining({
          turn_id: 0,
          enabled_plugins: 'alpha,zeta',
        }),
      });
    } finally {
      await local.dispose();
    }
  });

  it('keeps turn telemetry aligned with the request config across pre-step changes', async () => {
    const records: TelemetryRecord[] = [];
    const local = await openTestAgent({ telemetry: recordingTelemetry(records) });
    try {
      const localLoop = local.get(IAgentLoopService);
      const localProfile = local.get(IAgentProfileService);
      local.configure({
        modelCapabilities: {
          image_in: false,
          video_in: false,
          audio_in: false,
          thinking: true,
          tool_use: true,
          max_context_tokens: 1_000_000,
        },
      });
      localProfile.update({ activeToolNames: [] });
      localProfile.setThinking('on');
      localLoop.hooks.onWillBeginStep.register('test-change-thinking', async (_ctx, next) => {
        localProfile.setThinking('off');
        await next();
      });
      local.mockNextResponse({ type: 'text', text: 'hi' });

      await local.rpc.prompt({ input: [{ type: 'text', text: 'Hello' }] });
      await local.untilTurnEnd();

      const request = local.allEvents.find(
        (event) => event.type === '[wire]' && event.event === 'llm.request',
      );
      expect(request?.args).toMatchObject({ thinkingEffort: 'on' });
      expect(records).toContainEqual({
        event: 'turn_started',
        properties: expect.objectContaining({ turn_id: 0, thinking_effort: 'on' }),
      });
      expect(records).toContainEqual({
        event: 'turn_ended',
        properties: expect.objectContaining({ turn_id: 0, thinking_effort: 'on' }),
      });
    } finally {
      await local.dispose();
    }
  });

  it('attaches the latest request trace id to turn_ended', async () => {
    const records: TelemetryRecord[] = [];
    const local = await openTestAgent({ telemetry: recordingTelemetry(records) });
    try {
      local.get(IAgentProfileService).update({ activeToolNames: [] });
      local.mockNextProviderResponse({
        parts: [{ type: 'text', text: 'hi' }],
        traceId: 'trace-turn-1',
      });
      await local.rpc.prompt({ input: [{ type: 'text', text: 'Hello' }] });
      await local.untilTurnEnd();

      expect(records).toContainEqual({
        event: 'turn_ended',
        properties: expect.objectContaining({
          turn_id: 0,
          reason: 'completed',
          trace_id: 'trace-turn-1',
        }),
      });
    } finally {
      await local.dispose();
    }
  });

  it('clears the ambient trace id when the turn ends', async () => {
    const records: TelemetryRecord[] = [];
    const local = await openTestAgent({ telemetry: recordingTelemetry(records) });
    try {
      local.get(IAgentProfileService).update({ activeToolNames: [] });
      local.mockNextProviderResponse({
        parts: [{ type: 'text', text: 'hi' }],
        traceId: 'trace-turn-clear',
      });
      await local.rpc.prompt({ input: [{ type: 'text', text: 'Hello' }] });
      await local.untilTurnEnd();

      expect(local.get(ITelemetryService).getContext()['trace_id']).toBeUndefined();
    } finally {
      await local.dispose();
    }
  });

  it('does not reuse the previous step trace when a step hook fails before a request', async () => {
    const records: TelemetryRecord[] = [];
    const local = await openTestAgent({ telemetry: recordingTelemetry(records) });
    try {
      const localLoop = local.get(IAgentLoopService);
      local.get(IAgentProfileService).update({ activeToolNames: [] });
      localLoop.hooks.onDidFinishStep.register(
        'test-continue-after-first-step',
        async (hookCtx, next) => {
          if (hookCtx.step === 1) {
            localLoop.notify();
            return;
          }
          await next();
        },
      );
      localLoop.hooks.onWillBeginStep.register(
        'test-fail-before-second-request',
        async (hookCtx, next) => {
          if (hookCtx.turnId === 1 && hookCtx.step === 1) throw new Error('before step failed');
          await next();
        },
      );
      local.mockNextProviderResponse({
        parts: [{ type: 'text', text: 'first' }],
        traceId: 'trace-step-1',
      });

      await local.rpc.prompt({ input: [{ type: 'text', text: 'Hello' }] });
      await local.untilTurnEnd();
      await local.untilTurnEnd();

      expect(local.llmCalls).toHaveLength(1);
      const ended = records.filter((record) => record.event === 'turn_ended');
      expect(ended).toHaveLength(2);
      expect(ended[0]?.properties).toMatchObject({ reason: 'completed', request_id: 'trace-step-1' });
      expect(ended[1]?.properties).toMatchObject({ reason: 'failed' });
      expect(ended[1]?.properties?.['request_id']).toBeUndefined();
      expect(
        records.find((record) => record.event === 'turn_interrupted')?.properties?.['request_id'],
      ).toBeUndefined();
    } finally {
      await local.dispose();
    }
  });

  it('emits turn_interrupted with interrupt_reason filtered and turn_ended failed', async () => {
    const records: TelemetryRecord[] = [];
    const local = await openTestAgent({ telemetry: recordingTelemetry(records) });
    try {
      local.mockNextProviderResponse({
        parts: [{ type: 'text', text: 'blocked' }],
        finishReason: 'filtered',
        traceId: 'trace-turn-2',
      });
      await local.rpc.prompt({ input: [{ type: 'text', text: 'Hello' }] });
      await local.untilTurnEnd();

      expect(records).toContainEqual({
        event: 'turn_interrupted',
        properties: expect.objectContaining({
          turn_id: 0,
          at_step: 1,
          mode: 'agent',
          interrupt_reason: 'filtered',
          provider_type: 'kimi',
          protocol: 'openai',
          trace_id: 'trace-turn-2',
        }),
      });
      expect(records).toContainEqual({
        event: 'turn_ended',
        properties: expect.objectContaining({
          turn_id: 0,
          reason: 'failed',
          mode: 'agent',
          error_type: 'provider.filtered',
          trace_id: 'trace-turn-2',
        }),
      });
    } finally {
      await local.dispose();
    }
  });

  it('carries the last step trace id on the turn.ended event payload', async () => {
    const local = await openTestAgent();
    try {
      local.get(IAgentProfileService).update({ activeToolNames: [] });
      const ended: TurnEndedPayload[] = [];
      const subscription = local.get(IEventBus).subscribe(CoreLoopEvent, (envelope) => {
        if (envelope.committed !== undefined) ended.push(envelope.committed);
      });
      local.mockNextProviderResponse({
        parts: [{ type: 'text', text: 'hi' }],
        traceId: 'trace-payload-completed',
      });
      await local.rpc.prompt({ input: [{ type: 'text', text: 'Hello' }] });
      await local.untilTurnEnd();
      subscription.dispose();

      expect(ended).toHaveLength(1);
      expect(ended[0]!.requestId).toBe('trace-payload-completed');
      const record = (await local.persistedWireRecords()).find(
        (entry) => entry.type === 'turn.ended',
      );
      expect(record).toMatchObject({ requestId: 'trace-payload-completed' });
    } finally {
      await local.dispose();
    }
  });

  it('carries the in-flight trace id on the turn.ended payload when the turn fails', async () => {
    const local = await openTestAgent();
    try {
      local.get(IAgentProfileService).update({ activeToolNames: [] });
      const ended: TurnEndedPayload[] = [];
      const subscription = local.get(IEventBus).subscribe(CoreLoopEvent, (envelope) => {
        if (envelope.committed !== undefined) ended.push(envelope.committed);
      });
      local.mockNextProviderResponse({
        parts: [{ type: 'text', text: 'blocked' }],
        finishReason: 'filtered',
        traceId: 'trace-payload-failed',
      });
      await local.rpc.prompt({ input: [{ type: 'text', text: 'Hello' }] });
      await local.untilTurnEnd();
      subscription.dispose();

      expect(ended).toHaveLength(1);
      expect(ended[0]!.reason).toBe('failed');
      expect(ended[0]!.requestId).toBe('trace-payload-failed');
    } finally {
      await local.dispose();
    }
  });

  it('omits the request id on the turn.ended payload when the turn is cancelled', async () => {
    let requestStarted!: () => void;
    const started = new Promise<void>((resolve) => {
      requestStarted = resolve;
    });
    const generate: GenerateFn = {
      async generate(_config, _content, control) {
        control.onEvent?.({
          type: 'llm.streaming.headers',
          headers: { 'x-trace-id': 'trace-payload-cancelled' },
        });
        requestStarted();
        await new Promise<void>((_, reject) => {
          control.signal.addEventListener('abort', () =>{  reject(control.signal.reason as unknown); }, {
            once: true,
          });
        });
      },
    };
    const local = await openTestAgent({ generate });
    try {
      const ended: TurnEndedPayload[] = [];
      const subscription = local.get(IEventBus).subscribe(CoreLoopEvent, (envelope) => {
        if (envelope.committed !== undefined) ended.push(envelope.committed);
      });
      const prompt = local.rpc
        .prompt({ input: [{ type: 'text', text: 'Hello' }] })
        .catch(() => {});
      await started;
      const turnEnd = local.untilTurnEnd();
      local.get(IAgentLoopService).cancel({ turnId: 0 }, new Error('stop'));
      await turnEnd;
      await prompt;
      subscription.dispose();

      expect(ended).toHaveLength(1);
      expect(ended[0]!.reason).toBe('cancelled');
      expect(ended[0]!.requestId).toBeUndefined();
    } finally {
      await local.dispose();
    }
  });

  it('omits the trace id on the turn.ended payload when the turn saw none', async () => {
    const local = await openTestAgent();
    try {
      local.get(IAgentProfileService).update({ activeToolNames: [] });
      const ended: TurnEndedPayload[] = [];
      const subscription = local.get(IEventBus).subscribe(CoreLoopEvent, (envelope) => {
        if (envelope.committed !== undefined) ended.push(envelope.committed);
      });
      local.mockNextProviderResponse({ parts: [{ type: 'text', text: 'hi' }] });
      await local.rpc.prompt({ input: [{ type: 'text', text: 'Hello' }] });
      await local.untilTurnEnd();
      subscription.dispose();

      expect(ended).toHaveLength(1);
      expect(ended[0]!.requestId).toBeUndefined();
      const record = (await local.persistedWireRecords()).find(
        (entry) => entry.type === 'turn.ended',
      );
      expect(record).not.toHaveProperty('traceId');
    } finally {
      await local.dispose();
    }
  });

  it('does not leak a compaction request trace id into the turn.ended payload', async () => {
    const local = await openTestAgent();
    try {
      local.get(IAgentProfileService).update({ activeToolNames: [] });
      const ended: TurnEndedPayload[] = [];
      const subscription = local.get(IEventBus).subscribe(CoreLoopEvent, (envelope) => {
        if (envelope.committed !== undefined) ended.push(envelope.committed);
      });
      local.mockNextProviderResponse({
        parts: [{ type: 'text', text: 'first' }],
        traceId: 'trace-turn-one',
      });
      await local.rpc.prompt({ input: [{ type: 'text', text: 'Hello' }] });
      await local.untilTurnEnd();

      local.appendExchange(2, 'old user two', 'old assistant two', 80);
      local.mockNextProviderResponse({
        parts: [{ type: 'text', text: 'Compacted summary.' }],
        traceId: 'trace-compaction',
      });
      expect(local.get(IAgentFullCompactionService).begin({ source: 'manual' })).toBe(true);
      await local.get(IAgentFullCompactionService).compacting?.promise;

      local.mockNextProviderResponse({ parts: [{ type: 'text', text: 'second' }] });
      await local.rpc.prompt({ input: [{ type: 'text', text: 'Again' }] });
      await local.untilTurnEnd();
      subscription.dispose();

      expect(ended).toHaveLength(2);
      expect(ended[0]!.requestId).toBe('trace-turn-one');
      expect(ended[1]!.requestId).toBeUndefined();
    } finally {
      await local.dispose();
    }
  });

  it('emits turn_ended with error_type for an uncoded failure', async () => {
    const records: TelemetryRecord[] = [];
    const local = await openTestAgent({ telemetry: recordingTelemetry(records) });
    try {
      const workTool: ExecutableTool = legacyTool({
        name: 'Work',
        description: 'Pretend to work.',
        parameters: { type: 'object', properties: {}, additionalProperties: false },
        resolveExecution: () => ({
          approvalRule: 'Work',
          execute: async () => ({ output: 'should never run' }),
        }),
      });
      local.get(IAgentToolRegistryService).register(workTool);
      local.get(IAgentProfileService).update({ activeToolNames: ['Work'] });
      const subscription = registerLegacyBeforeExecute(local.get(IAgentToolExecutorService), () => {
        throw new Error('beforeExecute blew up');
      });
      local.mockNextResponse(
        { type: 'text', text: 'working' },
        { type: 'function', id: 'call-work-1', name: 'Work', arguments: '{}' },
      );
      await local.rpc.prompt({ input: [{ type: 'text', text: 'use the tool' }] });
      await local.untilTurnEnd();
      subscription.dispose();

      expect(records).toContainEqual({
        event: 'turn_ended',
        properties: expect.objectContaining({
          turn_id: 0,
          reason: 'failed',
          error_type: 'internal',
        }),
      });
    } finally {
      await local.dispose();
    }
  });

  it.each([
    ['user_cancelled', () => userCancellationReason()],
    ['aborted', () => new Error('stop')],
  ] as const)(
    'emits turn_interrupted with interrupt_reason %s on cancellation',
    async (expected, makeReason) => {
      const records: TelemetryRecord[] = [];
      const local = await openTestAgent({ telemetry: recordingTelemetry(records) });
      try {
        const localLoop = local.get(IAgentLoopService);
        let stepStarted!: () => void;
        const started = new Promise<void>((resolve) => {
          stepStarted = resolve;
        });
        localLoop.hooks.onWillBeginStep.register('test-hang', async (hookCtx, next) => {
          stepStarted();
          await new Promise<void>((_, reject) => {
            hookCtx.signal.addEventListener('abort', () =>{  reject(hookCtx.signal.reason); }, {
              once: true,
            });
          });
          await next();
        });

        const turn = submitTurn(localLoop, 'hang').turn;
        await started;
        localLoop.cancel({ turnId: turn.id }, makeReason());
        await expect(turn.result).resolves.toMatchObject({ type: 'cancelled' });

        expect(records).toContainEqual({
          event: 'turn_interrupted',
          properties: expect.objectContaining({
            turn_id: 0,
            interrupt_reason: expected,
            mode: 'agent',
          }),
        });
        expect(records).toContainEqual({
          event: 'turn_ended',
          properties: expect.objectContaining({ reason: 'cancelled' }),
        });
      } finally {
        await local.dispose();
      }
    },
  );
});

describe('interruption reminder', () => {
  let ctx: TestAgentContext;
  let loop: IAgentLoopService;

  beforeEach(async () => {
    ctx = createTestAgent();
    await ctx.open();
    loop = ctx.get(IAgentLoopService);
    await ctx.restorePersisted();
  });

  afterEach(async () => {
    try {
      await ctx.expectResumeMatches();
    } finally {
      await ctx.dispose();
    }
  });

  function cancelOnFirstDelta(): IDisposable {
    return onDelta(ctx, 'assistant.delta', () => {
      loop.cancel();
    });
  }

  function remindersIn(target: TestAgentContext): ContextMessage[] {
    return target
      .contextData()
      .history.filter(
        (message) =>
          message.origin?.kind === 'injection' && message.origin.variant === 'interruption',
      );
  }

  function interruptionReminders(): ContextMessage[] {
    return remindersIn(ctx);
  }

  function initialLoadableToolsMessage() {
    return expect.objectContaining({
      role: 'user',
      origin: expect.objectContaining({ kind: 'injection', variant: 'loadable-tools' }),
    });
  }

  function contentPartRecordsIn(target: TestAgentContext): number {
    return target.allEvents.filter(
      (entry) =>
        entry.type === '[wire]' &&
        entry.event === 'context.append_loop_event' &&
        (entry.args as { event?: { type?: string } }).event?.type === 'content.part',
    ).length;
  }

  it('preserves the partial stream and appends one reminder at the cancellation event point', async () => {
    ctx.mockNextResponse({ type: 'text', text: 'partial answer' }, { type: 'text', text: ' more' });
    const subscription = cancelOnFirstDelta();
    const turn = submitTurn(loop, 'Hello').turn;
    await expect(turn.result).resolves.toMatchObject({ type: 'cancelled' });
    subscription.dispose();

    expect(ctx.contextData().history.slice(0, 3)).toEqual([
      expect.objectContaining({ role: 'user', content: [{ type: 'text', text: 'Hello' }] }),
      initialLoadableToolsMessage(),
      {
        role: 'assistant',
        content: [{ type: 'text', text: 'partial answer' }],
        toolCalls: [],
        partial: true,
        contentTimings: [{ startedAt: expect.any(Number), durationMs: expect.any(Number) }],
      },
    ]);
    expect(interruptionReminders()).toHaveLength(1);

    const cancelRecord = ctx.allEvents.find(
      (entry) => entry.type === '[wire]' && entry.event === 'turn.cancel',
    );
    expect(cancelRecord?.args).toMatchObject({
      turnId: 0,
      target: 'active',
      reason: 'user_cancelled',
    });
    expect(turnEndedPayload(ctx)).toMatchObject({
      reason: 'cancelled',
      interruptReason: 'user_cancelled',
    });
    expect(contentPartRecordsIn(ctx)).toBe(1);

    ctx.mockNextResponse({ type: 'text', text: 'second answer' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Next' }] });
    await ctx.untilTurnEnd();

    expect(interruptionReminders()).toHaveLength(1);
    expect(interruptionReminders()[0]!.content).toEqual([
      {
        type: 'text',
        text: "<system-reminder>\nThe previous turn was interrupted by the user before completion; any partial output shown above is incomplete. The user's next message continues the conversation.\n</system-reminder>",
      },
    ]);
    expect(ctx.contextData().history.indexOf(interruptionReminders()[0]!)).toBe(3);
  });

  it('writes one active cancellation when cancel repeats before the turn settles', async () => {
    ctx.mockNextResponse({ type: 'text', text: 'partial answer' }, { type: 'text', text: ' more' });
    const results: boolean[] = [];
    let cancelled = false;
    const subscription = onDelta(ctx, 'assistant.delta', () => {
      if (cancelled) return;
      cancelled = true;
      results.push(loop.cancel(), loop.cancel());
    });
    const turn = submitTurn(loop, 'Hello').turn;
    await expect(turn.result).resolves.toMatchObject({ type: 'cancelled' });
    subscription.dispose();
    expect(results).toEqual([true, true]);
    expect(
      ctx.allEvents.filter((entry) => entry.type === '[wire]' && entry.event === 'turn.cancel'),
    ).toHaveLength(1);
    ctx.mockNextResponse({ type: 'text', text: 'second answer' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Next' }] });
    await ctx.untilTurnEnd();
    expect(interruptionReminders()).toHaveLength(1);
  });

  it('preserves the partial stream but appends no reminder on programmatic abort', async () => {
    ctx.mockNextResponse({ type: 'text', text: 'partial answer' }, { type: 'text', text: ' more' });
    const subscription = onDelta(ctx, 'assistant.delta', () => {
      loop.cancel(undefined, new Error('stop'));
    });
    const turn = submitTurn(loop, 'Hello').turn;
    await expect(turn.result).resolves.toMatchObject({ type: 'cancelled' });
    subscription.dispose();

    expect(ctx.contextData().history).toContainEqual({
      role: 'assistant',
      content: [{ type: 'text', text: 'partial answer' }],
      toolCalls: [],
      partial: true,
      contentTimings: [{ startedAt: expect.any(Number), durationMs: expect.any(Number) }],
    });
    expect(interruptionReminders()).toHaveLength(0);

    const cancelRecord = ctx.allEvents.find(
      (entry) => entry.type === '[wire]' && entry.event === 'turn.cancel',
    );
    expect(cancelRecord?.args).toMatchObject({ target: 'active', reason: 'aborted' });
    expect(turnEndedPayload(ctx)).toMatchObject({ reason: 'cancelled', interruptReason: 'aborted' });
  });

  it('does not stack a second reminder without an intervening message', async () => {
    ctx.mockNextResponse({ type: 'text', text: 'partial answer' });
    const subscription = cancelOnFirstDelta();
    const turn = submitTurn(loop, 'Hello').turn;
    await expect(turn.result).resolves.toMatchObject({ type: 'cancelled' });
    subscription.dispose();
    expect(interruptionReminders()).toHaveLength(1);

    ctx.get(IEventBus).publish(
      new CoreLoopEvent({
        agentId: 'main',
        event: {
          type: 'turn.ended',
          turnId: 99,
          outcome: { type: 'aborted', reason: new Error('user_cancelled') }, promptIds: [],
        },
        committed: {
          agentId: 'main',
          turnId: 99,
          reason: 'cancelled',
          interruptReason: 'user_cancelled',
        },
      }),
    );

    ctx.mockNextResponse({ type: 'text', text: 'second answer' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Next' }] });
    await ctx.untilTurnEnd();
    expect(interruptionReminders()).toHaveLength(1);
  });

  it('appends no reminder when a queued turn is user-cancelled before starting', async () => {
    let release!: () => void;
    let armed = true;
    let signalEntered!: () => void;
    const entered = new Promise<void>((resolve) => {
      signalEntered = resolve;
    });
    loop.hooks.onWillBeginStep.register('test-hang-queued-cancel', async (hookCtx, next) => {
      if (armed) {
        armed = false;
        signalEntered();
        await new Promise<void>((resolve) => {
          release = resolve;
        });
      }
      await next();
    });
    ctx.mockNextResponse({ type: 'text', text: 'unreached' });

    const active = submitTurn(loop, 'active').turn;
    const queued = submitTurn(loop, 'queued').turn;
    expect(queued.cancel()).toBe(true);
    await expect(queued.result).resolves.toMatchObject({ type: 'cancelled', steps: 0 });
    await entered;
    release();
    loop.cancel({ turnId: active.id });
    await expect(active.result).resolves.toMatchObject({ type: 'cancelled' });

    expect(interruptionReminders()).toHaveLength(1);

    ctx.mockNextResponse({ type: 'text', text: 'second answer' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Next' }] });
    await ctx.untilTurnEnd();
    expect(interruptionReminders()).toHaveLength(1);
  });

  it('sends the partial output and reminder in the next atomic step', async () => {
    ctx.mockNextResponse({ type: 'text', text: 'partial answer' }, { type: 'text', text: ' more' });
    const subscription = cancelOnFirstDelta();
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Hello' }] });
    await ctx.untilTurnEnd();
    subscription.dispose();
    ctx.llmInputs();

    ctx.mockNextResponse({ type: 'text', text: 'second answer' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Next' }] });
    await ctx.untilTurnEnd();

    expect(renderSnapshot(ctx.lastLlmInput())).toMatchInlineSnapshot(`
      "messages:
        <last>
        assistant: text "partial answer"
        user: text "<system-reminder>\\nThe previous turn was interrupted by the user before completion; any partial output shown above is incomplete. The user's next message continues the conversation.\\n</system-reminder>"
        user: text "Next""
    `);
  });

  it('undo removes the event-point interruption with its cancelled turn', async () => {
    ctx.mockNextResponse({ type: 'text', text: 'partial answer' });
    const subscription = cancelOnFirstDelta();
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Hello' }] });
    await ctx.untilTurnEnd();
    subscription.dispose();
    expect(interruptionReminders()).toHaveLength(1);

    await ctx.undoHistory(1);

    expect(ctx.contextData().history).toEqual([]);
    await ctx.expectResumeMatches();

    ctx.mockNextResponse({ type: 'text', text: 'second answer' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Next' }] });
    await ctx.untilTurnEnd();
    expect(interruptionReminders()).toHaveLength(0);
  });

  it('keeps an interruption reminder when undo only removes a later turn', async () => {
    ctx.mockNextResponse({ type: 'text', text: 'partial answer' });
    const subscription = cancelOnFirstDelta();
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Hello' }] });
    await ctx.untilTurnEnd();
    subscription.dispose();
    const interruptedHistory = ctx.contextData().history;

    ctx.mockNextResponse({ type: 'text', text: 'second answer' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Next' }] });
    await ctx.untilTurnEnd();

    await ctx.undoHistory(1);

    expect(ctx.contextData().history).toEqual(interruptedHistory);
    expect(interruptionReminders()).toHaveLength(1);
    await ctx.expectResumeMatches();

    await ctx.undoHistory(1);

    expect(ctx.contextData().history).toEqual([]);
  });

  it('undo removes a cancelled retry reminder with its preceding user prompt', async () => {
    ctx.mockNextResponse({ type: 'text', text: 'first answer' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Hello' }] });
    await ctx.untilTurnEnd();

    ctx.mockNextResponse({ type: 'text', text: 'partial retry' });
    const subscription = cancelOnFirstDelta();
    const retry = submitPromptTurn(loop, {
      message: { role: 'user', content: [] },
      meta: { origin: { kind: 'retry' } },
    }).turn;
    await expect(retry.result).resolves.toMatchObject({ type: 'cancelled' });
    subscription.dispose();
    expect(interruptionReminders()).toHaveLength(1);

    await ctx.undoHistory(1);

    expect(ctx.contextData().history).toEqual([]);
  });

  it('drops unsigned thinking but keeps signed thinking on user cancel', async () => {
    ctx.mockNextResponse({ type: 'think', think: 'pondering' }, { type: 'text', text: 'answer' });
    const subscription = onDelta(ctx, 'thinking.delta', () => {
      loop.cancel();
    });
    const turn = submitTurn(loop, 'Hello').turn;
    await expect(turn.result).resolves.toMatchObject({ type: 'cancelled' });
    subscription.dispose();

    const thinkParts = ctx
      .contextData()
      .history.flatMap((message) => message.content)
      .filter((part) => part.type === 'think');
    expect(thinkParts).toEqual([]);
    expect(interruptionReminders()).toHaveLength(1);

    ctx.mockNextResponse(
      { type: 'think', think: 'seg', encrypted: 'sig' },
      { type: 'text', text: 'partial answer' },
    );
    const second = onDelta(ctx, 'assistant.delta', () => {
      loop.cancel();
    });
    const secondTurn = submitTurn(loop, 'Again').turn;
    await expect(secondTurn.result).resolves.toMatchObject({ type: 'cancelled' });
    second.dispose();

    expect(ctx.contextData().history).toContainEqual({
      role: 'assistant',
      content: [
        { type: 'think', think: 'seg', encrypted: 'sig', detailsIndex: 0, reasoningKey: 'reasoning_details' },
        { type: 'text', text: 'partial answer' },
      ],
      toolCalls: [],
      partial: true,
      contentTimings: [
        { startedAt: expect.any(Number), durationMs: expect.any(Number) },
        { startedAt: expect.any(Number), durationMs: expect.any(Number) },
      ],
    });
  });

  it('records no partial content when the stream only produced whitespace', async () => {
    ctx.mockNextResponse({ type: 'text', text: '  ' }, { type: 'text', text: 'answer' });
    const subscription = cancelOnFirstDelta();
    const turn = submitTurn(loop, 'Hello').turn;
    await expect(turn.result).resolves.toMatchObject({ type: 'cancelled' });
    subscription.dispose();

    expect(contentPartRecordsIn(ctx)).toBe(0);
    expect(ctx.contextData().history.slice(0, 1)).toEqual([
      expect.objectContaining({ role: 'user' }),
    ]);
    expect(interruptionReminders()).toHaveLength(1);
  });

  it('does not stack a second reminder around a vacuous retry turn', async () => {
    ctx.mockNextResponse({ type: 'text', text: 'partial answer' });
    const first = cancelOnFirstDelta();
    const firstTurn = submitTurn(loop, 'Hello').turn;
    await expect(firstTurn.result).resolves.toMatchObject({ type: 'cancelled' });
    first.dispose();
    expect(interruptionReminders()).toHaveLength(1);

    ctx.mockNextResponse({ type: 'text', text: 'retried answer' });
    const onStepStarted = onProjected(ctx, 'turn.step.started', () => {
      loop.cancel();
    });
    const retryTurn = submitPromptTurn(loop, {
      message: { role: 'user', content: [] },
      meta: { origin: { kind: 'retry' } },
    }).turn;
    await expect(retryTurn.result).resolves.toMatchObject({ type: 'cancelled' });
    onStepStarted.dispose();
    expect(interruptionReminders()).toHaveLength(1);

    ctx.mockNextResponse({ type: 'text', text: 'third answer' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'Next' }] });
    await ctx.untilTurnEnd();
    expect(interruptionReminders()).toHaveLength(1);
  });

  it('renders a new interruption reminder after an intervening completed turn', async () => {
    ctx.mockNextResponse({ type: 'text', text: 'first partial answer' });
    const first = cancelOnFirstDelta();
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'first prompt' }] });
    await ctx.untilTurnEnd();
    first.dispose();

    ctx.mockNextResponse({ type: 'text', text: 'completed answer' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'completed prompt' }] });
    await ctx.untilTurnEnd();
    expect(interruptionReminders()).toHaveLength(1);

    ctx.mockNextResponse({ type: 'text', text: 'second partial answer' });
    const second = cancelOnFirstDelta();
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'second prompt' }] });
    await ctx.untilTurnEnd();
    second.dispose();

    ctx.mockNextResponse({ type: 'text', text: 'final answer' });
    await ctx.rpc.prompt({ input: [{ type: 'text', text: 'final prompt' }] });
    await ctx.untilTurnEnd();
    expect(interruptionReminders()).toHaveLength(2);
  });

  it('does not duplicate recorded content when cancelled during tool execution', async () => {
    const local = await openTestAgent(permissionModeServices('yolo'));
    const releaseSlowTool = deferred();
    try {
      const slowToolStarted = registerAbortableWorkTool(local, releaseSlowTool.promise, true);
      const localLoop = local.get(IAgentLoopService);
      local.mockNextResponse(
        { type: 'text', text: 'working' },
        { type: 'function', id: 'call-work-1', name: 'Work', arguments: '{}' },
      );
      local.mockNextResponse(
        { type: 'text', text: 'still working' },
        { type: 'function', id: 'call-work-2', name: 'Work', arguments: '{}' },
      );
      const turn = submitTurn(localLoop, 'do work').turn;
      await slowToolStarted.promise;
      localLoop.cancel({ turnId: turn.id });
      localLoop.cancel({ turnId: turn.id });
      await expect(turn.result).resolves.toMatchObject({ type: 'cancelled' });

      expect(contentPartRecordsIn(local)).toBe(2);
      expect(remindersIn(local)).toHaveLength(1);

      const loopEvents = local.allEvents
        .filter((entry) => entry.type === '[wire]' && entry.event === 'context.append_loop_event')
        .map((entry) => (entry.args as { event: LoopRecordedEvent }).event);
      const toolCalls = loopEvents.filter((event) => event.type === 'tool.call');
      const toolResults = loopEvents.filter((event) => event.type === 'tool.result');
      for (const call of toolCalls) {
        expect(
          toolResults.some(
            (result) => result.toolCallId === call.toolCallId && result.parentUuid === call.uuid,
          ),
        ).toBe(true);
      }
      expect(toolResults.find((event) => event.toolCallId === 'call-work-1')?.result.durationMs).toEqual(
        expect.any(Number),
      );
      expect(toolResults.filter((event) => event.toolCallId === 'call-work-2')).toEqual([
        expect.objectContaining({
          result: {
            output:
              'The user manually interrupted "Work" (and anything else running at the same time). This was a deliberate user action, not a system error, timeout, or capacity limit. Do not retry automatically or guess at the cause — wait for the user\'s next instruction.',
            isError: true,
          },
        }),
      ]);

      local.snapshots.drain();
      local.mockNextResponse({ type: 'text', text: 'follow-up answer' });
      await local.rpc.prompt({ input: [{ type: 'text', text: 'again' }] });
      await local.untilTurnEnd();

      const history = local.contextData().history;
      expect(remindersIn(local)).toHaveLength(1);
      const reminderIndex = history.indexOf(remindersIn(local)[0]!);
      expect(history.slice(0, reminderIndex).some((message) => message.role === 'tool')).toBe(true);
      expect(history[reminderIndex + 1]).toMatchObject({
        role: 'user',
        content: [{ type: 'text', text: 'again' }],
      });

      await local.expectResumeMatches();
    } finally {
      releaseSlowTool.resolve();
      await local.dispose();
    }
  });
});

describe('Goal request persistence', () => {
  it('makes request persistence optional for profiles and routes active Goal requests through Responses Beta', async () => {
    const ctx = createTestAgent();
    await ctx.restorePersisted();
    try {
      const profile = ctx.get(IAgentProfileService);
      const loop = ctx.get(IAgentLoopService) as AgentLoopService;
      const providerCatalog = new ProviderCatalogService();
      const responseModel = {
        id: 'gpt-6.3-astra',
        aliases: [],
        protocol: 'openai_responses',
        spec: {
          provider: 'openai-responses',
          name: 'gpt-6.3-astra',
          capability: { thinking: true, tool_use: true },
          thinking: { supportEfforts: ['max', 'xhigh'] },
          maxContextSize: 1000000,
        },
        endpoint: { baseUrl: 'https://api.example.test/v1', headers: {} },
        providerName: 'OpenAI',
        providerType: 'openai_responses',
      } as const;
      const routedOptions = (params: ReturnType<AgentLoopService['requestConfigSnapshot']>['params']) =>
        contentsOf(providerCatalog.createRequester(responseModel, params)).protocol?.options;
      const isPersistent = () =>
        loop.requestConfigSnapshot().params.model?.thinking?.persistent;

      expect(isPersistent()).toBeUndefined();
      const profileParams = loop.requestConfigSnapshot().params;
      expect(profileParams.model?.thinking?.effort).toBe('off');
      expect(routedOptions(profileParams)).not.toHaveProperty('beta');

      profile.setPersistent(true);
      expect(isPersistent()).toBe(true);
      expect(routedOptions(loop.requestConfigSnapshot().params)).toMatchObject({ beta: { enabled: true } });
      profile.setPersistent(false);
      expect(isPersistent()).toBeUndefined();
      expect(routedOptions(loop.requestConfigSnapshot().params)).not.toHaveProperty('beta');

      const goals = ctx.get(IAgentGoalService);
      await goals.createGoal({ objective: 'finish the task' });
      const goalParams = loop.requestConfigSnapshot().params;
      expect(goalParams.model?.thinking).toMatchObject({ effort: 'off', persistent: true });
      expect(profile.data().persistent).toBe(false);
      expect(profile.data().thinkingLevel).toBe('off');
      expect(routedOptions(goalParams)).toMatchObject({ beta: { enabled: true } });

      await goals.pauseGoal();
      const pausedParams = loop.requestConfigSnapshot().params;
      expect(pausedParams.model?.thinking?.persistent).toBeUndefined();
      expect(pausedParams.model?.thinking?.effort).toBe('off');
      expect(profile.data().persistent).toBe(false);
      expect(routedOptions(pausedParams)).not.toHaveProperty('beta');

      await goals.resumeGoal();
      const resumedParams = loop.requestConfigSnapshot().params;
      expect(resumedParams.model?.thinking).toMatchObject({ effort: 'off', persistent: true });
      expect(routedOptions(resumedParams)).toMatchObject({ beta: { enabled: true } });

      await goals.markComplete({ reason: 'done' });
      const completedParams = loop.requestConfigSnapshot().params;
      expect(completedParams.model?.thinking?.persistent).toBeUndefined();
      expect(completedParams.model?.thinking?.effort).toBe('off');
      expect(profile.data().persistent).toBe(false);
      expect(routedOptions(completedParams)).not.toHaveProperty('beta');
    } finally {
      await ctx.dispose();
    }
  });

  it('resolves Goal persistence after the restore barrier', async () => {
    const original = createTestAgent();
    let resumed: TestAgentContext | undefined;
    try {
      await original.restorePersisted();
      await original.get(IAgentGoalService).createGoal({ objective: 'resume the task' });
      const records = await original.persistedWireRecords();
      resumed = createTestAgent(
        wireRecordPersistenceServices(new InMemoryWireRecordPersistence(records)),
      );
      await resumed.restorePersisted();

      const goals = resumed.get(IAgentGoalService);
      const loop = resumed.get(IAgentLoopService) as AgentLoopService;
      expect(goals.getGoal().goal?.status).toBe('paused');
      expect(loop.requestConfigSnapshot().params.model?.thinking?.persistent).toBeUndefined();

      await goals.resumeGoal();
      expect(loop.requestConfigSnapshot().params.model?.thinking?.persistent).toBe(true);
    } finally {
      await resumed?.dispose();
      await original.dispose();
    }
  });

});

describe('aborted step tool execution', () => {
  it('accounts model usage when the step is aborted during tool execution', async () => {
    const ctx = createTestAgent(
      { generate: createAbortedStepGenerate() },
      permissionModeServices('yolo'),
    );
    await ctx.restorePersisted();
    try {
      const slowToolStarted = registerAbortableWorkTool(ctx);
      const goals = ctx.get(IAgentGoalService);
      await goals.createGoal({ objective: 'finish the task' });
      await goals.setBudgetLimits({ budgetLimits: { tokenBudget: 167 } });
      ctx.get(IEventBus).publish(
        new CoreLoopEvent({
          agentId: 'main',
          event: {
            type: 'turn.started',
            turnId: 1,
            trigger: 'normal',
            promptOnly: true,
            message: { role: 'user', content: [], attributes: { origin: { kind: 'user' } } }, promptIds: [],
          },
        }),
      );

      const loopService = ctx.get(IAgentLoopService);
      const { turn } = submitTurn(loopService, 'work');
      await slowToolStarted.promise;
      turn.cancel(new Error('cancelled by test'));

      await expect(turn.result).resolves.toMatchObject({ type: 'cancelled', steps: 2 });
      expect(ctx.usage.status()).toMatchObject({
        total: {
          inputOther: 107,
          output: 61,
          inputCacheRead: 0,
          inputCacheCreation: 0,
        },
        currentTurn: {
          inputOther: 107,
          output: 61,
          inputCacheRead: 0,
          inputCacheCreation: 0,
        },
      });
      expect(goals.getGoal().goal).toMatchObject({
        status: 'blocked',
        tokensUsed: 168,
        budget: { tokenBudgetReached: true },
      });
    } finally {
      await ctx.dispose();
    }
  });

  it('includes the programmatic abort reason when a tool execution is interrupted', async () => {
    const ctx = await openTestAgent(
      { generate: createAbortedStepGenerate() },
      permissionModeServices('yolo'),
    );
    let interrupted: TurnStepInterruptedPayload | undefined;
    const subscription = onProjected(ctx, 'turn.step.interrupted', (event) => {
      interrupted = event;
    });

    try {
      const slowToolStarted = registerAbortableWorkTool(ctx);
      const loopService = ctx.get(IAgentLoopService);
      const { turn } = submitTurn(loopService, 'work');
      await slowToolStarted.promise;
      turn.cancel(new Error('Tool execution timed out'));

      await expect(turn.result).resolves.toMatchObject({ type: 'cancelled', steps: 2 });
      expect(interrupted).toMatchObject({
        reason: 'aborted',
        message: 'Tool execution timed out',
      });
    } finally {
      subscription.dispose();
      await ctx.dispose();
    }
  });

});

function submitTurn(loop: IAgentLoopService, text: string): { readonly turn: Turn } {
  return submitPromptTurn(loop, {
    message: { role: 'user', content: [{ type: 'text', text }] },
    meta: { origin: { kind: 'user' } },
  });
}

function parkedLifecycleStub(): IAgentLifecycleService {
  return {
    _serviceBrand: undefined,
    onDidCreate: Event.None as Event<AgentContext>,
    onDidCreateScope: Event.None as Event<AgentScopeCreatedEvent>,
    onWillClose: Event.None as Event<AgentContext>,
    onDidClose: Event.None as Event<AgentContext>,
    create: () => Promise.reject(new Error('parked lifecycle stub')),
    fork: () => Promise.reject(new Error('parked lifecycle stub')),
    get: () => {},
    list: () => [],
    remove: () => Promise.resolve(),
    handleOf: () => {},
    adopt: (handle) => agentContextOf(handle),
  };
}


function createAbortedStepGenerate(): GenerateFn {
  const usages = [
    { inputOther: 100, output: 50, inputCacheRead: 0, inputCacheCreation: 0 },
    { inputOther: 7, output: 11, inputCacheRead: 0, inputCacheCreation: 0 },
  ];
  let requestIndex = 0;

  return requesterFromGenerateFn(async () => {
    const usage = usages[requestIndex];
    if (usage === undefined) throw new Error('Unexpected model request');
    requestIndex += 1;
    return {
      id: `response-${String(requestIndex)}`,
      message: {
        role: 'assistant',
        content: [],
        toolCalls: [
          {
            type: 'function',
            id: `call-work-${String(requestIndex)}`,
            name: 'Work',
            arguments: '{}',
          },
        ],
      },
      usage,
      finishReason: 'tool_calls',
      rawFinishReason: 'tool_calls',
    };
  });
}

function registerAbortableWorkTool(
  ctx: TestAgentContext,
  ignoreAbortGate?: Promise<void>,
  abandonOnStop = false,
): ReturnType<typeof deferred> {
  const slowToolStarted = deferred();
  let executions = 0;
  const tool: ExecutableTool = legacyTool({
    name: 'Work',
    description: 'Run one fast operation and one cancellable operation.',
    parameters: { type: 'object', properties: {}, additionalProperties: false },
    resolveExecution: () => ({
      approvalRule: 'Work',
      accesses: [],
      ...(abandonOnStop
        ? {
            stopping: ({ abandon }: { abandon: () => void }) => {
              abandon();
            },
          }
        : {}),
      execute: async ({ signal }) => {
        executions += 1;
        if (executions === 1) return { output: 'first step complete' };
        slowToolStarted.resolve();
        if (ignoreAbortGate !== undefined) {
          await ignoreAbortGate;
          return { output: 'second step late result' };
        }
        if (!signal.aborted) {
          await new Promise<void>((resolve) => {
            signal.addEventListener(
              'abort',
              () => {
                resolve();
              },
              { once: true },
            );
          });
        }
        return { output: 'second step cancelled' };
      },
    }),
  });
  ctx.get(IAgentProfileService).update({ activeToolNames: ['Work'] });
  ctx.get(IAgentToolRegistryService).register(tool);
  return slowToolStarted;
}

function deferred(): { readonly promise: Promise<void>; readonly resolve: () => void } {
  let resolve!: () => void;
  const promise = new Promise<void>((resolvePromise) => {
    resolve = resolvePromise;
  });
  return { promise, resolve };
}


function holdStepHook(
  loop: IAgentLoopService,
  step: number,
  entered: { resolve(): void },
  release: { readonly promise: Promise<void> },
) {
  return loop.hooks.onWillBeginStep.register('hold-second-step', async (hookCtx, next) => {
    if (hookCtx.step === step) {
      entered.resolve();
      await release.promise;
    }
    await next();
  });
}
