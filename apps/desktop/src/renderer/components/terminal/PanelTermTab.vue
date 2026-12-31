<script setup lang="ts">
import { computed, ref, useId, watch } from 'vue';
import { useI18n } from 'vue-i18n';
import type { SelectionActionPayload } from '@moonshot-ai/app-client/lib';
import type { TermTabPayload } from '@moonshot-ai/app-client/panel';
import { useConfirmDialog } from '@moonshot-ai/app-client/composables';
import { Icon, IconButton } from '@moonshot-ai/app-ui';
import { useNativeTerminal } from '../../composables/useNativeTerminal';
import { createTerminalCloseGuard } from '../../lib/terminalCloseGuard';
import { panelTabCloseAction, panelTabContextItems, usePanelTabContextMenu } from '../../lib/panelTabContextMenu';
import { PanelContextMenu } from '@moonshot-ai/app-components';
import { panelCloseTargets } from '@moonshot-ai/app-client/panel';
import { restartPanelTerminal, RIGHT_TOOLBAR_HEIGHT, useTerminalDockHost } from './terminalDock';
import TerminalControls from './TerminalControls.vue';
import TerminalView from './TerminalView.vue';

defineOptions({ name: 'PanelTermTab' });

const props = defineProps<{
  ptyId: string | null;
  error: string | null;
  active: boolean;
}>();
const emit = defineEmits<{
  quoteAction: [payload: SelectionActionPayload];
}>();
const { t } = useI18n();
const store = useNativeTerminal();
const dock = useTerminalDockHost();
const view = ref<{ clear: () => void } | null>(null);
const restarting = ref(false);
const restartError = ref<string | null>(null);
const terminal = computed(() => props.ptyId ? store.panelTabOf(props.ptyId) : undefined);
const tabs = computed(() => (dock?.panel.panelTabs.value ?? []).filter(tab => tab.type === 'term'));
const tabButtons = new Map<string, HTMLElement>();
const { confirm } = useConfirmDialog();
const approveClose = createTerminalCloseGuard({ inspect: ids => store.inspect(ids), confirm, t });
const ptyIdOf = (tab: { payload?: unknown }): string | undefined => (tab.payload as TermTabPayload | undefined)?.ptyId;
const activeId = computed(() => dock?.panel.activeTabId.value);
const context = usePanelTabContextMenu({
  id: `terminal-side.${useId()}`,
  items: id => panelTabContextItems(t, {
    index: tabs.value.findIndex(tab => tab.id === id),
    count: tabs.value.length,
    move: dock && !dock.mobile() ? 'bottom' : undefined,
  }),
  select: (action, id) => { void selectAction(action, id); },
  trigger: id => tabButtons.get(id),
});
const menuRef = context.menuRef;
watch([() => props.active, () => props.ptyId, tabs], () => context.close());

function setTabButton(id: string, el: unknown): void {
  if (el instanceof HTMLElement) {
    if (id === activeId.value && !tabButtons.has(id)) el.scrollIntoView?.({ block: 'nearest', inline: 'nearest' });
    tabButtons.set(id, el);
  } else tabButtons.delete(id);
}

async function selectAction(action: string, id: string): Promise<void> {
  if (!dock) return;
  const tab = tabs.value.find(item => item.id === id);
  if (!tab) return;
  if (action === 'move') {
    const ptyId = ptyIdOf(tab);
    if (!ptyId || dock.mobile() || !store.moveTabToBottom(ptyId, store.tabs.value.length)) return;
    if (dock.panel.panelExpanded.value) dock.panel.toggleExpanded();
    dock.panel.closeTab(id, { keepVisible: true });
    return;
  }
  const close = panelTabCloseAction(action);
  if (!close) return;
  const targets = panelCloseTargets(tabs.value, close, id);
  const key = store.currentKey.value;
  if (!await approveClose(targets.map(item => ({ id: item.id, title: item.title, ptyId: ptyIdOf(item) })))) return;
  if (store.currentKey.value !== key) return;
  for (const item of targets) {
    if (tabs.value.some(other => other.id === item.id && other.payload === item.payload)) dock.panel.closeTab(item.id);
  }
}

async function restart(): Promise<void> {
  if (!dock || !props.ptyId || restarting.value) return;
  restarting.value = true;
  try { restartError.value = await restartPanelTerminal(dock.panel, props.ptyId); }
  finally { restarting.value = false; }
}
</script>

<template>
  <div class="ptt" data-testid="termSlot" :style="{ '--ptt-toolbar-h': `${RIGHT_TOOLBAR_HEIGHT}px` }">
    <div v-if="dock && props.active" class="ptt-toolbar" role="toolbar" :aria-label="t('terminal.toolbarAria')">
      <PanelContextMenu ref="menuRef" :items="context.items.value" @select="context.select" />
      <div class="ptt-row">
        <span class="ptt-tag" :class="{ running: terminal?.status === 'running' }">
          {{ terminal ? terminal.status === 'running' ? t('terminal.running') : t('terminal.tabExited') : t('terminal.panelAria') }}
        </span>
        <button v-if="terminal?.runtime" class="ptt-version" type="button" :title="terminal.runtime.path" @click="dock.openSettings()">
          {{ terminal.runtime.source === 'internal' ? t('terminal.internal') : t('terminal.system') }} {{ terminal.runtime.version ?? terminal.runtime.name }}
        </button>
        <IconButton v-if="terminal?.status === 'exited'" :label="t('terminal.restartTab')" :disabled="restarting" @click="restart"><Icon name="undo" /></IconButton>
        <IconButton :label="t('terminal.clear')" :disabled="!terminal" @click="view?.clear()"><Icon name="trash" /></IconButton>
        <IconButton v-if="!dock.mobile()" :label="t('terminal.moveToBottomPanel')" :disabled="!terminal" @click="activeId && selectAction('move', activeId)"><Icon name="arrow-down" /></IconButton>
        <IconButton :label="t('terminal.collapse')" @click="dock.panel.hidePanel()"><Icon name="panel-collapse-right" /></IconButton>
      </div>
      <div class="ptt-strip" role="tablist" :aria-label="t('terminal.toolbarAria')">
        <div v-for="(tab, i) in tabs" :key="tab.id" class="ptt-tab" :class="{ selected: tab.id === activeId }" @contextmenu.prevent.stop="context.show(tab.id, $event.clientX, $event.clientY)">
          <button
            :ref="el => setTabButton(tab.id, el)" type="button" role="tab" :aria-selected="tab.id === activeId"
            :tabindex="tab.id === activeId ? 0 : -1" :title="tab.title" @click="dock.panel.activateTab(tab.id)"
            @keydown.delete.prevent="selectAction('close', tab.id)"
            @keydown.left.prevent="dock.panel.activateTab(tabs[(i + tabs.length - 1) % tabs.length]!.id)"
            @keydown.right.prevent="dock.panel.activateTab(tabs[(i + 1) % tabs.length]!.id)"
          >{{ store.panelTabOf(ptyIdOf(tab) ?? '')?.runtime?.name ?? tab.title }} · {{ i + 1 }}</button>
          <button type="button" :aria-label="t('terminal.closeTab')" @click="selectAction('close', tab.id)"><Icon name="close" size="sm" /></button>
        </div>
        <TerminalControls :tab="terminal ?? null" side @create="dock.openRight" />
      </div>
    </div>
    <div class="ptt-body">
      <TerminalView
        v-if="props.ptyId !== null && terminal"
        :key="props.ptyId"
        ref="view"
        :tab-id="props.ptyId"
        :active="props.active"
        panel-host
        @quote-action="emit('quoteAction', $event)"
      />
      <div v-else class="ptt-error" :role="props.error ? 'alert' : 'status'">{{ props.error ?? t('terminal.starting') }}</div>
      <span v-if="restartError" class="ptt-restart-error" role="alert">{{ restartError }}</span>
    </div>
  </div>
</template>

<style scoped>
.ptt {
  position: relative;
  height: 100%;
  min-height: 0;
  background: var(--color-bg);
  border-bottom: var(--pfc-host-h, 0px) solid transparent;
  display: flex;
  flex-direction: column;
  min-width: 0;
  --term-pad-inline: 10px;
  --term-pad-block: 10px;
}
.ptt-toolbar {
  flex: 0 0 var(--ptt-toolbar-h);
  display: grid;
  grid-template-rows: 1fr 1fr;
  min-width: 0;
  padding: 2px 8px 4px;
  box-sizing: border-box;
  color: var(--color-text-muted);
  background: var(--color-sidebar-bg);
  border-bottom: var(--p-hairline) solid var(--color-line);
}
.ptt-row, .ptt-strip, .ptt-tab {
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 4px;
}
.ptt-strip { overflow-x: auto; scrollbar-width: none; }
.ptt-tab {
  flex: none;
  border: var(--p-hairline) solid transparent;
  border-radius: var(--radius-sm);
  height: 32px;
}
.ptt-tab.selected {
  background: var(--color-bg);
  border-color: var(--color-line);
  color: var(--color-accent);
}
.ptt-tab button, .ptt-version {
  max-width: 165px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  cursor: pointer;
  color: inherit;
  background: transparent;
  border: 0;
  padding: 6px 8px;
  font: var(--weight-medium) var(--text-xs) var(--font-mono);
}
.ptt-tab button:hover, .ptt-version:hover { background: var(--color-hover); }
.ptt-tag {
  font-size: var(--text-xs);
  margin-right: auto;
  padding: 3px 6px;
  background: var(--color-hover);
  border-radius: var(--radius-xs);
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}
.ptt-tag.running::before { content: '● '; color: var(--color-success, var(--color-accent)); }
.ptt-version { min-width: 0; color: var(--color-accent); font-family: var(--font-ui); }
.ptt-body { position: relative; min-height: 0; flex: 1; }
.ptt-restart-error { position: absolute; inset: 0 0 auto; padding: 8px; background: var(--color-bg); color: var(--color-danger); overflow-wrap: anywhere; }
.ptt-error {
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: var(--space-4);
  color: var(--color-danger);
  font-size: var(--text-sm);
  text-align: center;
  user-select: text;
}
</style>
