<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import { useI18n } from 'vue-i18n';
import { tasksStore } from '@moonshot-ai/app-client/stores';
import { useKimiWebClient } from '@moonshot-ai/app-client/client';
import type { ConversationItem, ConversationTurn } from '@moonshot-ai/app-core/conversation';
import type { SessionTask } from '@moonshot-ai/app-core/api';
import { Button, Dialog, EmptyState, Spinner } from '@moonshot-ai/app-ui';

const MAIN_AGENT_ID = 'main';

const props = defineProps<{
  open: boolean;
  sessionId: string | null;
}>();

const emit = defineEmits<{
  close: [];
}>();

const { t } = useI18n();
const store = tasksStore();
const client = useKimiWebClient();

const tasks = computed(() => (props.sessionId ? store.tasksOf(props.sessionId, MAIN_AGENT_ID) : []));
const selectedTaskId = ref<string | null>(null);
const selectedTask = computed<SessionTask | undefined>(() =>
  tasks.value.find((task) => task.taskId === selectedTaskId.value),
);

const output = computed(() => {
  const sid = props.sessionId;
  const taskId = selectedTaskId.value;
  return sid && taskId ? client.taskOutputOf?.(sid, MAIN_AGENT_ID, taskId) : null;
});

const activityTurns = computed<readonly ConversationTurn[]>(() => {
  const sid = props.sessionId;
  const agentId = selectedTask.value?.agentId;
  if (!sid || !agentId) return [];
  const entry = client.auxiliaryConversations.getEntry(sid, agentId);
  if (entry === undefined) return [];
  void entry.version.value;
  return entry.view.turns;
});

const activityItems = computed<readonly ConversationItem[]>(() =>
  activityTurns.value.flatMap((turn) => turn.items).filter(isActivityItem),
);

let watched: { sessionId: string; taskId: string; agentId?: string } | null = null;

function releaseWatched(): void {
  if (watched === null) return;
  client.unwatchTaskOutput?.(watched.sessionId, MAIN_AGENT_ID, watched.taskId);
  if (watched.agentId !== undefined) {
    client.auxiliaryConversations.deactivate(watched.sessionId, watched.agentId);
  }
  watched = null;
}

function watchSelected(): void {
  releaseWatched();
  const sid = props.sessionId;
  const task = selectedTask.value;
  if (!props.open || !sid || task === undefined) return;
  client.watchTaskOutput?.(sid, MAIN_AGENT_ID, task.taskId);
  const agentId = task.agentId;
  if (agentId !== undefined) client.auxiliaryConversations.activate(sid, agentId);
  watched = { sessionId: sid, taskId: task.taskId, agentId };
}

// Same initial pick as the TUI browser: a running task, else the first one.
function pickInitial(): void {
  const candidates = tasks.value;
  selectedTaskId.value =
    candidates.find((task) => task.state === 'running')?.taskId ?? candidates[0]?.taskId ?? null;
}

watch(
  () => [props.open, props.sessionId] as const,
  ([open]) => {
    if (!open) {
      releaseWatched();
      selectedTaskId.value = null;
      return;
    }
    pickInitial();
  },
  { immediate: true },
);

watch(
  () => [selectedTaskId.value, props.open, props.sessionId] as const,
  () => {
    watchSelected();
  },
  { immediate: true },
);

watch(tasks, (next) => {
  if (selectedTaskId.value !== null && next.some((task) => task.taskId === selectedTaskId.value)) return;
  if (!props.open) return;
  pickInitial();
});

onBeforeUnmount(() => {
  releaseWatched();
});

function select(taskId: string): void {
  selectedTaskId.value = taskId;
}

function isActivityItem(item: ConversationItem): boolean {
  return item.type === 'assistant_message' || item.type === 'reasoning' || item.type === 'tool_call';
}

function activityLabel(item: ConversationItem): string {
  if (item.type === 'tool_call') {
    const failed = item.error !== undefined && item.error.length > 0;
    return `${failed ? '✗' : item.ended_at === undefined ? '•' : '✓'} ${item.name}`;
  }
  if (item.type === 'reasoning') return item.text;
  return item.type === 'assistant_message' ? item.text : '';
}
</script>

<template>
  <Dialog :open="open" :title="t('settings.toolsDialogs.tasksTitle')" @close="emit('close')">
    <div class="tasks-dialog">
      <EmptyState v-if="tasks.length === 0" :title="t('settings.toolsDialogs.tasksEmpty')" />
      <div v-else class="tasks-dialog__body">
        <div class="tasks-dialog__list">
          <div
            v-for="task in tasks"
            :key="task.taskId"
            class="tasks-dialog__row"
            :class="[{ 'is-selected': task.taskId === selectedTaskId }, `is-${task.state}`]"
            :data-task-id="task.taskId"
            role="button"
            tabindex="0"
            @click="select(task.taskId)"
            @keydown.enter.prevent="select(task.taskId)"
          >
            <div class="tasks-dialog__info">
              <div class="tasks-dialog__head">
                <span class="tasks-dialog__badge tasks-dialog__badge--kind">{{ task.kind }}</span>
                <span class="tasks-dialog__badge tasks-dialog__badge--state">{{ task.state }}</span>
                <span class="tasks-dialog__desc">{{ task.description || task.command || task.taskId }}</span>
              </div>
              <span v-if="task.resultSummary || task.stateReason" class="tasks-dialog__meta">
                {{ task.resultSummary || task.stateReason }}
              </span>
            </div>
            <div v-if="task.state === 'running' && task.parentToolCallId" class="tasks-dialog__actions">
              <Button
                v-if="!task.detached"
                size="sm"
                variant="secondary"
                @click.stop="store.detachTask(task.parentToolCallId)"
              >
                {{ t('settings.toolsDialogs.taskBackground') }}
              </Button>
              <Button
                size="sm"
                variant="secondary"
                @click.stop="store.cancelTask(task.parentToolCallId)"
              >
                {{ t('settings.toolsDialogs.taskStop') }}
              </Button>
            </div>
          </div>
        </div>
        <div v-if="selectedTask" class="tasks-dialog__detail">
          <section class="tasks-dialog__section">
            <h4 class="tasks-dialog__section-title">{{ t('settings.toolsDialogs.tasksOutputTitle') }}</h4>
            <div v-if="output?.status === 'loading'" class="tasks-dialog__status">
              <Spinner />
              <span>{{ t('settings.toolsDialogs.tasksOutputLoading') }}</span>
            </div>
            <p v-else-if="output?.status === 'failed'" class="tasks-dialog__status">
              {{ t('settings.toolsDialogs.tasksOutputFailed') }}
            </p>
            <p v-else-if="!output || output.text.length === 0" class="tasks-dialog__status">
              {{ t('settings.toolsDialogs.tasksOutputEmpty') }}
            </p>
            <pre v-else class="tasks-dialog__output" data-testid="task-output">{{ output.text }}</pre>
          </section>
          <section v-if="selectedTask.agentId" class="tasks-dialog__section">
            <h4 class="tasks-dialog__section-title">{{ t('settings.toolsDialogs.tasksActivityTitle') }}</h4>
            <p v-if="activityItems.length === 0" class="tasks-dialog__status">
              {{ t('settings.toolsDialogs.tasksActivityEmpty') }}
            </p>
            <ul v-else class="tasks-dialog__activity" data-testid="task-activity">
              <li
                v-for="item in activityItems"
                :key="item.item_id"
                class="tasks-dialog__activity-row"
                :class="`is-${item.type}`"
              >
                {{ activityLabel(item) }}
              </li>
            </ul>
          </section>
        </div>
        <p v-else class="tasks-dialog__status">{{ t('settings.toolsDialogs.tasksSelectHint') }}</p>
      </div>
    </div>
    <template #foot>
      <Button variant="secondary" @click="emit('close')">{{ t('settings.toolsDialogs.close') }}</Button>
    </template>
  </Dialog>
</template>

<style scoped>
.tasks-dialog {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
  min-width: min(620px, 80vw);
}
.tasks-dialog__body {
  display: flex;
  gap: var(--space-3);
  align-items: flex-start;
  flex-wrap: wrap;
}
.tasks-dialog__list {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  max-height: 380px;
  overflow-y: auto;
  flex: 1 1 0;
  min-width: 0;
  padding: var(--space-1);
}
.tasks-dialog__row {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: var(--space-3);
  padding: var(--space-2) var(--space-3);
  border: var(--p-hairline) solid color-mix(in srgb, var(--color-line) 55%, transparent);
  border-radius: var(--radius-lg);
  background: var(--color-surface);
  flex-wrap: wrap;
  cursor: pointer;
  transition:
    background var(--duration-base) var(--ease-out),
    border-color var(--duration-base) var(--ease-out);
}
.tasks-dialog__row:hover {
  border-color: color-mix(in srgb, var(--color-text) 16%, var(--color-line));
  background: var(--color-surface-raised);
}
.tasks-dialog__row.is-selected {
  border-color: color-mix(in srgb, var(--color-accent) 45%, var(--color-line));
  background: color-mix(in srgb, var(--color-accent) 5%, var(--color-surface));
}
.tasks-dialog__row.is-running.is-selected {
  border-color: var(--color-accent);
}
.tasks-dialog__info {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
  min-width: 0;
  flex: 1 1 auto;
}
.tasks-dialog__head {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  flex-wrap: wrap;
}
.tasks-dialog__badge {
  display: inline-flex;
  align-items: center;
  padding: 1px var(--space-2);
  border-radius: var(--radius-full);
  background: var(--color-selected);
  color: var(--color-text-muted);
  font-size: var(--text-xs);
  font-weight: var(--weight-medium);
  text-autospace: normal;
}
.tasks-dialog__badge--kind {
  background: var(--color-surface);
  color: var(--color-text-muted);
}
.tasks-dialog__row.is-running .tasks-dialog__badge--state {
  background: var(--color-accent-soft);
  color: var(--color-accent);
}
.tasks-dialog__row.is-completed .tasks-dialog__badge--state {
  background: var(--color-success-soft);
  color: var(--color-success);
}
.tasks-dialog__row.is-failed .tasks-dialog__badge--state {
  background: var(--color-danger-soft);
  color: var(--color-danger);
}
.tasks-dialog__desc {
  font-size: var(--text-sm);
  font-weight: var(--weight-medium);
  overflow-wrap: anywhere;
}
.tasks-dialog__meta {
  font-size: var(--text-xs);
  color: var(--color-text-muted);
  overflow-wrap: anywhere;
}
.tasks-dialog__actions {
  display: flex;
  gap: var(--space-2);
}
.tasks-dialog__detail {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
  flex: 1 1 0;
  min-width: 0;
  max-height: 380px;
  overflow-y: auto;
  padding: var(--space-1);
}
.tasks-dialog__section {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  min-width: 0;
  padding: var(--space-3);
  border: var(--p-hairline) solid color-mix(in srgb, var(--color-line) 55%, transparent);
  border-radius: var(--radius-lg);
  background: var(--color-surface);
}
.tasks-dialog__section-title {
  margin: 0;
  font-size: var(--text-xs);
  font-weight: var(--weight-medium);
  color: var(--color-text-muted);
  letter-spacing: 0.01em;
}
.tasks-dialog__status {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  margin: 0;
  font-size: var(--text-xs);
  color: var(--color-text-muted);
}
.tasks-dialog__output {
  margin: 0;
  padding: var(--space-3);
  border: var(--p-hairline) solid color-mix(in srgb, var(--color-line) 45%, transparent);
  border-radius: var(--radius-md);
  background: var(--color-well, transparent);
  font-family: var(--font-mono, monospace);
  font-size: var(--text-xs);
  line-height: var(--leading-normal);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  max-height: 220px;
  overflow-y: auto;
}
.tasks-dialog__activity {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
  margin: 0;
  padding: 0;
  list-style: none;
}
.tasks-dialog__activity-row {
  position: relative;
  padding-left: var(--space-3);
  font-size: var(--text-xs);
  color: var(--color-text);
  overflow-wrap: anywhere;
  white-space: pre-wrap;
}
.tasks-dialog__activity-row::before {
  content: '';
  position: absolute;
  left: 0;
  top: 0.55em;
  width: 5px;
  height: 5px;
  border-radius: var(--radius-full);
  background: var(--color-line);
}
.tasks-dialog__activity-row.is-reasoning {
  color: var(--color-text-muted);
}
.tasks-dialog__activity-row.is-tool_call {
  font-family: var(--font-mono, monospace);
}
.tasks-dialog__activity-row.is-tool_call::before {
  background: var(--color-accent);
}
</style>
