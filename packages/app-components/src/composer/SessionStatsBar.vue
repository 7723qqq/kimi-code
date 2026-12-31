<script setup lang="ts">
import { useKimiWebClient } from '@moonshot-ai/app-client/client';
import {
  EMPTY_SESSION_STATS,
  firstTokenAverageMs,
  formatStatDuration,
  formatTokenSpeed,
  formatTokens,
  sessionCacheHitRate,
} from '@moonshot-ai/app-core/lib';
import { ContextRing, Icon, IconButton, isImeKeyEvent, Menu } from '@moonshot-ai/app-ui';
import { panelApiKey } from '@moonshot-ai/app-client/panel';
import { useContextInspector } from '@moonshot-ai/app-core';
import { computed, inject, ref, useId, watch } from 'vue';
import { useI18n } from 'vue-i18n';

const props = defineProps<{ usage?: { used: number; max: number } }>();
const { t, n } = useI18n();
const client = useKimiWebClient();
const panel = inject(panelApiKey, null);
const { contextInspectorEnabled } = useContextInspector();
const contextShortcut = computed(() => contextInspectorEnabled.value && !!panel?.openContext && !!client.activeSessionId?.value);
const running = computed(() => {
  if (!panel?.openActivity || !client.activeSessionId?.value) return null;
  const tasks = client.tasks?.value?.filter(task => task.state === 'run' && !task.suspended) ?? [];
  if (tasks.length === 0) return null;
  const label = t('inspector.runningTasks', { count: tasks.length });
  const longest = Math.max(...tasks.map(task => task.durationMs ?? -1));
  if (longest < 0) return label;
  const seconds = Math.floor(longest / 1000);
  return `${label} · ${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;
});
const stats = computed(() => client.sessionStats?.value ?? EMPTY_SESSION_STATS);
const hasCounts = computed(() => stats.value.turnCount > 0 || stats.value.stepCount > 0);
const hasTokens = computed(() => stats.value.inputTokens > 0 || stats.value.outputTokens > 0);
const firstToken = computed(() => firstTokenAverageMs(stats.value));
const hitRate = computed(() => sessionCacheHitRate(stats.value));
const stepSpeed = computed(() => speedLabel(stats.value.tokenSpeedStep));
const averageSpeed = computed(() => speedLabel(stats.value.tokenSpeedAverage));
const context = computed(() => {
  const ctxUsed = props.usage?.used ?? client.status?.value?.ctxUsed ?? 0;
  const ctxMax = props.usage?.max ?? client.status?.value?.ctxMax ?? 0;
  if (ctxMax <= 0) return null;
  const pct = Math.min(100, Math.max(0, Math.ceil((ctxUsed / ctxMax) * 100)));
  return { pct, used: formatTokens(ctxUsed), max: formatTokens(ctxMax) };
});

function speedLabel(speed: number | null): string | null {
  return speed !== null && speed > 0
    ? t('composer.statsTokenSpeed', { speed: formatTokenSpeed(speed) })
    : null;
}

const hasReadout = computed(
  () =>
    running.value !== null ||
    hasCounts.value ||
    hasTokens.value ||
    stats.value.llmTotalMs > 0 ||
    stats.value.toolTotalMs > 0 ||
    firstToken.value !== null ||
    stepSpeed.value !== null ||
    averageSpeed.value !== null ||
    hitRate.value !== null,
);
const turns = computed(() => t('composer.statsTurns', { count: stats.value.turnCount }));
const steps = computed(() => t('composer.statsSteps', { count: stats.value.stepCount }));
const speed = computed(() => stepSpeed.value ?? averageSpeed.value);
const metrics = computed(() => {
  const items: { id: string; text: string; title?: string }[] = [];
  if (running.value) items.push({ id: 'running', text: running.value });
  if (hasCounts.value) {
    items.push({ id: 'turns', text: turns.value }, { id: 'steps', text: steps.value });
  }
  if (speed.value) {
    const title = stepSpeed.value
      ? t('composer.statsTokenSpeedStep')
      : t('composer.statsTokenSpeedAverage');
    items.push({ id: 'speed', text: speed.value, title });
  }
  if (hitRate.value !== null) {
    items.push({
      id: 'cache',
      text: t('composer.statsCache', { pct: hitRate.value }),
      title: t('composer.statsCacheHit'),
    });
  }
  if (context.value) {
    items.push({
      id: 'context',
      text: `${context.value.pct}%`,
      title: t('status.ctxTooltip', context.value),
    });
  }
  return items;
});

const bar = ref<HTMLElement>();
const summary = ref<HTMLElement>();
const trigger = ref<{ el?: HTMLButtonElement }>();
const visibleCount = ref(Infinity);
const open = ref(false);
const details = ref<{ el?: HTMLElement }>();
const detailsId = useId();

watch(
  [bar, () => metrics.value.map((item) => item.id).join(',')],
  ([root], previous, onCleanup) => {
    void previous;
    const button = trigger.value?.el;
    if (!root || !button || !summary.value || typeof ResizeObserver !== 'function') return;
    const items = Array.from(summary.value.children);
    const observer = new ResizeObserver(() => {
      let available = root.getBoundingClientRect().width - button.getBoundingClientRect().width;
      let count = 0;
      for (const item of items) {
        available -= item.getBoundingClientRect().width;
        if (available < 0) break;
        count++;
      }
      visibleCount.value = count;
    });
    for (const el of [root, button, ...items]) observer.observe(el, { box: 'border-box' });
    onCleanup(() => observer.disconnect());
  },
  { flush: 'post' },
);

function close(): void {
  open.value = false;
}

function dismiss(): void {
  close();
  trigger.value?.el?.focus({ preventScroll: true });
}

watch([() => client.activeSessionId?.value, hasReadout], close);
watch(
  open,
  (shown, previous, onCleanup) => {
    void previous;
    const button = trigger.value?.el;
    const panel = details.value?.el;
    const root = bar.value;
    if (!shown || !button || !panel || !root) return;

    const viewport = window.visualViewport;
    const position = () => {
      const margin = 8;
      const gap = 4;
      const rect = button.getBoundingClientRect();
      const left = (viewport?.offsetLeft ?? 0) + margin;
      const right = left + (viewport?.width ?? window.innerWidth) - 2 * margin;
      const top = (viewport?.offsetTop ?? 0) + margin;
      const bottom = Math.min(
        rect.top - gap,
        top + (viewport?.height ?? window.innerHeight) - 2 * margin,
      );
      const width = Math.max(0, Math.min(300, right - left));
      panel.style.width = `${width}px`;
      panel.style.left = `${Math.max(left, Math.min(rect.right, right) - width)}px`;
      panel.style.bottom = `${window.innerHeight - bottom}px`;
      panel.style.maxHeight = `${Math.max(0, bottom - top)}px`;
    };
    const onOutside = (event: Event) => {
      const target = event.target;
      if (target instanceof Node && !button.contains(target) && !panel.contains(target)) close();
    };
    const onKeydown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || isImeKeyEvent(event)) return;
      event.preventDefault();
      event.stopPropagation();
      dismiss();
    };

    position();
    panel.focus({ preventScroll: true });
    const observer = typeof ResizeObserver === 'function' ? new ResizeObserver(position) : null;
    if (root.parentElement) observer?.observe(root.parentElement);
    if (summary.value) observer?.observe(summary.value);
    const events = new window.AbortController();
    const { signal } = events;
    const capture = { capture: true, signal };
    document.addEventListener('pointerdown', onOutside, capture);
    document.addEventListener('click', onOutside, capture);
    document.addEventListener('focusin', onOutside, capture);
    window.addEventListener('keydown', onKeydown, capture);
    window.addEventListener('blur', close, { signal });
    window.addEventListener('resize', position, { signal });
    window.addEventListener('scroll', position, capture);
    viewport?.addEventListener('resize', position, { signal });
    viewport?.addEventListener('scroll', position, { signal });
    onCleanup(() => {
      observer?.disconnect();
      events.abort();
    });
  },
  { flush: 'post' },
);
</script>

<template>
  <div v-if="hasReadout" ref="bar" class="session-stats">
    <div
      ref="summary"
      class="stats-summary"
      role="status"
      :aria-label="t('composer.sessionStatsAria')"
    >
      <span
        v-for="(item, index) in metrics"
        :key="item.id"
        :aria-hidden="index >= visibleCount"
        :title="item.title"
        :class="{ 'stats-usage': item.id === 'context' }"
        :role="item.id === 'context' && !contextShortcut ? 'img' : undefined"
        :aria-label="item.id === 'context' && !contextShortcut ? item.title : undefined"
      >
        <button v-if="item.id === 'running'" type="button" class="stats-action" @click.stop="panel?.openActivity?.()">
          {{ item.text }}
        </button>
        <button
          v-else-if="item.id === 'context' && context && contextShortcut"
          class="stats-action"
          type="button"
          :aria-label="`${t('inspector.sessionInfo.viewContext')} · ${item.title}`"
          @click.stop="panel?.openContext?.()"
        >
          <ContextRing :pct="context.pct" />{{ item.text }}
        </button>
        <template v-else>
          <span v-if="item.id === 'steps'" class="stats-dot" aria-hidden="true">·</span>
          <ContextRing v-if="item.id === 'context' && context" :pct="context.pct" />
          {{ item.text }}
        </template>
      </span>
    </div>
    <IconButton
      ref="trigger"
      size="sm"
      :label="t('composer.statsDetails')"
      :tooltip="t('composer.statsDetails')"
      aria-haspopup="dialog"
      :aria-controls="open ? detailsId : undefined"
      :aria-expanded="open"
      @click.stop="open = !open"
    >
      <Icon name="dots-horizontal" />
    </IconButton>
    <Teleport to="body">
      <Menu
        v-if="open"
        :id="detailsId"
        ref="details"
        class="stats-details ui-menu-floating"
        role="dialog"
        :aria-label="t('composer.sessionStatsAria')"
        tabindex="-1"
        @click.stop
      >
        <div class="stats-header">
          <strong>{{ t('composer.sessionStatsAria') }}</strong>
          <IconButton size="sm" :label="t('common.close')" @click="dismiss">
            <Icon name="close" />
          </IconButton>
        </div>
        <div v-if="hasCounts">{{ turns }} · {{ steps }}</div>
        <dl v-if="stats.llmTotalMs > 0 || stats.toolTotalMs > 0 || firstToken !== null || speed">
          <template v-if="stats.llmTotalMs > 0">
            <dt>{{ t('composer.statsLlmTime') }}</dt>
            <dd>{{ formatStatDuration(stats.llmTotalMs) }}</dd>
          </template>
          <template v-if="stats.toolTotalMs > 0">
            <dt>{{ t('composer.statsToolTime') }}</dt>
            <dd>{{ formatStatDuration(stats.toolTotalMs) }}</dd>
          </template>
          <template v-if="firstToken !== null">
            <dt>{{ t('composer.statsFirstTokenAvg') }}</dt>
            <dd>{{ formatStatDuration(firstToken) }}</dd>
          </template>
          <template v-if="stepSpeed">
            <dt>{{ t('composer.statsTokenSpeedStep') }}</dt>
            <dd>{{ stepSpeed }}</dd>
          </template>
          <template v-if="averageSpeed">
            <dt>{{ t('composer.statsTokenSpeedAverage') }}</dt>
            <dd>{{ averageSpeed }}</dd>
          </template>
        </dl>
        <dl v-if="hasTokens || hitRate !== null || context">
          <template v-if="hasTokens">
            <dt>{{ t('composer.statsInput') }}</dt>
            <dd>{{ n(stats.inputTokens) }}</dd>
            <dt>{{ t('composer.statsOutput') }}</dt>
            <dd>{{ n(stats.outputTokens) }}</dd>
          </template>
          <template v-if="hitRate !== null">
            <dt>{{ t('composer.statsCacheHit') }}</dt>
            <dd>{{ hitRate }}%</dd>
          </template>
          <template v-if="context">
            <dt>{{ t('composer.statsContext') }}</dt>
            <dd>{{ t('composer.statsContextUsage', context) }}</dd>
          </template>
        </dl>
      </Menu>
    </Teleport>
  </div>
</template>

<style scoped>
.session-stats,
.stats-details.ui-menu {
  color: var(--color-text-muted);
  font-family: var(--font-ui);
  font-size: var(--text-xs);
  line-height: var(--leading-normal);
  font-variant-numeric: tabular-nums;
}
.session-stats,
.stats-summary,
.stats-summary > span,
.stats-header {
  display: flex;
  align-items: center;
}
.session-stats {
  min-width: 0;
  margin: 0 var(--space-1) var(--space-1);
}
.stats-summary {
  flex: 1;
  position: relative;
  min-width: 0;
  overflow: hidden;
  white-space: nowrap;
}
.stats-summary > span {
  flex: none;
  width: max-content;
  gap: var(--space-1);
  padding-right: var(--space-3);
}
.stats-summary > span:first-child {
  padding-right: var(--space-1);
}
.stats-action {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
  padding: 0;
  border: 0;
  border-radius: var(--radius-xs);
  background: transparent;
  color: var(--color-accent);
  font: inherit;
  cursor: pointer;
}
.stats-action:hover { background: var(--color-hover); }
.stats-action:focus-visible { outline: 2px solid currentColor; outline-offset: -2px; }
.stats-summary > .stats-usage {
  margin-inline-start: auto;
  padding-right: var(--space-1);
  font-size: var(--text-sm);
}
.stats-summary > [aria-hidden='true'] {
  position: absolute;
  left: 0;
  visibility: hidden;
}
.stats-dot {
  color: var(--color-text-faint);
}
.session-stats [aria-expanded='true'] {
  color: var(--color-text);
  background: var(--color-selected);
}
.stats-details.ui-menu {
  top: auto;
  min-width: 0;
  box-sizing: border-box;
  display: block;
  padding: var(--space-2) var(--space-3) var(--space-3);
  overflow: auto;
  overscroll-behavior: contain;
  overflow-wrap: anywhere;
  outline: none;
}
.stats-header {
  justify-content: space-between;
  font-size: var(--text-sm);
  color: var(--color-text-strong);
}
.stats-details dl {
  margin: var(--space-2) 0 0;
  padding-top: var(--space-2);
  border-top: var(--p-hairline) solid var(--color-line);
  display: grid;
  grid-template-columns: 1fr auto;
  gap: var(--space-1-5) var(--space-3);
}
.stats-details dd {
  margin: 0;
  text-align: right;
  color: var(--color-text);
  font-weight: var(--weight-medium);
}
</style>
