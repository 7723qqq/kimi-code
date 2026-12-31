<script setup lang="ts">
import { computed, inject, nextTick, onUnmounted, ref, watch } from 'vue';
import { useI18n } from 'vue-i18n';
import { Icon, IconButton, Select } from '@moonshot-ai/app-ui';
import { useConfirmDialog, useIsMobile, useWarningActions } from '@moonshot-ai/app-client/composables';
import { useKimiWebClient } from '@moonshot-ai/app-client/client';
import type { useFilePreview, usePanelTabs } from '@moonshot-ai/app-client/composables';
import type { FilePreviewRequest } from '@moonshot-ai/app-core/client';
import { hasDesktopBridge } from '@moonshot-ai/app-core/lib';
import { ResizeHandle, resolveOpenInTarget, useDefaultOpenInTarget, useFileStaleness } from '@moonshot-ai/app-components';
import { OpenInServiceKey } from '@moonshot-ai/app-client/contracts';
import { useNativeTerminal } from '../../composables/useNativeTerminal';
import { createTerminalCloseGuard } from '../../lib/terminalCloseGuard';
import { focusAfterTabClose } from './tabCloseFocus';
import PanelTabBar from './PanelTabBar.vue';
import PanelLauncher from './PanelLauncher.vue';
import ProjectInfoDialog from './ProjectInfoDialog.vue';
import type { PanelQuickAction } from './panelQuickActions';
import PanelTermTab from '../terminal/PanelTermTab.vue';
import PanelBrowserTab from '../browser/PanelBrowserTab.vue';
import type {
  BrowserTabPayload,
  BtwTabPayload,
  PanelLauncherType,
  TermTabPayload,
  TurnDiffTabPayload,
} from '@moonshot-ai/app-client/panel';
import { isDebugModeEnabled, setTraceEnabled } from '@moonshot-ai/app-client/trace';
import { createSideChatCloseGuard, panelCloseTargets, type PanelCloseAction } from '@moonshot-ai/app-client/panel';
import type { SelectionActionPayload } from '@moonshot-ai/app-client/lib';
import { panelComponents } from './panelComponents';
import { panelTabProps, type PanelAdapterCtx } from './panelAdapters';
import type { OpenMediaRequest } from '../../types';
import { getNativeBrowserBridge } from '../../lib/nativeBrowser';
import { registerBrowserOverlayDialog } from '../../lib/browserOverlayDialog';
import type { BrowserTabAction } from '../../lib/browserTabMenu';
import { createBrowserId, type BrowserState } from '../../../shared/browser';
import { clonedBrowserTabPayload } from '../../lib/browserTabClone';
import type { BrowserSettingsSection } from '../../../shared/browser-data';

const props = defineProps<{
  panel: ReturnType<typeof usePanelTabs>;
  layoutMoving?: boolean;
  filePreview: ReturnType<typeof useFilePreview>;
  openFile?: (target: FilePreviewRequest) => void;
  onOpenMedia: (payload: OpenMediaRequest) => void;
  onOpenBtw: () => Promise<unknown> | void;
  onOpenTerm: () => Promise<unknown> | void;
  canOpenTerm: boolean;
  canOpenBrowser: boolean;
  browserOccluded: boolean;
  onQuoteAction: (payload: SelectionActionPayload, source?: string) => void;
}>();
const emit = defineEmits<{
  openBrowserSettings: [section: BrowserSettingsSection];
}>();

const { t } = useI18n();
const { pushOperationFailure } = useWarningActions();
const isMobile = useIsMobile();
const client = useKimiWebClient();
const rootEl = ref<HTMLElement | null>(null);
const shellEl = ref<HTMLElement | null>(null);
const contentVisible = ref(props.panel.panelVisible.value);
watch([props.panel.panelVisible, () => props.layoutMoving === true], ([visible, moving]) => {
  if (visible) contentVisible.value = true;
  else if (!moving) contentVisible.value = false;
});
const terminalStore = useNativeTerminal();
const desktopBridge = hasDesktopBridge();
const presentedTabs = computed(() => props.panel.panelTabs.value.filter(tab => {
  return desktopBridge || (tab.type !== 'browser' && tab.type !== 'term');
}).map(tab => {
  if (tab.type !== 'term') return tab;
  const payload = tab.payload as TermTabPayload | undefined;
  const terminal = terminalStore.allTabs.value.find(item => item.id === payload?.ptyId);
  const binary = terminal?.binary ?? terminal?.shell ?? payload?.title;
  return binary ? { ...tab, title: binary } : tab;
}));
const { confirm } = useConfirmDialog();
function moveTerminalToBottom(tabId: string, index: number): void {
  const tab = props.panel.panelTabs.value.find(item => item.id === tabId);
  const ptyId = tab?.type === 'term' ? (tab.payload as TermTabPayload | undefined)?.ptyId : undefined;
  if (ptyId !== undefined && terminalStore.moveTabToBottom(ptyId, index) !== null) props.panel.closeTab(tabId, { keepVisible: true });
}
const approveClose = createTerminalCloseGuard({ inspect: ids => terminalStore.inspect(ids), confirm, t });
const approveSideChatClose = createSideChatCloseGuard({
  hasActivity: (agentId) =>
    client.sideChatRunningOf(agentId) ||
    client.sideChatSendingOf(agentId) ||
    client.sideChatTurnsOf(agentId).length > 0,
  confirm,
  t,
});
async function requestClose(action: PanelCloseAction, id?: string): Promise<void> {
  const targets = panelCloseTargets(presentedTabs.value, action, id);
  if (targets.length === 0) return;
  const session = client.activeSessionId.value;
  const workspace = client.activeWorkspaceId.value;
  const approved = await approveClose(targets.map(tab => ({
    id: tab.id, title: tab.presentation?.title ?? tab.title,
    ptyId: tab.type === 'term' ? (tab.payload as TermTabPayload | undefined)?.ptyId : undefined,
  })));
  if (!approved || session !== client.activeSessionId.value || workspace !== client.activeWorkspaceId.value) return;
  const sideChatApproved = await approveSideChatClose(targets);
  if (!sideChatApproved || session !== client.activeSessionId.value || workspace !== client.activeWorkspaceId.value) return;
  for (const tab of targets) {
    if (props.panel.panelTabs.value.some(current => current.id === tab.id && current.payload === tab.payload)) props.panel.closeTab(tab.id);
  }
  focusAfterTabClose();
}

const staleness = useFileStaleness({ turns: client.turns, sessionId: client.activeSessionId, cwd: computed(() => client.status.value.cwd) });

const previewTracker = staleness.createTracker('preview', () => {
  const target = props.filePreview.previewTarget.value;
  if (!target || typeof target.content === 'string') return [];
  return [
    props.filePreview.previewAbsolutePath.value,
    props.filePreview.previewNormalizedPath.value,
    target.path,
  ];
});
let previewStartMarkers: ReadonlyMap<string, string> | undefined;
watch(props.filePreview.previewLoadStartedSeq, () => {
  previewStartMarkers = staleness.markers.value;
});
watch(props.filePreview.previewLoadedSeq, () => previewTracker.markLoaded(previewStartMarkers));
watch(
  () => props.filePreview.previewTarget.value,
  (target) => {
    if (target && typeof target.content === 'string') previewTracker.markLoaded();
  },
);

const diffTracker = staleness.createTracker('diff', () => {
  const rel = client.selectedDiffPath.value;
  if (!rel) return [];
  const cwd = client.selectedDiffRoot.value ?? client.status.value.cwd;
  return [rel, cwd ? (/[/\\]$/.test(cwd) ? `${cwd}${rel}` : `${cwd}/${rel}`) : null];
});
let diffStartMarkers: ReadonlyMap<string, string> | undefined;
watch(
  () => client.fileDiffLoadStartedSeq.value,
  () => { diffStartMarkers = staleness.markers.value; },
);
watch(
  () => client.fileDiffLoadedSeq.value,
  () => diffTracker.markLoaded(diffStartMarkers),
);
if (client.selectedDiffPath.value) void client.loadFileDiff(client.selectedDiffPath.value, { preserveCurrent: true, root: client.selectedDiffRoot.value });

const adapterCtx: PanelAdapterCtx = {
  panel: props.panel,
  client,
  filePreview: props.filePreview,
  previewStale: previewTracker.stale,
  diffStale: diffTracker.stale,
  onOpenMedia: props.onOpenMedia,
  onQuoteAction: (payload, source) => props.onQuoteAction(payload, source),
  openFile: (target) => (props.openFile ?? props.panel.openFilePreview)(target),
};

const activeBinding = computed(() => {
  if (!contentVisible.value) return null;
  const tab = props.panel.activeTab.value;
  if (
    !tab ||
    tab.type === 'term' ||
    tab.type === 'browser'
  ) {
    return null;
  }
  const component = panelComponents[tab.type];
  if (!component) return null;
  const bindings = panelTabProps(tab, adapterCtx);
  if (!bindings) return null;
  let key = tab.id;
  if (tab.type === 'turn-diff' && tab.payload !== undefined) {
    key = `${tab.id}:${(tab.payload as TurnDiffTabPayload).turnId}:${(tab.payload as TurnDiffTabPayload).change.path}`;
  } else if (tab.type === 'diff') {
    key = `${tab.id}:${client.activeSessionId.value ?? ''}:${bindings['root'] ?? ''}`;
  }
  const cache = tab.type === 'agent' || tab.type === 'turn-diff' ? tab.type : null;
  return { tabId: tab.id, key, component, props: bindings, cache };
});

const termBindings = computed(() =>
  props.panel.panelTabs.value
    .filter((tab) => tab.type === 'term')
    .map((tab) => {
      const payload = (tab.payload ?? {}) as TermTabPayload;
      return { tabId: tab.id, ptyId: payload.ptyId ?? null, error: payload.error ?? null };
    }),
);

const browserBindings = computed(() =>
  props.panel.panelTabs.value
    .filter((tab) => tab.type === 'browser' && tab.payload !== undefined)
    .map((tab) => ({
      tabId: tab.id,
      browserId: (tab.payload as BrowserTabPayload).browserId,
    })),
);
const browserStates = ref<Record<string, BrowserState>>({});
watch(browserBindings, bindings => {
  const ids = new Set(bindings.map(binding => binding.tabId));
  browserStates.value = Object.fromEntries(Object.entries(browserStates.value).filter(([id]) => ids.has(id)));
});
function onBrowserStateChange(tabId: string, state: BrowserState): void {
  browserStates.value[tabId] = state;
}
let renameTabId: string | null = null;
const renameDialog = registerBrowserOverlayDialog({
  id: 'browser.tab.rename',
  onConfirm: value => {
    if (renameTabId !== null) props.panel.renameBrowserTab(renameTabId, value ?? '');
    renameTabId = null;
    renameDialog.close();
  },
  onCancel: () => { renameTabId = null; renameDialog.close(); },
});
onUnmounted(() => renameDialog.dispose());
type BrowserPanelInstance = InstanceType<typeof PanelBrowserTab>;
const browserPanelRefs = new Map<string, BrowserPanelInstance>();
function setBrowserPanelRef(tabId: string, instance: unknown): void {
  if (instance === null) browserPanelRefs.delete(tabId);
  else browserPanelRefs.set(tabId, instance as BrowserPanelInstance);
}
function browserActive(tabId: string): boolean {
  return contentVisible.value && tabId === props.panel.activeTabId.value;
}

async function openBrowserUrl(url: string): Promise<void> {
  const tab = props.panel.openTab('browser', {
    browserId: createBrowserId(),
  } satisfies BrowserTabPayload);
  await nextTick();
  await browserPanelRefs.get(tab.id)?.navigateTo(url);
}

function focusPanelTab(tabId: string): void {
  document
    .querySelector<HTMLElement>(`.ptb-tab-main[data-tab-id="${CSS.escape(tabId)}"]`)
    ?.focus();
}

function onBrowserTabAction(tabId: string, action: BrowserTabAction): void {
  void runBrowserTabAction(tabId, action).catch(error => pushOperationFailure('browser-tab-action', error, { title: t('browser.tabMenu.actionFailed') }));
}

async function runBrowserTabAction(tabId: string, action: BrowserTabAction): Promise<void> {
  const source = props.panel.panelTabs.value.find(tab => tab.id === tabId && tab.type === 'browser');
  if (!source?.payload) return;
  if ((action === 'new-right' || action === 'duplicate') && !props.canOpenBrowser) return;
  const payload = source.payload as BrowserTabPayload;
  if (action === 'new-right') {
    const tab = props.panel.openTab('browser', { browserId: createBrowserId() } satisfies BrowserTabPayload);
    props.panel.moveTabAfter(tab.id, tabId);
    await nextTick();
    await browserPanelRefs.get(tab.id)?.focusAddress();
    return;
  }
  if (action === 'duplicate') {
    const bridge = getNativeBrowserBridge();
    if (bridge === null) return;
    const session = client.activeSessionId.value, workspace = client.activeWorkspaceId.value;
    const interaction = props.panel.panelInteractionVersion.value;
    const browserId = createBrowserId();
    const state = await bridge.browserClone(payload.browserId, browserId);
    if (client.activeSessionId.value !== session || client.activeWorkspaceId.value !== workspace || !props.panel.panelTabs.value.some(tab => tab.id === tabId)) {
      bridge.browserClose(browserId);
      return;
    }
    const copy: BrowserTabPayload = clonedBrowserTabPayload(payload, browserId, state);
    const tab = interaction === props.panel.panelInteractionVersion.value ? props.panel.openTab('browser', copy) : props.panel.addTabInBackground('browser', copy);
    props.panel.moveTabAfter(tab.id, tabId);
    browserStates.value[tab.id] = state;
    return;
  }
  if (action === 'rename') {
    renameTabId = tabId;
    renameDialog.show({ title: t('browser.tabMenu.rename'), confirmLabel: t('browser.tabMenu.saveName'), cancelLabel: t('common.cancel'), closeLabel: t('common.close'), variant: 'primary', input: { label: t('browser.tabMenu.tabName'), value: payload.customTitle ?? source.title, placeholder: t('browser.tabMenu.automaticName') } });
    return;
  }
  if (action === 'copy-url' || action === 'open-external' || action === 'mute' || action === 'unmute') {
    const state = await getNativeBrowserBridge()?.browserTabCommand({ browserId: payload.browserId, action });
    if (state && props.panel.panelTabs.value.some(tab => tab.id === tabId)) browserStates.value[tabId] = state;
    return;
  }
  if (action === 'fork') {
    const sessionId = client.activeSessionId.value;
    if (sessionId !== null) {
      props.panel.activateTab(tabId);
      await client.forkSession(sessionId);
    }
    return;
  }
  if (action === 'reload') {
    await browserPanelRefs.get(tabId)?.reload();
    return;
  }
  if (action === 'close') {
    props.panel.closeTab(tabId);
    focusAfterTabClose();
    return;
  }
  await requestClose(action === 'close-others' ? 'others' : 'right', tabId);
  await nextTick();
  focusPanelTab(tabId);
}

watch(
  () => [props.panel.activeTab.value, contentVisible.value] as const,
  ([tab, visible]) => {
    if (visible && tab?.type === 'file' && tab.payload !== undefined) {
      void props.filePreview.openFilePreview(tab.payload as FilePreviewRequest);
    } else {
      props.filePreview.closeFilePreview();
    }
  },
  { immediate: true },
);

watch(
  () => isDebugModeEnabled() ? null : props.panel.panelTabs.value.find((tab) => tab.type === 'inspector')?.id,
  (id) => {
    if (id !== null && id !== undefined) props.panel.closeTab(id);
  },
  { immediate: true },
);

watch(
  () => isDebugModeEnabled() && props.panel.panelTabs.value.some((tab) => tab.type === 'inspector'),
  (inspectorOpen) => {
    setTraceEnabled(inspectorOpen);
  },
  { immediate: true },
);

async function onAddTab(type: PanelLauncherType): Promise<void> {
  const launcherHadFocus =
    document.activeElement instanceof HTMLElement &&
    document.activeElement.closest('.pl') !== null;
  const sessionAtCall = client.activeSessionId.value;
  const workspaceAtCall = client.activeWorkspaceId.value;
  if (type === 'browser') {
    const tab = props.panel.openTab('browser', {
      browserId: createBrowserId(),
    } satisfies BrowserTabPayload);
    await nextTick();
    await browserPanelRefs.get(tab.id)?.focusAddress();
    return;
  }
  let landed: Promise<unknown> | void = undefined;
  if (type === 'activity') props.panel.openTab('activity', {});
  else if (type === 'diff') props.panel.openDiffDetail();
  else if (type === 'files') props.panel.openFilesPanel();
  else if (type === 'inspector') props.panel.openTab('inspector');
  else if (type === 'term') landed = props.onOpenTerm();
  else landed = props.onOpenBtw();
  let acted = false;
  const onUserAction = (e: Event): void => {
    if (e instanceof KeyboardEvent && e.repeat) return;
    acted = true;
    props.panel.bumpInteractionVersion();
    disarm();
  };
  const disarm = (): void => {
    document.removeEventListener('pointerdown', onUserAction, true);
    document.removeEventListener('keydown', onUserAction, true);
    window.removeEventListener('blur', onUserAction);
    document.removeEventListener('visibilitychange', onUserAction);
  };
  if (type === 'term' || type === 'btw') {
    document.addEventListener('pointerdown', onUserAction, true);
    document.addEventListener('keydown', onUserAction, true);
    window.addEventListener('blur', onUserAction);
    document.addEventListener('visibilitychange', onUserAction);
  }
  try {
    const result = (await landed) as { sessionId?: string | null } | undefined;
    if (acted) return;
    if (!launcherHadFocus) return;
    if (type === 'btw') {
      if (result?.sessionId != null && result.sessionId !== client.activeSessionId.value) return;
    } else if (
      client.activeSessionId.value !== sessionAtCall ||
      (sessionAtCall === null && client.activeWorkspaceId.value !== workspaceAtCall)
    ) {
      return;
    }
    if (!props.panel.panelVisible.value || props.panel.activeTabId.value === null) return;
    await nextTick();
    if (type === 'btw') {
      focusSideChatInput();
      return;
    }
    const target = type === 'activity' ? '.workspace-views [data-view="activity"]' : '.ptb-tab.on .ptb-tab-main';
    rootEl.value?.querySelector<HTMLElement>(target)?.focus();
  } finally {
    disarm();
  }
}

function activatePanelTab(id: string): void {
  props.panel.activateTab(id);
}

const openInService = inject(OpenInServiceKey);
const projectInfoOpen = ref(false);
const projectCwd = computed(() => client.status.value.cwd);
const projectLabel = computed(() => client.visibleWorkspace?.value?.name || projectCwd.value);
const projectStats = computed(() => {
  const stats = client.gitDiffStats?.value;
  return stats && (stats.totalAdditions > 0 || stats.totalDeletions > 0) ? stats : null;
});
const projectChanges = computed(() => {
  const count = client.changes?.value.length;
  return count ? t('panel.projectInfoChanges', { count }) : '';
});
const canOpenBottomTerm = computed(() => terminalStore.available && !isMobile.value);
const launcherProps = computed(() => ({
  canOpenDiff: Boolean(client.activeSessionId.value),
  canOpenFiles: Boolean(client.activeWorkspaceId.value),
  canOpenTerm: props.canOpenTerm,
  canOpenBrowser: props.canOpenBrowser,
  canOpenBtw: Boolean(client.activeSessionId.value),
  canOpenBottomTerm: canOpenBottomTerm.value,
}));

function onQuickAction(action: PanelQuickAction): void {
  if (action === 'newWeb') {
    void onAddTab('browser');
    return;
  }
  if (action === 'bottomTerm') {
    if (canOpenBottomTerm.value) terminalStore.openPanel(projectCwd.value || undefined);
    return;
  }
  projectInfoOpen.value = true;
}

async function openProjectInDefaultApp(): Promise<void> {
  const root = projectCwd.value;
  if (openInService === undefined || !root) return;
  try {
    const apps = await openInService.catalog();
    const target = resolveOpenInTarget(apps.map((app) => app.id), useDefaultOpenInTarget().value);
    if (target === null) return;
    await openInService.open(target, { path: root });
  } catch (error) {
    pushOperationFailure('open-project-in-app', error, { title: t('filePreview.openFailed') });
  }
}

function onProjectViewChanges(): void {
  projectInfoOpen.value = false;
  props.panel.openDiffDetail();
}

function onProjectViewFiles(): void {
  projectInfoOpen.value = false;
  props.panel.openFilesPanel();
}

function onProjectOpenWith(): void {
  projectInfoOpen.value = false;
  void openProjectInDefaultApp();
}

const activePanelRef = ref<{
  focusInput?: () => void;
} | null>(null);
function focusSideChatInput(): void {
  activePanelRef.value?.focusInput?.();
}


async function browserShortcut(action: 'reload' | 'new-tab' | 'focus-address'): Promise<boolean> {
  if (!props.canOpenBrowser || isMobile.value) return false;
  if (action === 'new-tab') { await onAddTab('browser'); return true; }
  const active = props.panel.activeTab.value;
  if (!props.panel.panelVisible.value || active?.type !== 'browser') return false;
  const browser = browserPanelRefs.get(active.id);
  if (browser === undefined) return true;
  if (action === 'reload') await browser.reload();
  else await browser.focusAddress();
  return true;
}

const pfcHostEl = ref<HTMLElement | null>(null);
defineExpose({
  focusSideChatInput, openBrowserUrl, browserShortcut, requestClose, openLauncherTab: onAddTab,
  openProjectInfo: () => { projectInfoOpen.value = true; },
  syncActiveBrowserBounds, rootEl, pfcHostEl,
});
const pfcHostH = ref(0);
let pfcHostRO: ResizeObserver | null = null;
watch(pfcHostEl, (el, prev) => {
  pfcHostRO?.disconnect();
  pfcHostRO = null;
  if (el !== null && typeof ResizeObserver !== 'undefined') {
    pfcHostRO = new ResizeObserver(() => {
      pfcHostH.value = el.offsetHeight;
    });
    pfcHostRO.observe(el);
  }
  pfcHostH.value = el?.offsetHeight ?? 0;
});
onUnmounted(() => pfcHostRO?.disconnect());
function syncActiveBrowserBounds(): void {
  const activeId = props.panel.activeTabId.value;
  if (activeId !== null) browserPanelRefs.get(activeId)?.syncBoundsNow();
}
watch(() => props.layoutMoving === true, (moving, _wasMoving, onCleanup) => {
  if (!moving) {
    void nextTick(syncActiveBrowserBounds);
    return;
  }
  let frame = 0;
  const follow = (): void => {
    syncActiveBrowserBounds();
    frame = requestAnimationFrame(follow);
  };
  follow();
  onCleanup(() => cancelAnimationFrame(frame));
});
watch([props.panel.panelVisible, props.panel.panelExpanded], () => void nextTick(syncActiveBrowserBounds));
function setPreviewWidth(width: number): void {
  rootEl.value?.style.setProperty('--preview-w', `${width}px`);
  shellEl.value?.style.setProperty('--preview-w', `${width}px`);
}
function applyPreviewWidthLive(width: number): void {
  setPreviewWidth(width);
  syncActiveBrowserBounds();
}
watch(
  [rootEl, shellEl, () => props.panel.previewPanelWidth.value],
  ([, , w]) => {
    setPreviewWidth(w);
    void nextTick(syncActiveBrowserBounds);
  },
  { immediate: true },
);
</script>

<template>
  <aside
    ref="rootEl"
    class="global-preview"
    :class="{ open: panel.panelVisible.value, mobile: isMobile, expanded: panel.panelExpanded.value, moving: layoutMoving && !panel.panelDragging.value }"
    role="complementary"
    :aria-label="t('layout.detailPanelAria')"
    :aria-hidden="!panel.panelVisible.value"
    :inert="!panel.panelVisible.value"
  >
    <ResizeHandle
      v-if="panel.panelVisible.value && !isMobile && !panel.panelExpanded.value"
      class="panel-resize"
      data-testid="railSizer"
      :storage-key="panel.PREVIEW_WIDTH_KEY"
      :default-width="panel.previewDefaultWidth.value"
      :min="panel.PREVIEW_MIN"
      :max="panel.previewMax.value"
      reverse
      :aria-label="t('layout.resizePreviewAria')"
      :apply-live="applyPreviewWidthLive"
      @update:width="panel.previewWidth.value = $event"
      @update:dragging="panel.panelDragging.value = $event"
    />
    <div ref="shellEl" class="pt-shell" :style="{ '--pfc-host-h': `${pfcHostH}px` }">
      <PanelTabBar
        :tabs="presentedTabs"
        :active-tab-id="panel.activeTabId.value"
        :revealed-tab-id="panel.revealedTabId.value"
        :expanded="panel.panelExpanded.value"
        :visible="panel.panelVisible.value"
        :can-expand="!isMobile && props.panel.panelCanExpand.value"
        :can-open-diff="Boolean(client.activeSessionId.value)"
        :can-open-files="Boolean(client.activeWorkspaceId.value)"
        :can-open-term="canOpenTerm"
        :can-open-browser="canOpenBrowser"
        :can-fork-browser="Boolean(client.activeSessionId.value)"
        :browser-states="browserStates"
        :can-open-btw="Boolean(client.activeSessionId.value)"
        :can-open-bottom-term="canOpenBottomTerm"
        @activate="activatePanelTab"
        @move="panel.moveTab"
        @move-to-bottom="moveTerminalToBottom"
        @close="requestClose('close', $event)"
        @close-others="requestClose('others', $event)"
        @close-to-right="requestClose('right', $event)"
        @close-all="requestClose('all')"
        @add="onAddTab"
        @quick="onQuickAction"
        @browser-tab-action="onBrowserTabAction"
        @toggle-expanded="panel.toggleExpanded()"
        @hide="panel.hidePanel()"
      />
      <div v-if="activeBinding?.component === panelComponents.activity && projectLabel" class="project-strip">
        <button type="button" :title="t('panel.projectInfoTitle')" @click="projectInfoOpen = true">
          <Icon name="folder" size="sm" /><strong>{{ projectLabel }}</strong><Icon name="chevron-down" size="sm" />
        </button>
        <button
          v-if="client.gitInfo?.value && client.activeSessionId.value"
          type="button"
          class="project-git"
          :title="t('panel.projectInfoViewChanges')"
          :aria-description="projectChanges || undefined"
          @click="onProjectViewChanges"
        >
          <Icon name="worktree-branch" size="sm" /><span>{{ client.gitInfo.value.branch }}</span>
          <small v-if="client.gitInfo.value.ahead">↑{{ client.gitInfo.value.ahead }}</small>
          <small v-if="client.gitInfo.value.behind">↓{{ client.gitInfo.value.behind }}</small>
          <template v-if="projectStats">
            <small class="git-add" :title="projectChanges">+{{ projectStats.totalAdditions }}</small>
            <small class="git-del" :title="projectChanges">−{{ projectStats.totalDeletions }}</small>
          </template>
          <small v-else-if="projectChanges">{{ projectChanges }}</small>
        </button>
      </div>
      <div v-if="activeBinding?.component === panelComponents.btw" class="side-controls">
        <div class="side-heading">
          <strong>{{ t('sideChat.title') }}</strong>
          <button type="button" class="side-new" data-testid="newSide" @click="onAddTab('btw')">
            <Icon name="plus" size="sm" />{{ t('sideChat.newThread') }}
          </button>
          <IconButton size="sm" :label="t('sideChat.collapse')" @click="panel.hidePanel()">
            <Icon name="close" size="sm" />
          </IconButton>
        </div>
        <Select
          data-testid="sideThread"
          :aria-label="t('sideChat.switchThread')"
          :model-value="activeBinding.tabId"
          :options="presentedTabs.filter(tab => tab.type === 'btw').map(tab => ({
            value: tab.id,
            label: (tab.payload as BtwTabPayload).seq === 1 ? t('sideChat.independent') : tab.title,
          }))"
          @update:model-value="activatePanelTab"
        />
      </div>
      <div class="pt-body">
        <PanelBrowserTab
          v-for="binding in browserBindings"
          @state-change="state => onBrowserStateChange(binding.tabId, state)"
          v-show="browserActive(binding.tabId)"
          :key="binding.tabId"
          :ref="(instance) => setBrowserPanelRef(binding.tabId, instance)"
          :browser-id="binding.browserId"
          :active="browserActive(binding.tabId)"
          :occluded="browserOccluded"
          :expanded="panel.panelExpanded.value"
          @toggle-expanded="panel.toggleExpanded()"
          @title-change="panel.updateBrowserTabTitle(binding.tabId, $event)"
          @favicon-change="panel.updateBrowserTabFavicon(binding.tabId, $event)"
          @loading-change="panel.updateBrowserTabLoading(binding.tabId, $event)"
          @open-settings="emit('openBrowserSettings', $event)"
        />
        <PanelTermTab
          v-for="binding in termBindings"
          v-show="contentVisible && binding.tabId === panel.activeTabId.value"
          :key="binding.tabId"
          :pty-id="binding.ptyId"
          :error="binding.error"
          :active="panel.panelVisible.value && binding.tabId === panel.activeTabId.value"
          @quote-action="onQuoteAction"
        />
        <KeepAlive :max="6">
          <component
            :is="activeBinding.component"
            v-if="activeBinding?.cache === 'agent'"
            :key="activeBinding.key"
            ref="activePanelRef"
            v-bind="activeBinding.props"
          />
        </KeepAlive>
        <KeepAlive :max="2">
          <component
            :is="activeBinding.component"
            v-if="activeBinding?.cache === 'turn-diff'"
            :key="activeBinding.key"
            ref="activePanelRef"
            v-bind="activeBinding.props"
          />
        </KeepAlive>
        <component
          :is="activeBinding.component"
          v-if="activeBinding && activeBinding.cache === null"
          :key="activeBinding.key"
          ref="activePanelRef"
          v-bind="activeBinding.props"
        >
          <template #launcher>
            <PanelLauncher inline v-bind="launcherProps" @open="onAddTab" @quick="onQuickAction" />
          </template>
        </component>
        <PanelLauncher
          v-if="!activeBinding && panel.panelTabs.value.length === 0"
          v-bind="launcherProps"
          @open="onAddTab"
          @quick="onQuickAction"
        />
      </div>
      <div ref="pfcHostEl" class="pfc-host" />
    </div>
    <ProjectInfoDialog
      :open="projectInfoOpen"
      :cwd="projectCwd"
      :git-info="client.gitInfo?.value ?? null"
      :change-count="client.changes?.value?.length ?? 0"
      :can-open-changes="Boolean(client.activeSessionId.value)"
      :can-open-files="Boolean(client.activeWorkspaceId.value)"
      :can-open-with="openInService !== undefined && Boolean(projectCwd)"
      @close="projectInfoOpen = false"
      @view-changes="onProjectViewChanges"
      @view-files="onProjectViewFiles"
      @open-with="onProjectOpenWith"
    />
  </aside>
</template>

<style scoped>
@property --preview-w {
  syntax: '<length>';
  inherits: false;
  initial-value: 0px;
}

.global-preview {
  --preview-w: var(--panel-default-w);
  grid-column: 4;
  grid-row: 1 / -1;
  min-width: 0;
  min-height: 0;
  width: 0;
  background: var(--color-bg);
  overflow: hidden;
  position: relative;
}
.global-preview.moving:not(.mobile),
.global-preview.moving:not(.mobile) .pt-shell {
  transition: width var(--motion-layout);
}
.global-preview.open {
  width: var(--preview-w);
}
.global-preview.open:not(.mobile):not(.expanded) {
  overflow: visible;
}
.global-preview.expanded {
  width: auto;
}
.global-preview.mobile {
  position: fixed;
  inset: 0;
  z-index: var(--z-sticky);
  width: auto;
  transition: none;
  border-top: var(--p-hairline) solid var(--color-text);
}
.global-preview.mobile:not(.open) {
  display: none;
}

.panel-resize {
  position: absolute;
  left: calc(-1 * var(--space-1));
  top: 0;
  bottom: 0;
  width: var(--space-1);
  margin: 0;
  -webkit-app-region: no-drag;
}
.panel-resize :deep(.rh-bar) {
  left: auto;
  right: 0;
  width: var(--space-05);
}

.pt-shell {
  --preview-w: var(--panel-default-w);
  display: flex;
  flex-direction: column;
  height: 100%;
  box-sizing: border-box;
  position: relative;
  overflow: hidden;
}
.global-preview:not(.mobile) .pt-shell {
  width: var(--preview-w);
  border-left: var(--p-hairline) solid var(--color-line);
}
@media (max-width: 859px) {
  .global-preview:not(.mobile).open .pt-shell { width: 100%; }
  .panel-resize { display: none; }
}
.global-preview:not(.mobile).expanded .pt-shell {
  width: auto;
  border-left: none;
}
.project-strip {
  display: flex;
  flex: none;
  align-items: center;
  gap: 7px;
  padding: 0 16px;
  min-height: 42px;
  background: var(--bg);
  color: var(--muted);
  font: 13px var(--font-ui);
  border: 0;
  border-bottom: 1px solid var(--line);
  justify-content: space-between;
}
.project-strip button {
  display: flex;
  align-items: center;
  min-width: 0;
  gap: 6px;
  padding: 4px;
  min-height: 32px;
  color: inherit;
  font: inherit;
  border: 0;
  border-radius: 8px;
  background: transparent;
  cursor: pointer;
}
.project-strip button:hover { background: var(--side); }
.project-strip button:focus-visible { outline: 2px solid var(--accent); }
.project-strip strong { color: var(--fg); font-weight: 600; }
.project-strip :is(strong, span) { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.project-strip .project-git { flex-shrink: 0; max-width: 72%; gap: 4px; }
.project-strip small { flex: none; color: var(--accent); font-variant-numeric: tabular-nums; }
.project-strip .git-add { color: var(--sea); }
.project-strip .git-del { color: var(--red); }
.side-controls {
  flex: none;
  display: grid;
  gap: 6px;
  width: min(100%, 820px);
  box-sizing: border-box;
  margin-inline: auto;
  padding: 12px 16px 4px;
  font-size: 14px;
}
.side-heading, .side-new {
  display: flex;
  align-items: center;
  gap: 6px;
}
.side-heading strong { margin-right: auto; font-weight: 600; }
.side-new {
  min-height: 32px;
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--color-accent);
  font: 13px var(--font-ui);
  cursor: pointer;
}
.side-new:hover { background: var(--color-hover); }
.side-new:focus-visible { outline: 2px solid var(--color-accent); }
@media (max-width: 640px) {
  .side-controls { padding-inline: 12px; }
  .side-heading button { min-height: 44px; min-width: 44px; }
}
.pt-body {
  flex: 1;
  min-height: 0;
}
.pfc-host {
  position: absolute;
  left: 0;
  right: 0;
  bottom: 0;
  z-index: var(--z-sticky);
  width: 100%;
  max-width: var(--p-content-max);
  margin: 0 auto;
  box-sizing: border-box;
  padding: 0 var(--space-4) var(--space-4);
}
.pfc-host:empty {
  padding: 0;
}
.pt-body > * {
  height: 100%;
  box-sizing: border-box;
}
</style>
