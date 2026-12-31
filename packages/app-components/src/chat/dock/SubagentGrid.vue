<script setup lang="ts">
import { useI18n } from 'vue-i18n';
import type { TaskItem } from '@moonshot-ai/app-core/client/types';
import { Icon, IconButton, Spinner, StatusDot, Tooltip } from '@moonshot-ai/app-ui';
import { useTaskList, type TaskListEmits, type TaskListProps } from './useTaskList';

const props = defineProps<TaskListProps>();

function num(task: TaskItem, i: number): string {
  return String((task.swarmIndex ?? i) + 1).padStart(2, '0');
}

function modelEffortLabel(task: TaskItem): string | undefined {
  const parts = [modelDisplay?.(task.model), subagentEffort?.(task.thinkingEffort)].filter(
    (part): part is string => part !== undefined,
  );
  return parts.length > 0 ? parts.join(' · ') : undefined;
}

function canOpen(task: TaskItem): boolean {
  return Boolean(task.agentId) || Boolean(task.output && task.output.length > 0);
}

const { t, locale } = useI18n();
const { panelApi, modelDisplay, subagentEffort, isCancelling, stateLabel, durationLabel } = useTaskList(props, t, locale);
const emit = defineEmits<TaskListEmits>();
</script>

<template>
  <div v-if="tasks.length === 0" class="sg-empty">
    <span class="sg-empty-icon" aria-hidden="true"><Icon name="sparkles" size="sm" /></span>
    <span>{{ t('tasks.emptyTasks') }}</span>
  </div>
  <div v-else class="sg-grid">
    <Tooltip v-for="(task, i) in tasks" :key="task.id" :text="task.name">
      <div
        class="sg-card"
        :class="[`s-${task.state}`, { openable: canOpen(task) }]"
        :aria-busy="task.state === 'run'"
      >
        <button
          v-if="canOpen(task)"
          type="button"
          class="sg-open"
          :aria-label="task.name"
          @click="panelApi?.openAgent(task.agentId ?? task.id)"
        />
        <div class="sg-top">
          <span class="sg-num">{{ num(task, i) }}</span>
          <div class="sg-heading">
            <span class="sg-name">{{ task.name }}</span>
            <span v-if="task.meta" class="sg-desc">{{ task.meta }}</span>
          </div>
        </div>
        <div class="sg-foot">
          <div v-if="modelEffortLabel(task)" class="sg-model">
            <Icon name="robot" size="sm" /><span>{{ modelEffortLabel(task) }}</span>
          </div>
          <div class="sg-status">
            <span class="sg-state">
              <StatusDot v-if="task.state === 'run'" status="running" />
              <Icon v-else-if="task.state === 'done'" class="sg-ic-done" name="circle-check" size="sm" />
              <Icon v-else-if="task.state === 'cancelled'" class="sg-cancelled" name="stop" size="sm" />
              <Icon v-else name="close" size="sm" />
              {{ stateLabel(task.state) }}
            </span>
            <span v-if="durationLabel(task)" class="sg-time"><Icon name="clock" size="sm" />{{ durationLabel(task) }}</span>
          </div>
        </div>
        <Tooltip v-if="task.state === 'run'" :text="t('tasks.stop')">
          <IconButton
            class="sg-cancel"
            size="sm"
            :label="t('tasks.stop')"
            :disabled="isCancelling(task)"
            @click.stop="emit('cancel', task.id)"
          >
            <Spinner v-if="isCancelling(task)" size="sm" />
            <Icon v-else name="stop" size="sm" />
          </IconButton>
        </Tooltip>
      </div>
    </Tooltip>
  </div>
</template>

<style scoped>
.sg-empty {
  height: 100%;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: var(--space-2);
  color: var(--color-text-faint);
  font-size: var(--text-sm);
  user-select: none;
}
.sg-empty-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 32px;
  height: 32px;
  border-radius: var(--radius-full);
  background: var(--color-selected);
  color: var(--color-text-muted);
}
.sg-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(min(100%, max(var(--p-subagent-card-min), 220px)), 1fr));
  gap: var(--space-2);
}
.sg-card {
  position: relative;
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
  padding: var(--space-3);
  border: var(--p-hairline) solid color-mix(in srgb, var(--color-line) 60%, transparent);
  border-radius: var(--radius-lg);
  background: var(--color-surface);
  transition:
    background var(--duration-base) var(--ease-out),
    border-color var(--duration-base) var(--ease-out),
    box-shadow var(--duration-base) var(--ease-out),
    transform var(--duration-base) var(--ease-out);
}
.sg-card.s-run {
  border-color: color-mix(in srgb, var(--color-accent) 32%, var(--color-line));
  background:
    linear-gradient(180deg, color-mix(in srgb, var(--color-accent) 5%, transparent), transparent 42%),
    var(--color-surface);
}
.sg-card.s-run::before {
  content: '';
  position: absolute;
  top: 0;
  right: var(--radius-lg);
  left: var(--radius-lg);
  height: 2px;
  border-radius: var(--radius-full);
  background: linear-gradient(90deg, transparent, var(--color-accent), transparent);
  background-size: 200% 100%;
  animation: sg-run-flow 1.8s linear infinite;
  pointer-events: none;
}
@keyframes sg-run-flow {
  from { background-position: 100% 0; }
  to { background-position: -100% 0; }
}
@media (prefers-reduced-motion: reduce) {
  .sg-card.s-run::before { animation: none; }
}
.sg-card.openable {
  cursor: pointer;
}
.sg-card.openable:hover {
  border-color: color-mix(in srgb, var(--color-text) 16%, var(--color-line));
  background-color: var(--color-surface-raised);
  box-shadow: 0 4px 12px color-mix(in srgb, var(--color-text) 7%, transparent);
  transform: translateY(-1px);
}
.sg-card.s-run.openable:hover {
  border-color: color-mix(in srgb, var(--color-accent) 55%, var(--color-line));
}
.sg-card:not(.openable) {
  cursor: not-allowed;
}
.sg-open {
  position: absolute;
  inset: 0;
  z-index: 1;
  padding: 0;
  border: none;
  border-radius: var(--radius-lg);
  background: transparent;
  cursor: pointer;
}
.sg-open:focus-visible {
  outline: none;
  box-shadow: var(--p-focus-ring);
}
.sg-top {
  display: flex;
  align-items: flex-start;
  gap: var(--space-2);
  min-width: 0;
}
.sg-heading {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: var(--space-1);
  min-width: 0;
}
.sg-name {
  overflow: hidden;
  color: var(--color-text);
  font-size: var(--text-base);
  font-weight: var(--weight-medium);
  line-height: var(--leading-snug, 1.35);
  text-overflow: ellipsis;
  white-space: nowrap;
}
.sg-num {
  display: inline-flex;
  flex: none;
  align-items: center;
  justify-content: center;
  width: 24px;
  height: 24px;
  border-radius: var(--radius-full);
  background: var(--color-selected);
  color: var(--color-text-muted);
  font-size: var(--text-xs);
  font-variant-numeric: tabular-nums;
  font-weight: var(--weight-medium);
}
.s-run .sg-num {
  background: var(--color-accent-soft);
  color: var(--color-accent);
}
.s-done .sg-num {
  background: var(--color-success-soft);
  color: var(--color-success);
}
.s-fail .sg-num {
  background: var(--color-danger-soft);
  color: var(--color-danger);
}
.sg-card:has(.sg-cancel) .sg-top {
  padding-right: calc(var(--icon-button-sm) + var(--space-1));
}
@media (hover: none) {
  .sg-card:has(.sg-cancel) .sg-top {
    padding-right: calc(var(--touch-target-min) + var(--space-1));
  }
}
.sg-desc {
  color: var(--color-text-muted);
  font-size: var(--text-sm);
  line-height: var(--leading-caption);
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
}
.sg-foot {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  margin-top: auto;
}
.sg-model {
  display: inline-flex;
  align-items: center;
  align-self: flex-start;
  gap: var(--space-1);
  max-width: 100%;
  padding: 2px var(--space-2);
  border-radius: var(--radius-sm);
  background: var(--color-selected);
  color: var(--color-text-muted);
  font-size: var(--text-xs);
}
.sg-model span {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.sg-status {
  display: flex;
  align-items: center;
  gap: var(--space-2);
}
.sg-state {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
  padding: 2px var(--space-2);
  border-radius: var(--radius-full);
  background: var(--color-selected);
  color: var(--color-text-muted);
  font-size: var(--text-xs);
  font-weight: var(--weight-medium);
  text-autospace: normal;
}
.s-run .sg-state {
  background: var(--color-accent-soft);
  color: var(--color-accent);
}
.s-done .sg-state {
  background: var(--color-success-soft);
  color: var(--color-success);
}
.s-fail .sg-state {
  background: var(--color-danger-soft);
  color: var(--color-danger);
}
.sg-ic-done {
  color: currentColor;
  transform: scale(0.91);
}
.sg-cancelled { color: currentColor; }
.sg-time {
  margin-left: auto;
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
  color: var(--color-text-muted);
  font-size: var(--text-xs);
  font-variant-numeric: tabular-nums;
  text-autospace: normal;
}
.sg-cancel {
  position: absolute;
  z-index: 2;
  top: var(--space-2);
  right: var(--space-2);
  color: var(--color-text-muted);
  opacity: 0;
  transition: opacity var(--duration-base) var(--ease-out);
}
.sg-card:hover .sg-cancel,
.sg-cancel:focus-visible {
  opacity: 1;
}
.sg-cancel:hover:not(:disabled) {
  color: var(--color-danger);
}
@media (hover: none) {
  .sg-cancel {
    top: 0;
    right: 0;
    width: var(--touch-target-min);
    height: var(--touch-target-min);
    opacity: 1;
  }
}
</style>
