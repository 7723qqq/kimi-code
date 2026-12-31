<script setup lang="ts">
import { computed, inject, ref, shallowRef, watch } from 'vue';
import { activityTimeline, type ActivityRecord } from './activityTimeline';
import { useI18n } from 'vue-i18n';
import { Button } from '@moonshot-ai/app-ui';
import { Markdown } from '@moonshot-ai/app-markdown';
import { useContextInspector } from '@moonshot-ai/app-core';
import { formatDuration, formatTokens } from '@moonshot-ai/app-core/lib';
import ContextInspectorDialog from '../../inspector/ContextInspectorDialog.vue';
import type { AppApprovalRequest, SessionPlan } from '@moonshot-ai/app-core/api';
import { taskProgress, taskStatusLabel, type TaskItem } from '@moonshot-ai/app-core/client';
import { useKimiWebClient } from '@moonshot-ai/app-client/client';
import { approvalsStore, sessionInfoStore } from '@moonshot-ai/app-client/stores';
import { panelApiKey } from '@moonshot-ai/app-client/panel';
import { ContextComposition, resolveCompactPhase } from '@moonshot-ai/app-components/support';
import {
  useActivityTaskFeeds,
  useConfirmDialog,
  useMainConversation,
  useSessionActivity,
} from '@moonshot-ai/app-client/composables';
import { ModelDisplayKey, SubagentEffortKey } from '@moonshot-ai/app-client/contracts';
import { ActivityFeed, ActivityJobCard, TodoCard } from '@moonshot-ai/app-components';
import ActivityGoalDialog from './ActivityGoalDialog.vue';

const props = defineProps<{
  onOpenAgent?: (id: string) => void;
  onOpenFile?: (path: string) => void;
}>();

const { t, locale } = useI18n();
const client = useKimiWebClient();
const { confirm } = useConfirmDialog();
const { activeMainConversation } = useMainConversation();
const { activity } = useSessionActivity();
const { contextInspectorEnabled } = useContextInspector();
const panel = inject(panelApiKey, null);
const inspector = shallowRef<{ role?: string; view?: 'calls' | 'usage' }>();
const sessionId = computed(() => client.activeSessionId.value);
const info = sessionInfoStore();
const contextState = computed(() => sessionId.value ? info.contextState(sessionId.value) : undefined);
const snapshot = computed(() => contextState.value?.value ?? null);
const compactPhase = computed(() => resolveCompactPhase(client.compaction?.value, client.pendingCompaction?.value));
const sessionCalls = computed(() => {
  const conversation = activeMainConversation();
  if (!conversation) return 0;
  void conversation.version.value;
  let count = 0;
  for (const turn of conversation.view.turns) {
    for (const item of turn.items) if (item.type === 'tool_call') count++;
  }
  return count;
});
const contextUsage = computed(() => {
  const ctxUsed = snapshot.value?.tokens.used ?? client.status.value.ctxUsed;
  const ctxMax = snapshot.value?.tokens.max ?? client.status.value.ctxMax;
  if (!ctxMax || ctxMax <= 0 || ctxUsed === null || ctxUsed === undefined) return null;
  return {
    used: formatTokens(ctxUsed),
    max: formatTokens(ctxMax),
    pct: Math.min(100, Math.max(0, Math.ceil(ctxUsed * 100 / ctxMax))),
  };
});
const groupCount = computed(() => snapshot.value?.groups.filter(group => group.tokens > 0).length ?? 0);
const summaryLimit = 3;
const compactLabel = computed(() => {
  if (compactPhase.value === 'queued') return t('inspector.compactQueued');
  if (compactPhase.value === 'compacting') return t('inspector.compactingContext');
  return t('inspector.compactContext');
});
const canCompact = computed(() => {
  const conversation = activeMainConversation();
  if (!conversation || !panel?.compactContext || compactPhase.value !== 'idle') return false;
  void conversation.version.value;
  return conversation.view.turns.length > 0;
});
watch([sessionId, contextInspectorEnabled], ([sid, enabled], previous, onCleanup) => {
  void previous;
  inspector.value = undefined;
  if (!sid || !enabled) return;
  void info.observeContext(sid);
  onCleanup(() => info.unobserveContext(sid));
}, { immediate: true });

const modelDisplay = inject(ModelDisplayKey);
const subagentEffort = inject(SubagentEffortKey);

const live = computed(() => activity.value !== 'idle' || client.tasks.value.some(task => task.state === 'run'));

function clockOf(at: string): string {
  const ms = Date.parse(at);
  if (!Number.isFinite(ms)) return '';
  return new Date(ms).toLocaleTimeString(locale.value, {
    hour12: false,
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
  });
}

const frozen = shallowRef<ActivityRecord[] | null>(null);
const timeline = computed(() => {
  const conversation = activeMainConversation();
  if (conversation === null) return { events: [], pending: 0 };
  void conversation.version.value;
  return activityTimeline(conversation.view.turns, t('status.activityThinking'), clockOf, frozen.value);
});
const following = computed(() => frozen.value === null);
const visibleEvents = computed(() => frozen.value ?? timeline.value.events);

function setFollowing(next: boolean): void {
  frozen.value = next ? null : visibleEvents.value;
}

watch(
  () => client.activeSessionId.value,
  () => setFollowing(true),
);

useActivityTaskFeeds();
const tasks = client.tasks;
const doneCount = computed(() => tasks.value.filter((task) => task.state === 'done').length);
const failedCount = computed(() => tasks.value.filter((task) => task.state === 'fail').length);

function isCancelling(task: TaskItem): boolean {
  return client.pendingTaskCancellations[task.id] === true;
}

function detailId(task: TaskItem): string {
  return task.kind === 'subagent' ? (task.agentId ?? task.id) : task.id;
}

function modelLabel(task: TaskItem): string | undefined {
  if (task.kind !== 'subagent') return undefined;
  return modelDisplay?.(task.model) ?? task.model;
}

function effortLabel(task: TaskItem): string | undefined {
  if (task.kind !== 'subagent') return undefined;
  return subagentEffort?.(task.thinkingEffort) ?? task.thinkingEffort;
}

function durationLabel(task: TaskItem): string {
  return typeof task.durationMs === 'number' ? formatDuration(task.durationMs, locale.value) : '';
}

function openTask(task: TaskItem): void {
  props.onOpenAgent?.(detailId(task));
}

function stopTask(task: TaskItem): void {
  void client.cancelTask(task.id);
}

const goal = computed(() => client.goal.value);
const judge = computed(() => client.goalJudge.value);
const goalDialogOpen = ref(false);
const goalDialogMode = computed<'create' | 'edit'>(() => (goal.value === null ? 'create' : 'edit'));
const goalPaused = computed(() => goal.value?.status === 'paused' || goal.value?.status === 'blocked');

const goalStatusLabel = computed(() => {
  if (judge.value?.phase === 'started') return t('status.goalCardVerifying');
  const status = goal.value?.status;
  if (status === 'active') return t('status.goalStatusActive');
  if (status === 'paused') return t('status.goalStatusPaused');
  if (status === 'blocked') return t('status.goalStatusBlocked');
  if (status === 'complete') return t('status.goalStatusComplete');
  return '';
});

const goalRejectedReason = computed(() => {
  const current = judge.value;
  if (current?.phase !== 'completed' || current.ok !== false) return '';
  return current.reason ?? '';
});

async function cancelGoal(): Promise<void> {
  const ok = await confirm({
    title: t('status.goalCancel'),
    message: t('status.goalCancelConfirm'),
    confirmLabel: t('status.goalCancelConfirmYes'),
    cancelLabel: t('status.goalCancelConfirmNo'),
  });
  if (ok) client.controlGoal('cancel');
}

function toggleGoalPause(): void {
  client.controlGoal(goalPaused.value ? 'resume' : 'pause');
}

function openAgent(id: string): void {
  props.onOpenAgent?.(id);
}

const planMode = computed(() => client.planMode.value || client.planArmed.value);
const latestPlan = computed<SessionPlan | undefined>(() => Object.values(client.sessionPlans.value).at(-1));
const planView = ref<'markdown' | 'paths'>('markdown');
const canSwitchPlanKind = computed(() => Boolean(latestPlan.value?.plan && latestPlan.value?.path));

function openPlanPath(): void {
  const path = latestPlan.value?.path;
  if (path) props.onOpenFile?.(path);
}
const planFeedback = ref('');
const planSubmitting = ref(false);

const planApproval = computed<AppApprovalRequest | undefined>(() => {
  const plan = latestPlan.value;
  const sid = client.activeSessionId.value;
  if (!plan || !sid) return;
  return (approvalsStore().approvalsBySession[sid] ?? []).find(
    (approval) => approval.toolCallId === plan.toolCallId,
  );
});

const planOptions = computed<readonly string[]>(() => {
  const display = planApproval.value?.display;
  if (typeof display !== 'object' || display === null) return [];
  const options = (display as { options?: unknown }).options;
  if (!Array.isArray(options)) return [];
  return options.flatMap((option) => {
    if (typeof option !== 'object' || option === null) return [];
    const label = (option as { label?: unknown }).label;
    return typeof label === 'string' ? [label] : [];
  });
});

function planReviewLabel(plan: SessionPlan): string {
  const state = plan.review.state;
  if (state === 'approved') return t('status.planCardReviewApproved');
  if (state === 'rejected') return t('status.planCardReviewRejected');
  if (state === 'cancelled') return t('status.planCardReviewCancelled');
  return t('status.planCardReviewPending');
}

watch(() => planApproval.value?.approvalId, () => {
  planFeedback.value = '';
  planView.value = 'markdown';
});

async function submitPlanReview(decision: 'approve' | 'revise' | 'reject', selectedLabel?: string): Promise<void> {
  const approval = planApproval.value;
  if (!approval || planSubmitting.value) return;
  planSubmitting.value = true;
  try {
    if (decision === 'approve') {
      await client.respondApproval(
        approval.approvalId,
        selectedLabel === undefined ? { decision: 'approved' } : { decision: 'approved', selectedLabel },
      );
    } else if (decision === 'reject') {
      await client.respondApproval(approval.approvalId, { decision: 'rejected', selectedLabel: 'Reject and Exit' });
    } else {
      const feedback = planFeedback.value.trim();
      await client.respondApproval(approval.approvalId, {
        decision: 'rejected',
        selectedLabel: 'Revise',
        ...(feedback === '' ? {} : { feedback }),
      });
    }
    planFeedback.value = '';
  } finally {
    planSubmitting.value = false;
  }
}

const todos = computed(() => client.todos.value);
const todoDone = computed(() => todos.value.filter((todo) => todo.status === 'done').length);

const mainStatus = computed(() => {
  switch (activity.value) {
    case 'awaiting-approval': return t('status.activityAwaitingApproval');
    case 'awaiting-question': return t('status.activityAwaitingQuestion');
    case 'running': return t('tasks.running');
    case 'idle': return t('tasks.gridIdle');
  }
});

const agentCards = computed(() => {
  const main = {
    key: 'main',
    id: '',
    name: t('tasks.gridMainAgent'),
    role: todos.value.find((todo) => todo.status === 'in_progress')?.title ?? t('tasks.gridMainAgentRole'),
    state: activity.value,
    label: mainStatus.value,
    progress: todos.value.length > 0 ? { done: todoDone.value, total: todos.value.length } : undefined,
    duration: '',
  };
  const subs = tasks.value
    .filter((task) => task.kind === 'subagent')
    .map((task) => ({
      key: `task:${task.id}`,
      id: detailId(task),
      name: task.name,
      role: task.progress?.current || task.meta || t('tasks.dockAgentShort'),
      state: task.suspended ? 'paused' : task.state,
      label: taskStatusLabel(task, isCancelling(task), t),
      progress: taskProgress(task),
      duration: durationLabel(task),
    }));
  return [main, ...subs];
});
</script>

<template>
  <div class="activity" :class="{ paused: !live }" data-testid="overview">
    <section class="block" data-testid="activity">
      <div class="row section-title">
        <strong data-testid="agentTitle">{{ t('tasks.jobsTitle') }}</strong>
        <span v-if="tasks.length > 0" class="count">{{ doneCount }}/{{ tasks.length }}</span>
        <span v-if="failedCount > 0" class="pending-mini is-aborted">{{ t('tasks.jobsFailed', { count: failedCount }) }}</span>
      </div>
      <div data-testid="jobs">
        <p v-if="tasks.length === 0" class="empty">{{ t('tasks.jobsEmpty') }}</p>
        <ActivityJobCard
          v-for="task in tasks"
          :key="task.id"
          :task="task"
          :cancelling="isCancelling(task)"
          :clickable="Boolean(props.onOpenAgent && detailId(task))"
          :model="modelLabel(task)"
          :effort="effortLabel(task)"
          :duration="durationLabel(task)"
          @open="openTask"
          @stop="stopTask"
        />
      </div>
    </section>

    <section class="block">
      <ActivityFeed
        :events="visibleEvents"
        :live="live"
        :following="following"
        :pending="timeline.pending"
        :empty-label="live ? t('tasks.feedEmptyRunning') : t('tasks.feedEmptyIdle')"
        @update:following="setFollowing"
      />
    </section>

    <section class="block" data-testid="workGridBlock">
      <div class="row section-title">
        <strong>{{ t('tasks.gridTitle') }}</strong>
        <span class="pending-mini" data-testid="workGridMeta">
          {{ t('tasks.gridTodoMeta', { done: todoDone, total: todos.length }) }}
        </span>
      </div>
      <div class="work-grid" data-testid="workGrid">
        <button
          v-if="goal === null"
          type="button"
          class="wg-card wg-goal-empty"
          data-testid="goalCard"
          @click="goalDialogOpen = true"
        >
          <small>{{ t('status.goalLabel') }}</small>
          <b class="cut">{{ t('status.goalCardEmpty') }}</b>
          <small>{{ t('status.goalCardEmptyHint') }}</small>
        </button>
        <div v-else class="wg-card wg-wide" data-testid="goalCard">
          <small>{{ t('status.goalLabel') }} · {{ goalStatusLabel }}</small>
          <b class="cut">{{ goal.objective }}</b>
          <small v-if="goal.completionCriterion" class="cut">
            {{ t('status.goalCardCriterion') }}：{{ goal.completionCriterion }}
          </small>
          <small v-if="goalRejectedReason" class="tp-fail">{{ goalRejectedReason }}</small>
          <div class="wg-actions">
            <Button v-if="goal.status !== 'complete'" size="xs" variant="secondary" @click="goalDialogOpen = true">{{ t('status.goalEdit') }}</Button>
            <Button v-if="goal.status === 'active' || goalPaused" size="xs" variant="secondary" @click="toggleGoalPause">
              {{ goalPaused ? t('status.goalResume') : t('status.goalPause') }}
            </Button>
            <Button size="xs" variant="secondary" @click="cancelGoal">{{ t('status.goalCancel') }}</Button>
          </div>
        </div>

        <div class="wg-card wg-wide" data-testid="planCard">
          <small>
            {{ t('status.planCardTitle') }}
            <template v-if="latestPlan"> · {{ planReviewLabel(latestPlan) }}</template>
          </small>
          <template v-if="latestPlan">
            <Markdown v-if="planView === 'markdown' && latestPlan.plan" :text="latestPlan.plan" />
            <div v-else-if="latestPlan.path" class="wg-list">
              <Button size="xs" variant="secondary" @click="openPlanPath">
                {{ latestPlan.path }}
              </Button>
            </div>
            <small v-if="latestPlan.review.feedback" class="tp-fail">
              {{ t('tools.plan.feedback') }}：{{ latestPlan.review.feedback }}
            </small>
            <div v-if="planApproval" class="wg-actions">
              <template v-if="planOptions.length > 0">
                <Button
                  v-for="option in planOptions"
                  :key="option"
                  size="xs"
                  variant="secondary"
                  :disabled="planSubmitting"
                  @click="submitPlanReview('approve', option)"
                >
                  {{ option }}
                </Button>
              </template>
              <template v-else>
                <Button size="xs" :disabled="planSubmitting" @click="submitPlanReview('approve')">
                  {{ t('status.planCardApprove') }}
                </Button>
              </template>
              <Button size="xs" variant="secondary" data-testid="planFeedbackSave" :disabled="planSubmitting" @click="submitPlanReview('revise')">
                {{ t('status.planCardRevise') }}
              </Button>
              <Button size="xs" variant="secondary" :disabled="planSubmitting" @click="submitPlanReview('reject')">
                {{ t('status.planCardReject') }}
              </Button>
            </div>
            <input
              v-if="planApproval"
              v-model="planFeedback"
              class="wg-input"
              data-testid="planFeedback"
              type="text"
              :placeholder="t('status.planCardFeedbackPlaceholder')"
              :aria-label="t('status.planCardFeedbackPlaceholder')"
            />
            <div v-if="canSwitchPlanKind" class="wg-actions">
              <Button
                size="xs"
                variant="secondary"
                @click="planView = planView === 'markdown' ? 'paths' : 'markdown'"
              >
                {{ planView === 'markdown' ? t('status.planCardKindPaths') : t('status.planCardKindMarkdown') }}
              </Button>
            </div>
          </template>
          <template v-else>
            <b>{{ planMode ? t('status.planCardRunning') : t('status.planCardOff') }}</b>
            <small>{{ planMode ? t('status.planEmptyArmed') : t('status.planCardOffHint') }}</small>
          </template>
          <div v-if="!planApproval" class="wg-actions">
            <Button size="xs" variant="secondary" data-testid="planToggle" @click="client.togglePlanMode()">
              {{ planMode ? t('status.planCardStop') : t('status.planCardStart') }}
            </Button>
          </div>
        </div>

        <div class="wg-card wg-wide">
          <small>{{ t('tasks.gridTodoTitle') }}</small>
          <TodoCard compact :todos="todos" />
        </div>

        <div class="wg-card wg-wide">
          <small>{{ t('tasks.gridAgentsTitle') }}</small>
          <div class="work-grid">
            <button
              v-for="agent in agentCards"
              :key="agent.key"
              type="button"
              class="wg-card wg-agent"
              :disabled="!agent.id || !props.onOpenAgent"
              :title="[agent.name, agent.role].join(' · ')"
              @click="openAgent(agent.id)"
            >
              <b class="cut">{{ agent.name }}</b>
              <small class="cut">{{ agent.role }}</small>
              <span class="wg-status">
                <span class="wg-pill" :data-state="agent.state">{{ agent.label }}</span>
                <small v-if="agent.duration"><time>{{ agent.duration }}</time></small>
                <small v-if="agent.progress" class="count">{{ agent.progress.done }}/{{ agent.progress.total }}</small>
              </span>
              <span v-if="agent.progress" class="wg-track" aria-hidden="true">
                <i :style="{ transform: `scaleX(${agent.progress.done / agent.progress.total})` }" />
              </span>
              <span
                v-else-if="agent.state === 'run' || agent.state === 'running' || agent.state === 'paused'"
                class="wg-track indeterminate"
                :title="t('tasks.stepsUnknown')"
              />
            </button>
          </div>
        </div>
      </div>
    </section>

    <section v-if="sessionId && contextInspectorEnabled" class="block" data-testid="contextBlock">
      <div class="row section-title">
        <strong>{{ t('inspector.title') }}</strong>
        <small v-if="contextUsage" class="count">{{ t('composer.statsContextUsage', contextUsage) }}</small>
        <button class="context-link" type="button" @click="inspector = {}">{{ t('inspector.viewDetails') }}</button>
      </div>
      <progress v-if="contextUsage" :aria-label="t('inspector.title')" :value="contextUsage.pct" max="100" />
      <ContextComposition
        v-if="snapshot"
        :snapshot="snapshot"
        :model-id="client.status.value.modelId"
        :ctx-used="client.status.value.ctxUsed"
        :ctx-max="client.status.value.ctxMax"
        :loop-control="client.config.value?.loopControl"
        :top-groups="summaryLimit"
        can-open-detail
        @toggle="role => inspector = { role }"
      />
      <div v-if="contextState?.status === 'error'" class="context-error" role="alert">
        {{ contextState.message }}
        <Button size="xs" variant="secondary" @click="info.refreshContext(sessionId)">{{ t('inspector.retry') }}</Button>
      </div>
      <div class="row context-actions">
        <button type="button" class="context-link" @click="inspector = { view: 'calls' }">
          {{ t('inspector.sessionCalls', { count: sessionCalls }) }}
        </button>
        <button v-if="groupCount > summaryLimit" type="button" class="context-link" @click="inspector = { view: 'usage' }">
          {{ t('inspector.allGroups', { count: groupCount }) }}
        </button>
        <Button size="xs" variant="secondary" :disabled="!canCompact" @click="panel?.compactContext?.(sessionId)">
          {{ compactLabel }}
        </Button>
      </div>
      <ContextInspectorDialog v-if="inspector" :session-id="sessionId" :selection="inspector" @close="inspector = undefined" />
    </section>
    <slot name="launcher" />

    <ActivityGoalDialog
      v-model:open="goalDialogOpen"
      :mode="goalDialogMode"
      :objective="goal?.objective ?? ''"
      :criterion="goal?.completionCriterion"
    />
  </div>
</template>

<style scoped>
.activity {
  display: flex;
  flex-direction: column;
  height: 100%;
  padding: 0 16px;
  overflow: auto;
  font-size: 13px;
}

.block {
  flex: none;
  padding: 8px 0;
  border-bottom: 1px solid var(--line);
}

.block:last-of-type {
  border-bottom: none;
}

.row {
  display: flex;
  align-items: center;
  gap: 8px;
}

.section-title {
  min-height: 26px;
  margin-bottom: 4px;
}

.section-title strong {
  font-size: 14px;
  font-weight: 650;
}

.context-link {
  flex: none;
  margin-left: auto;
  padding: 5px;
  color: var(--accent);
  border: 0;
  border-radius: 6px;
  background: transparent;
  font: inherit;
  cursor: pointer;
}
.context-link:hover { background: var(--highlight); }
.context-link:focus-visible { outline: 2px solid var(--accent); }
.context-actions {
  flex-wrap: wrap;
  justify-content: space-between;
  gap: 4px;
  margin-top: 6px;
  font-size: 12px;
}
.context-actions .context-link { margin-left: 0; }
.context-error { overflow-wrap: anywhere; color: var(--red); }
progress {
  display: block;
  margin-bottom: 8px;
  width: 100%;
  height: 6px;
  border: 0;
  border-radius: 4px;
  overflow: hidden;
  accent-color: var(--accent);
}
progress::-webkit-progress-bar { background: var(--soft); }
progress::-webkit-progress-value { background: var(--accent); }

.section-title .pending-mini {
  margin-left: auto;
  font-size: 11px;
}

.count {
  color: var(--muted);
  font-family: var(--mono);
  font-size: 12px;
}

.pending-mini {
  padding: 1px 5px;
  border-radius: 5px;
  background: color-mix(in oklch, var(--sand) 12%, var(--bg));
  color: var(--sand);
  font-size: 10px;
  white-space: nowrap;
}

.pending-mini.is-aborted {
  background: color-mix(in oklch, var(--red) 12%, var(--bg));
  color: var(--red);
}

.empty {
  margin: 8px 0 0;
  color: var(--muted);
  font-size: 12px;
}

.work-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 6px;
}

.wg-card {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  align-content: start;
  gap: 4px;
  min-width: 0;
  padding: 8px 9px;
  border: 1px solid var(--line);
  border-radius: 10px;
  background: var(--side);
  color: var(--fg);
  font: inherit;
  font-size: 12px;
  text-align: left;
  overflow-wrap: anywhere;
}
button.wg-card:not(:disabled) { cursor: pointer; }
button.wg-card:not(:disabled):hover { background: var(--highlight); border-color: var(--accent); }
button.wg-card:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
.wg-card > :deep(.md) { max-height: 38dvh; overflow: auto; }
@media (max-width: 640px) {
  .activity { padding: 0 14px; }
  .wg-actions :deep(button) { min-height: 44px; }
}

.wg-goal-empty {
  grid-template-columns: minmax(0, max-content);
  justify-content: center;
}

.wg-wide {
  grid-column: 1 / -1;
}

.wg-agent {
  background: var(--bg);
  gap: 2px;
}

.wg-agent:disabled {
  cursor: default;
}

.wg-track {
  height: 2px;
  background: var(--line);
  border-radius: var(--r-track);
}

.wg-track.indeterminate {
  background: repeating-linear-gradient(115deg, var(--accent) 0 3px, var(--line) 3px 7px);
  opacity: 0.65;
}

.wg-track i {
  display: block;
  height: 100%;
  border-radius: inherit;
  transform-origin: left center;
  background: var(--accent);
}

.wg-status {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  justify-content: space-between;
  gap: 2px 4px;
}

.wg-card small {
  color: var(--muted);
  font-size: 11px;
}

.wg-card b {
  font-size: 12px;
  font-weight: 600;
}

.cut {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.wg-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
}

.wg-list {
  display: grid;
  gap: 2px;
}

.wg-input {
  width: 100%;
  padding: 4px 6px;
  border: 1px solid var(--line);
  border-radius: 6px;
  background: var(--bg);
  color: var(--fg);
  font: inherit;
  font-size: 12px;
}

.wg-pill {
  padding: 1px 6px;
  border: 1px solid color-mix(in oklch, currentColor 40%, var(--line));
  border-radius: 999px;
  color: var(--muted);
  font-size: 10px;
}

.wg-pill:is([data-state='running'], [data-state='run']) { color: var(--accent); }
.wg-pill:is([data-state^='awaiting-'], [data-state='paused']) { color: var(--sand); }
.wg-pill[data-state='done'] { color: var(--sea); }
.wg-pill[data-state='fail'] { color: var(--red); }

.tp-fail {
  color: var(--red);
}

@media (max-height: 840px) and (min-width: 860px) {
  .block { padding: 5px 0; }
  .section-title { margin-bottom: 0; }
  .wg-card { padding: 5px 7px; }
}
</style>
