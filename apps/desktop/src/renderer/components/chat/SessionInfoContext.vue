<script setup lang="ts">
import { computed, ref } from 'vue';
import { useI18n } from 'vue-i18n';
import { Icon } from '@moonshot-ai/app-ui';
import {
  ContextSummaryBody,
  resolveContextUsageParts,
  type CompactPhase,
} from '@moonshot-ai/app-components/support';
import type { SessionContextInfoState } from '@moonshot-ai/app-client/stores';

const props = withDefaults(defineProps<{
  state?: SessionContextInfoState;
  modelId?: string;
  ctxUsed?: number;
  ctxMax?: number;
  loopControl?: unknown;
  canCompact?: boolean;
  compactPhase?: CompactPhase;
  floating?: boolean;
}>(), {
  canCompact: false,
  compactPhase: 'idle',
});

const emit = defineEmits<{
  compact: [];
  openContext: [];
}>();

const { t } = useI18n();
const expanded = ref(!props.floating);
const showSummary = computed(() => props.floating || expanded.value);

const snapshot = computed(() => props.state?.value ?? null);
const loading = computed(() => props.state?.status === 'loading');
const error = computed(() => props.state?.status === 'error' ? props.state.message : '');

const usageParts = computed(() =>
  resolveContextUsageParts(snapshot.value, props.ctxUsed, props.ctxMax, props.loopControl, {
    used: (n) => t('inspector.usedAmount', { n }),
    usedShare: (pct) => t('inspector.usedShare', { pct }),
    total: (n) => t('inspector.totalAmount', { n }),
  }),
);
</script>

<template>
  <section class="si-context" :class="{ 'is-collapsed': !expanded }">
    <button class="sic-heading" type="button" :aria-expanded="expanded" @click="expanded = !expanded">
      <Icon name="histogram" size="sm" />
      <span class="sic-title">{{ t('inspector.title') }}</span>
      <span v-if="usageParts" class="sic-usage">
        <span>{{ usageParts.used }}</span>
        <span v-if="usageParts.detail">{{ usageParts.detail }}</span>
      </span>
      <Icon class="sic-chevron" :class="{ collapsed: !expanded }" name="chevron-down" size="sm" />
    </button>

    <ContextSummaryBody
      v-if="showSummary"
      :snapshot="snapshot"
      :model-id="modelId"
      :ctx-used="ctxUsed"
      :ctx-max="ctxMax"
      :loop-control="loopControl"
      :loading="loading"
      :error="error"
      :can-compact="canCompact"
      :compact-phase="compactPhase"
      @compact="emit('compact')"
    />
    <div v-if="showSummary" class="sic-actions">
      <button type="button" class="sic-action" @click="emit('openContext')">{{ t('inspector.sessionInfo.viewContext') }}</button>
    </div>
  </section>
</template>

<style scoped>
.si-context {
  position: relative;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  padding: var(--space-2) var(--space-3) var(--space-3);
  border: var(--p-hairline) solid var(--color-line);
  border-radius: var(--radius-md);
  background: var(--color-surface);
}
.si-context.is-collapsed {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
}
.is-collapsed .sic-heading, .is-collapsed :deep(.ctx-summary-body) { grid-column: 1 / -1; }
.is-collapsed :deep(.ctx-summary) { display: contents; }
.is-collapsed :deep(.ctx-role-list), .is-collapsed :deep(.ctx-capacity-list), .is-collapsed :deep(.ctx-details) { display: none; }
.is-collapsed .sic-actions { grid-area: 3 / 1; }
.is-collapsed :deep(.ctx-summary-actions) { grid-area: 3 / 2; }
.is-collapsed .sic-action, .is-collapsed :deep(.ctx-summary-btn) {
  width: 100%;
  height: auto;
  min-height: 30px;
  border: var(--p-hairline) solid var(--color-line);
  border-radius: var(--radius-sm);
  background: var(--color-bg);
}
.is-collapsed :deep(.ctx-summary-btn:hover:not(:disabled)) { background: var(--color-hover); }
.sic-heading {
  width: 100%;
  min-width: 0;
  min-height: 32px;
  display: flex;
  align-items: center;
  gap: var(--space-2);
  padding: 0;
  border: 0;
  border-radius: var(--radius-xs);
  background: transparent;
  color: var(--color-text);
  font-family: var(--font-ui);
  font-size: var(--text-xs);
  font-weight: var(--weight-medium);
  text-align: left;
  cursor: pointer;
}
.sic-heading:focus-visible { outline: none; box-shadow: var(--p-focus-ring); }
.sic-title {
  flex: 1 1 auto;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.sic-usage {
  flex: none;
  color: var(--color-text-muted);
  font-weight: var(--weight-regular);
  font-variant-numeric: proportional-nums;
  white-space: nowrap;
}
.sic-chevron {
  flex: none;
  color: var(--color-text-faint);
  transition: transform var(--duration-fast) var(--ease-out);
}
.sic-chevron.collapsed {
  transform: rotate(-90deg);
}
.sic-actions {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-1);
}
.sic-action {
  min-height: 26px;
  padding: 4px var(--space-2);
  border: var(--p-hairline) solid var(--color-line);
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--color-text);
  font-family: var(--font-ui);
  font-size: var(--text-xs);
  cursor: pointer;
}
.sic-action:hover { background: var(--color-hover); }
.sic-action:focus-visible { outline: none; box-shadow: var(--p-focus-ring); }
</style>
