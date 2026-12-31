<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { taskProgress, taskStatusLabel, type TaskItem } from '@moonshot-ai/app-core/client';
import { Icon, Spinner } from '@moonshot-ai/app-ui';

const props = withDefaults(defineProps<{
  task: TaskItem;
  cancelling?: boolean;
  clickable?: boolean;
  model?: string;
  effort?: string;
  duration?: string;
}>(), { clickable: true });

const emit = defineEmits<{
  open: [task: TaskItem];
  stop: [task: TaskItem];
}>();

const { t } = useI18n();

const live = computed(() => props.task.state === 'run');
const failed = computed(() => props.task.state === 'fail');
const stopped = computed(() => props.task.state === 'cancelled');
const done = computed(() => props.task.state === 'done');

const badgeIcon = computed(() => {
  if (props.task.kind === 'bash') return 'terminal';
  if (props.task.kind === 'subagent') return 'robot';
  return 'tool';
});

const badgeTone = computed(() => {
  if (props.task.kind === 'bash') return 'teal';
  if (props.task.kind === 'subagent') {
    const index = props.task.swarmIndex;
    return index === undefined ? '' : ['teal', '', 'amber'][index % 3];
  }
  return 'amber';
});

const progress = computed(() => taskProgress(props.task));
const stepLabel = computed(() => {
  const steps = progress.value;
  return steps
    ? t('tasks.stepsDone', { done: steps.done, total: steps.total })
    : t('tasks.stepsUnknown');
});
const subtitle = computed(() =>
  progress.value?.current || props.task.meta || props.task.output?.at(-1) || '',
);
const statusLabel = computed(() => taskStatusLabel(props.task, Boolean(props.cancelling), t));
const description = computed(() =>
  [
    statusLabel.value,
    props.duration,
    progress.value || live.value ? stepLabel.value : '',
    subtitle.value,
  ].filter(Boolean).join(' · '),
);

const chip = computed(() => [props.model, props.effort].filter(Boolean).join(' · '));

const stopLabel = computed(() => `${t('tasks.stop')} · ${props.task.name}`);
</script>

<template>
  <div class="job-row" :class="{ stopped, 'is-fail': failed }">
    <button
      type="button"
      class="job"
      :class="{ live }"
      :disabled="clickable === false"
      :aria-label="task.name"
      :aria-description="description"
      :title="[task.name, description].join(' · ')"
      @click="emit('open', task)"
    >
      <span class="badge" :class="badgeTone">
        <Icon :name="badgeIcon" size="md" aria-hidden="true" />
      </span>
      <span class="grow">
        <b>{{ task.name }}</b>
        <small v-if="subtitle" class="cut">{{ subtitle }}</small>
        <span v-if="chip || duration" class="job-meta">
          <span v-if="chip" class="job-chip" :title="chip">{{ chip }}</span>
          <time v-if="duration">{{ duration }}</time>
        </span>
        <span
          v-if="live || progress"
          class="track"
          :class="{ indeterminate: !progress, paused: task.suspended || cancelling }"
          role="progressbar"
          :aria-label="stepLabel"
          :aria-valuemin="progress ? 0 : undefined"
          :aria-valuenow="progress?.done"
          :aria-valuemax="progress?.total"
        >
          <i v-if="progress" :style="{ transform: `scaleX(${progress.done / progress.total})` }" />
        </span>
      </span>
      <span class="state">
        <span :class="{ 'tp-fail': failed, ok: done || stopped }">
          <Spinner v-if="cancelling" size="xs" aria-hidden="true" />
          <Icon v-else-if="failed" name="close" size="sm" aria-hidden="true" />
          <Icon v-else-if="stopped" name="stop" size="sm" aria-hidden="true" />
          <Icon v-else-if="done" name="check" size="sm" aria-hidden="true" />
          <small>{{ statusLabel }}</small>
        </span>
        <small v-if="progress" class="steps" :title="stepLabel">{{ progress.done }}/{{ progress.total }}</small>
      </span>
    </button>
    <button
      v-if="live"
      type="button"
      class="job-stop"
      :title="t('tasks.stop')"
      :aria-label="stopLabel"
      :disabled="cancelling"
      @click.stop="emit('stop', task)"
    >
      <Spinner v-if="cancelling" size="xs" aria-hidden="true" />
      <Icon v-else name="stop" size="sm" aria-hidden="true" />
    </button>
  </div>
</template>

<style scoped>
.job-row {
  display: flex;
  align-items: stretch;
  gap: 4px;
  margin-top: 5px;
}

.job-row:first-child { margin-top: 0; }

.job {
  flex: 1;
  min-width: 0;
  width: 100%;
  display: flex;
  align-items: center;
  justify-content: start;
  gap: 8px;
  min-height: 48px;
  padding: 6px 8px;
  border: 1px solid var(--line);
  border-radius: var(--r-job);
  background: transparent;
  color: var(--fg);
  font: inherit;
  text-align: left;
  cursor: pointer;
}

.job.live {
  background: var(--side);
  border-color: var(--line);
}

.job:hover:not(:disabled) {
  background: var(--highlight);
  border-color: var(--accent);
}

.job:disabled {
  cursor: default;
}

.badge {
  flex: none;
  width: 28px;
  height: 28px;
  display: grid;
  place-items: center;
  border-radius: 9px;
  background: var(--highlight);
  color: var(--accent);
}

.badge.teal {
  background: color-mix(in oklch, var(--sea) 11%, var(--bg));
  color: var(--sea);
}

.badge.amber {
  background: color-mix(in oklch, var(--sand) 10%, var(--bg));
  color: var(--sand);
}

.grow {
  flex: 1;
  min-width: 0;
}

.job b {
  display: block;
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.job-row.is-fail .job b {
  color: var(--red);
}

.cut {
  display: block;
  margin-top: 1px;
  color: var(--muted);
  font-size: 12px;
  line-height: 1.4;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.job-row:not(.stopped):not(.is-fail) .job:not(.live) .cut {
  color: var(--sea);
}

.job-row:not(.stopped):not(.is-fail) .job:not(.live) .badge {
  background: color-mix(in oklch, var(--sea) 9%, var(--bg));
  color: var(--sea);
}

.job-meta {
  display: flex;
  align-items: center;
  gap: 5px;
  margin-top: 2px;
  font-size: 11px;
  color: var(--muted);
  white-space: nowrap;
  font-variant-numeric: tabular-nums;
}

.job-chip {
  overflow: hidden;
  text-overflow: ellipsis;
  padding: 0 4px;
  border: 1px solid var(--line);
  border-radius: 5px;
}

.track {
  display: block;
  height: 3px;
  margin-top: 5px;
  overflow: hidden;
  border-radius: var(--r-track);
  background: var(--line);
  color: var(--accent);
}

.job.live .badge.teal + .grow .track:not(.paused) { color: var(--sea); }
.job.live .badge.amber + .grow .track:not(.paused) { color: var(--sand); }

.track i {
  display: block;
  height: 100%;
  transform-origin: left center;
  border-radius: inherit;
  background: currentColor;
}

.track.indeterminate {
  background: repeating-linear-gradient(115deg, currentColor 0 3px, var(--line) 3px 7px);
  background-size: 16px 100%;
  opacity: 0.65;
}

@media (prefers-reduced-motion: no-preference) {
  :root[data-motion='full'] .track i {
    transition: transform 245ms ease-out;
  }
  :root[data-motion='full'] .indeterminate:not(.paused) {
    animation: stripes 1.1s linear infinite;
  }
}

@keyframes stripes {
  to { background-position: 16px 0; }
}

.state {
  flex: none;
  display: grid;
  justify-items: end;
  gap: 2px;
  min-width: 34px;
  color: var(--accent);
}

.state > span {
  display: flex;
  align-items: center;
  gap: 3px;
}

.state small { font-size: 11px; }
.state .steps { font: 12px var(--mono); }
.job:not(.live) :is(.state, .track) { color: var(--sea); }
.job-row.is-fail :is(.state, .track) { color: var(--red); }
.job-row.stopped :is(.state, .track), .track.paused { color: var(--muted); }

.job-stop {
  flex: none;
  width: 30px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: 1px solid var(--line);
  border-radius: 10px;
  background: var(--bg);
  color: var(--muted);
  cursor: pointer;
}

.job-stop:hover:not(:disabled) {
  color: var(--red);
  border-color: var(--red);
}

.job-stop:disabled {
  opacity: 0.5;
  cursor: default;
}

.job-row.stopped .job {
  opacity: 0.72;
}

@media (max-height: 840px) and (min-width: 860px) {
  .job {
    position: relative;
    overflow: hidden;
    min-height: 40px;
    padding: 5px 8px;
  }
  .badge { width: 26px; height: 26px; }
  .grow { display: flex; align-items: center; gap: 2px 6px; flex-wrap: wrap; }
  .job b { max-width: 100%; }
  .job b:has(+ .cut) { max-width: 54%; }
  .cut { flex: 1; min-width: 0; margin-top: 0; }
  .job-meta { flex-basis: 100%; min-width: 0; margin-top: 0; }
  .track { position: absolute; inset: auto 0 0; height: 2px; margin: 0; }
}

@media (hover: none) {
  .job-stop {
    width: var(--touch-target-min);
  }
}
</style>
