<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { useKimiWebClient } from '@moonshot-ai/app-client/client';
import {
  EMPTY_SESSION_STATS,
  firstTokenAverageMs,
  formatStatDuration,
  formatTokenSpeed,
  formatTokens,
  sessionCacheHitRate,
} from '@moonshot-ai/app-core/lib';

const { t } = useI18n();
const client = useKimiWebClient();
const stats = computed(() => client.sessionStats?.value ?? EMPTY_SESSION_STATS);
const status = computed(() => client.status?.value ?? null);

const hasReadout = computed(() => {
  const s = stats.value;
  return (
    s.turnCount > 0 ||
    s.stepCount > 0 ||
    s.llmTotalMs > 0 ||
    s.toolTotalMs > 0 ||
    s.tokenSpeedStep !== null ||
    s.tokenSpeedAverage !== null ||
    sessionCacheHitRate(s) !== null ||
    s.inputTokens > 0 ||
    s.outputTokens > 0
  );
});

const groups = computed<readonly (readonly string[])[]>(() => {
  const s = stats.value;
  const result: string[][] = [];
  if (s.turnCount > 0 || s.stepCount > 0) {
    result.push([
      t('composer.statsTurns', { count: s.turnCount }),
      t('composer.statsSteps', { count: s.stepCount }),
    ]);
  }
  const timing: string[] = [];
  if (s.llmTotalMs > 0) {
    timing.push(t('composer.statsLlmTime', { time: formatStatDuration(s.llmTotalMs) }));
  }
  if (s.toolTotalMs > 0) {
    timing.push(t('composer.statsToolTime', { time: formatStatDuration(s.toolTotalMs) }));
  }
  if (timing.length > 0) result.push(timing);

  const latency: string[] = [];
  const firstToken = firstTokenAverageMs(s);
  if (firstToken !== null) {
    latency.push(t('composer.statsFirstTokenAvg', { time: formatStatDuration(firstToken) }));
  }
  const speed: string[] = [];
  if (s.tokenSpeedStep !== null && s.tokenSpeedStep > 0) {
    speed.push(t('composer.statsTokenSpeedStep', { speed: formatTokenSpeed(s.tokenSpeedStep) }));
  }
  if (s.tokenSpeedAverage !== null && s.tokenSpeedAverage > 0) {
    speed.push(
      t('composer.statsTokenSpeedAverage', { speed: formatTokenSpeed(s.tokenSpeedAverage) }),
    );
  }
  if (speed.length > 0) latency.push(speed.join(' · '));
  if (latency.length > 0) result.push(latency);

  const hitRate = sessionCacheHitRate(s);
  if (hitRate !== null) {
    result.push([t('composer.statsCacheHit', { pct: hitRate })]);
  }
  if (s.inputTokens > 0 || s.outputTokens > 0) {
    result.push([
      t('composer.statsInputOutput', {
        input: formatTokens(s.inputTokens),
        output: formatTokens(s.outputTokens),
      }),
    ]);
  }
  const ctxUsed = status.value?.ctxUsed ?? 0;
  const ctxMax = status.value?.ctxMax ?? 0;
  if (ctxMax > 0) {
    const pct = Math.min(100, Math.max(0, Math.ceil((ctxUsed / ctxMax) * 100)));
    result.push([
      t('composer.statsContext', {
        pct,
        tokens: formatTokens(ctxUsed),
        max: formatTokens(ctxMax),
      }),
    ]);
  }
  return result;
});
</script>

<template>
  <div
    v-if="hasReadout"
    class="session-stats"
    role="status"
    :aria-label="t('composer.sessionStatsAria')"
  >
    <template v-for="(group, gi) in groups" :key="gi">
      <span v-if="gi > 0" class="session-stats-sep" aria-hidden="true">|</span>
      <span class="session-stats-group">
        <template v-for="(item, ii) in group" :key="ii">
          <span v-if="ii > 0" class="session-stats-dot" aria-hidden="true">·</span>
          <span class="session-stats-item">{{ item }}</span>
        </template>
      </span>
    </template>
  </div>
</template>

<style scoped>
.session-stats {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  column-gap: var(--space-2);
  row-gap: 2px;
  margin: 0 var(--space-1) var(--space-2);
  color: var(--color-text-muted);
  font-family: var(--font-ui);
  font-size: var(--text-xs);
  line-height: var(--leading-normal);
  font-variant-numeric: tabular-nums;
}
.session-stats-group {
  display: inline-flex;
  align-items: center;
  column-gap: var(--space-1);
  white-space: nowrap;
}
.session-stats-sep,
.session-stats-dot {
  color: var(--color-text-faint, var(--color-text-muted));
  opacity: 0.6;
}
</style>