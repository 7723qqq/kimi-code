import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { effectScope, nextTick } from 'vue';

import type { SessionTask } from '@moonshot-ai/app-core/api';
import type { ConversationTurn } from '@moonshot-ai/app-core/conversation';
import { resetKimiClientDeps, setKimiClientDeps } from '../src/client/deps';
import { setConversationHooks, useConversations } from '../src/composables/useConversations';
import { useSideChat } from '../src/composables/useSideChat';
import { useActivityTaskFeeds, useTaskViews } from '../src/composables/useTaskViews';
import { agentStatesStore } from '../src/stores/agentStates';
import { sessionsStore } from '../src/stores/sessions';
import { tasksStore } from '../src/stores/tasks';
import { createFakeKimiWebApi } from '../src/testing/fakeKimiWebApi';

const AT = '2026-01-01T00:00:00.000Z';
const SID = 's1';

function turnWithBash(taskId: string, command: string): ConversationTurn {
  return {
    turn_id: 't0',
    ordinal: 0,
    turn_number: 1,
    kind: 'agent',
    status: 'ended',
    outcome: 'completed',
    started_at: AT,
    steps: [],
    items: [
      {
        type: 'tool_call',
        item_id: 'call-1',
        status: 'ended',
        created_at: AT,
        name: 'Bash',
        input: { command },
        task_id: taskId,
        started_at: AT,
      },
    ],
  };
}

const tasks: SessionTask[] = [
  {
    taskId: 'build',
    kind: 'shell',
    state: 'completed',
    detached: true,
    description: 'build',
    startedAt: AT,
    endedAt: '2026-01-01T00:00:05.000Z',
  },
  {
    taskId: 'btw',
    kind: 'subagent',
    state: 'running',
    detached: true,
    description: 'side question',
    agentId: 'agent-btw',
    startedAt: AT,
  },
];

beforeEach(() => {
  setKimiClientDeps({ api: () => createFakeKimiWebApi({}), t: (key) => key });
  setConversationHooks({ connection: () => null });
});

afterEach(() => {
  useSideChat().clearSideChatForSession(SID);
  useConversations().mainConversations.forget(SID);
  useConversations().auxiliaryConversations.forget(SID);
  useConversations().auxiliaryConversations.forget('s2');
  agentStatesStore().resetAgentStates();
  tasksStore().resetTasks();
  sessionsStore().setActiveSessionId(undefined);
  setConversationHooks(null);
  resetKimiClientDeps();
});

describe('useTaskViews', () => {
  it('projects only the owning child agent’s todos and updates when they change or clear', () => {
    sessionsStore().setActiveSessionId(SID);
    const task: SessionTask = {
      taskId: 'run', kind: 'subagent', state: 'running', agentId: 'child', detached: true,
    };
    const store = tasksStore();
    store.upsertTask(SID, 'main', { ...task, taskId: 'old', state: 'completed' });
    store.upsertTask(SID, 'main', task);
    store.upsertTask(SID, 'main', { ...task, taskId: 'cmd', kind: 'shell', agentId: 'main' });
    store.upsertTask(SID, 'main', { ...task, taskId: 'unresolved', agentId: undefined });
    const agents = agentStatesStore();
    agents.setTodos(SID, 'main', [{ title: 'Main plan', status: 'done' }]);
    agents.setTodos('s2', 'child', [{ title: 'Other session', status: 'done' }]);
    const { tasks: rows } = useTaskViews();
    expect(rows.value.every((item) => item.progress === undefined)).toBe(true);
    agents.setTodos(SID, 'child', [
      { title: 'Read', status: 'done' },
      { title: 'Implement', status: 'in_progress' },
      { title: 'Test', status: 'pending' },
    ]);
    expect(rows.value.map((item) => item.progress)).toEqual([
      undefined, { done: 1, total: 3, current: 'Implement' }, undefined, undefined,
    ]);
    agents.setTodos(SID, 'child', [{ title: 'Replan', status: 'pending' }]);
    expect(rows.value[1]?.progress).toMatchObject({ done: 0, total: 1 });
    store.upsertTask(SID, 'main', { ...task, phase: 'suspended', startedAt: 'invalid' });
    expect(rows.value[1]?.suspended).toBe(true);
    expect(rows.value[1]?.durationMs).toBeUndefined();
    agents.setTodos(SID, 'child', []);
    expect(rows.value[1]?.progress).toBeUndefined();
    agents.setTodos(SID, 'child', [{ title: 'Replan', status: 'done' }]);
    expect(rows.value[1]?.progress).toMatchObject({ done: 1, total: 1 });
    store.upsertTask(SID, 'main', {
      ...task, state: 'completed', startedAt: AT, endedAt: '2026-01-01T00:00:05.000Z',
      resultSummary: 'Reviewed\nNo issues',
    });
    expect(rows.value[1]).toMatchObject({
      progress: { done: 1, total: 1 }, durationMs: 5000, output: ['Reviewed', 'No issues'],
    });
    agents.forgetAgent(SID, 'child');
    expect(rows.value[1]?.progress).toBeUndefined();
  });

  it('holds active child feeds once and releases them on settlement, session switch and disposal', async () => {
    sessionsStore().setActiveSessionId(SID);
    const task: SessionTask = {
      taskId: 'run', kind: 'subagent', state: 'running', agentId: 'child', detached: true,
    };
    const store = tasksStore();
    store.upsertTask(SID, 'main', task);
    store.upsertTask(SID, 'main', { ...task, taskId: 'dup', agentId: 'child' });
    store.upsertTask(SID, 'main', { ...task, taskId: 'cmd', kind: 'shell', agentId: 'main' });
    store.upsertTask(SID, 'main', { ...task, taskId: 'end', agentId: 'old', state: 'completed' });
    store.upsertTask('s2', 'main', task);
    useTaskViews();
    const { auxiliaryConversations: pool } = useConversations();
    const scope = effectScope();
    scope.run(useActivityTaskFeeds);
    try {
      expect(pool.entriesOf(SID).map((entry) => entry.agentId)).toEqual(['child']);
      expect(pool.getEntry(SID, 'child')?.holders).toBe(1);
      store.upsertTask(SID, 'main', { ...task, taskId: 'dup', state: 'completed' });
      await nextTick();
      expect(pool.getEntry(SID, 'child')?.holders).toBe(1);
      sessionsStore().setActiveSessionId('s2');
      await nextTick();
      expect(pool.getEntry(SID, 'child')?.holders).toBe(0);
      expect(pool.getEntry('s2', 'child')?.holders).toBe(1);
      store.upsertTask('s2', 'main', { ...task, state: 'failed' });
      await nextTick();
      expect(pool.getEntry('s2', 'child')?.holders).toBe(0);
      sessionsStore().setActiveSessionId(SID);
      await nextTick();
      expect(pool.getEntry(SID, 'child')?.holders).toBe(1);
    } finally {
      scope.stop();
    }
    expect(pool.getEntry(SID, 'child')?.holders).toBe(0);
  });

  it('lists the open session tasks with commands from its transcript and hides open side chat rows', () => {
    sessionsStore().setActiveSessionId(SID);
    const { mainConversations } = useConversations();
    mainConversations.activate(SID, 'main');
    mainConversations.handleFrame(SID, 'main', {
      type: 'turns',
      turns: [turnWithBash('build', 'pnpm build')],
      has_more: false,
    });
    for (const task of tasks) tasksStore().upsertTask(SID, 'main', task);
    useSideChat().restoreSideChatTarget(SID, { agentId: 'agent-btw', seq: 1 });
    const { activeAppTasks, tasks: rows, findBashCommandForTask } = useTaskViews();

    expect(activeAppTasks.value.map((task) => task.id)).toEqual(['build']);
    expect(rows.value).toMatchObject([
      { id: 'build', kind: 'bash', state: 'done', meta: '$ pnpm build', timing: 'tasks.timingDone' },
    ]);
    expect(findBashCommandForTask(activeAppTasks.value[0]!)).toBe('pnpm build');
    expect(useTaskViews()).toBe(useTaskViews());
  });
});
