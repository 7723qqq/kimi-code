<script setup lang="ts">
import { Icon, Pill, StatusDot } from '@moonshot-ai/app-ui';

defineProps<{
  icon: string;
  active?: boolean;
  label: string;
  description?: string;
  indicators?: readonly { status: string; count: string | number }[];
}>();

const emit = defineEmits<{ click: [event: MouseEvent] }>();
</script>

<template>
  <Pill
    class="work-pill"
    :active="active"
    :aria-pressed="active"
    :aria-expanded="active"
    :aria-label="label"
    :aria-description="description || undefined"
    :title="description ? `${label} · ${description}` : label"
    @click="emit('click', $event)"
  >
    <Icon :name="icon" size="md" />
    <span class="work-pill__label"><slot /></span>
    <span v-if="$slots.meta" class="work-pill__meta"><slot name="meta" /></span>
    <span
      v-for="item in indicators"
      :key="item.status"
      class="work-pill__indicator"
      aria-hidden="true"
    >
      <StatusDot :status="item.status" size="sm" />
      <span class="work-pill__count">{{ ` ${item.count}` }}</span>
    </span>
  </Pill>
</template>

<style scoped>
.ui-pill.work-pill {
  flex: none;
  gap: var(--space-1-5);
  height: auto;
  min-height: 28px;
  padding: var(--space-1) 10px;
  border-radius: var(--radius-full);
  border-color: color-mix(in srgb, var(--color-line) 50%, transparent);
  background: color-mix(in srgb, var(--color-surface-raised) 90%, var(--color-surface));
  box-shadow: var(--shadow-xs);
  color: var(--color-text);
  font-size: var(--text-sm);
  line-height: 1.3;
  white-space: nowrap;
}
.ui-pill.work-pill :deep(svg) {
  width: var(--p-ic-md);
  height: var(--p-ic-md);
  color: var(--color-text-muted);
}
.ui-pill.work-pill:hover:not(:disabled) {
  border-color: var(--color-line);
  background: var(--color-surface);
}
.ui-pill.work-pill.is-active,
.ui-pill.work-pill.is-active:hover:not(:disabled) {
  border-color: var(--color-accent-bd);
  background: color-mix(in srgb, var(--color-accent) 9%, var(--color-surface-raised));
  color: var(--color-link);
}
.ui-pill.work-pill.is-active :deep(svg) {
  color: inherit;
}
.ui-pill.work-pill:focus-visible {
  box-shadow: var(--p-focus-ring-strong);
}
.work-pill__indicator {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
  color: var(--color-text-muted);
  font-variant-numeric: tabular-nums;
}
.work-pill.pill-collapsed {
  padding-inline: var(--space-1-5);
  gap: var(--space-1);
}
.pill-collapsed .work-pill__label,
.pill-collapsed .work-pill__meta,
.pill-collapsed .work-pill__count {
  display: none;
}
@media (pointer: coarse) {
  .ui-pill.work-pill {
    min-width: var(--touch-target-min);
    min-height: var(--touch-target-min);
    justify-content: center;
  }
}
</style>
