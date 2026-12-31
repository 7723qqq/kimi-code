<script setup lang="ts">
import { computed, ref } from 'vue';
import { useI18n } from 'vue-i18n';
import { useResizable } from '@moonshot-ai/app-client/composables';
import ResizeHandle from './ResizeHandle.vue';
import { resizeHandleStep } from './lib/resizeSteps';
import type { FileTreePosition } from './composables/useFileTreePosition';

export type FileTreeFramePosition = FileTreePosition | 'left' | 'right';

const { t } = useI18n();

const props = withDefaults(defineProps<{ position?: FileTreeFramePosition }>(), { position: 'top' });
const emit = defineEmits<{ 'update:width': [width: number] }>();

const TREE_HEIGHT_KEY = 'kimi-web.file-tree-height';
const DEFAULT_HEIGHT = 224;
const MIN_HEIGHT = 120;
const MAX_HEIGHT = 420;

const TREE_WIDTH_KEY = 'kimi-web.file-tree-width';

function cssWidthToken(name: string, fallback: number): number {
  if (typeof document === 'undefined' || typeof getComputedStyle !== 'function') return fallback;
  const parsed = Number.parseFloat(getComputedStyle(document.documentElement).getPropertyValue(name));
  return Number.isFinite(parsed) && parsed > 0 ? parsed : fallback;
}

const DEFAULT_WIDTH = cssWidthToken('--file-tree-panel-w', 224);
const MIN_WIDTH = cssWidthToken('--file-tree-panel-min-w', 160);
const MAX_WIDTH = cssWidthToken('--file-tree-panel-max-w', 400);

const isHorizontal = computed(() => props.position === 'left' || props.position === 'right');
const width = ref(DEFAULT_WIDTH);

function setWidth(next: number): void {
  width.value = next;
  emit('update:width', next);
}

const {
  width: height,
  dragging,
  cursor,
  setWidth: setHeight,
  onPointerDown,
} = useResizable({
  storageKey: TREE_HEIGHT_KEY,
  defaultWidth: DEFAULT_HEIGHT,
  min: MIN_HEIGHT,
  max: MAX_HEIGHT,
  reverse: () => props.position === 'bottom',
  axis: 'y',
});

function onKeydown(event: KeyboardEvent): void {
  if (event.key !== 'ArrowUp' && event.key !== 'ArrowDown') return;
  event.preventDefault();
  const dir = event.key === 'ArrowDown' ? 1 : -1;
  const sign = props.position === 'bottom' ? -dir : dir;
  setHeight(height.value + sign * resizeHandleStep(event.shiftKey));
}
</script>

<template>
  <aside
    v-if="isHorizontal"
    class="fts-frame"
    :class="`fts-frame--${position}`"
    :style="{ width: `${width}px` }"
  >
    <ResizeHandle
      class="fts-frame-resize fts-frame-resize--horizontal"
      :storage-key="TREE_WIDTH_KEY"
      :default-width="DEFAULT_WIDTH"
      :min="MIN_WIDTH"
      :max="MAX_WIDTH"
      :reverse="position === 'right'"
      :aria-label="t('fileTree.resize')"
      @update:width="setWidth"
    />
    <div class="fts-frame-body">
      <slot />
    </div>
  </aside>
  <aside v-else class="fts-frame" :class="`fts-frame--${position}`" :style="{ height: `${height}px` }">
    <div
      class="fts-frame-resize"
      :class="{ dragging }"
      :style="{ cursor }"
      role="separator"
      aria-orientation="horizontal"
      :aria-label="t('fileTree.resizeHeight')"
      :aria-valuenow="Math.round(height)"
      :aria-valuemin="MIN_HEIGHT"
      :aria-valuemax="MAX_HEIGHT"
      tabindex="0"
      @pointerdown="onPointerDown"
      @keydown="onKeydown"
    >
      <span class="fts-frame-bar" aria-hidden="true" />
    </div>
    <div class="fts-frame-body">
      <slot />
    </div>
  </aside>
</template>

<style scoped>
.fts-frame {
  position: relative;
  flex: none;
  min-height: 0;
  display: flex;
  flex-direction: column;
}

.fts-frame--top {
  border-bottom: var(--p-hairline) solid var(--color-line);
}

.fts-frame--bottom {
  border-top: var(--p-hairline) solid var(--color-line);
}

.fts-frame--left {
  border-right: var(--p-hairline) solid var(--color-line);
}

.fts-frame--right {
  border-left: var(--p-hairline) solid var(--color-line);
}

.fts-frame-resize {
  position: relative;
  flex: none;
  height: 4px;
  margin: -2px 0;
  background: transparent;
  touch-action: none;
  z-index: var(--z-dropdown);
}

.fts-frame-resize--horizontal {
  position: absolute;
  top: 0;
  bottom: 0;
  height: auto;
  margin: 0;
}

.fts-frame--left > .fts-frame-resize--horizontal {
  right: 0;
}

.fts-frame--right > .fts-frame-resize--horizontal {
  left: 0;
}

.fts-frame--bottom > .fts-frame-resize {
  order: -1;
}

.fts-frame-bar {
  position: absolute;
  inset: 1px 0;
  background: transparent;
  transition: background 0.12s;
}

.fts-frame-resize:hover .fts-frame-bar {
  background: var(--color-selected);
}

.fts-frame-resize.dragging .fts-frame-bar {
  background: var(--color-line-strong);
}

.fts-frame-resize:focus-visible {
  outline: none;
  box-shadow: var(--p-focus-ring);
}

.fts-frame-body {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
</style>
