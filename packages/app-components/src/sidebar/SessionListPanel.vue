<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, onUpdated, provide, ref, watch, type Directive } from 'vue';
import { useI18n } from 'vue-i18n';
import { createRowMemo } from '@moonshot-ai/app-core/client';
import type { PinnedEntry, Session, WorkspaceGroup as SessionGroup, WorkspaceView } from '@moonshot-ai/app-core/client/types';
import {
  copyTextToClipboard,
  followUiPreferences,
  loadCollapsedWorkspaces,
  loadSessionsSectionCollapsed,
  loadSidebarViewMode,
  pinnedSessionKey,
  pinnedWorkspaceKey,
  saveCollapsedWorkspaces,
  savePinnedCollapsed,
  saveSessionsSectionCollapsed,
  saveSidebarViewMode,
  nativePath,
  UI_PREFERENCE_KEYS,
  pathSearchKey,
  sessionEnvironmentTag,
  type DropPosition,
  type PinnedInsertTarget,
  type SidebarViewMode,
  type WorkspaceSortMode,
} from '@moonshot-ai/app-core/lib';
import { useSidebarTabs, useAppearance } from '@moonshot-ai/app-core';
import { SESSIONS_EXPAND_BATCH, useKimiWebClient } from '@moonshot-ai/app-client/client';
import { cliSessionImportStore, hostsStore, sessionViewsStore, sessionsStore, workspacesStore } from '@moonshot-ai/app-client/stores';
import WorkspaceIcon from '../WorkspaceIcon.vue';
import { useOverlayScrollbar } from '@moonshot-ai/app-client/composables';
import { useSidebarSelection } from './useSidebarSelection';
import { useSidebarMenu } from './useSidebarMenu';
import { track } from '@moonshot-ai/app-client/contracts';
import { Icon, IconButton, isImeKeyEvent, Menu, MenuItem, Tooltip } from '@moonshot-ai/app-ui';
import PinnedSessionList from '../PinnedSessionList.vue';
import SessionRow from '../SessionRow.vue';
import WorkspaceGroup from '../WorkspaceGroup.vue';
import WorkspaceMenu from './WorkspaceMenu.vue';
import WorkspaceDirectory from './WorkspaceDirectory.vue';
import WorkspaceHoverCard from './WorkspaceHoverCard.vue';
import SidebarSectionHeader from './SidebarSectionHeader.vue';
import { useWorkspaceHoverCard } from './useWorkspaceHoverCard';
import { useWorkspaceRename } from './useWorkspaceRename';
import {
  EMPTY_GROUP_RECORD,
  createGroupScopedRecords,
  scopedActiveSessionId,
  sidebarSessionSources,
  workspaceIdsContainingSession,
} from './groupScopedProps';
import { useSessionDrag, usePinnedReturnTarget, useWorkspaceReorder } from '../composables/useSessionDrag';
import { useAnchoredMenu } from '../composables/useAnchoredMenu';

const { t } = useI18n();

const props = withDefaults(
  defineProps<{
    statusTab: 'open' | 'done' | 'workspaces';
    query?: string;
    canEditWorkspace?: boolean;
    workspaceHoverEnabled?: boolean;
    canOpenWorkspaceDirectory?: boolean;
  }>(),
  { canEditWorkspace: false, workspaceHoverEnabled: false, canOpenWorkspaceDirectory: false },
);

const emit = defineEmits<{
  select: [sessionId: string];
  clearQuery: [];
  createInWorkspace: [workspaceId: string];
  addWorkspace: [];
  editWorkspace: [workspace: WorkspaceView];
  generateTitle: [id: string, done: (title: string | null) => void];
  deleteWorkspace: [id: string];
  openWorkspaceDirectory: [path: string];
  'update:statusTab': [tab: 'open' | 'done' | 'workspaces'];
}>();

const client = useKimiWebClient();
const sessionViews = sessionViewsStore();
const workspaces = workspacesStore();
const sessionStore = sessionsStore();

const initialRows = 3;
const allGroups = computed(() => sessionViews.workspaceGroups);
const groups = computed(() => sessionViews.unpinnedWorkspaceGroups);
const pinnedWorkspaceGroups = computed(() => sessionViews.pinnedWorkspaceGroups);
const memoGroups = createRowMemo<SessionGroup>((group) => group.workspace.id);
const groupRows = computed(() => {
  const rows = memoGroups(allGroups.value.map((group) =>
    group.initialCount > initialRows ? { ...group, initialCount: initialRows } : group,
  ));
  return new Map(rows.map((group) => [group.workspace.id, group]));
});
function sidebarGroup(group: SessionGroup): SessionGroup {
  return groupRows.value.get(group.workspace.id) ?? group;
}
const pinnedSessions = computed(() => sessionViews.pinnedSessions);
const pinnedWorkspaceIds = computed(() => workspaces.pinnedWorkspaceIds);
const pinnedWorkspaceIdsSet = computed(() => new Set(pinnedWorkspaceIds.value));
const pinnedEntries = computed<PinnedEntry[]>(() => {
  if (sessionViews.pinnedEntries) return sessionViews.pinnedEntries;
  return [
    ...pinnedWorkspaceGroups.value.map((group) => ({
      key: pinnedWorkspaceKey(group.workspace.id),
      kind: 'workspace' as const,
      group,
    })),
    ...pinnedSessions.value.map((session) => ({
      key: pinnedSessionKey(session.id),
      kind: 'session' as const,
      session,
    })),
  ];
});
const pendingBySession = computed(() => sessionViews.pendingBySession);
const unreadBySession = computed(() => sessionViews.unreadBySession);
const activeWorkspaceId = computed(() => workspaces.activeWorkspaceId);
const workspaceSortMode = computed(() => workspaces.workspaceSortMode);
const activeId = computed(() => sessionStore.activeSessionId ?? '');
const flatSessions = computed(() => {
  if (client.sidebarFlatSessions) return client.sidebarFlatSessions.value;
  const pinned = new Set(workspaces.pinnedWorkspaceIds);
  return client.flatSessions.value.filter((session) => !pinned.has(session.workspaceId ?? ''));
});
const flatHasMore = computed(() =>
  client.sidebarFlatSessionsHasMore
    ? client.sidebarFlatSessionsHasMore.value
    : client.flatSessionsHasMore.value,
);
const flatLoadingMore = client.flatSessionsLoadingMore;
function loadMoreSidebarFlat(): void {
  if (client.loadMoreSidebarFlatSessions) client.loadMoreSidebarFlatSessions();
  else void client.loadMoreFlatSessions();
}
const doneSessions = client.doneSessions;
const doneHasMore = client.doneSessionsHasMore;
const doneLoadingMore = client.doneSessionsLoadingMore;
const initialized = client.initialized;

const {
  workspace: hoverWorkspace,
  cardStyle: hoverCardStyle,
  scheduleOpen: scheduleWorkspaceHoverOpen,
  cancelClose: cancelWorkspaceHoverClose,
  scheduleClose: scheduleWorkspaceHoverClose,
  close: closeWorkspaceHover,
} = useWorkspaceHoverCard();

function onWorkspaceHoverStart(workspace: WorkspaceView, anchor: { right: number; top: number }): void {
  if (props.workspaceHoverEnabled) scheduleWorkspaceHoverOpen(workspace, anchor);
}

function onWorkspaceHoverMouseEnter(workspace: WorkspaceView, event: MouseEvent): void {
  if (!props.workspaceHoverEnabled || wsMenuOpenId.value !== null || renamingId.value === workspace.id) return;
  const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
  onWorkspaceHoverStart(workspace, { right: rect.right, top: rect.top });
}

watch(() => props.workspaceHoverEnabled, (enabled) => {
  if (!enabled) closeWorkspaceHover();
});

const { sidebarTabs } = useSidebarTabs();

const term = computed(() => props.query?.trim().toLowerCase() ?? '');
const listMode = ref<SidebarViewMode>(loadSidebarViewMode());
const multi = ref(false);
const multiButton = ref<HTMLButtonElement | null>(null);
const sessionsEl = ref<HTMLElement | null>(null);
const sourceById = computed(() => new Map(sessionStore.sessions.map((session) => [session.id, session])));
provide(sidebarSessionSources, sourceById);
const directoryGroups = computed(() => {
  const q = term.value;
  if (!q) return allGroups.value;
  const path = pathSearchKey(q);
  return allGroups.value.filter(({ workspace }) =>
    workspace.name.toLowerCase().includes(q) || pathSearchKey(workspace.root).includes(path) ||
    pathSearchKey(workspace.shortPath).includes(path),
  );
});
const resultRows = computed<Session[]>(() => {
  if (!multi.value && (!term.value || props.statusTab === 'workspaces')) return [];
  const q = term.value;
  const projects = new Set(directoryGroups.value.map((group) => group.workspace.id));
  const rows: Session[] = [];
  const seen = new Set<string>();
  function add(row: Session, workspace?: WorkspaceView): void {
    if (seen.has(row.id) || hostsStore().blocked(workspace?.hostId ?? row.hostId)) return;
    const id = workspace?.id ?? row.workspaceId;
    const record = sourceById.value.get(row.id);
    const lastPrompt = row.lastPrompt ?? record?.lastPrompt;
    if (q && !projects.has(id ?? '') && !row.title.toLowerCase().includes(q) && !lastPrompt?.toLowerCase().includes(q)) return;
    seen.add(row.id);
    rows.push({
      ...row,
      workspaceId: id,
      hostId: workspace?.hostId ?? row.hostId,
      workspaceName: workspace?.name ?? row.workspaceName,
      cwdLabel: workspace?.name ?? row.cwdLabel ?? '-',
      environment: row.environment ?? sessionEnvironmentTag(record),
      pullRequest: row.pullRequest ?? record?.pullRequest,
    });
  }
  if (q || props.statusTab !== 'done') {
    for (const row of pinnedSessions.value) add(row);
    for (const group of allGroups.value) for (const row of group.sessions) add(row, group.workspace);
  }
  if (sidebarTabs.value && (q || props.statusTab !== 'open')) {
    for (const row of doneSessions.value) add(row);
  }
  if (listMode.value === 'flat') {
    rows.sort((a, b) => Number(!!b.pinned) - Number(!!a.pinned) || (b.updatedAt ?? '').localeCompare(a.updatedAt ?? ''));
  }
  return rows;
});
const { selected, selectedOpen, selectedDone, selectLabel, running, toggleAll, runBatch } =
  useSidebarSelection(resultRows, sidebarTabs);
const picked = ref(-1);

function resultTargets(): HTMLElement[] {
  const selector = multi.value ? '.batch-row input:enabled' : '.se-open, .ws-dir-open:enabled';
  const root = term.value || multi.value ? sessionsEl.value : sessionsEl.value?.parentElement;
  return Array.from(root?.querySelectorAll<HTMLElement>(selector) ?? [])
    .filter((el) => !el.closest('[inert]'));
}

function focusResult(key: 'ArrowDown' | 'ArrowUp' | 'Enter'): void {
  const targets = resultTargets();
  const n = targets.length;
  if (!n) return;
  if (key === 'Enter') {
    targets[picked.value < 0 || picked.value >= n ? 0 : picked.value]?.click();
    return;
  }
  picked.value = key === 'ArrowDown' ? (picked.value + 1) % n : (Math.max(0, picked.value) + n - 1) % n;
  const next = targets[picked.value];
  next?.scrollIntoView?.({ block: 'nearest' });
  if (!term.value && !multi.value) next?.focus();
}

function toggleMulti(): void {
  if (running.value) return;
  multi.value = !multi.value;
  selected.value.clear();
  if (multi.value) {
    setSessionsCollapsed(false);
    if (props.statusTab !== 'done') void client.loadAllSessions();
  } else multiButton.value?.focus({ preventScroll: true });
}

function onListKeydown(event: KeyboardEvent): void {
  if (isImeKeyEvent(event) || !(event.target instanceof HTMLElement)) return;
  if (event.target.matches('input:not([type=checkbox])') || event.target.closest('.ui-menu')) return;
  if (event.target.matches('.gh-name, .done-gh-name') && (event.key === 'F10' && event.shiftKey || event.key === 'ContextMenu')) {
    event.target.closest('.gh, .done-gh')?.querySelector<HTMLButtonElement>('.gh-more')?.click();
  } else if (event.target.matches('.gh-name, .done-gh-name') && (event.key === 'Enter' || event.key === ' ')) {
    event.target.click();
  } else if (event.key === 'Escape' && (multi.value || term.value)) {
    if (multi.value) toggleMulti();
    else emit('clearQuery');
  } else if (multi.value && (event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'a') {
    toggleAll();
  } else if (['ArrowUp', 'ArrowDown', 'Home', 'End'].includes(event.key)) {
    const targets = resultTargets();
    const index = targets.indexOf(event.target);
    if (index < 0) return;
    const n = targets.length;
    const delta = event.key === 'ArrowUp' ? -1 : 1;
    const next = event.key === 'Home' ? 0 : event.key === 'End' ? n - 1 : (index + delta + n) % n;
    targets[next]?.focus();
  } else return;
  event.preventDefault();
  event.stopPropagation();
}
const sessionsScrolled = ref(false);
const sessionsCanScrollDown = ref(false);
const {
  thumb: sessionsThumb,
  thumbVisible: sessionsThumbVisible,
  scrolling: sessionsScrolling,
  update: updateSessionsThumb,
  markScrolling: markSessionsScrolling,
  onThumbPointerDown: onSessionsThumbPointerDown,
  onListMouseEnter: onSessionsListMouseEnter,
  onListMouseLeave: onSessionsListMouseLeave,
  onThumbMouseEnter: onSessionsThumbMouseEnter,
  onThumbMouseLeave: onSessionsThumbMouseLeave,
} = useOverlayScrollbar(sessionsEl);

const sessionsCollapsed = ref(loadSessionsSectionCollapsed());

function updateSessionsScrollState(el = sessionsEl.value): void {
  if (!el) return;
  if (sessionsCollapsed.value) {
    sessionsScrolled.value = false;
    sessionsCanScrollDown.value = false;
    updateSessionsThumb();
    return;
  }
  sessionsScrolled.value = el.scrollTop > 0;
  sessionsCanScrollDown.value = el.scrollTop + el.clientHeight < el.scrollHeight - 1;
  updateSessionsThumb();
}

function onSessionsScroll(e: Event): void {
  updateSessionsScrollState(e.target as HTMLElement);
  markSessionsScrolling();
  closeWorkspaceHover();
  closeViewMenu();
  workspaceMenuRef.value?.close();
}

let sessionsResizeObserver: ResizeObserver | null = null;
onMounted(() => {
  nextTick(() => {
    updateSessionsScrollState();
    if (typeof ResizeObserver === 'function' && sessionsEl.value) {
      sessionsResizeObserver = new ResizeObserver(scheduleSessionsScrollState);
      sessionsResizeObserver.observe(sessionsEl.value);
    }
  });
});
let sessionsScrollStateFrame = 0;
function scheduleSessionsScrollState(): void {
  if (sessionsScrollStateFrame) return;
  sessionsScrollStateFrame = requestAnimationFrame(() => {
    sessionsScrollStateFrame = 0;
    updateSessionsScrollState();
  });
}
onUpdated(scheduleSessionsScrollState);
const { fontScale } = useAppearance();
watch(fontScale, () => void nextTick(() => updateSessionsScrollState()));
onBeforeUnmount(() => {
  if (sessionsScrollStateFrame) cancelAnimationFrame(sessionsScrollStateFrame);
  sessionsResizeObserver?.disconnect();
  if (flashWsTimer) clearTimeout(flashWsTimer);
  if (flashSessionTimer) clearTimeout(flashSessionTimer);
});

function setSessionsCollapsed(next: boolean): void {
  if (sessionsCollapsed.value === next) return;
  sessionsCollapsed.value = next;
  saveSessionsSectionCollapsed(next);
  if (next) {
    closeWorkspaceHover();
    cancelRenameWorkspace();
  }
  updateSessionsScrollState();
}

function toggleSessionsCollapsed(): void {
  setSessionsCollapsed(!sessionsCollapsed.value);
}

watch([() => props.statusTab, sidebarTabs], () => {
  multi.value = false;
  selected.value.clear();
  setSessionsCollapsed(false);
});
watch([term, multi, () => props.statusTab], () => {
  picked.value = -1;
  if (term.value) setSessionsCollapsed(false);
  if (sessionsEl.value) sessionsEl.value.scrollTop = 0;
  closeWorkspaceHover();
});

const collapsedIds = ref<Set<string>>(new Set(loadCollapsedWorkspaces()));

function isCollapsed(id: string): boolean {
  return collapsedIds.value.has(id);
}

function toggleCollapse(id: string): void {
  const next = new Set(collapsedIds.value);
  if (next.has(id)) next.delete(id);
  else next.add(id);
  collapsedIds.value = next;
  saveCollapsedWorkspaces(next);
}

function collapseAllWorkspaces(): void {
  setSessionsCollapsed(false);
  const next = new Set(allGroups.value.map((g) => g.workspace.id));
  collapsedIds.value = next;
  saveCollapsedWorkspaces(next);
}

function expandAllWorkspaces(): void {
  setSessionsCollapsed(false);
  const next = new Set<string>();
  collapsedIds.value = next;
  saveCollapsedWorkspaces(next);
}

const allCollapsed = computed(
  () =>
    allGroups.value.length > 0 &&
    allGroups.value.every((g) => collapsedIds.value.has(g.workspace.id)),
);

const visibleLimits = ref<Map<string, number>>(new Map());

function visibleLimit(id: string): number | undefined {
  return visibleLimits.value.get(id);
}

function onExpand(id: string): void {
  const group = allGroups.value.find((g) => g.workspace.id === id);
  if (!group) return;
  const next = (visibleLimits.value.get(id) ?? sidebarGroup(group).initialCount) + SESSIONS_EXPAND_BATCH;
  const limits = new Map(visibleLimits.value);
  limits.set(id, next);
  visibleLimits.value = limits;
  if (group.sessions.length < next && group.hasMore) {
    void client.loadMoreSessions(id);
  }
}

function onCollapse(id: string): void {
  if (!visibleLimits.value.has(id)) return;
  const limits = new Map(visibleLimits.value);
  limits.delete(id);
  visibleLimits.value = limits;
}

const {
  pinnedDragSession,
  workspaceDragId,
  workspaceDragOver: dragOver,
  startSessionRowDrag,
} = useSessionDrag();

const { onDragOver: onGroupDragOver, onDrop: onGroupDrop } = useWorkspaceReorder({
  getOrder: () => allGroups.value.map((g) => g.workspace.id),
  onReorder: (next) => void client.reorderWorkspaces(next),
  enabled: () =>
    workspaceSortMode.value === 'manual' &&
    !pinnedWorkspaceIdsSet.value.has(workspaceDragId.value ?? ''),
});

function onDropPinnedSession(id: string): void {
  client.unpinSession(id);
}

onBeforeUnmount(
  followUiPreferences(
    [
      UI_PREFERENCE_KEYS.sidebarSessionsSectionCollapsed,
      UI_PREFERENCE_KEYS.sidebarCollapsedWorkspaces,
      UI_PREFERENCE_KEYS.sidebarViewMode,
    ],
    () => {
      sessionsCollapsed.value = loadSessionsSectionCollapsed();
      collapsedIds.value = new Set(loadCollapsedWorkspaces());
      listMode.value = loadSidebarViewMode();
    },
  ),
);

const sectionHeaderTitle = computed(() => {
  if (term.value) {
    const count = props.statusTab === 'workspaces' && !multi.value ? directoryGroups.value.length : resultRows.value.length;
    return `${t('sidebar.search')} · ${count}`;
  }
  if (props.statusTab === 'workspaces') return t('sidebar.allProjects');
  return listMode.value === 'grouped' ? t('sidebar.projectSessions') : t('sidebar.sessionsHeader');
});

const sectionFoldLabel = computed(() => {
  const isProjects =
    props.statusTab === 'workspaces' || (props.statusTab !== 'done' && listMode.value === 'grouped');
  if (isProjects) {
    return sessionsCollapsed.value
      ? t('sidebar.expandProjectsSection')
      : t('sidebar.collapseProjectsSection');
  }
  return sessionsCollapsed.value
    ? t('sidebar.expandSessionsSection')
    : t('sidebar.collapseSessionsSection');
});

function setListMode(mode: SidebarViewMode): void {
  setSessionsCollapsed(false);
  if (listMode.value === mode) return;
  listMode.value = mode;
  saveSidebarViewMode(mode);
}

function visibleGroupRowIds(group: (typeof groups.value)[number]): string[] {
  const cap = visibleLimit(group.workspace.id) ?? sidebarGroup(group).initialCount;
  const head = group.sessions.slice(0, cap);
  if (activeId.value && !head.some((s) => s.id === activeId.value)) {
    const active = group.sessions.find((s) => s.id === activeId.value);
    if (active) return [...head, active].map((s) => s.id);
  }
  return head.map((s) => s.id);
}

function pinnedGroupRowCount(group: (typeof groups.value)[number]): number {
  if (isCollapsed(group.workspace.id)) return 1;
  const limit = visibleLimit(group.workspace.id) ?? sidebarGroup(group).initialCount;
  const canExpand = group.sessions.length > limit || group.hasMore || group.loadingMore;
  const canCollapse = limit > sidebarGroup(group).initialCount;
  const contentRows = group.sessions.length === 0 ? 1 : visibleGroupRowIds(group).length;
  return 1 + contentRows + (canExpand || canCollapse ? 1 : 0);
}

const flatLimit = 6;
const flatOpenExpanded = ref(false);
const flatDoneExpanded = ref(false);
const expandedDoneGroups = ref(new Set<string>());

function previewRows(rows: Session[], limit: number, expanded: boolean): Session[] {
  if (expanded || rows.length <= limit) return rows;
  return rows.filter((row, index) => index < limit || row.id === activeId.value);
}

const visibleFlat = computed(() => previewRows(flatSessions.value, flatLimit, flatOpenExpanded.value));
const visibleDone = computed(() => previewRows(doneSessions.value, flatLimit, flatDoneExpanded.value));

function toggleDoneGroup(id: string): void {
  if (!expandedDoneGroups.value.delete(id)) expandedDoneGroups.value.add(id);
}

const pinnedWorkspaceRowCount = computed(() =>
  pinnedWorkspaceGroups.value.reduce((total, group) => total + pinnedGroupRowCount(group), 0),
);

const siblingOrder = computed<string[]>(() => {
  if (multi.value) return [];
  if (props.statusTab === 'workspaces') {
    return directoryGroups.value.filter((g) => !hostsStore().blocked(g.workspace.hostId)).map((g) => g.workspace.id);
  }
  if (term.value) return resultRows.value.map((row) => row.id);
  if (props.statusTab === 'open') {
    const pinnedSiblingIds = pinnedEntries.value.flatMap((entry) =>
      entry.kind === 'workspace' ? visibleGroupRowIds(entry.group) : [entry.session.id],
    );
    if (listMode.value === 'flat') {
      return [...pinnedSiblingIds, ...visibleFlat.value.map((s) => s.id)];
    }
    return [...pinnedSiblingIds, ...groups.value.flatMap((g) => visibleGroupRowIds(g))];
  }
  if (listMode.value === 'flat') return visibleDone.value.map((s) => s.id);
  return doneGroups.value.flatMap((g) => g.visible.map((s) => s.id));
});

function groupOfSession(id: string): string | null {
  if (props.statusTab === 'open') {
    return allGroups.value.find((g) => g.sessions.some((s) => s.id === id))?.workspace.id ?? null;
  }
  if (props.statusTab === 'done') {
    return doneGroups.value.find((g) => g.sessions.some((s) => s.id === id))?.workspace.id ?? null;
  }
  return null;
}

function getSiblingOrder(): string[] {
  return siblingOrder.value;
}

function expandGroupIfCollapsed(wsId: string | null, sessionId?: string): void {
  if (term.value) return;
  if (props.statusTab === 'open') {
    if (sessionId !== undefined && pinnedSessions.value.some((s) => s.id === sessionId)) {
      revealPinnedSection();
      return;
    }
    if (wsId !== null && pinnedWorkspaceIdsSet.value.has(wsId)) {
      revealPinnedSection();
      if (isCollapsed(wsId)) toggleCollapse(wsId);
      return;
    }
  }
  setSessionsCollapsed(false);
  if (wsId !== null && isCollapsed(wsId)) toggleCollapse(wsId);
}

const openGroups = computed(() => {
  if (!sidebarTabs.value) return groups.value;
  const doneIds = new Set(doneSessions.value.map((session) => session.workspaceId));
  return groups.value.filter((group) =>
    group.sessions.length > 0 || group.workspace.id === activeWorkspaceId.value ||
    (!group.pinnedCount && !doneIds.has(group.workspace.id)),
  );
});

const displayedOpenGroups = computed(() => [...pinnedWorkspaceGroups.value, ...openGroups.value]);

const openGroupIdsWithActiveSession = computed(() =>
  workspaceIdsContainingSession(displayedOpenGroups.value, activeId.value),
);

function groupActiveId(workspaceId: string): string {
  return scopedActiveSessionId(activeId.value, openGroupIdsWithActiveSession.value.has(workspaceId));
}

const scopePendingByGroup = createGroupScopedRecords<{ approvals: number; questions: number }>(
  (a, b) => a.approvals === b.approvals && a.questions === b.questions,
);
const scopeUnreadByGroup = createGroupScopedRecords<boolean>();
const pendingByOpenGroup = computed(() => scopePendingByGroup(displayedOpenGroups.value, pendingBySession.value));
const unreadByOpenGroup = computed(() => scopeUnreadByGroup(displayedOpenGroups.value, unreadBySession.value));

const doneGroups = computed(() => {
  const byProject = new Map<string, Session[]>();
  for (const row of doneSessions.value) {
    if (!row.workspaceId) continue;
    const rows = byProject.get(row.workspaceId) ?? [];
    rows.push({ ...row, cwdLabel: undefined });
    byProject.set(row.workspaceId, rows);
  }
  return allGroups.value.flatMap(({ workspace }) => {
    const sessions = byProject.get(workspace.id);
    if (!sessions) return [];
    const expanded = expandedDoneGroups.value.has(workspace.id);
    const visible = previewRows(sessions, initialRows, expanded);
    return [{ workspace, sessions, visible, expanded }];
  });
});

watch(allGroups, (next) => {
  const ids = new Set(next.map((group) => group.workspace.id));
  for (const id of visibleLimits.value.keys()) if (!ids.has(id)) visibleLimits.value.delete(id);
  for (const id of expandedDoneGroups.value) if (!ids.has(id)) expandedDoneGroups.value.delete(id);
});

watch(
  () => initialized.value,
  (ready) => {
    if (!ready) return;
    if (props.statusTab === 'open' && listMode.value === 'flat' && client.ensureSidebarFlatSessions) {
      void client.ensureSidebarFlatSessions();
    } else {
      void client.ensureFlatSessions();
    }
    void client.ensureDoneSessions();
  },
  { immediate: true },
);

watch(
  [
    () => initialized.value,
    () => props.statusTab === 'open' && listMode.value === 'flat',
    () => workspaces.pinnedWorkspaceIds.join('\0'),
  ],
  ([ready, flatActive]) => {
    if (!ready || !flatActive) return;
    if (client.ensureSidebarFlatSessions) {
      void client.ensureSidebarFlatSessions();
    } else {
      void client.ensureFlatSessions();
    }
  },
);

const viewMenuRef = ref<InstanceType<typeof Menu> | null>(null);
const {
  open: viewMenuOpen,
  menuStyle: viewMenuStyle,
  toggleAnchored: toggleViewMenuAnchored,
  close: closeViewMenu,
} = useAnchoredMenu(viewMenuRef);

const { focusMenu, onMenuKeydown } = useSidebarMenu(closeViewMenu);
async function toggleViewMenu(e: MouseEvent): Promise<void> {
  const anchor = e.currentTarget instanceof HTMLElement ? e.currentTarget : null;
  await toggleViewMenuAnchored(e, 'right');
  if (viewMenuOpen.value) focusMenu(viewMenuRef.value?.el, anchor);
}

function chooseListMode(mode: SidebarViewMode): void {
  setListMode(mode);
  closeViewMenu();
}

function chooseSortMode(mode: WorkspaceSortMode): void {
  client.setWorkspaceSortMode(mode);
  closeViewMenu();
}

function openSessionAdmin(): void {
  client.openSessionAdmin();
  closeViewMenu();
}

const cliImport = cliSessionImportStore();

function openCliSessionImport(): void {
  closeViewMenu();
  void cliImport.openDialog();
}

const renamingFlatId = ref<string | null>(null);

const flatLikeListActive = computed(
  () => !sessionsCollapsed.value && props.statusTab === 'open' && listMode.value === 'flat',
);

const {
  dropHover: flatPinnedDropHover,
  onDragOver: onSessionsPinnedDragOver,
  onDrop: onSessionsPinnedDrop,
  onDragLeave: onSessionsPinnedDragLeave,
} = usePinnedReturnTarget({
  isTarget: () => flatLikeListActive.value,
  onReturn: (id) => client.unpinSession(id),
});

function handleGhClick(wsId: string, e: MouseEvent): void {
  closeWorkspaceHover();
  if ((e.target as Element).closest('.gh-more, .gh-add')) return;
  toggleCollapse(wsId);
}

function onSelectSession(sessionId: string): void {
  emit('select', sessionId);
}

const pinnedListRef = ref<InstanceType<typeof PinnedSessionList> | null>(null);

function revealPinnedSection(): void {
  if (props.statusTab !== 'open') emit('update:statusTab', 'open');
  if (pinnedListRef.value) {
    pinnedListRef.value.expand();
  } else {
    savePinnedCollapsed(false);
  }
}

function onPinSession(id: string): void {
  revealPinnedSection();
  client.togglePinSession(id);
}

function onPinWorkspace(workspace: WorkspaceView): void {
  if (!workspaces.pinnedWorkspaceIds.includes(workspace.id)) revealPinnedSection();
  client.togglePinWorkspace(workspace.id);
}

function onReloadSession(id: string): void {
  track('session_menu_action', { action: 'reload' });
  void client.reloadSession(id);
}

function onDropPin(id: string, target?: PinnedInsertTarget): void {
  revealPinnedSection();
  client.pinSession(id, target);
}

function onDropPinWorkspace(workspaceId: string, target?: PinnedInsertTarget): void {
  revealPinnedSection();
  client.pinWorkspace(workspaceId, target);
}

function onReorderPinned(fromKey: string, toKey: string, position: DropPosition): void {
  client.reorderPinned(fromKey, toKey, position);
}

const flashSessionId = ref<string | null>(null);
let flashSessionTimer: ReturnType<typeof setTimeout> | null = null;

function readDurationMs(el: HTMLElement, token: string): number {
  const raw = getComputedStyle(el).getPropertyValue(token).trim();
  const match = /^([\d.]+)(ms|s)$/.exec(raw);
  if (!match) return 0;
  const value = Number.parseFloat(match[1]!);
  return match[2] === 's' ? value * 1000 : value;
}

function scrollBehavior(): ScrollBehavior {
  return window.matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth';
}

function flashSessionRow(sessionId: string, row: HTMLElement): void {
  flashSessionId.value = sessionId;
  if (flashSessionTimer) clearTimeout(flashSessionTimer);
  flashSessionTimer = setTimeout(() => {
    flashSessionId.value = null;
    flashSessionTimer = null;
  }, readDurationMs(row, '--duration-flash'));
}

function locateSession(sessionId: string): void {
  if (multi.value && !running.value) toggleMulti();
  if (listMode.value === 'flat' && flatSessions.value.some((s) => s.id === sessionId) && !visibleFlat.value.some((s) => s.id === sessionId)) {
    flatOpenExpanded.value = true;
  }
  const pinnedGroup = pinnedWorkspaceGroups.value.find((g) => g.sessions.some((s) => s.id === sessionId));
  const pinned = !!pinnedGroup || pinnedSessions.value.some((s) => s.id === sessionId);
  if (pinned) {
    revealPinnedSection();
    if (pinnedGroup && isCollapsed(pinnedGroup.workspace.id)) toggleCollapse(pinnedGroup.workspace.id);
  } else {
    if (props.statusTab !== 'open') emit('update:statusTab', 'open');
    setSessionsCollapsed(false);
    if (listMode.value === 'grouped') {
      const group = groups.value.find((g) => g.sessions.some((s) => s.id === sessionId));
      if (group && isCollapsed(group.workspace.id)) toggleCollapse(group.workspace.id);
    }
  }
  void nextTick(() => {
    const root = pinned ? (pinnedListRef.value?.$el as HTMLElement | null) : sessionsEl.value;
    const row = [...(root?.querySelectorAll<HTMLElement>('[data-session-id]') ?? [])].find(
      (el) => el.dataset.sessionId === sessionId,
    );
    if (!row) return;
    row.scrollIntoView({ block: pinned ? 'nearest' : 'start', behavior: scrollBehavior() });
    flashSessionRow(sessionId, row);
  });
}

const flashWsId = ref<string | null>(null);
let flashWsTimer: ReturnType<typeof setTimeout> | null = null;

function locateWorkspace(workspaceId: string): void {
  if (multi.value && !running.value) toggleMulti();
  const pinned = pinnedWorkspaceGroups.value.some((group) => group.workspace.id === workspaceId);
  if (pinned) revealPinnedSection();
  else {
    if (props.statusTab !== 'open') emit('update:statusTab', 'open');
    if (listMode.value !== 'grouped') setListMode('grouped');
    setSessionsCollapsed(false);
  }
  if (isCollapsed(workspaceId)) toggleCollapse(workspaceId);
  client.openWorkspace(workspaceId);
  void nextTick(() => {
    const root = pinned ? (pinnedListRef.value?.$el as HTMLElement | null) : sessionsEl.value;
    const target = [...(root?.querySelectorAll<HTMLElement>('[data-ws-id]') ?? [])].find(
      (el) => el.dataset.wsId === workspaceId,
    );
    target?.scrollIntoView({ block: 'start', behavior: scrollBehavior() });
    if (!target) return;
    flashWsId.value = workspaceId;
    if (flashWsTimer) clearTimeout(flashWsTimer);
    flashWsTimer = setTimeout(() => {
      flashWsId.value = null;
      flashWsTimer = null;
    }, readDurationMs(target, '--duration-flash'));
  });
}

const {
  renamingId,
  renameValue,
  renameInputRef,
  startRenameWorkspace,
  confirmRenameWorkspace,
  cancelRenameWorkspace,
  updateRenameValue,
} = useWorkspaceRename();

onBeforeUnmount(() => cancelRenameWorkspace());

function getRenameInputRef() {
  return renameInputRef;
}

function setDoneRenameRef(element: unknown): void {
  renameInputRef.value = element instanceof HTMLInputElement ? element : null;
}

const wsMenuOpenId = ref<string | null>(null);
const workspaceMenuRef = ref<InstanceType<typeof WorkspaceMenu> | null>(null);

function openGhMenu(ws: WorkspaceView, e: MouseEvent): void {
  e.preventDefault();
  e.stopPropagation();
  closeWorkspaceHover();
  void workspaceMenuRef.value?.openContext(e, ws);
}

function toggleWsMenu(ws: WorkspaceView, e: MouseEvent): void {
  closeWorkspaceHover();
  void workspaceMenuRef.value?.toggle(e, ws);
}

function copyWsPath(ws: WorkspaceView): void {
  void copyTextToClipboard(nativePath(ws.root));
}

function startRenameWs(ws: WorkspaceView): void {
  startRenameWorkspace(ws.id, ws.name);
}

function deleteWs(ws: WorkspaceView): void {
  emit('deleteWorkspace', ws.id);
}

const workspaceOrderIds = computed(() => allGroups.value.map((g) => g.workspace.id));
const movableWorkspaceIds = computed(() =>
  workspaceOrderIds.value.filter((id) => !pinnedWorkspaceIdsSet.value.has(id)),
);

function onMoveWorkspace(delta: 1 | -1, ws: WorkspaceView): void {
  if (workspaceSortMode.value !== 'manual') return;
  const movable = movableWorkspaceIds.value;
  const from = movable.indexOf(ws.id);
  const neighborId = movable[from + delta];
  if (from < 0 || neighborId === undefined) return;
  const next = [...workspaceOrderIds.value];
  const fromIndex = next.indexOf(ws.id);
  const toIndex = next.indexOf(neighborId);
  if (fromIndex < 0 || toIndex < 0) return;
  next[fromIndex] = neighborId;
  next[toIndex] = ws.id;
  void client.reorderWorkspaces(next);
}

// The shared group also renders in other surfaces; bind navigation semantics
// only to this panel's project headings, not to the session buttons below them.
function updateHeading(root: HTMLElement, group: SessionGroup): void {
  const heading = root.querySelector<HTMLElement>('.gh-name');
  if (!heading) return;
  const { workspace } = group;
  const total = group.hasMore ? Math.max(group.sessions.length, workspace.sessionCount - group.pinnedCount) : group.sessions.length;
  heading.dataset.count = String(total);
  heading.tabIndex = 0;
  heading.setAttribute('role', 'button');
  heading.setAttribute('aria-expanded', String(!isCollapsed(workspace.id)));
  heading.setAttribute('aria-label', `${workspace.name} · ${t('sidebar.projectCount', { count: total })}`);
  const more = root.querySelector<HTMLElement>('.show-more:not(:disabled) .show-more-label');
  const remaining = total - visibleGroupRowIds(group).length;
  if (more) more.dataset.remaining = remaining > 0 ? ` · ${remaining}` : '';
  root.querySelector('.gh-more')?.setAttribute('aria-label', t('sidebar.projectOptions', { name: workspace.name }));
  root.querySelector('.gh-add')?.setAttribute('aria-label', t('sidebar.newInProject', { name: workspace.name }));
}
const vProjectHeading: Directive<HTMLElement, SessionGroup> = {
  mounted: (root, binding) => updateHeading(root, binding.value),
  updated: (root, binding) => updateHeading(root, binding.value),
};

function updatePinnedHeadings(root: HTMLElement): void {
  if (pinnedWorkspaceGroups.value.length === 0) return;
  for (const row of root.querySelectorAll<HTMLElement>('[data-ws-id]')) {
    const group = groupRows.value.get(row.dataset.wsId ?? '');
    if (group) updateHeading(row, group);
  }
}
const vPinnedHeadings: Directive<HTMLElement> = {
  mounted: updatePinnedHeadings,
  updated: updatePinnedHeadings,
};

const openGroupListeners = {
  onGroupClick: handleGhClick,
  onWorkspaceHoverStart,
  onWorkspaceHoverEnd: scheduleWorkspaceHoverClose,
  onGroupContextmenu: openGhMenu,
  onToggleWsMenu: toggleWsMenu,
  onCreateInWorkspace: (id: string) => emit('createInWorkspace', id),
  onSelectSession,
  onRenameSession: (id: string, title: string) => void client.renameSession(id, title),
  onGenerateSessionTitle: (id: string, done: (title: string | null) => void) => emit('generateTitle', id, done),
  onArchiveSession: (id: string) => void client.archiveSessionWithToast(id),
  onDeleteSession: (id: string) => void client.deleteSessionWithToast(id),
  onForkSession: (id: string) => void client.forkSession(id),
  onReloadSession,
  onExportSession: (id: string) => void client.exportSessionWithToast(id),
  onPinSession,
  onDropPinnedSession,
  onExpand,
  onCollapse,
  onConfirmRename: confirmRenameWorkspace,
  onCancelRename: cancelRenameWorkspace,
  onUpdateRenameValue: updateRenameValue,
};

defineExpose({
  focusResult,
  revealPinnedSection,
  locateSession,
  locateWorkspace,
  getSiblingOrder,
  groupOfSession,
  expandGroupIfCollapsed,
  sessionsCanScrollDown,
});
</script>

<template>
  <div class="session-list-panel" @keydown="onListKeydown">
    <div
      v-pinned-headings="[collapsedIds, visibleLimits]"
      class="sessions-head"
      :class="{ 'sessions-head--scrolled': sessionsScrolled }"
    >
      <PinnedSessionList
        v-if="!multi && !term && pinnedEntries.length > 0 && statusTab === 'open'"
        ref="pinnedListRef"
        :sessions="pinnedSessions"
        :entries="pinnedEntries"
        :pinned-workspace-ids="pinnedWorkspaceIds"
        :workspace-row-count="pinnedWorkspaceRowCount"
        :active-id="activeId"
        :pending-by-session="pendingBySession"
        :unread-by-session="unreadBySession"
        state-tag="open"
        :flash-session-id="flashSessionId"
        :flash-workspace-id="flashWsId"
        @select-session="onSelectSession"
        @rename-session="(id, title) => void client.renameSession(id, title)"
        @generate-session-title="(id, done) => emit('generateTitle', id, done)"
        @archive-session="(id) => void client.archiveSessionWithToast(id)"
        @delete-session="(id) => void client.deleteSessionWithToast(id)"
        @fork-session="(id) => void client.forkSession(id)"
        @export-session="(id) => void client.exportSessionWithToast(id)"
        @pin-session="onPinSession"
        @reload-session="onReloadSession"
        @drop-pin="onDropPin"
        @drop-pin-workspace="onDropPinWorkspace"
        @reorder-pinned="onReorderPinned"
      >
        <template #workspace="{ group: g }">
          <WorkspaceGroup
            :group="sidebarGroup(g)"
            :active-workspace-id="activeWorkspaceId"
            :active-id="groupActiveId(g.workspace.id)"
            :renaming-id="renamingId"
            :rename-value="renameValue"
            :rename-input-ref="getRenameInputRef()"
            :pending-by-session="pendingByOpenGroup.get(g.workspace.id) ?? EMPTY_GROUP_RECORD"
            :unread-by-session="unreadByOpenGroup.get(g.workspace.id) ?? EMPTY_GROUP_RECORD"
            :ws-menu-open-id="wsMenuOpenId"
            :sortable="true"
            :in-pinned-section="true"
            :is-collapsed="isCollapsed"
            :visible-limit="visibleLimit"
            :flash-session-id="flashSessionId"
            :workspace-hover-enabled="workspaceHoverEnabled"
            state-tag="open"
            v-bind="openGroupListeners"
          />
        </template>
      </PinnedSessionList>
      <SidebarSectionHeader
        :title="sectionHeaderTitle"
        :collapsed="sessionsCollapsed"
        :toggle-label="sectionFoldLabel"
        label-class="side-section-label"
        heading-class="side-section-heading"
        title-class="side-section-title"
        toggle-class="side-section-fold"
        collapsed-toggle-class="side-section-fold--on"
        actions-class="side-section-actions"
        title-test-id="scope"
        toggle-test-id="navFold"
        @toggle="toggleSessionsCollapsed"
      >
        <template #actions>
          <IconButton
            v-if="!multi && !term && statusTab !== 'workspaces' && listMode === 'grouped' && allGroups.length"
            class="side-section-toggle"
            size="sm"
            :label="allCollapsed ? t('sidebar.expandAll') : t('sidebar.collapseAll')"
            :tooltip="allCollapsed ? t('sidebar.expandAll') : t('sidebar.collapseAll')"
            @click.stop="allCollapsed ? expandAllWorkspaces() : collapseAllWorkspaces()"
          >
            <Icon v-if="allCollapsed" name="expand" />
            <Icon v-else name="collapse" />
          </IconButton>
          <Tooltip v-if="!multi" :text="t('sidebar.newWorkspace')">
            <IconButton
              class="side-section-toggle"
              size="sm"
              data-testid="navAdd"
              :label="t('sidebar.newWorkspace')"
              @click.stop="emit('addWorkspace')"
            >
              <Icon name="folder-plus" />
            </IconButton>
          </Tooltip>
          <Tooltip :text="t('sidebar.viewSwitcher')">
            <IconButton
              class="side-section-toggle side-section-view"
              size="sm"
              data-testid="navView"
              :label="t('sidebar.viewSwitcher')"
              aria-haspopup="menu"
              :aria-expanded="viewMenuOpen"
              @click.stop="toggleViewMenu"
            >
              <Icon name="view-switch" />
            </IconButton>
          </Tooltip>
          <button
            ref="multiButton"
            type="button"
            class="multi"
            data-testid="multi"
            :disabled="running"
            :aria-pressed="multi"
            :aria-label="multi ? t('common.cancel') : t('sidebar.select')"
            @click="toggleMulti"
          >
            <Icon :name="multi ? 'close' : 'checkbox-checked'" />
            <span>{{ multi ? t('common.cancel') : t('sidebar.select') }}</span>
          </button>
        </template>
      </SidebarSectionHeader>
      <div v-if="multi" class="batch" data-testid="batch" :aria-busy="running">
        <div class="batch-summary">
          <label>
            <input
              data-testid="selectAll"
              type="checkbox"
              :disabled="running || !resultRows.length"
              :checked="!!selected.size && selected.size === resultRows.length"
              :indeterminate="!!selected.size && selected.size < resultRows.length"
              @change="toggleAll"
            />
            {{ t('sidebar.selectAll') }}
          </label>
          <span role="status">{{ t('sidebar.selectionCount', { count: selected.size, total: resultRows.length }) }}</span>
        </div>
        <div class="batch-actions">
          <button v-if="selectedOpen.length || (!selected.size && statusTab !== 'done')" type="button" data-testid="batchArchive" :disabled="running || !selectedOpen.length" @click="runBatch('archive')">
            {{ selectLabel }}
          </button>
          <button v-if="selectedDone.length || (!selected.size && statusTab === 'done')" type="button" data-testid="batchRestore" :disabled="running || !selectedDone.length" @click="runBatch('restore')">
            {{ t('sidebar.reopen') }}
          </button>
          <button type="button" class="danger" data-testid="batchDelete" :disabled="running || !selected.size" @click="runBatch('delete')">
            {{ t('sidebar.delete') }}
          </button>
        </div>
      </div>
    </div>

    <div
      ref="sessionsEl"
      class="sessions"
      data-testid="sessions"
      :class="{
        scrolling: sessionsScrolling,
        'sessions--collapsed': sessionsCollapsed,
        'pinned-drag-active': flatLikeListActive && pinnedDragSession !== null,
        'flat-pinned-drop-hover': flatPinnedDropHover,
      }"
      :inert="sessionsCollapsed || undefined"
      @scroll="onSessionsScroll"
      @dragover="onSessionsPinnedDragOver"
      @drop="onSessionsPinnedDrop"
      @dragleave="onSessionsPinnedDragLeave"
      @mouseenter="onSessionsListMouseEnter"
      @mouseleave="onSessionsListMouseLeave"
    >
      <template v-if="multi || (term && statusTab !== 'workspaces')">
        <template v-for="(s, index) in resultRows" :key="s.id">
          <label v-if="multi" class="batch-row" :class="{ picked: picked === index }" :data-session-id="s.id">
            <input v-model="selected" type="checkbox" :value="s.id" :disabled="running" />
            <span>
              <b>{{ s.title || t('sidebar.untitledSession') }}</b>
              <small>{{ s.workspaceName }}</small>
            </span>
            <Icon v-if="s.archived" name="check" :label="t('sidebar.tabDone')" />
          </label>
          <SessionRow
            v-else
            :session="s"
            :data-session-id="s.id"
            :class="{ picked: picked === index }"
            :active="s.id === activeId"
            :approval-count="pendingBySession[s.id]?.approvals ?? 0"
            :question-count="pendingBySession[s.id]?.questions ?? 0"
            :unread="unreadBySession[s.id] ?? false"
            :state-tag="s.archived ? 'done' : 'open'"
            @select="onSelectSession"
            @rename="(id, title) => void client.renameSession(id, title)"
            @generate-title="(id, done) => emit('generateTitle', id, done)"
            @archive="(id) => void client.archiveSessionWithToast(id)"
            @restore="(id) => void client.restoreSessionWithToast(id)"
            @delete="(id) => void client.deleteSessionWithToast(id)"
            @fork="(id) => void client.forkSession(id)"
            @reload="onReloadSession"
            @export="(id) => void client.exportSessionWithToast(id)"
            @pin="onPinSession"
          />
        </template>
        <div v-if="!resultRows.length && (multi || !directoryGroups.length)" class="empty">
          {{ term ? t('sidebar.searchNoResults') : t('sidebar.noSessions') }}
        </div>
        <button
          v-if="sidebarTabs && doneHasMore && (term || statusTab !== 'open')"
          class="show-more"
          type="button"
          :disabled="doneLoadingMore || running"
          @click="client.loadMoreDoneSessions()"
        >
          {{ doneLoadingMore ? t('sidebar.loadingMore') : t('sidebar.loadMore') }} · {{ t('sidebar.tabDone') }}
        </button>
      </template>
      <template v-else-if="statusTab === 'open'">
        <template v-if="listMode === 'flat'">
          <SessionRow
            v-for="s in visibleFlat"
            :key="s.id"
            :data-session-id="s.id"
            :class="{ 'se-locate-flash': flashSessionId === s.id }"
            :session="s"
            :active="s.id === activeId"
            :approval-count="pendingBySession[s.id]?.approvals ?? 0"
            :question-count="pendingBySession[s.id]?.questions ?? 0"
            :unread="unreadBySession[s.id] ?? false"
            state-tag="open"
            :draggable="renamingFlatId !== s.id"
            @dragstart="startSessionRowDrag"
            @rename-state-change="renamingFlatId = $event ? s.id : null"
            @select="onSelectSession"
            @rename="(id, title) => void client.renameSession(id, title)"
            @generate-title="(id, done) => emit('generateTitle', id, done)"
            @archive="(id) => void client.archiveSessionWithToast(id)"
            @delete="(id) => void client.deleteSessionWithToast(id)"
            @fork="(id) => void client.forkSession(id)"
            @reload="onReloadSession"
            @export="(id) => void client.exportSessionWithToast(id)"
            @pin="onPinSession"
          />
          <div
            v-if="flatSessions.length === 0 && !flatHasMore && pinnedSessions.length === 0 && pinnedWorkspaceGroups.length === 0"
            class="empty"
          >
            {{ t('sidebar.noSessions') }}
          </div>
          <button
            v-if="flatOpenExpanded || visibleFlat.length < flatSessions.length"
            class="show-more"
            type="button"
            :aria-expanded="flatOpenExpanded"
            @click="flatOpenExpanded = !flatOpenExpanded"
          >
            <Icon :name="flatOpenExpanded ? 'chevron-up' : 'chevron-down'" size="sm" />
            {{ flatOpenExpanded ? t('sidebar.showLess') : `${t('sidebar.showMore')} · ${flatSessions.length - visibleFlat.length}` }}
          </button>
          <div v-if="flatHasMore && visibleFlat.length === flatSessions.length" class="show-more-row">
            <button
              class="show-more"
              :disabled="flatLoadingMore"
              @click.stop="loadMoreSidebarFlat()"
            >
              <span class="show-more-label">{{
                flatLoadingMore ? t('sidebar.loadingMore') : t('sidebar.loadMore')
              }}</span>
              <Icon name="chevron-down" size="sm" />
            </button>
          </div>
        </template>
        <template v-else>
          <div v-if="groups.length === 0 && pinnedWorkspaceGroups.length === 0" class="empty">
            {{ t('workspace.noWorkspace') }}
          </div>
          <div v-else-if="openGroups.length === 0 && pinnedSessions.length === 0 && pinnedWorkspaceGroups.length === 0" class="empty">
            {{ t('sidebar.noOpenSessions') }}
          </div>
          <template v-else>
            <div
              v-for="g in openGroups"
              :key="g.workspace.id"
              v-project-heading="g"
              class="ws-drop-target"
              :data-collapsed="isCollapsed(g.workspace.id)"
              :data-limit="visibleLimit(g.workspace.id)"
              :data-ws-id="g.workspace.id"
              :class="{
                'drop-before': dragOver?.id === g.workspace.id && dragOver.position === 'before',
                'drop-after': dragOver?.id === g.workspace.id && dragOver.position === 'after',
                'ws-locate-flash': flashWsId === g.workspace.id,
              }"
              @dragover="onGroupDragOver($event, g.workspace.id)"
              @drop="onGroupDrop(g.workspace.id)"
            >
              <WorkspaceGroup
                :group="sidebarGroup(g)"
                :active-workspace-id="activeWorkspaceId"
                :active-id="groupActiveId(g.workspace.id)"
                :renaming-id="renamingId"
                :rename-value="renameValue"
                :rename-input-ref="getRenameInputRef()"
                :pending-by-session="pendingByOpenGroup.get(g.workspace.id) ?? EMPTY_GROUP_RECORD"
                :unread-by-session="unreadByOpenGroup.get(g.workspace.id) ?? EMPTY_GROUP_RECORD"
                :ws-menu-open-id="wsMenuOpenId"
                :sortable="true"
                :is-collapsed="isCollapsed"
                :visible-limit="visibleLimit"
                :flash-session-id="flashSessionId"
                :workspace-hover-enabled="workspaceHoverEnabled"
                state-tag="open"
                v-bind="openGroupListeners"
              />
            </div>
          </template>
        </template>
      </template>

      <template v-else-if="statusTab === 'done'">
        <template v-if="listMode === 'flat'">
          <SessionRow
            v-for="s in visibleDone"
            :key="s.id"
            :data-session-id="s.id"
            :session="s"
            :active="s.id === activeId"
            :approval-count="pendingBySession[s.id]?.approvals ?? 0"
            :question-count="pendingBySession[s.id]?.questions ?? 0"
            :unread="unreadBySession[s.id] ?? false"
            state-tag="done"
            @select="onSelectSession"
            @rename="(id, title) => void client.renameSession(id, title)"
            @generate-title="(id, done) => emit('generateTitle', id, done)"
            @restore="(id) => void client.restoreSessionWithToast(id)"
            @delete="(id) => void client.deleteSessionWithToast(id)"
            @fork="(id) => void client.forkSession(id)"
            @export="(id) => void client.exportSessionWithToast(id)"
          />
          <button
            v-if="flatDoneExpanded || visibleDone.length < doneSessions.length"
            class="show-more"
            type="button"
            :aria-expanded="flatDoneExpanded"
            @click="flatDoneExpanded = !flatDoneExpanded"
          >
            <Icon :name="flatDoneExpanded ? 'chevron-up' : 'chevron-down'" size="sm" />
            {{ flatDoneExpanded ? t('sidebar.showLess') : `${t('sidebar.showMore')} · ${doneSessions.length - visibleDone.length}` }}
          </button>
        </template>
        <template v-else>
          <div v-for="g in doneGroups" :key="g.workspace.id" class="done-group">
            <div
              class="done-gh"
              :class="{ 'host-unavailable': hostsStore().unavailable(g.workspace.hostId) }"
              @click="toggleCollapse(g.workspace.id)"
              @mouseenter="onWorkspaceHoverMouseEnter(g.workspace, $event)"
              @mouseleave="scheduleWorkspaceHoverClose"
              @contextmenu="openGhMenu(g.workspace, $event)"
            >
              <WorkspaceIcon v-if="g.workspace.hostId !== undefined" class="done-gh-folder" :host-id="g.workspace.hostId" status="all" />
              <Icon v-else-if="isCollapsed(g.workspace.id)" class="done-gh-folder" name="folder-closed" />
              <Icon v-else class="done-gh-folder" name="folder" />
              <span v-if="renamingId !== g.workspace.id" tabindex="0" role="button" class="done-gh-name" :aria-expanded="!isCollapsed(g.workspace.id)">{{ g.workspace.name }}</span>
              <input
                v-else
                :ref="setDoneRenameRef"
                v-model="renameValue"
                class="done-rename"
                :aria-label="t('sidebar.rename')"
                @click.stop
                @keydown.enter.stop="!isImeKeyEvent($event) && confirmRenameWorkspace()"
                @keydown.esc.stop="!isImeKeyEvent($event) && cancelRenameWorkspace()"
                @blur="confirmRenameWorkspace()"
              />
              <span class="done-gh-count">{{ g.sessions.length }}</span>
              <span class="done-gh-act">
                <IconButton
                  class="gh-more"
                  :class="{ open: wsMenuOpenId === g.workspace.id }"
                  size="sm"
                  :label="t('sidebar.options')"
                  :tooltip="t('sidebar.options')"
                  aria-haspopup="menu"
                  :aria-expanded="wsMenuOpenId === g.workspace.id"
                  @click.stop="toggleWsMenu(g.workspace, $event)"
                >
                  <Icon name="dots-horizontal" />
                </IconButton>
              </span>
            </div>
            <div v-if="!isCollapsed(g.workspace.id)" class="done-sessions">
              <SessionRow
                v-for="s in g.visible"
                :key="s.id"
                :data-session-id="s.id"
                :session="s"
                :active="s.id === activeId"
                :approval-count="pendingBySession[s.id]?.approvals ?? 0"
                :question-count="pendingBySession[s.id]?.questions ?? 0"
                :unread="unreadBySession[s.id] ?? false"
                state-tag="done"
                @select="onSelectSession"
                @rename="(id, title) => void client.renameSession(id, title)"
                @generate-title="(id, done) => emit('generateTitle', id, done)"
                @restore="(id) => void client.restoreSessionWithToast(id)"
                @delete="(id) => void client.deleteSessionWithToast(id)"
                @fork="(id) => void client.forkSession(id)"
                @export="(id) => void client.exportSessionWithToast(id)"
              />
              <button
                v-if="g.expanded || g.visible.length < g.sessions.length"
                class="show-more"
                type="button"
                :aria-expanded="g.expanded"
                @click="toggleDoneGroup(g.workspace.id)"
              >
                <Icon :name="g.expanded ? 'chevron-up' : 'chevron-down'" size="sm" />
                {{ g.expanded ? t('sidebar.showLess') : `${t('sidebar.showMore')} · ${g.sessions.length - g.visible.length}` }}
              </button>
            </div>
          </div>
        </template>
        <div v-if="doneSessions.length === 0 && !doneHasMore" class="empty">
          {{ t('sidebar.noDoneSessions') }}
        </div>
        <div v-if="doneHasMore && (listMode !== 'flat' || visibleDone.length === doneSessions.length)" class="show-more-row">
          <button
            class="show-more"
            :disabled="doneLoadingMore"
            @click.stop="void client.loadMoreDoneSessions()"
          >
            <span class="show-more-label">{{
              doneLoadingMore ? t('sidebar.loadingMore') : t('sidebar.loadMore')
            }}</span>
            <Icon name="chevron-down" size="sm" />
          </button>
        </div>
      </template>

      <template v-if="!multi && (statusTab === 'workspaces' || (term && directoryGroups.length))">
        <WorkspaceDirectory
          :groups="directoryGroups"
          :query="term"
          :picked="picked - (statusTab === 'workspaces' ? 0 : resultRows.length)"
          :reorderable="workspaceSortMode === 'manual' && !term"
          @drag-over="onGroupDragOver"
          @drop-group="onGroupDrop"
          :ws-menu-open-id="wsMenuOpenId"
          :workspace-hover-enabled="workspaceHoverEnabled"
          @create-in-workspace="(id) => emit('createInWorkspace', id)"
          @open-menu="openGhMenu"
          @toggle-menu="toggleWsMenu"
          @workspace-hover-start="onWorkspaceHoverStart"
          @workspace-hover-end="scheduleWorkspaceHoverClose"
        />
      </template>
    </div>

    <div
      v-if="!sessionsCollapsed && sessionsThumb"
      class="sessions-thumb"
      :class="{ visible: sessionsThumbVisible }"
      :style="{ top: `${sessionsThumb.top}px`, height: `${sessionsThumb.height}px` }"
      aria-hidden="true"
      @pointerdown="onSessionsThumbPointerDown"
      @mouseenter="onSessionsThumbMouseEnter"
      @mouseleave="onSessionsThumbMouseLeave"
    />

    <WorkspaceMenu
      ref="workspaceMenuRef"
      :open-id="wsMenuOpenId"
      :can-edit="props.canEditWorkspace"
      :manual-sort="workspaceSortMode === 'manual'"
      :order-ids="movableWorkspaceIds"
      @update:open-id="wsMenuOpenId = $event"
      @pin="onPinWorkspace"
      @copy-path="copyWsPath"
      @create-session="(ws) => emit('createInWorkspace', ws.id)"
      @rename="startRenameWs"
      @edit="(ws) => emit('editWorkspace', ws)"
      @move-up="(ws) => onMoveWorkspace(-1, ws)"
      @move-down="(ws) => onMoveWorkspace(1, ws)"
      @remove="deleteWs"
    />
    <WorkspaceHoverCard
      v-if="hoverWorkspace"
      :workspace="hoverWorkspace"
      :style="hoverCardStyle"
      :can-open="props.canOpenWorkspaceDirectory"
      @open-directory="(path) => emit('openWorkspaceDirectory', path)"
      @mouseenter="cancelWorkspaceHoverClose"
      @mouseleave="scheduleWorkspaceHoverClose"
    />
    <Transition name="ui-menu-pop">
      <Menu
        v-if="viewMenuOpen"
        ref="viewMenuRef"
        class="view-menu sidebar-menu ui-menu-floating"
        :aria-label="t('sidebar.viewSwitcher')"
        @keydown="onMenuKeydown"
        data-testid="navMenu"
        :style="viewMenuStyle"
        @click.stop
      >
        <template v-if="statusTab !== 'workspaces'">
        <div class="view-menu-label anchored-menu-label">{{ t('sidebar.viewGroup') }}</div>
        <MenuItem :active="listMode === 'flat'" @click="chooseListMode('flat')">
          <Icon name="list" size="sm" />
          {{ t('sidebar.viewFlat') }}
          <span class="view-menu-check anchored-menu-check">
            <Icon v-if="listMode === 'flat'" name="check" size="sm" />
          </span>
        </MenuItem>
        <MenuItem :active="listMode === 'grouped'" @click="chooseListMode('grouped')">
          <Icon name="folder-tree" size="sm" />
          {{ t('sidebar.viewGrouped') }}
          <span class="view-menu-check anchored-menu-check">
            <Icon v-if="listMode === 'grouped'" name="check" size="sm" />
          </span>
        </MenuItem>
        </template>
        <template v-if="statusTab === 'workspaces' || listMode === 'grouped'">
          <div class="view-menu-label anchored-menu-label">{{ t('sidebar.sortGroup') }}</div>
          <MenuItem :active="workspaceSortMode === 'manual'" @click="chooseSortMode('manual')">
            <Icon name="grip" size="sm" />
            {{ t('sidebar.sortManual') }}
            <span class="view-menu-check anchored-menu-check">
              <Icon v-if="workspaceSortMode === 'manual'" name="check" size="sm" />
            </span>
          </MenuItem>
          <MenuItem :active="workspaceSortMode === 'recent'" @click="chooseSortMode('recent')">
            <Icon name="clock" size="sm" />
            {{ t('sidebar.sortRecent') }}
            <span class="view-menu-check anchored-menu-check">
              <Icon v-if="workspaceSortMode === 'recent'" name="check" size="sm" />
            </span>
          </MenuItem>
        </template>
        <template v-if="sidebarTabs">
          <MenuItem separator />
          <MenuItem @click="openSessionAdmin">
            <Icon name="session-admin" size="sm" />
            {{ t('sidebar.sessionAdmin') }}
          </MenuItem>
        </template>
        <template v-if="cliImport.desktopApp">
          <MenuItem separator />
          <MenuItem class="view-menu-import-cli" @click="openCliSessionImport">
            <Icon name="download" size="sm" />
            {{ t('cliSessionImport.menuImport') }}
          </MenuItem>
        </template>
      </Menu>
    </Transition>
  </div>
</template>

<style scoped>
.session-list-panel {
  display: contents;
}

.sessions-head {
  position: relative;
  z-index: 1;
  flex: none;
  padding: 0 var(--sb-inset);
  border-bottom: 1px solid transparent;
  transition: border-color var(--duration-base) var(--ease-out),
    box-shadow var(--duration-base) var(--ease-out);
}
.sessions-head::after {
  content: '';
  position: absolute;
  left: 0;
  right: 0;
  height: var(--p-sidebar-seam-h);
  pointer-events: none;
  opacity: 0;
  transition: opacity var(--duration-base) var(--ease-out);
  top: 100%;
  background:
    linear-gradient(to bottom, color-mix(in srgb, var(--color-text) 1.5%, transparent), transparent 35%),
    linear-gradient(to bottom, color-mix(in srgb, var(--color-text) 1%, transparent), transparent 65%),
    linear-gradient(to bottom, color-mix(in srgb, var(--color-text) 0.75%, transparent), transparent);
  transition-duration: var(--duration-slow);
}
.sessions-head--scrolled {
  border-bottom-color: var(--color-line);
}
.sessions-head--scrolled::after { opacity: 1; }

.sessions-head .pinned + .side-section-label {
  margin-top: var(--space-1);
}
.sessions-head .side-section-toggle,
.session-list-panel :deep(.gh-actions .ui-icon-button) {
  color: var(--muted);
  width: var(--sb-btn);
  height: var(--sb-btn);
  border-radius: 7px;
}
.side-section-toggle svg, .multi svg { width: 16px; height: 16px; }
.multi, .batch-actions button {
  display: inline-flex;
  justify-content: center;
  align-items: center;
  gap: 4px;
  padding: 4px 5px;
  min-height: var(--sb-btn);
  font: 400 var(--text-sm)/1.55 var(--font-ui);
  border: none;
  border-radius: 7px;
  background: transparent;
  color: var(--accent);
  cursor: pointer;
}
.multi:hover, .batch-actions button:hover:not(:disabled), .batch-row:hover { background: var(--dim); }
.multi:disabled, .batch-actions button:disabled { opacity: 0.5; cursor: default; }
@container sidebar-col (max-width: 240px) {
  .multi { width: var(--sb-btn); }
  .multi span { display: none; }
}
.batch {
  font-size: var(--text-sm);
  background: var(--bg);
  border: 1px solid var(--line);
  border-radius: 10px;
  padding: 6px 8px;
  margin-bottom: 9px;
}
.batch-summary, .batch-actions, .batch-summary label, .batch-row {
  display: flex;
  align-items: center;
  gap: 5px;
}
.batch-summary, .batch-actions { flex-wrap: wrap; justify-content: space-between; }
.batch-summary label { cursor: pointer; min-height: var(--sb-btn); }
.batch-summary span { font-size: var(--text-xs); color: var(--muted); }
.batch-actions { gap: 2px; margin-top: 3px; }
.batch-actions button { flex: 1 0 auto; }
.batch-actions .danger { color: var(--red); }
.batch-row {
  cursor: pointer;
  min-height: var(--sb-row);
  padding: 5px 9px;
  border-radius: 8px;
  font-size: var(--text-sm);
}
.batch-row span { display: grid; min-width: 0; flex: 1; }
.batch-row b, .batch-row small { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
.batch-row small { color: var(--muted); font-size: var(--text-xs); }
.batch input, .batch-row input { width: 16px; height: 16px; margin: 1px 3px; flex: none; accent-color: var(--accent); }
.sessions .picked, .batch-row:has(:checked) { background: var(--highlight); color: var(--accent); }
.ws-drop-target + .ws-drop-target, .done-group + .done-group { margin-top: 9px; }
.session-list-panel :deep(.group .gh) {
  min-height: max(32px, var(--sb-btn));
  justify-content: center;
  padding: 0 7px;
}
.session-list-panel :deep(.gh .gh-top) { gap: 7px; }
.session-list-panel :deep(.gh .gh-folder) { width: 16px; height: 16px; }
.session-list-panel :deep(.gh .gh-name) {
  flex: 0 1 auto;
  font: 600 var(--text-sm)/1.55 var(--font-ui);
  color: var(--fg);
  mask-image: none;
  text-overflow: ellipsis;
}
.session-list-panel :deep(.gh-name::after) {
  content: attr(data-count);
  margin-left: 7px;
  font-size: var(--text-xs);
  font-weight: 400;
  color: var(--muted);
}
.session-list-panel :deep(.gh .gh-actions) { position: static; transform: none; margin-left: auto; padding: 0; gap: 1px; }
.session-list-panel :deep(.gh .gh-add) { order: -1; }
.session-list-panel :deep(.group .group-empty) { padding: 4px 0 10px 30px; color: var(--muted); }
.session-list-panel :deep(.group .show-more-row) { padding-left: 28px; }
.session-list-panel :deep(.group .show-more) { padding: 3px 0; min-height: 29px; }
.session-list-panel :deep(.show-more-label::after) { content: attr(data-remaining); }
.done-rename { min-width: 0; flex: 1; padding: 3px; border: 1px solid var(--accent); border-radius: 6px; background: var(--bg); color: var(--fg); }
@media (hover: none), (pointer: coarse) {
  .session-list-panel :deep(.gh .gh-actions) { opacity: 1; pointer-events: auto; }
  .session-list-panel :deep(.group .show-more) { min-height: 44px; }
}

.sessions {
  flex: 1;
  overflow-y: auto;
  padding: 0 var(--sb-inset) 14px;
  min-height: 96px;
  overscroll-behavior: contain;
  overflow-anchor: none;
  scroll-padding-block: 6px;
  --overlay-scrollbar-thumb-min: var(--space-6);
  scrollbar-width: none;
  opacity: 1;
  visibility: visible;
  transition:
    opacity var(--duration-base) var(--ease-out),
    transform var(--duration-base) var(--ease-out),
    visibility 0s;
}
.sessions.sessions--collapsed {
  overflow-y: hidden;
  pointer-events: none;
  opacity: 0;
  visibility: hidden;
  transform: translateY(-6px);
  transition:
    opacity var(--duration-base) var(--ease-out),
    transform var(--duration-base) var(--ease-out),
    visibility 0s linear var(--duration-base);
}
/* A8.1 高度档（基准 workbench.html:262）：矮窗口下会话列表不再自带滚动条，整列随页滚动。 */
@media (max-height: 530px) {
  .sessions {
    overflow: visible;
    flex: none;
    min-height: 0;
  }
}
@media (prefers-reduced-motion: reduce) {
  .sessions,
  .sessions.sessions--collapsed {
    transition: none;
  }
}
.sessions::-webkit-scrollbar { display: none; }
.sessions.pinned-drag-active { box-shadow: inset 0 0 0 1px var(--color-accent); }
.sessions.flat-pinned-drop-hover { box-shadow: inset 0 0 0 2px var(--color-accent); }

.sessions-thumb {
  position: absolute;
  right: 0;
  width: var(--space-1);
  border-radius: var(--radius-full);
  background: color-mix(in srgb, var(--color-text) 12%, transparent);
  opacity: 0;
  pointer-events: none;
  transition:
    opacity var(--duration-base) var(--ease-out),
    background var(--duration-base) var(--ease-out);
  z-index: var(--z-raised);
  touch-action: none;
}
.sessions-thumb.visible {
  opacity: 1;
  pointer-events: auto;
}
.sessions-thumb.visible:hover {
  background: color-mix(in srgb, var(--color-text) 25%, transparent);
}
.sessions-thumb::before {
  content: '';
  position: absolute;
  top: 0;
  bottom: 0;
  left: calc(-1 * var(--space-2));
  right: 0;
}

.ws-drop-target.drop-before { box-shadow: inset 0 2px 0 var(--color-accent); }
.ws-drop-target.drop-after { box-shadow: inset 0 -2px 0 var(--color-accent); }

.done-gh {
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 0 7px;
  min-height: max(32px, var(--sb-btn));
  border-radius: var(--radius-sm);
  font-family: var(--font-ui);
  color: var(--color-text);
  user-select: none;
  position: relative;
  cursor: pointer;
}
.done-gh:hover {
  background: var(--sb-hover, var(--color-hover));
}
.done-gh-folder {
  flex: none;
  color: var(--color-text-muted);
}
.done-gh.host-unavailable .done-gh-name { color: var(--color-text-faint); }
.done-gh-name {
  min-width: 0;
  font: 600 var(--text-sm)/1.55 var(--font-ui);
  color: var(--fg);
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}
.done-gh-count {
  flex: none;
  color: var(--color-text-faint);
  font-size: var(--text-xs);
  font-variant-numeric: tabular-nums;
}
.done-gh-act {
  margin-inline-start: auto;
  display: inline-flex;
  align-items: center;
  transition: opacity var(--duration-fast) var(--ease-out);
}
@media (hover: hover) and (pointer: fine) {
  .done-gh:not(:hover, :focus-within, :has(.open)) .done-gh-act { opacity: 0; }
}

.show-more-row {
  display: flex;
  align-items: center;
  justify-content: center;
}
.show-more {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: var(--space-1);
  margin: 0;
  padding: 6px var(--space-3);
  min-width: 0;
  border: none;
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--color-text-muted);
  font-family: var(--font-ui);
  font-size: var(--text-xs);
  line-height: var(--leading-tight);
  cursor: pointer;
}
.show-more:hover { background: var(--sb-hover, var(--color-hover)); }
.show-more:focus-visible { outline: none; box-shadow: var(--p-focus-ring); }
.show-more-label {
  flex: none;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

</style>

<style src="../lib/anchored-menu.css"></style>

<style scoped src="../lib/locate-flash.css"></style>

<style scoped src="./sidebar-empty.css"></style>
<style scoped src="./sidebar-menu.css"></style>
