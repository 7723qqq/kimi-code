import { computed, onScopeDispose, watch } from 'vue';
import type { AppTask } from '@moonshot-ai/app-core/api';
import {
  buildSwarmGroups,
  sessionTasksToAppTasks,
  swarmMembersByToolCall,
  type SwarmGroup,
  type SwarmMember,
} from '@moonshot-ai/app-core/client';
import type { TaskItem, TaskState } from '@moonshot-ai/app-core/client/types';
import { formatDuration as formatTaskDuration } from '@moonshot-ai/app-core/lib';
import { t, clientLocale } from '../client/deps';
import { useTaskClock } from '../client/useTaskClock';
import { agentStatesStore } from '../stores/agentStates';
import { sessionRuntimeStore } from '../stores/sessionRuntime';
import { sessionsStore } from '../stores/sessions';
import { tasksStore } from '../stores/tasks';
import { useConversations } from './useConversations';
import { useMainConversation } from './useMainConversation';
import { useSideChat } from './useSideChat';

function childAgentId(task: AppTask): string | undefined {
  return task.kind === 'subagent' && task.agentId !== 'main' ? task.agentId : undefined;
}

export function useActivityTaskFeeds(): void {
  const { activeAppTasks } = useTaskViews();
  const { auxiliaryConversations } = useConversations();
  const held = new Map<string, string>();

  // Task checklist frames follow conversation subscriptions. Keep one holder per visible running agent.
  function sync(tasks: readonly AppTask[]): void {
    const wanted = new Map<string, string>();
    for (const task of tasks) {
      const id = childAgentId(task);
      if (id && task.status === 'running') wanted.set(id, task.sessionId);
    }
    for (const [id, sid] of held) {
      if (wanted.get(id) === sid) continue;
      auxiliaryConversations.deactivate(sid, id);
      held.delete(id);
    }
    for (const [id, sid] of wanted) {
      if (held.has(id)) continue;
      auxiliaryConversations.activate(sid, id);
      held.set(id, sid);
    }
  }

  watch(activeAppTasks, sync, { immediate: true });
  onScopeDispose(() => sync([]));
}

function createTaskViews() {
  const { activeMainConversation } = useMainConversation();
  const { sideChatTargetBySession, isClosedSideChatAgent } = useSideChat();

  const bashCommandIndex = computed<Map<string, string>>(() => {
    const conversation = activeMainConversation();
    const index = new Map<string, string>();
    if (conversation === null) return index;
    for (const turn of conversation.view.turns) {
      for (const item of turn.items) {
        if (item.type !== 'tool_call' || (item.name !== 'Bash' && item.name !== 'bash')) continue;
        const input = item.input as { command?: unknown } | undefined;
        if (typeof input?.command !== 'string') continue;
        if (item.task_id !== undefined) index.set(item.task_id, input.command);
      }
    }
    return index;
  });

  function findBashCommandForTask(task: AppTask): string | undefined {
    return bashCommandIndex.value.get(task.id);
  }

  const agentPromptIndex = computed<Map<string, string | string[]>>(() => {
    const conversation = activeMainConversation();
    const index = new Map<string, string | string[]>();
    if (conversation === null) return index;
    for (const turn of conversation.view.turns) {
      for (const item of turn.items) {
        if (item.type !== 'tool_call') continue;
        const input = item.input as { prompt?: unknown; items?: unknown } | undefined;
        const prompt = typeof input?.prompt === 'string' ? input.prompt : undefined;
        if (prompt && !index.has(item.item_id)) index.set(item.item_id, prompt);
        const items = input?.items;
        if (!prompt && Array.isArray(items) && !index.has(item.item_id)) {
          const texts = items.filter((entry): entry is string => typeof entry === 'string');
          if (texts.length > 0) index.set(item.item_id, texts);
        }
      }
    }
    return index;
  });

  function findSubagentPromptForTask(task: AppTask): string | undefined {
    if (!task.parentToolCallId) return undefined;
    const entry = agentPromptIndex.value.get(task.parentToolCallId);
    if (Array.isArray(entry)) {
      return task.swarmIndex !== undefined ? entry[task.swarmIndex] : undefined;
    }
    return entry;
  }

  function toUiTask(task: AppTask): TaskItem {
    let state: TaskState;
    if (task.status === 'running') {
      state = 'run';
    } else if (task.status === 'completed') {
      state = 'done';
    } else if (task.status === 'cancelled') {
      state = 'cancelled';
    } else {
      state = 'fail';
    }

    const end = state === 'run' ? Date.now() : Date.parse(task.completedAt ?? '');
    const elapsedMs = end - Date.parse(task.startedAt ?? '');
    const durationMs = Number.isFinite(elapsedMs) && elapsedMs >= 0 ? elapsedMs : undefined;
    let timing: string = task.status;
    if (durationMs !== undefined && state === 'run') {
      const elapsed = Math.round(durationMs / 1000);
      const m = Math.floor(elapsed / 60);
      const s = elapsed % 60;
      timing = t('tasks.timingRunning', { time: `${m}:${String(s).padStart(2, '0')}` });
    } else if (durationMs !== undefined) {
      timing = t('tasks.timingDone', {
        time: formatTaskDuration(durationMs, clientLocale()),
      });
    }

    const output = task.outputLines?.length ? task.outputLines : task.text?.split(/\r?\n/);

    const command =
      task.kind === 'bash' ? (task.command ?? findBashCommandForTask(task)) : undefined;
    const meta =
      task.kind === 'bash' && command
        ? `$ ${command}`
        : task.kind === 'subagent'
          ? (findSubagentPromptForTask(task) ?? task.subagentType)
          : undefined;

    return {
      id: task.id,
      agentId: task.agentId,
      name: task.description || command || task.agentId || task.id,
      kind: task.kind,
      state,
      suspended: task.subagentPhase === 'suspended',
      progress: progressByTask.value.get(task.id),
      timing,
      durationMs,
      meta,
      output,
      runInBackground: task.runInBackground,
      parentToolCallId: task.parentToolCallId,
      swarmIndex: task.swarmIndex,
      completedAt: task.completedAt,
      createdAt: task.createdAt,
      model: task.model,
      thinkingEffort: task.thinkingEffort,
    };
  }

  const activeAppTasks = computed<AppTask[]>(() => {
    const sid = sessionsStore().activeSessionId;
    if (!sid) return [];
    const hiddenBtwAgentIds = new Set(
      (sideChatTargetBySession.value[sid] ?? []).map((target) => target.agentId),
    );
    const hidesBtwRow = (agentId: string | undefined): boolean =>
      agentId !== undefined &&
      (hiddenBtwAgentIds.has(agentId) || isClosedSideChatAgent(sid, agentId));
    return sessionTasksToAppTasks(tasksStore().tasksOf(sid, 'main'), sid).filter(
      (task) => !hidesBtwRow(task.agentId ?? task.id),
    );
  });

  const progressByTask = computed(() => {
    // Resuming an agent creates another task row. Its current list belongs to the live or last run.
    const owners = new Map<string, AppTask>();
    for (const task of activeAppTasks.value) {
      const id = childAgentId(task);
      if (id && owners.get(id)?.status !== 'running') owners.set(id, task);
    }
    const progress = new Map<string, TaskItem['progress']>();
    for (const [agentId, task] of owners) {
      const todos = agentStatesStore().todosOf(task.sessionId, agentId);
      if (todos.length === 0) continue;
      progress.set(task.id, {
        done: todos.filter((todo) => todo.status === 'done').length,
        total: todos.length,
        current: todos.find((todo) => todo.status === 'in_progress')?.title,
      });
    }
    return progress;
  });

  const taskClock = useTaskClock(activeAppTasks);

  const tasks = computed<TaskItem[]>(() => {
    void taskClock.tick.value;
    const items = activeAppTasks.value.map(toUiTask);
    const sid = sessionsStore().activeSessionId;
    if (sid) {
      const runtime = sessionRuntimeStore().runtimeFor(sid);
      let serials = runtime.subagentCardSerials;
      if (!serials) {
        serials = new Map();
        runtime.subagentCardSerials = serials;
      }
      const cards = items.filter((item) => item.kind === 'subagent' && item.runInBackground);
      const unnumbered = cards
        .filter((item) => !serials.has(item.agentId ?? item.id))
        .toSorted((a, b) => (a.createdAt ?? '').localeCompare(b.createdAt ?? ''));
      let next = serials.size === 0 ? 0 : Math.max(...serials.values()) + 1;
      for (const item of unnumbered) serials.set(item.agentId ?? item.id, next++);
      for (const item of cards) item.swarmIndex = serials.get(item.agentId ?? item.id);
    }
    return items;
  });

  const swarms = computed<SwarmGroup[]>(() => buildSwarmGroups(activeAppTasks.value));
  const swarmMembersByToolCallId = computed<Map<string, SwarmMember[]>>(() =>
    swarmMembersByToolCall(activeAppTasks.value),
  );

  return {
    activeAppTasks,
    tasks,
    swarms,
    swarmMembersByToolCallId,
    findBashCommandForTask,
    findSubagentPromptForTask,
    taskClock,
  };
}

let sharedTaskViews: ReturnType<typeof createTaskViews> | undefined;

export function useTaskViews() {
  sharedTaskViews ??= createTaskViews();
  return sharedTaskViews;
}
