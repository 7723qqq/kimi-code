<script setup lang="ts">
import { watch } from 'vue';
import { useI18n } from 'vue-i18n';
import { useResizable } from '@moonshot-ai/app-client/composables';
import { resizeHandleStep } from '../../lib/resizeSteps';

const props = withDefaults(
  defineProps<{
    storageKey: string;
    defaultHeight: number;
    min: number;
    max: number;
    ariaLabel?: string;
    applyLive?: (height: number) => void;
  }>(),
  {},
);

const emit = defineEmits<{
  'update:height': [height: number];
  'update:dragging': [dragging: boolean];
}>();

const { t } = useI18n();

const { width: height, dragging, cursor, setWidth, onPointerDown } = useResizable({
  storageKey: props.storageKey,
  defaultWidth: props.defaultHeight,
  min: props.min,
  max: () => props.max,
  axis: 'y',
  reverse: true,
  applyLive: props.applyLive,
});

emit('update:height', height.value);
watch(height, (h) => emit('update:height', h));
watch(dragging, (d) => emit('update:dragging', d));

function onKeydown(event: KeyboardEvent): void {
  if (event.key === 'Home') {
    event.preventDefault();
    setWidth(props.min);
    return;
  }
  if (event.key === 'End') {
    event.preventDefault();
    setWidth(props.max);
    return;
  }
  if (event.key !== 'ArrowUp' && event.key !== 'ArrowDown') return;
  event.preventDefault();
  const step = (event.key === 'ArrowUp' ? 1 : -1) * resizeHandleStep(event.shiftKey);
  setWidth(height.value + step);
}

function onDoubleClick(): void {
  setWidth(props.defaultHeight);
}
</script>

<template>
  <div
    class="trh"
    data-testid="termGrip"
    :class="{ dragging }"
    :style="{ cursor }"
    role="separator"
    aria-orientation="horizontal"
    :aria-label="ariaLabel ?? t('layout.resizeHandleAria')"
    :aria-valuenow="Math.round(height)"
    :aria-valuemin="min"
    :aria-valuemax="max"
    :aria-valuetext="t('terminal.resizeValueText', { height: Math.round(height) })"
    tabindex="0"
    @pointerdown="onPointerDown"
    @keydown="onKeydown"
    @dblclick="onDoubleClick"
  >
    <span class="trh-bar" aria-hidden="true"></span>
  </div>
</template>

<style scoped>
.trh {
  height: 12px;
  flex: none;
  position: relative;
  display: grid;
  place-items: center;
  background: var(--color-sidebar-bg);
  touch-action: none;
  user-select: none;
  margin: calc(var(--space-05) * -1) 0;
  z-index: var(--z-dropdown);
}
.trh-bar {
  width: 46px;
  height: 3px;
  border-radius: 3px;
  background: color-mix(in oklch, var(--muted) 45%, transparent);
  transition: background var(--duration-fast) var(--ease-out), width var(--duration-fast) var(--ease-out);
}
.trh:is(:hover, :focus-visible, .dragging) .trh-bar {
  width: 62px;
  background: var(--color-accent);
}
.trh:focus-visible {
  outline: none;
  box-shadow: var(--p-focus-ring);
}
</style>
