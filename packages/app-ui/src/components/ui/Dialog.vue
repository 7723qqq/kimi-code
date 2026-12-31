<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch, type StyleValue } from 'vue';
import { useKimiI18n } from '@moonshot-ai/app-i18n';
import { pushDialog, removeDialog, topDialogId } from '../../composables/dialogStack';
import IconButton from './IconButton.vue';
import Icon from './Icon.vue';

const props = withDefaults(defineProps<{
  open: boolean;
  title?: string;
  ariaLabel?: string;
  description?: string;
  closeOnOverlay?: boolean;
  closeOnEsc?: boolean;
  forwardEsc?: boolean;
  size?: 'sm' | 'md' | 'lg' | 'xl';
  panelClass?: string;
  panelStyle?: StyleValue;
  height?: 'auto' | 'fixed';
  padded?: boolean;
  hideClose?: boolean;
  level?: 'raised' | 'grouped';
  initialFocus?: HTMLElement | string | (() => HTMLElement | null | undefined);
  focusOnOpen?: boolean;
  topmost?: boolean;
}>(), {
  closeOnOverlay: true,
  closeOnEsc: true,
  size: 'md',
  height: 'auto',
  padded: true,
  level: 'raised',
  focusOnOpen: true,
});

const emit = defineEmits<{
  'update:open': [value: boolean];
  close: [];
}>();

const { t } = useKimiI18n();

const overlay = ref<HTMLElement | null>(null);
const panel = ref<HTMLElement | null>(null);
let previouslyFocused: Element | null = null;

const dialogId = Symbol('kimi-dialog');
const isTop = computed(() => topDialogId.value === dialogId);

defineExpose({ isTop });

const FOCUSABLE =
  'a[href], button:not([disabled]), textarea:not([disabled]), input:not([disabled]), select:not([disabled]), [tabindex]:not([tabindex="-1"])';

function close() {
  emit('update:open', false);
  emit('close');
}

function focusables(): HTMLElement[] {
  return panel.value ? Array.from(panel.value.querySelectorAll<HTMLElement>(FOCUSABLE)) : [];
}

function resolveInitialFocus(): HTMLElement | null {
  const { initialFocus } = props;
  if (!initialFocus) return null;
  if (typeof initialFocus === 'function') {
    return initialFocus() ?? null;
  }
  if (typeof initialFocus === 'string') {
    return panel.value?.querySelector<HTMLElement>(initialFocus) ?? null;
  }
  return panel.value?.contains(initialFocus) ? initialFocus : null;
}

function onKeydown(event: KeyboardEvent) {
  if (!props.open || !isTop.value) return;
  if (event.key === 'Escape') {
    if (props.forwardEsc) return;
    event.preventDefault();
    event.stopPropagation();
    if (props.closeOnEsc) close();
    return;
  }
  if (event.key !== 'Tab') return;
  const list = focusables();
  const first = list[0];
  const last = list[list.length - 1];
  if (!first || !last) {
    event.preventDefault();
    panel.value?.focus();
    return;
  }
  const active = document.activeElement;
  const inside = active instanceof Node && panel.value?.contains(active) === true;
  if (!inside) {
    event.preventDefault();
    (event.shiftKey ? last : first).focus();
    return;
  }
  if (event.shiftKey && (active === first || active === panel.value)) {
    event.preventDefault();
    last.focus();
  } else if (!event.shiftKey && active === last) {
    event.preventDefault();
    first.focus();
  }
}

function onOverlayKeydown(event: KeyboardEvent) {
  onKeydown(event);
}

function onWindowKeydown(event: KeyboardEvent) {
  if (overlay.value && event.target instanceof Node && overlay.value.contains(event.target)) return;
  onKeydown(event);
}

let overlayMouseDown = false;
function onOverlayMouseDown(event: MouseEvent) {
  overlayMouseDown = event.target === event.currentTarget;
}
function onOverlayClick(event: MouseEvent) {
  if (props.closeOnOverlay && overlayMouseDown && event.target === event.currentTarget) close();
  overlayMouseDown = false;
}

watch(
  () => props.open,
  async (isOpen) => {
    if (isOpen) {
      pushDialog(dialogId, props.topmost);
      previouslyFocused = document.activeElement;
      if (props.focusOnOpen) {
        await nextTick();
        if (!props.open) return;
        const initial = resolveInitialFocus();
        const list = focusables();
        (initial ?? list[0] ?? panel.value)?.focus({ preventScroll: true });
      }
    } else {
      removeDialog(dialogId);
      if (previouslyFocused instanceof HTMLElement) {
        const restoreTo = previouslyFocused;
        previouslyFocused = null;
        await nextTick();
        if (!props.open && restoreTo.isConnected) restoreTo.focus({ preventScroll: true });
      }
    }
  },
  { immediate: true },
);

if (typeof window !== 'undefined') {
  window.addEventListener('keydown', onWindowKeydown);
}
onBeforeUnmount(() => {
  if (typeof window !== 'undefined') window.removeEventListener('keydown', onWindowKeydown);
  if (props.open) {
    removeDialog(dialogId);
    if (previouslyFocused instanceof HTMLElement) {
      const restoreTo = previouslyFocused;
      void nextTick(() => {
        if (restoreTo.isConnected) restoreTo.focus({ preventScroll: true });
      });
    }
  }
});
</script>

<template>
  <Teleport to="body">
    <div v-if="open" ref="overlay" class="ui-dialog__overlay" :class="{ 'ui-dialog__overlay--topmost': topmost }" @keydown="onOverlayKeydown" @mousedown="onOverlayMouseDown" @click="onOverlayClick">
      <div
        ref="panel"
        class="ui-dialog"
        data-testid="dialog"
        :class="[`ui-dialog--${size}`, panelClass, { 'ui-dialog--flush': !padded, 'ui-dialog--fixed-height': height === 'fixed', 'ui-dialog--grouped': level === 'grouped' }]"
        :style="panelStyle"
        role="dialog"
        :aria-modal="isTop"
        :aria-label="ariaLabel ?? title"
        :inert="!isTop"
        tabindex="-1"
      >
        <div v-if="title || $slots.head" class="ui-dialog__head">
          <slot name="head">
            <div class="ui-dialog__titles">
              <div v-if="title" class="ui-dialog__title" data-testid="dialogTitle">{{ title }}</div>
              <div v-if="description" class="ui-dialog__desc">{{ description }}</div>
            </div>
          </slot>
          <IconButton v-if="!hideClose" class="ui-dialog__close" size="sm" :label="t('common.close')" :tooltip="t('common.close')" @click="close">
            <Icon name="close" size="md" />
          </IconButton>
        </div>
        <div class="ui-dialog__body" data-testid="body"><slot /></div>
        <div v-if="$slots.foot" class="ui-dialog__foot"><slot name="foot" /></div>
      </div>
    </div>
  </Teleport>
</template>

<style scoped>
.ui-dialog__overlay {
  position: fixed;
  inset: 0;
  z-index: var(--z-modal);
  display: flex;
  align-items: center;
  justify-content: center;
  padding: var(--space-6);
  background: var(--color-scrim);
  animation: kimi-dialog-overlay-in var(--duration-base) var(--ease-out);
}
.ui-dialog__overlay--topmost { z-index: var(--z-max); }
@keyframes kimi-dialog-overlay-in {
  from { opacity: 0; }
  to { opacity: 1; }
}
.ui-dialog {
  /* 基准对话框档（workbench.html:16）：默认 540px、圆角 18px、max-height 88dvh。 */
  max-height: min(88dvh, calc(100vh - var(--space-8) * 2));
  display: flex;
  flex-direction: column;
  background: var(--color-surface-raised);
  border: var(--p-hairline) solid var(--color-line);
  border-radius: var(--radius-xl);
  box-shadow: var(--sheet);
  outline: none;
  overflow: hidden;
  animation: kimi-card-in var(--duration-slow) var(--ease-out);
}
.ui-dialog--sm { width: min(360px, 100%); }
.ui-dialog--md { width: min(540px, 100%); }
.ui-dialog--lg { width: min(640px, 100%); }
/* 基准 dialog.wide：min(900px, 95vw)。 */
.ui-dialog--xl { width: min(900px, 95vw); }
.ui-dialog--fixed-height { height: min(680px, calc(100vh - var(--space-8) * 2)); }
.ui-dialog--grouped { background: var(--color-bg); }
.ui-dialog--flush .ui-dialog__body { padding: 0; }
.ui-dialog__head {
  display: flex;
  align-items: flex-start;
  gap: var(--space-3);
  /* 基准粘性头：13px 20px / 16px / 下边框 / sticky + 不透明底。 */
  padding: 13px 20px;
  border-bottom: var(--p-hairline) solid var(--color-line);
  position: sticky;
  top: 0;
  z-index: 1;
  background: var(--color-surface-raised);
  flex: none;
}
.ui-dialog--grouped .ui-dialog__head { background: var(--color-bg); }
.ui-dialog__titles { flex: 1; min-width: 0; }
.ui-dialog__title {
  font-size: 16px;
  font-weight: 500;
  color: var(--color-text);
  line-height: var(--leading-tight);
  overflow-wrap: anywhere;
}
.ui-dialog__desc { margin-top: 4px; font-size: var(--text-base); color: var(--color-text-muted); }
.ui-dialog__close { flex: none; margin-top: -2px; }
/* 基准 #body：18px 22px 22px（≤640 14px）。 */
.ui-dialog__body { flex: 1; min-height: 0; padding: 18px 22px 22px; color: var(--color-text); overflow: auto; }
.ui-dialog__foot {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: var(--space-2);
  padding: 14px var(--dialog-pad-x) var(--dialog-pad-x);
}

@media (max-width: 640px) {
  .ui-dialog__overlay {
    align-items: flex-end;
    padding: 0;
    top: var(--app-top, 0px);
    bottom: auto;
    height: 100vh;
    height: 100dvh;
    height: var(--app-height, 100dvh);
  }
  .ui-dialog {
    width: 100%;
    max-width: 100%;
    max-height: calc(var(--app-height, 100dvh) * 0.86);
    border-right: none;
    border-bottom: none;
    border-left: none;
    border-radius: var(--radius-xl) var(--radius-xl) 0 0;
    padding-bottom: var(--safe-bottom, 0px);
    animation: ui-dialog-sheet-up var(--duration-slow) var(--ease-out);
  }
  .ui-dialog--fixed-height {
    height: calc(var(--app-height, 100dvh) * 0.86);
  }
  /* 基准 ≤640：#body{padding:14px} */
  .ui-dialog__body { padding: 14px; }
  .ui-dialog__head { padding: 13px 14px; }
}
@keyframes ui-dialog-sheet-up {
  from { transform: translateY(101%); }
  to { transform: translateY(0); }
}
</style>
