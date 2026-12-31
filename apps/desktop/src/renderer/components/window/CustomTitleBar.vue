<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from 'vue';
import { useI18n } from 'vue-i18n';
import { Icon, IconButton } from '@moonshot-ai/app-ui';
import { useCanaryChannel } from '@moonshot-ai/app-client/composables';
import { useSessionMentions } from '@moonshot-ai/app-core/composables';
import { shortcutTooltip } from '../../composables/useShortcuts';
import { focusLeavesMenu, StandaloneAltTracker } from '../../lib/menuAccess';
import BrandLogo from '../onboarding/BrandLogo.vue';
import DebugMenu from '../DebugMenu.vue';
import UpdateIndicator from '../UpdateIndicator.vue';
import HistoryNavButtons from './HistoryNavButtons.vue';

type MenuId = 'file' | 'edit' | 'view' | 'help';

const props = defineProps<{ sidebarCollapsed: boolean; fullscreen: boolean }>();
const emit = defineEmits<{ toggleSidebar: []; navigate: [direction: 'back' | 'forward'] }>();

const { t } = useI18n();
const canary = useCanaryChannel();
const { sessionMentions } = useSessionMentions();
const sidebarToggleTooltip = computed(() =>
  shortcutTooltip(
    props.sidebarCollapsed ? t('sidebar.expandSidebar') : t('sidebar.collapseSidebar'),
    'toggleSidebar',
  ),
);
const openMenu = ref<MenuId | null>(null);
const menuExpanded = ref(false);
const menuHost = ref<HTMLElement>();
const menuToggle = ref<HTMLButtonElement>();
function dismissMenu(event: Event): void {
  if (event.target instanceof Node && !menuHost.value?.contains(event.target)) menuExpanded.value = false;
}
function toggleMenu(): void {
  menuExpanded.value = !menuExpanded.value;
  if (menuExpanded.value) {
    menuAccessOrigin = menuToggle.value ?? null;
    void nextTick(() => triggers.value.file?.focus());
  }
}
const triggers = ref<Partial<Record<MenuId, HTMLButtonElement>>>({});
const menus: MenuId[] = ['file', 'edit', 'view', 'help'];
let popupRequest = 0;
let menuAccessOrigin: HTMLElement | null = null;
const standaloneAlt = new StandaloneAltTracker();
const labels = computed<Record<MenuId, string>>(() => ({
  file: t('app.menuFile'),
  edit: t('app.menuEdit'),
  view: t('app.menuView'),
  help: t('app.menuHelp'),
}));

function bridge(): {
  popupWindowsMenu?: (request: {
    id: MenuId;
    x: number;
    y: number;
  }) => Promise<{ opened: boolean }>;
} | undefined {
  return (window as typeof window & { kimiDesktop?: ReturnType<typeof bridge> }).kimiDesktop;
}

async function popup(id: MenuId): Promise<void> {
  const button = triggers.value[id];
  const popupMenu = bridge()?.popupWindowsMenu;
  if (!button || !popupMenu) return;
  menuExpanded.value = true;
  await nextTick();
  const rect = button.getBoundingClientRect();
  const request = ++popupRequest;
  openMenu.value = id;
  try {
    await popupMenu({ id, x: rect.left, y: rect.bottom });
  } finally {
    if (request === popupRequest) {
      openMenu.value = null;
      menuExpanded.value = false;
    }
  }
}

function setTrigger(id: MenuId, element: unknown): void {
  if (element instanceof HTMLButtonElement) triggers.value[id] = element;
}

function isMenuTrigger(element: unknown): element is HTMLButtonElement {
  return element instanceof HTMLButtonElement && Object.values(triggers.value).includes(element);
}

function rememberMenuAccessOrigin(element: unknown = document.activeElement): void {
  if (element instanceof HTMLElement && !isMenuTrigger(element)) {
    menuAccessOrigin = element;
  }
}

function restoreMenuAccessOrigin(): void {
  menuExpanded.value = false;
  const origin = menuAccessOrigin;
  menuAccessOrigin = null;
  if (origin?.isConnected) origin.focus({ preventScroll: true });
}

function onTriggerFocus(event: FocusEvent): void {
  rememberMenuAccessOrigin(event.relatedTarget);
}

function onMenuFocusout(event: FocusEvent): void {
  if (focusLeavesMenu(event.relatedTarget, Object.values(triggers.value))) {
    menuAccessOrigin = null;
  }
}

function onKeydown(event: KeyboardEvent, id: MenuId): void {
  if (event.key === 'Escape') {
    event.preventDefault();
    restoreMenuAccessOrigin();
    return;
  }
  const index = menus.indexOf(id);
  if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') {
    event.preventDefault();
    const delta = event.key === 'ArrowLeft' ? -1 : 1;
    const next = menus[(index + delta + menus.length) % menus.length];
    if (next) triggers.value[next]?.focus();
    return;
  }
  if (event.key === 'ArrowDown' || event.key === 'Enter' || event.key === ' ') {
    event.preventDefault();
    restoreMenuAccessOrigin();
    void popup(id);
  }
}

function onWindowKeydown(event: KeyboardEvent): void {
  standaloneAlt.keydown(event);
  if (event.defaultPrevented) return;
  if (event.key === 'Alt') {
    if (!event.ctrlKey && !event.metaKey && !event.shiftKey) event.preventDefault();
    return;
  }
  if (event.key === 'Escape' && (menuAccessOrigin || isMenuTrigger(document.activeElement))) {
    event.preventDefault();
    restoreMenuAccessOrigin();
    return;
  }
  if (!event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
  const id = ({ f: 'file', e: 'edit', v: 'view', h: 'help' } as const)[event.key.toLowerCase() as 'f'];
  if (id) {
    event.preventDefault();
    restoreMenuAccessOrigin();
    void popup(id);
  }
}

function onWindowKeyup(event: KeyboardEvent): void {
  const enterMenuAccess = standaloneAlt.keyup(event);
  if (!enterMenuAccess || event.defaultPrevented || event.ctrlKey || event.metaKey || event.shiftKey) return;
  event.preventDefault();
  if (menuAccessOrigin || isMenuTrigger(document.activeElement)) {
    restoreMenuAccessOrigin();
  } else {
    rememberMenuAccessOrigin();
    menuExpanded.value = true;
    void nextTick(() => triggers.value.file?.focus());
  }
}

onMounted(() => {
  document.addEventListener('pointerdown', dismissMenu, true);
  document.addEventListener('focusin', dismissMenu);
  window.addEventListener('keydown', onWindowKeydown);
  window.addEventListener('keyup', onWindowKeyup);
});
onBeforeUnmount(() => {
  document.removeEventListener('pointerdown', dismissMenu, true);
  document.removeEventListener('focusin', dismissMenu);
  window.removeEventListener('keydown', onWindowKeydown);
  window.removeEventListener('keyup', onWindowKeyup);
});
</script>

<template>
  <header class="custom-titlebar" :class="{ 'is-fullscreen': fullscreen }" aria-label="Kimi Code">
    <div ref="menuHost" class="custom-titlebar-safe">
      <button ref="menuToggle" class="custom-titlebar-brand" type="button" :aria-label="t('app.applicationMenu')" :title="t('app.applicationMenu')" :aria-expanded="menuExpanded" @click="toggleMenu">
        <BrandLogo :size="32" variant="theme" :canary="canary.isCanaryBuild.value" />
        <span>Kimi Code</span>
      </button>
      <IconButton
        class="custom-sidebar-toggle"
        size="sm"
        :label="sidebarCollapsed ? t('sidebar.expandSidebar') : t('sidebar.collapseSidebar')"
        :tooltip="sidebarToggleTooltip.text"
        :keys="sidebarToggleTooltip.keys"
        @click="emit('toggleSidebar')"
      >
        <Icon :name="sidebarCollapsed ? 'panel-expand' : 'panel-collapse'" />
      </IconButton>
      <nav v-show="menuExpanded" class="custom-menubar" :aria-label="t('app.applicationMenu')" @focusout="onMenuFocusout" @keydown.esc="restoreMenuAccessOrigin">
        <HistoryNavButtons v-if="sessionMentions" class="custom-history-nav" @navigate="emit('navigate', $event)" />
        <button
          v-for="id in menus"
          :key="id"
          :ref="(element) => setTrigger(id, element)"
          type="button"
          aria-haspopup="menu"
          :aria-expanded="openMenu === id"
          @mousedown.prevent
          @click="popup(id)"
          @mouseenter="openMenu !== null && openMenu !== id && popup(id)"
          @focus="onTriggerFocus"
          @keydown="onKeydown($event, id)"
        >
          {{ labels[id] }}
        </button>
        <DebugMenu class="custom-update" />
        <UpdateIndicator class="custom-update" />
      </nav>
    </div>
  </header>
</template>

<style scoped>
.custom-titlebar {
  position: absolute;
  inset: 0 auto auto 0;
  width: var(--brand-width);
  z-index: var(--z-dropdown);
  height: var(--panel-head-h);
  background: transparent;
  -webkit-app-region: drag;
  user-select: none;
}
.custom-titlebar-safe {
  width: 100%;
  height: 100%;
  justify-content: space-between;
  padding-right: var(--space-3);
  display: flex;
  align-items: center;
  min-width: 0;
  padding-left: var(--space-3);
  box-sizing: border-box;
}
.custom-titlebar.is-fullscreen .custom-titlebar-safe {
  width: 100%;
  height: 100%;
  margin-left: 0;
}
.custom-titlebar-brand {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  flex: none;
  color: var(--color-text);
  background: transparent;
  border: 0;
  border-radius: var(--radius-sm);
  padding: 2px;
  font: 650 19px/1.2 var(--font-ui);
  letter-spacing: -0.65px;
  cursor: pointer;
  -webkit-app-region: no-drag;
}
.custom-titlebar-brand :deep(.brand-logo) { border: 0; transform: scale(1.1); }
.custom-titlebar-brand :deep(.bl-tile) { visibility: hidden; }
.custom-titlebar-brand:hover, .custom-titlebar-brand[aria-expanded='true'] { background: var(--dim); }
.custom-titlebar-brand:focus-visible { outline: 2px solid var(--accent); }
:global(.app:is(.left-drawer, .sidebar-collapsed) .custom-titlebar-brand span) { display: none; }
:global(.app:is(.left-drawer, .sidebar-collapsed) .custom-titlebar-safe) { padding-inline: 6px; }
.custom-sidebar-toggle {
  flex: none;
  margin-left: var(--space-2);
  -webkit-app-region: no-drag;
}
.custom-history-nav {
  flex: none;
}
.custom-menubar {
  position: absolute;
  left: 8px;
  top: calc(100% - 4px);
  display: flex;
  align-items: stretch;
  flex-direction: column;
  width: min(210px, calc(100vw - 16px));
  max-height: calc(100dvh - var(--panel-head-h) - 8px);
  overflow-y: auto;
  border: 1px solid var(--line);
  border-radius: 12px;
  background: var(--bg);
  padding: 6px;
  box-shadow: var(--sheet);
  -webkit-app-region: no-drag;
}
.custom-update {
  margin-left: var(--space-2);
  -webkit-app-region: no-drag;
}
.custom-menubar button {
  height: calc(var(--titlebar-height) - 2 * var(--space-1));
  padding: 0 var(--space-3);
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--color-text-muted);
  font: inherit;
  font-size: var(--text-sm);
  cursor: pointer;
}
.custom-menubar button:hover,
.custom-menubar button[aria-expanded='true'] {
  background: var(--color-hover);
  color: var(--color-text);
}
.custom-menubar button:focus-visible {
  outline: none;
  box-shadow: var(--p-focus-ring);
}
@media (forced-colors: active) {
  .custom-menubar button:hover,
  .custom-menubar button[aria-expanded='true'] {
    outline: medium solid Highlight;
  }
}
</style>
