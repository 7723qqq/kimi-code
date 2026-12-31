<script setup lang="ts">
import { computed, nextTick, onUnmounted, ref, useId, watch } from 'vue';
import { useI18n } from 'vue-i18n';
import { Icon, IconButton, Menu, MenuItem } from '@moonshot-ai/app-ui';
import { selectTerminalRuntime, type TerminalProfile } from '../../../shared/terminal-activity';
import type { BrowserOverlayMenuItem } from '../../../shared/browser-overlay';
import { useNativeTerminal, type NativeTerminalTab } from '../../composables/useNativeTerminal';
import { registerBrowserOverlayMenu } from '../../lib/browserOverlayMenu';
import { useTerminalDockHost } from './terminalDock';

const props = defineProps<{ tab: NativeTerminalTab | null; side?: boolean }>();
const emit = defineEmits<{ create: [profile?: TerminalProfile] }>();
const { t } = useI18n();
const store = useNativeTerminal();
const dock = useTerminalDockHost();
const menu = ref<{ el: HTMLElement | undefined } | null>(null);
const trigger = ref<HTMLElement | null>(null);
const localOpen = ref(false);
const position = ref({ left: '0px', top: '0px' });
const limit = 32;
const full = computed(() => store.allTabs.value.filter(tab => tab.status === 'running').length >= limit);
const newLabel = computed(() => full.value ? t('terminal.newTabLimit', { max: limit }) : t('terminal.newTab'));
const profiles = computed(() => {
  const catalog = store.runtimes.value;
  if (!catalog || props.tab?.ssh) return [];
  const preferred = selectTerminalRuntime(catalog, store.preferences.value.profile);
  return catalog.runtimes.filter(runtime => runtime.shell !== 'default' || !catalog.windows || runtime === preferred ||
    !catalog.runtimes.some(other => other !== runtime && other.path === runtime.path))
    .map(runtime => ({
      id: `${runtime.source}.${runtime.shell}`,
      profile: { shell: runtime.shell, source: runtime.source, exact: true },
      label: runtime.shell === 'default' ? t('terminal.loginShell', { name: runtime.name }) : runtime.name,
      description: runtime.version ?? (runtime.shell === 'default' ? '' : t('terminal.unknownVersion')),
      selected: runtime === preferred,
    }));
});
const items = computed(() => {
  const rows: BrowserOverlayMenuItem[] = [];
  if (props.tab?.ssh) rows.push({ kind: 'note', id: 'remote', label: t('terminal.remoteHint') });
  else if (store.runtimeError.value) rows.push({ kind: 'note', id: 'error', label: t('terminal.probeFailed') });
  else if (!store.runtimes.value) rows.push({ kind: 'note', id: 'loading', label: store.loadingRuntimes.value ? t('terminal.detecting') : t('terminal.unavailable') });
  for (const source of ['internal', 'system'] as const) {
    const group = profiles.value.filter(item => item.profile.source === source);
    if (group.length === 0) continue;
    rows.push({ kind: 'section', id: source, label: source === 'internal' ? t('terminal.internalGroup') : t('terminal.systemGroup') });
    for (const { id, label, description, selected } of group) {
      rows.push({ kind: 'item', id, label, description, icon: 'terminal', selected, disabled: full.value });
    }
  }
  if (dock) {
    rows.push({ kind: 'separator' });
    rows.push({ kind: 'item', id: 'settings', label: t('terminal.settings'), icon: 'settings' });
  }
  return rows;
});

const overlay = registerBrowserOverlayMenu({
  id: `terminal-profiles.${useId()}`,
  items: () => items.value,
  placement: props.side ? 'bottom-start' : 'top-start',
  width: 272,
  onSelect: select,
});
const expanded = computed(() => overlay.open.value || localOpen.value);
watch(items, () => {
  if (overlay.open.value) overlay.refresh();
  if (localOpen.value) void nextTick(positionMenu);
});
watch([store.currentKey, store.open, () => props.tab?.id], () => closeMenu());

function closeMenu(restore = false): void {
  if (overlay.open.value) overlay.close({ refocus: restore });
  localOpen.value = false;
  window.removeEventListener('pointerdown', outside, true);
  window.removeEventListener('resize', positionMenu);
  if (restore) trigger.value?.focus();
}
onUnmounted(() => closeMenu());

function select(id: string): void {
  closeMenu();
  if (id === 'settings') dock?.openSettings();
  else {
    const item = profiles.value.find(profile => profile.id === id);
    if (item && !full.value) emit('create', item.profile);
  }
}
function outside(event: PointerEvent): void {
  if (event.target instanceof Node && !menu.value?.el?.contains(event.target) && !trigger.value?.contains(event.target)) closeMenu();
}
function positionMenu(): void {
  const element = menu.value?.el;
  const rect = trigger.value?.getBoundingClientRect();
  if (!element || !rect) return;
  const maxTop = window.innerHeight - element.offsetHeight - 8;
  const desired = props.side ? rect.bottom + 4 : rect.top - element.offsetHeight - 4;
  position.value = {
    left: `${Math.max(8, Math.min(rect.left, window.innerWidth - element.offsetWidth - 8))}px`,
    top: `${Math.max(8, Math.min(desired, maxTop))}px`,
  };
}
function toggle(event: Event): void {
  if (expanded.value) return closeMenu(true);
  if (!(event.currentTarget instanceof HTMLElement)) return;
  trigger.value = event.currentTarget;
  if (!props.tab?.ssh) void store.refreshRuntimes();
  if (overlay.available) {
    overlay.show(trigger.value, { initialFocus: 'first-item' });
    return;
  }
  localOpen.value = true;
  window.addEventListener('pointerdown', outside, true);
  window.addEventListener('resize', positionMenu);
  void nextTick(() => {
    positionMenu();
    menu.value?.el?.querySelector<HTMLElement>('button:enabled')?.focus({ preventScroll: true });
  });
}
function navigate(event: KeyboardEvent): void {
  if (event.key === 'Tab') return closeMenu();
  if (event.key === 'Escape') {
    event.preventDefault();
    event.stopPropagation();
    return closeMenu(true);
  }
  if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) return;
  const buttons = Array.from(menu.value?.el?.querySelectorAll<HTMLButtonElement>('button:enabled') ?? []);
  const index = buttons.findIndex(button => button === document.activeElement);
  const next = event.key === 'Home' ? 0 : event.key === 'End' ? buttons.length - 1 : index + (event.key === 'ArrowDown' ? 1 : -1);
  event.preventDefault();
  buttons[(next + buttons.length) % buttons.length]?.focus();
}
</script>

<template>
  <div class="term-create">
    <IconButton size="md" :label="t('terminal.newTab')" :tooltip="newLabel" :disabled="full" @click="emit('create')">
      <Icon name="plus" size="sm" />
    </IconButton>
    <button
      type="button" class="term-choose" data-testid="termChoose" aria-haspopup="menu"
      :aria-expanded="expanded" :aria-label="t('terminal.choose')" :title="t('terminal.choose')"
      @click="toggle" @keydown.down.prevent="toggle"
    ><Icon name="chevron-down" size="sm" /></button>
    <button v-if="!side && tab?.runtime && dock" type="button" class="term-version" :title="tab.runtime.path" @click="dock.openSettings()">
      {{ tab.runtime.source === 'internal' ? t('terminal.internal') : t('terminal.system') }} {{ tab.runtime.version ?? tab.runtime.name }}
    </button>
    <Teleport to="body">
      <Menu v-if="localOpen" ref="menu" class="term-menu" :style="position" :aria-label="t('terminal.choose')" @keydown="navigate">
        <template v-for="(row, i) in items" :key="i">
          <MenuItem v-if="row.kind === 'separator'" separator />
          <MenuItem v-else-if="row.kind === 'item'" :disabled="row.disabled" :selected="row.selected" @click="select(row.id)">
            <Icon v-if="row.icon" :name="row.icon" size="sm" /> {{ row.label }} <small>{{ row.description }}</small>
          </MenuItem>
          <div v-else-if="row.kind === 'note' || row.kind === 'section'" class="term-group">{{ row.label }}</div>
        </template>
      </Menu>
    </Teleport>
  </div>
</template>

<style scoped>
.term-create { display: flex; flex: none; align-items: center; gap: 2px; }
.term-choose, .term-version {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  height: var(--tp-hit, 32px);
  padding: 0 var(--space-2);
  background: transparent;
  color: var(--color-text-muted);
  border: 0;
  border-left: var(--p-hairline) solid var(--color-line);
  cursor: pointer;
}
.term-version { color: var(--color-accent); font-size: var(--text-xs); white-space: nowrap; }
.term-choose:hover, .term-version:hover, .term-choose[aria-expanded='true'] { background: var(--color-hover); }
.term-menu {
  position: fixed;
  z-index: var(--z-dropdown);
  width: min(272px, calc(100vw - 16px));
  min-width: 0;
  max-height: calc(100vh - 16px);
  overflow: auto;
  box-sizing: border-box;
}
.term-group { padding: var(--space-2); font-size: var(--text-xs); color: var(--color-text-muted); }
.term-menu small { margin-left: auto; color: var(--color-text-muted); }
@media (pointer: coarse) { .term-choose { width: 44px; } }
</style>
