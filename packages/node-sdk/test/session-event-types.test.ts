import { describe, expect, expectTypeOf, it } from 'bun:test';

import { TaskOutput } from '@moonshot-ai/agent-core-v2';

import type { ApprovalRequest, ApprovalResponse, Event, QuestionRequest } from '#/index';
import { translateDomainEvent } from '#/v2/event-mapper';

type EventByType<T extends Event['type']> = Extract<Event, { readonly type: T }>;

describe('Event public types', () => {
  it('narrows assistant deltas by type', () => {
    expectTypeOf<EventByType<'assistant.delta'>['delta']>().toEqualTypeOf<string>();
  });

  it('narrows hook results by type', () => {
    expectTypeOf<EventByType<'hook.result'>['hookEvent']>().toEqualTypeOf<string>();
    expectTypeOf<EventByType<'hook.result'>['content']>().toEqualTypeOf<string>();
    expectTypeOf<EventByType<'hook.result'>['blocked']>().toEqualTypeOf<boolean | undefined>();
  });

  it('narrows tool calls by type', () => {
    expectTypeOf<EventByType<'tool.call.started'>['toolCallId']>().toEqualTypeOf<string>();
    expectTypeOf<EventByType<'tool.call.started'>['name']>().toEqualTypeOf<string>();
    expectTypeOf<EventByType<'tool.call.started'>['args']>().toEqualTypeOf<unknown>();
    expectTypeOf<EventByType<'mcp.server.status'>['server']['nextRetryAt']>().toEqualTypeOf<
      number | undefined
    >();
  });

  it('exposes LLM stream timing on step completion events', () => {
    expectTypeOf<EventByType<'turn.step.completed'>['llmFirstTokenLatencyMs']>().toEqualTypeOf<
      number | undefined
    >();
    expectTypeOf<EventByType<'turn.step.completed'>['llmStreamDurationMs']>().toEqualTypeOf<
      number | undefined
    >();
    expectTypeOf<EventByType<'turn.step.completed'>['llmRequestBuildMs']>().toEqualTypeOf<
      number | undefined
    >();
    expectTypeOf<EventByType<'turn.step.completed'>['llmServerFirstTokenMs']>().toEqualTypeOf<
      number | undefined
    >();
    expectTypeOf<EventByType<'turn.step.completed'>['llmServerDecodeMs']>().toEqualTypeOf<
      number | undefined
    >();
    expectTypeOf<EventByType<'turn.step.completed'>['llmClientConsumeMs']>().toEqualTypeOf<
      number | undefined
    >();
    expectTypeOf<EventByType<'turn.step.completed'>['llmClientBlockedMs']>().toEqualTypeOf<
      number | undefined
    >();
  });

  it('narrows subagent lifecycle events by type', () => {
    expectTypeOf<EventByType<'subagent.spawned'>['subagentId']>().toEqualTypeOf<string>();
    expectTypeOf<EventByType<'subagent.spawned'>['runInBackground']>().toEqualTypeOf<boolean>();
    expectTypeOf<EventByType<'subagent.suspended'>['reason']>().toEqualTypeOf<string>();
  });

  it('narrows cron fired events by type', () => {
    expectTypeOf<EventByType<'cron.fired'>['prompt']>().toEqualTypeOf<string>();
    expectTypeOf<EventByType<'cron.fired'>['origin']['kind']>().toEqualTypeOf<'cron_job'>();
  });

  it('exposes approval and question reverse-RPC requests', () => {
    expectTypeOf<ApprovalRequest['turnId']>().toEqualTypeOf<number | undefined>();
    expectTypeOf<ApprovalRequest['toolName']>().toEqualTypeOf<string>();
    expectTypeOf<QuestionRequest['questions'][number]['question']>().toEqualTypeOf<string>();
  });

  it('exposes optional session scope on approval responses', () => {
    expectTypeOf<ApprovalResponse['scope']>().toEqualTypeOf<'session' | undefined>();
  });

  it('maps the v2 task.output event onto the v1 background.task.output name', () => {
    const event = new TaskOutput({
      agentId: 'main',
      taskId: 'bash-12345678',
      chunk: 'hello\n',
      outputSizeBytes: 6,
    });

    const translated = translateDomainEvent(event, 's1', 'main');

    expect(translated).toMatchObject({
      type: 'background.task.output',
      sessionId: 's1',
      agentId: 'main',
      taskId: 'bash-12345678',
      chunk: 'hello\n',
      outputSizeBytes: 6,
    });
  });

  it('covers every event in exhaustive switches', () => {
    function handle(event: Event): void {
      switch (event.type) {
        case 'agent.status.updated':
        case 'session.meta.updated':
        case 'event.session.created':
        case 'event.session.status_changed':
        case 'event.session.work_changed':
        case 'event.workspace.created':
        case 'event.workspace.updated':
        case 'event.workspace.deleted':
        case 'event.config.changed':
        case 'event.config.warning':
        case 'event.model_catalog.changed':
        case 'event.plugin.changed':
        case 'event.capability.changed':
        case 'goal.updated':
        case 'skill.activated':
        case 'plugin_command.activated':
        case 'environment.status.changed':
        case 'error':
        case 'warning':
        case 'turn.started':
        case 'turn.ended':
        case 'turn.step.started':
        case 'turn.step.completed':
        case 'turn.step.retrying':
        case 'turn.step.stream_reset':
        case 'turn.step.interrupted':
        case 'assistant.delta':
        case 'hook.result':
        case 'thinking.delta':
        case 'tool.call.delta':
        case 'tool.call.started':
        case 'tool.updated':
        case 'tool.progress':
        case 'shell.output':
        case 'shell.started':
        case 'shell.completed':
        case 'tool.result':
        case 'tool.list.updated':
        case 'mcp.server.status':
        case 'subagent.spawned':
        case 'subagent.started':
        case 'subagent.suspended':
        case 'subagent.completed':
        case 'subagent.failed':
        case 'subagent.cancelled':
        case 'compaction.started':
        case 'compaction.blocked':
        case 'compaction.schedule_changed':
        case 'compaction.cancelled':
        case 'compaction.completed':
        case 'task.started':
        case 'task.terminated':
        case 'background.task.started':
        case 'background.task.terminated':
        case 'background.task.output':
        case 'cron.fired':
        case 'prompt.submitted':
        case 'prompt.completed':
        case 'prompt.aborted':
        case 'prompt.steered':
        case 'prompt.queued':
        case 'todo.updated':
          return;
        default:
          assertNever(event);
      }
    }

    expectTypeOf(handle).toEqualTypeOf<(event: Event) => void>();
  });
});

function assertNever(value: never): never {
  throw new Error(String(value));
}
