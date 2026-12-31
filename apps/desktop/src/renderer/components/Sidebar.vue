<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { useI18n } from 'vue-i18n';
import { serverEndpointLabel } from '../api/config';
import {
  fetchDevBackendState,
  initialDevBackendState,
  shortOrigin,
  switchDevBackend,
  type BackendName,
  type DevBackendState,
} from '../api/devBackend';
import { logWarn } from '@moonshot-ai/app-core/lib';
import {
  formatShortcutText,
  openTabAttention,
  canDropWorkspaceFolders,
  extractDroppedFolderPaths,
  looksLikeFolderDrag,
} from '@moonshot-ai/app-core/lib';
import { SearchSessionsDialog } from '@moonshot-ai/app-components';
import UpdateIndicator from './UpdateIndicator.vue';
import DebugMenu from './DebugMenu.vue';
import UserMenu from './UserMenu.vue';
import HistoryNavButtons from './window/HistoryNavButtons.vue';
import { RcDeviceSwitcher, SessionListPanel, useAnchoredMenu } from '@moonshot-ai/app-components';
import { hasCustomTitleBar, hasDesktopBridge, isLinuxDesktop, isMacosDesktop } from '@moonshot-ai/app-core/lib';
import type { WorkspaceView } from '../types';
import { useVibrancy } from '../composables/useVibrancy';
import { resolveSidebarTabs, useSessionMentions, useSidebarTabs } from '@moonshot-ai/app-core';
import { resolvedBindingKeys, shortcutTooltip } from '../composables/useShortcuts';
import { canOpenDirectoryInNative, openDirectoryInNative } from '../lib/nativeOpenIn';
import { useKimiWebClient } from '@moonshot-ai/app-client/client';
import { configStore, hostsStore, sessionViewsStore, sessionsStore, workspacesStore } from '@moonshot-ai/app-client/stores';
import { track } from '@moonshot-ai/app-client/contracts';
import type { SessionCreatedSource } from '../../shared/track-events';
import { Icon, IconButton, isImeKeyEvent, Kbd, Menu, MenuItem, Pill } from '@moonshot-ai/app-ui';

const { t } = useI18n();

const { vibrancy } = useVibrancy();

const desktopBridge = hasDesktopBridge();
const isDev = import.meta.env.DEV && desktopBridge;
const devBackend = ref<DevBackendState | null>(isDev ? initialDevBackendState() : null);
if (isDev) {
  onMounted(async () => {
    const live = await fetchDevBackendState();
    if (live) devBackend.value = live;
  });
}
const endpoint = computed(() => {
  if (!isDev) return '';
  const current = devBackend.value?.current;
  return current ? shortOrigin(current) : serverEndpointLabel();
});
const backendNames: BackendName[] = ['default', 'multi'];
function presetUrl(name: BackendName): string {
  const url = devBackend.value?.presets[name] ?? '';
  return url ? shortOrigin(url) : '';
}
function isCurrentBackend(name: BackendName): boolean {
  const state = devBackend.value;
  return state !== null && state.current === state.presets[name];
}

withDefaults(
  defineProps<{
    colWidth?: number;
    collapsed?: boolean;
    dragging?: boolean;
    moving?: boolean;
  }>(),
  {
    colWidth: 220,
    collapsed: false,
    dragging: false,
    moving: false,
  },
);

const emit = defineEmits<{
  select: [selection: { sessionId: string; source: SessionCreatedSource }];
  create: [];
  createInWorkspace: [workspaceId: string];
  addWorkspace: [];
  editWorkspace: [workspace: WorkspaceView];
  addWorkspacePaths: [paths: string[]];
  generateTitle: [id: string, done: (title: string | null) => void];
  deleteWorkspace: [id: string];
  openSettings: [];
  login: [];
  collapse: [];
  navigate: [direction: 'back' | 'forward'];
}>();

const client = useKimiWebClient();
const sessionViews = sessionViewsStore();
const workspaces = workspacesStore();
const sessionStore = sessionsStore();

const sessions = computed(() => sessionViews.sessionsForView);
const pinnedSessions = computed(() => sessionViews.pinnedSessions);
const pendingBySession = computed(() => sessionViews.pendingBySession);
const unreadBySession = computed(() => sessionViews.unreadBySession);
const activeWorkspaceId = computed(() => workspaces.activeWorkspaceId);
const activeId = computed(() => sessionStore.activeSessionId ?? '');
const flatSessions = client.flatSessions;
const doneSessions = client.doneSessions;
const backend = client.backend;

const panelRef = ref<InstanceType<typeof SessionListPanel> | null>(null);

const showSearch = ref(false);
const query = ref('');
const filterInput = ref<HTMLInputElement | null>(null);

function onFilterKeydown(event: KeyboardEvent): void {
  if (isImeKeyEvent(event)) return;
  if (event.key === 'Escape') {
    if (query.value) query.value = '';
    else filterInput.value?.blur();
  } else if (event.key === 'ArrowDown' || event.key === 'ArrowUp' || event.key === 'Enter') {
    panelRef.value?.focusResult(event.key);
  } else return;
  event.preventDefault();
  event.stopPropagation();
}
const sessionSearchKeys = computed(() => resolvedBindingKeys('searchSessions'));
const newChatKeys = computed(() => resolvedBindingKeys('newSession'));
const settingsTooltip = computed(() => shortcutTooltip(t('settings.title'), 'openSettings'));
const collapseTooltip = computed(() => shortcutTooltip(t('sidebar.collapseSidebar'), 'toggleSidebar'));

function openSearch(): void {
  void client.loadAllSessions();
  showSearch.value = true;
}

function toggleSearch(): void {
  if (showSearch.value) {
    showSearch.value = false;
  } else {
    openSearch();
  }
}

function onFilterFocus(): void {
  track('action_invoked', { action: 'searchSessions', source: 'button' });
  void client.loadAllSessions();
}

const searchWorkspaces = computed(() => sessionViews.workspaceGroups.map((g) => g.workspace));

function onSearchSelectSession(sessionId: string): void {
  query.value = '';
  emit('select', { sessionId, source: 'search' });
  panelRef.value?.locateSession(sessionId);
}

function onSearchSelectWorkspace(workspaceId: string): void {
  query.value = '';
  panelRef.value?.locateWorkspace(workspaceId);
}

const statusTab = ref<'open' | 'done' | 'workspaces'>('open');

const { sidebarTabs, setSidebarTabs } = useSidebarTabs();
const config = configStore();
// Older servers send only a boolean. Newer ones distinguish an explicit opt-out
// from the engine's experimental default, which is not a layout preference.
watch(
  [() => config.experimentalFeatures, () => config.experimentalFlags],
  ([features, flags]) => {
    const feature = features.find((entry) => entry.id === 'sidebar_multi_tab');
    setSidebarTabs(resolveSidebarTabs(feature, flags['sidebar_multi_tab']));
  },
  { immediate: true },
);
const { sessionMentions } = useSessionMentions();
watch(sidebarTabs, (on) => {
  if (!on && statusTab.value !== 'open') statusTab.value = 'open';
});

const openAttention = computed(() =>
  openTabAttention(
    [...pinnedSessions.value, ...flatSessions.value].map((s) => ({
      busy: s.busy,
      unread: unreadBySession.value[s.id] ?? false,
      questionCount: pendingBySession.value[s.id]?.questions ?? 0,
      approvalCount: pendingBySession.value[s.id]?.approvals ?? 0,
      pendingInteraction: s.pendingInteraction,
      lastTurnReason: s.lastTurnReason,
    })),
  ),
);

const doneAttention = computed(() =>
  openTabAttention(
    doneSessions.value.map((s) => ({
      busy: s.busy,
      unread: unreadBySession.value[s.id] ?? false,
      questionCount: pendingBySession.value[s.id]?.questions ?? 0,
      approvalCount: pendingBySession.value[s.id]?.approvals ?? 0,
      pendingInteraction: s.pendingInteraction,
      lastTurnReason: s.lastTurnReason,
    })),
  ),
);

function tabHint(label: string, shortcut: string): string {
  const keys = formatShortcutText(resolvedBindingKeys(shortcut));
  return keys.length > 0 ? `${label} · ${keys.join(' ')}` : label;
}

const statusTabOptions = computed(() => [
  {
    value: 'open',
    label: t('sidebar.tabOpen'),
    hint: tabHint(t('sidebar.loadedCount', { count: sessions.value.length }), 'sidebarTabOpen'),
    attention: openAttention.value !== null || sessions.value.some((session) => session.busy),
  },
  {
    value: 'done',
    label: t('sidebar.tabDone'),
    hint: tabHint(t('sidebar.loadedCount', { count: doneSessions.value.length }), 'sidebarTabDone'),
    attention: doneAttention.value !== null,
  },
  {
    value: 'workspaces',
    label: t('sidebar.tabWorkspaces'),
    hint: tabHint(t('sidebar.manageProjects', { count: searchWorkspaces.value.length }), 'sidebarTabWorkspaces'),
    attention: searchWorkspaces.value.some((ws) => hostsStore().unavailable(ws.hostId)),
  },
] as const);

function setStatusTab(tab: string): void {
  if (!sidebarTabs.value || (tab !== 'open' && tab !== 'done' && tab !== 'workspaces')) return;
  statusTab.value = tab;
  if (tab === 'done') void client.ensureDoneSessions();
}

function onTabKeydown(event: KeyboardEvent, index: number): void {
  const tabs = statusTabOptions.value;
  let next = index;
  if (event.key === 'Home') next = 0;
  else if (event.key === 'End') next = tabs.length - 1;
  else if (event.key === 'ArrowLeft') next = (index + tabs.length - 1) % tabs.length;
  else if (event.key === 'ArrowRight') next = (index + 1) % tabs.length;
  else return;
  event.preventDefault();
  event.stopPropagation();
  const tab = tabs[next];
  if (!tab || !(event.currentTarget instanceof HTMLElement)) return;
  setStatusTab(tab.value);
  event.currentTarget.parentElement?.querySelectorAll('button')[next]?.focus();
}

function selectSibling(delta: 1 | -1): void {
  const panel = panelRef.value;
  if (!panel) return;
  const ids = panel.getSiblingOrder();
  if (ids.length === 0) return;
  const currentId = statusTab.value === 'workspaces' ? (activeWorkspaceId.value ?? '') : activeId.value;
  const idx = ids.findIndex((id) => id === currentId);
  const nextIdx =
    idx === -1 ? (delta > 0 ? 0 : ids.length - 1) : (idx + delta + ids.length) % ids.length;
  const id = ids[nextIdx];
  if (id === undefined) return;
  if (statusTab.value === 'workspaces') {
    panel.expandGroupIfCollapsed(null);
    emit('createInWorkspace', id);
    return;
  }
  const wsId = panel.groupOfSession(id);
  panel.expandGroupIfCollapsed(wsId, id);
  emit('select', { sessionId: id, source: 'sidebar' });
}

function onSelectSession(sessionId: string): void {
  emit('select', { sessionId, source: query.value.trim() ? 'search' : 'sidebar' });
}

const canOpenWorkspaceDirectory = computed(() => canOpenDirectoryInNative());

async function onOpenWorkspaceDirectory(path: string): Promise<void> {
  const opened = await openDirectoryInNative(path);
  if (!opened) client.notify({ severity: 'warning', title: t('sidebar.openDirectoryFailed') });
}

function revealPinnedSection(): void {
  panelRef.value?.revealPinnedSection();
}

defineExpose({ openSearch, toggleSearch, isSearchOpen: () => showSearch.value, setStatusTab, selectSibling, revealPinnedSection });

const folderDropDepth = ref(0);
const folderDropActive = ref(false);

function folderDropReset(): void {
  folderDropDepth.value = 0;
  folderDropActive.value = false;
}

function onFolderDragEnter(event: DragEvent): void {
  if (!canDropWorkspaceFolders() || !looksLikeFolderDrag(event)) return;
  event.preventDefault();
  event.stopPropagation();
  folderDropDepth.value += 1;
  folderDropActive.value = true;
}

function onFolderDragOver(event: DragEvent): void {
  if (!canDropWorkspaceFolders() || !looksLikeFolderDrag(event)) return;
  event.preventDefault();
  event.stopPropagation();
  if (event.dataTransfer) event.dataTransfer.dropEffect = 'copy';
}

function onFolderDragLeave(event: DragEvent): void {
  if (!canDropWorkspaceFolders() || !looksLikeFolderDrag(event)) return;
  folderDropDepth.value = Math.max(0, folderDropDepth.value - 1);
  if (folderDropDepth.value === 0) folderDropActive.value = false;
}

function onFolderDrop(event: DragEvent): void {
  folderDropReset();
  if (!canDropWorkspaceFolders()) return;
  const paths = extractDroppedFolderPaths(event);
  if (paths.length === 0) return;
  event.preventDefault();
  event.stopPropagation();
  emit('addWorkspacePaths', paths);
}

const backendMenuRef = ref<InstanceType<typeof Menu> | null>(null);
const {
  open: backendMenuOpen,
  menuStyle: backendMenuStyle,
  toggleAnchored: toggleBackendMenuAnchored,
  close: closeBackendMenu,
} = useAnchoredMenu(backendMenuRef);

function toggleBackendMenu(e: MouseEvent): void {
  if (devBackend.value === null) return;
  void toggleBackendMenuAnchored(e, 'left');
}

async function chooseBackend(name: BackendName): Promise<void> {
  if (isCurrentBackend(name)) {
    closeBackendMenu();
    return;
  }
  const next = await switchDevBackend(name);
  if (next === null) {
    logWarn('[kimi-code] dev backend switch failed:', name);
    closeBackendMenu();
    return;
  }
  window.location.reload();
}

const logoRef = ref<SVGSVGElement | null>(null);
let blinkTimer: ReturnType<typeof setTimeout> | undefined;
onBeforeUnmount(() => clearTimeout(blinkTimer));

function blinkOnce(): void {
  const el = logoRef.value;
  if (!el) return;
  el.classList.remove('blink-now');
  void el.getBoundingClientRect();
  el.classList.add('blink-now');
  clearTimeout(blinkTimer);
  blinkTimer = setTimeout(() => el.classList.remove('blink-now'), 300);
}

function onLogoClick(): void {
  blinkOnce();
}
</script>

<template>
  <aside
    class="side"
    :aria-label="t('sidebar.navigation')"
    :class="{
      'macos-desktop': isMacosDesktop,
      'custom-titlebar': hasCustomTitleBar,
      'history-nav': sessionMentions,
      vibrancy,
      collapsed,
      moving: moving && !dragging,
    }"
    :style="{ width: collapsed ? '0px' : colWidth + 'px' }"
  >
    <div
      class="col"
      :style="{ width: colWidth + 'px' }"
      @dragenter="onFolderDragEnter"
      @dragover="onFolderDragOver"
      @dragleave="onFolderDragLeave"
      @drop="onFolderDrop"
    >
      <div v-if="!hasCustomTitleBar" class="ch">
        <div class="ch-brand">
            <!-- brand-mark:start — generated by scripts/icon-tools/build-brand-icons.mjs from
                 KIMI CODE LOGO/Original Logo.svg; do not edit by hand -->
            <svg ref="logoRef" class="ch-logo" viewBox="0 0 32 28.2791" fill="none" xmlns="http://www.w3.org/2000/svg" role="img" aria-label="Kimi Code" @click="onLogoClick">
              <defs>
                <radialGradient id="chLogoFace" cx="0" cy="0" r="1" gradientUnits="userSpaceOnUse" gradientTransform="translate(14.5195 12.5993) scale(14.1117)">
                  <stop stop-color="#117DFB" />
                  <stop offset="0.759254" stop-color="#449BFF" />
                  <stop offset="1" stop-color="#77B6FF" />
                </radialGradient>
              </defs>
              <path d="M 14.5195 0.3556 C 22.2186 0.3556 28.4601 6.5969 28.4601 14.2961 C 28.4601 21.9952 22.2186 28.2366 14.5195 28.2366 C 6.8204 28.2366 0.579 21.9952 0.579 14.2961 C 0.579 6.5969 6.8204 0.3556 14.5195 0.3556 Z" fill="#2389FF" />
              <path d="M 14.5195 0.3556 C 22.2186 0.3556 28.4601 6.5969 28.4601 14.2961 C 28.4601 21.9952 22.2186 28.2366 14.5195 28.2366 C 6.8204 28.2366 0.579 21.9952 0.579 14.2961 C 0.579 6.5969 6.8204 0.3556 14.5195 0.3556 Z" fill="url(#chLogoFace)" />
              <g class="ch-eyes" fill="#fff">
                <path class="ch-eye" d="M 12.8637 8.8339 C 12.7301 7.8611 13.4042 6.965 14.3693 6.8324 C 15.3344 6.6999 16.2251 7.3811 16.3587 8.3539 L 16.7656 11.3165 C 16.8992 12.2893 16.2251 13.1854 15.26 13.318 C 14.2949 13.4505 13.4042 12.7693 13.2706 11.7965 L 12.8637 8.8339 Z" />
                <path class="ch-eye" d="M 20.1974 7.8996 C 20.0705 6.9754 20.6717 6.1295 21.5403 6.0102 C 22.4089 5.8909 23.216 6.5434 23.3429 7.4676 L 23.7295 10.282 C 23.8564 11.2062 23.2551 12.0521 22.3865 12.1714 C 21.5179 12.2907 20.7109 11.6382 20.5839 10.714 L 20.1974 7.8996 Z" />
              </g>
              <rect x="0" y="17.8221" width="31.9124" height="10.4405" rx="1.158" fill="#002E58" />
              <path d="M 2.6265 21.0396 L 5.5577 22.7318 C 5.7989 22.8711 5.7989 23.2193 5.5577 23.3586 L 2.6265 25.0509" stroke="#fff" stroke-width="1.3133" stroke-linecap="round" />
              <path d="M 8.7332 25.439 H 11.6282" stroke="#007CFF" stroke-width="1.3133" stroke-linecap="round" />
              <path d="M 28.9734 0 C 30.2364 0 31.2604 1.0239 31.2604 2.287 C 31.2604 3.55 30.2364 4.574 28.9734 4.574 L 26.9555 4.574 C 26.8068 4.574 26.6864 4.4535 26.6864 4.3049 L 26.6864 2.287 C 26.6864 1.0239 27.7103 0 28.9734 0 Z" fill="#1783FF" />
            </svg>
            <!-- brand-mark:end -->
            <span class="ch-name">Kimi Code</span>
            <Pill
              v-if="isDev && !isMacosDesktop"
              class="ch-backend"
              :clickable="devBackend !== null"
              :title="t('sidebar.backendTitle', { backend, endpoint })"
              @click="toggleBackendMenu"
            >
              <span class="ch-backend-kind" :class="`is-${backend}`">{{ backend }}</span>
              <span class="ch-backend-ep"> · {{ endpoint }}</span>
              <Icon v-if="devBackend !== null" name="chevron-down" size="sm" />
            </Pill>
        </div>
        <div class="ch-tail">
          <!-- Desktop-only 分叉块（与 UpdateIndicator 同块，docs/native-divergence.md）：
               统一的 debug 入口（原 Canary 徽章），
               dev / canary 构建才渲染。 -->
          <DebugMenu />
          <HistoryNavButtons v-if="isLinuxDesktop && sessionMentions" @navigate="emit('navigate', $event)" />
          <IconButton
            v-if="!isMacosDesktop"
            class="ch-collapse"
            size="sm"
            data-testid="leftToggle"
            :label="t('sidebar.collapseSidebar')"
            :tooltip="collapseTooltip.text"
            :keys="collapseTooltip.keys"
            @click.stop="emit('collapse')"
          >
            <Icon name="panel-collapse" />
          </IconButton>
          <UpdateIndicator />
        </div>
      </div>

      <RcDeviceSwitcher />

      <div class="sidebar-actions">
        <button class="btn-new-chat" type="button" @click.stop="emit('create')">
          <Icon name="file-edit" />
          <span>{{ t('sidebar.newChat') }}</span>
          <Kbd :keys="newChatKeys" />
        </button>
        <label class="search">
          <Icon class="search-icon" name="search" />
          <input
            ref="filterInput"
            v-model="query"
            class="search-input"
            data-testid="query"
            type="search"
            autocomplete="off"
            :aria-label="t('sidebar.searchPlaceholder')"
            :placeholder="t('sidebar.searchPlaceholder')"
            @focus="onFilterFocus"
            @keydown="onFilterKeydown"
          />
          <Kbd v-if="!query" :keys="sessionSearchKeys" />
        </label>
      </div>

      <div v-if="sidebarTabs" class="status-tabs">
        <div class="status-seg" data-testid="navTabs" role="tablist" :aria-label="t('sidebar.navigation')">
          <button
            v-for="(tab, index) in statusTabOptions"
            :key="tab.value"
            type="button"
            role="tab"
            class="ui-seg__item"
            :class="{ 'is-on': tab.value === statusTab }"
            :data-view="tab.value"
            :data-hint="tab.hint"
            :aria-description="tab.attention ? `${tab.hint} · ${t('sidebar.attention')}` : tab.hint"
            :aria-selected="tab.value === statusTab"
            :tabindex="tab.value === statusTab ? 0 : -1"
            @click="setStatusTab(tab.value)"
            @keydown="onTabKeydown($event, index)"
          >
            {{ tab.label }}
            <i v-if="tab.attention" class="tab-dot" aria-hidden="true" />
          </button>
        </div>
      </div>

      <SessionListPanel
        ref="panelRef"
        :status-tab="statusTab"
        :query="query"
        @clear-query="query = ''; filterInput?.focus()"
        :can-edit-workspace="true"
        :workspace-hover-enabled="desktopBridge"
        :can-open-workspace-directory="canOpenWorkspaceDirectory"
        @open-workspace-directory="onOpenWorkspaceDirectory"
        @update:status-tab="setStatusTab"
        @select="onSelectSession"
        @create-in-workspace="(id) => emit('createInWorkspace', id)"
        @add-workspace="emit('addWorkspace')"
        @edit-workspace="emit('editWorkspace', $event)"
        @generate-title="(id, done) => emit('generateTitle', id, done)"
        @delete-workspace="(id) => emit('deleteWorkspace', id)"
      />

      <!-- Footer: account area (user menu) pinned under the session list, with
           the settings entry pinned at its right edge. -->
      <div class="side-footer" :class="{ 'side-footer--shadowed': panelRef?.sessionsCanScrollDown }">
        <div class="side-footer-account">
          <UserMenu @login="emit('login')" @open-settings="emit('openSettings')" />
        </div>
        <IconButton
          class="side-footer-settings"
          size="sm"
          :label="t('settings.title')"
          :tooltip="settingsTooltip.text"
          :keys="settingsTooltip.keys"
          @click.stop="emit('openSettings')"
        >
          <Icon name="settings" />
        </IconButton>
      </div>

      <!-- Folder-drop affordance (desktop only): shown while a folder drag
           hovers the sidebar. Purely visual (pointer-events none) — the
           handlers on .col receive the drop. Pure CSS show/hide like the
           composer's drop overlay (a <Transition> can strand an invisible
           node when the drag ends before the enter transition starts). -->
      <div class="folder-drop-overlay" :class="{ show: folderDropActive }" aria-hidden="true">
        <div class="folder-drop-card">
          <Icon name="folder" size="lg" />
          <span>{{ t('sidebar.dropToAddWorkspace') }}</span>
        </div>
      </div>
    </div>

    <!-- Dev backend switcher menu (position:fixed, anchored to the brand pill) -->
    <Transition name="ui-menu-pop">
      <Menu
        v-if="backendMenuOpen"
        ref="backendMenuRef"
        class="ui-menu-floating backend-menu"
        :style="backendMenuStyle"
        @click.stop
      >
        <MenuItem v-for="name in backendNames" :key="name" @click="chooseBackend(name)">
          <span class="section-menu-check">
            <Icon v-if="isCurrentBackend(name)" name="check" size="sm" />
          </span>
          <span class="backend-menu-name">{{ name }}</span>
          <span class="backend-menu-url">{{ presetUrl(name) }}</span>
        </MenuItem>
      </Menu>
    </Transition>
    <!-- Session search dialog (Cmd/Ctrl+K) -->
    <SearchSessionsDialog
      v-if="showSearch"
      :sessions="sessions"
      :workspaces="searchWorkspaces"
      :active-id="activeId"
      @select="onSearchSelectSession"
      @select-workspace="onSearchSelectWorkspace"
      @close="showSearch = false"
    />
  </aside>
</template>

<style scoped>
.side {
  background: var(--color-sidebar-bg);
  display: flex;
  flex-direction: row;
  justify-content: flex-end;
  overflow: hidden;
  min-width: 0;
  height: 100%;
  --sb-inset: 11px;
  --sb-pad-x: 20px;
  --sb-gutter: 16px;
  --sb-gap: 6px;
  --sb-btn: 30px;
  --sb-row: 36px;
  font-variant-numeric: tabular-nums;
  --sb-action-inset: calc((max(var(--text-sm) * var(--leading-tight), var(--p-ic-md)) + 2 * var(--space-2) - var(--icon-button-sm)) / 2);
  --sb-hover: var(--color-hover);
  --sb-selected: var(--highlight);
  user-select: none;
}
.side :deep(:is(input, textarea, [contenteditable='true'])) {
  user-select: text;
}
.side.macos-desktop.vibrancy { background: var(--color-sidebar-tint, transparent); }

/* A8.1 高度档（基准 workbench.html:262）：矮窗口下侧栏整列滚动、页头压缩。 */
@media (max-height: 530px) {
  .col {
    overflow-y: auto;
  }
  .side .ch { flex-basis: 46px; }
  .sidebar-actions .search { margin-block: 3px; }
}
.side.macos-desktop.vibrancy .ch,
.side.macos-desktop.vibrancy .sidebar-actions,
.side.macos-desktop.vibrancy .side-footer {
  background: transparent;
}
.side.moving {
  transition: width var(--motion-layout), visibility var(--motion-layout);
}
.side.moving .col {
  transition: width var(--motion-layout);
}
.side.collapsed {
  visibility: hidden;
}

.col {
  flex: none;
  min-width: 0;
  display: flex;
  flex-direction: column;
  min-height: 0;
  width: 100%;
  box-sizing: border-box;
  border-right: 1px solid var(--line);
  overflow-y: auto;
  overscroll-behavior: contain;
  scrollbar-width: thin;
  container-type: inline-size;
  container-name: sidebar-col;
  position: relative;
}

.ch {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 0 var(--sb-inset) 0 15px;
  flex: 0 0 60px;
  width: 100%;
  box-sizing: border-box;
  container-type: inline-size;
  container-name: sidebar-header;
}
.side.macos-desktop .ch {
  padding-left: 116px;
  -webkit-app-region: drag;
}
.side.macos-desktop.history-nav .ch {
  padding-left: 168px;
}
.ch-collapse { width: 32px; height: 32px; color: var(--muted); }
.ch-logo {
  height: 23px;
  -webkit-app-region: no-drag;
  width: auto;
  flex: none;
  display: block;
  cursor: pointer;
  user-select: none;
  touch-action: none;
  transition: transform 0.18s ease;
}
.ch-logo:hover {
  transform: scale(1.08);
}
.ch-brand {
  display: flex;
  align-items: center;
  gap: 11px;
  min-width: 0;
  overflow: hidden;
  flex: 1;
  user-select: none;
  touch-action: none;
}
.ch-tail {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  flex: none;
  min-width: 0;
  margin-left: auto;
}
.ch-name {
  font-size: 17px;
  font-weight: 650;
  letter-spacing: -0.45px;
  line-height: 22px;
  color: var(--color-text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.ch-backend {
  flex: none;
  min-width: 0;
  font-family: var(--font-ui);
}
.ch-backend-kind {
  font-family: inherit;
  font-weight: 500;
  color: var(--color-text-muted);
}
.ch-backend-kind.is-v2 {
  color: var(--color-accent);
}
.ch-backend-ep {
  font-family: inherit;
  color: var(--color-text-faint);
  overflow: hidden;
  text-overflow: ellipsis;
}

@container sidebar-col (max-width: 320px) {
  .ch-backend-ep { display: none; }
}
@container sidebar-header (max-width: 136px) {
  .ch-name { display: none; }
}
@container sidebar-header (max-width: 100px) {
  .ch-brand:has(+ .ch-tail :is(.dbg-pill, .upd-pill)) { display: none; }
}

.sidebar-actions {
  display: grid;
  flex: none;
  grid-template-columns: minmax(0, 1fr);
  align-items: center;
  padding: 0 var(--sb-inset);
  position: relative;
  z-index: 1;
  background: var(--color-sidebar-bg);
}
.sidebar-actions .btn-new-chat {
  min-height: 38px;
  padding: 5px 10px;
  gap: 10px;
  font-size: var(--text-base);
  font-weight: 600;
  background: var(--bg);
  border: 1px solid var(--line);
  border-radius: 8px;
  box-shadow: 0 1px 3px #17274106;
}
.sidebar-actions :deep(.kw-icon) { width: 17px; height: 17px; }
.sidebar-actions .btn-new-chat:hover { background: var(--dim); }
.btn-new-chat svg { flex: none; }
.btn-new-chat span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
@container sidebar-col (max-width: 219px) {
  .sidebar-actions :deep(.ui-kbd) { display: none; }
}

.search {
  grid-column: 1 / -1;
  display: flex;
  align-items: center;
  gap: 9px;
  width: 100%;
  min-height: 37px;
  margin: 5px 0 10px;
  padding: 0 9px;
  border: 1px solid transparent;
  border-radius: 9px;
  color: var(--muted);
  cursor: text;
}
.search:hover { background: var(--sb-hover); }
.search:focus-within {
  background: var(--bg);
  border-color: var(--accent);
}
.search-input::placeholder { color: var(--muted); }
.search-icon {
  flex: none;
  transform: translateY(-0.5px);
}
.search-input {
  flex: 1;
  min-width: 0;
  color: var(--fg);
  padding: 0;
  border: none;
  outline: none;
  background: transparent;
  font: 400 var(--text-sm)/1.55 var(--font-ui);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.status-tabs {
  flex: none;
  padding: 0 var(--sb-inset) 8px;
}
.status-seg {
  position: relative;
  isolation: isolate;
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  padding: 3px;
  gap: 3px;
  border-radius: 10px;
  background: var(--dim);
}
.status-seg::before {
  content: '';
  position: absolute;
  z-index: -1;
  inset: 3px auto 3px 3px;
  width: calc((100% - 12px) / 3);
  border-radius: 7px;
  background: var(--bg);
  box-shadow: 0 1px 4px #12274417;
  transition: transform 185ms cubic-bezier(.2, .75, .24, 1);
}
.status-seg:has([data-view=done].is-on)::before { transform: translateX(calc(100% + 3px)); }
.status-seg:has([data-view=workspaces].is-on)::before { transform: translateX(calc(200% + 6px)); }
.ui-seg__item {
  display: flex;
  align-items: center;
  justify-content: center;
  min-width: 0;
  min-height: 29px;
  gap: 7px;
  padding: 3px 0;
  border: 0;
  border-radius: 7px;
  background: transparent;
  font: 400 var(--text-sm)/1.55 var(--font-ui);
  color: var(--muted);
  cursor: pointer;
}
.ui-seg__item.is-on { font-weight: 600; color: var(--fg); }
.ui-seg__item:hover:not(.is-on) { background: var(--dim); }
.ui-seg__item::after {
  position: absolute;
  content: attr(data-hint);
  inset: auto 0 calc(100% + 5px);
  border-radius: 7px;
  padding: 5px 3px;
  background: var(--fg);
  color: var(--bg);
  font: 400 var(--text-xs)/1.55 var(--font-ui);
  pointer-events: none;
  visibility: hidden;
  opacity: 0;
  transition: opacity var(--duration-fast);
}
.ui-seg__item:focus-visible::after { visibility: visible; opacity: 1; }
@media (hover: hover) {
  .ui-seg__item:hover::after { visibility: visible; opacity: 1; transition-delay: 420ms; }
}
.tab-dot { flex: none; width: 6px; height: 6px; border-radius: 50%; background: var(--accent); }
[data-view=workspaces] .tab-dot { background: var(--red); }
@media (prefers-reduced-motion: reduce) {
  .status-seg::before, .ch-logo { transition: none; }
}
@media (max-width: 640px), (pointer: coarse) {
  .side { --sb-btn: 38px; --sb-row: 44px; }
  .ui-seg__item { min-height: 38px; }
  .sidebar-actions :is(.btn-new-chat, .search) { min-height: 44px; }
  .search-input { font-size: 16px; }
  .sidebar-actions :deep(.ui-kbd) { display: none; }
}

.side-footer {
  flex: none;
  position: relative;
  z-index: 1;
  display: flex;
  align-items: center;
  gap: 3px;
  margin-inline: var(--sb-inset);
  padding: 8px 0 calc(8px + env(safe-area-inset-bottom));
  border-top: 1px solid var(--line);
  background: var(--color-sidebar-bg);
}
.side-footer-account {
  flex: 1 1 auto;
  min-width: 0;
}
.side-footer .side-footer-settings {
  flex: none;
  width: max(34px, var(--sb-btn));
  height: max(34px, var(--sb-btn));
  color: var(--muted);
}
.side-footer::before {
  content: '';
  position: absolute;
  left: 0;
  right: 0;
  height: var(--p-sidebar-seam-h);
  pointer-events: none;
  opacity: 0;
  transition: opacity var(--duration-base) var(--ease-out);
  bottom: 100%;
  background:
    linear-gradient(to top, color-mix(in srgb, var(--color-text) 1.5%, transparent), transparent 35%),
    linear-gradient(to top, color-mix(in srgb, var(--color-text) 1%, transparent), transparent 65%),
    linear-gradient(to top, color-mix(in srgb, var(--color-text) 0.75%, transparent), transparent);
  transition-duration: var(--duration-slow);
}
.side-footer--shadowed::before { opacity: 1; }

.folder-drop-overlay {
  position: absolute;
  inset: 0;
  z-index: 1;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: var(--space-3);
  box-sizing: border-box;
  background: color-mix(in srgb, var(--color-sidebar-bg) 72%, transparent);
  pointer-events: none;
  opacity: 0;
  visibility: hidden;
  transition:
    opacity var(--duration-base) ease,
    visibility var(--duration-base);
}
.folder-drop-overlay.show {
  opacity: 1;
  visibility: visible;
}
.folder-drop-card {
  max-width: 100%;
  box-sizing: border-box;
  padding: var(--space-4);
}
.folder-drop-card svg {
  flex: none;
}
.folder-drop-card span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.section-menu-check {
  display: inline-flex;
  flex: none;
  width: 14px;
}
.backend-menu-name {
  font-family: var(--font-mono);
  font-weight: 500;
}
.backend-menu-url {
  margin-left: 8px;
  font-family: var(--font-mono);
  color: var(--color-text-muted);
}
</style>

<style scoped src="@moonshot-ai/app-components/sidebar-row-button.css"></style>

<style scoped src="@moonshot-ai/app-components/drop-card.css"></style>
