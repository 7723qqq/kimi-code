<script setup lang="ts">
import { computed, inject, nextTick, onUnmounted, ref, watch } from 'vue';
import { useI18n } from 'vue-i18n';
import type { Session } from '@moonshot-ai/app-core/client/types';
import {
  applySessionEmoji,
  copyTextToClipboard,
  isWorktreeSession,
  sessionLink,
  sessionLinksSupported,
  splitSessionEmoji,
} from '@moonshot-ai/app-core/lib';
import { Badge, Icon, IconButton, isImeKeyEvent, Menu, MenuItem, Spinner, StatusDot, Tooltip } from '@moonshot-ai/app-ui';
import SessionEmojiPicker from './SessionEmojiPicker.vue';
import WorkspaceIcon from './WorkspaceIcon.vue';
import SessionHoverCard from './worktree/SessionHoverCard.vue';
import SessionWorktreeIcon from './worktree/SessionWorktreeIcon.vue';
import { pullRequestIcon, pullRequestStateKey } from './worktree/sessionDirectoryDisplay';
import { useSessionHoverCard } from './sidebar/useSessionHoverCard';
import { track } from '@moonshot-ai/app-client/contracts';
import { configStore, sessionViewsStore, sessionsStore } from '@moonshot-ai/app-client/stores';
import { useSidebarTabs } from '@moonshot-ai/app-core';
import { sessionDisplayStatus, sessionEnvironmentTag } from '@moonshot-ai/app-core/lib';
import { useSidebarMenu } from './sidebar/useSidebarMenu';
import { sidebarSessionSources } from './sidebar/groupScopedProps';

const { t } = useI18n();

const { sidebarTabs } = useSidebarTabs();
const config = computed(() => configStore().config);

const props = withDefaults(
  defineProps<{
    session: Session;
    active: boolean;
    approvalCount?: number;
    questionCount?: number;
    unread?: boolean;
    stateTag?: 'open' | 'done';
    compactPinned?: boolean;
    showPinnedWorkspace?: boolean;
  }>(),
  {
    approvalCount: 0,
    questionCount: 0,
    unread: false,
    stateTag: undefined,
    compactPinned: false,
    showPinnedWorkspace: false,
  },
);

const emit = defineEmits<{
  select: [id: string];
  rename: [id: string, title: string];
  generateTitle: [id: string, done: (title: string | null) => void];
  renameStateChange: [editing: boolean];
  dragstart: [id: string, event: DragEvent];
  archive: [id: string];
  restore: [id: string];
  delete: [id: string];
  fork: [id: string];
  reload: [id: string];
  export: [id: string];
  pin: [id: string];
}>();

const isFlat = computed(() => !props.compactPinned && props.session.cwdLabel !== undefined);
const resolvedPinnedWorkspaceLabel = computed(() => {
  if (!props.compactPinned) return null;
  const label = props.session.workspaceName ?? props.session.cwdLabel;
  return label && label !== '-' ? label : null;
});
const showPinnedSubRow = computed(
  () => props.showPinnedWorkspace && resolvedPinnedWorkspaceLabel.value !== null,
);
const compactWorkspaceTooltip = computed(() => {
  if (!props.compactPinned || props.showPinnedWorkspace || renaming.value) return null;
  return resolvedPinnedWorkspaceLabel.value;
});
const subLabel = computed(() =>
  props.compactPinned
    ? resolvedPinnedWorkspaceLabel.value
    : (props.session.workspaceName ?? props.session.cwdLabel),
);
const sources = inject(sidebarSessionSources, null);
const source = computed(() => sources?.value.get(props.session.id));
const pullRequest = computed(() => props.session.pullRequest ?? source.value?.pullRequest);
const showSubRow = computed(() => isFlat.value || showPinnedSubRow.value ||
  (!props.compactPinned && !!(pullRequest.value || environment.value)));
const timeLabel = computed(() => {
  if (!sources || !props.session.updatedAt) return props.session.time;
  void sessionViewsStore().sessionTimeClock;
  const minutes = Math.floor((Date.now() - Date.parse(props.session.updatedAt)) / 60000);
  if (!Number.isFinite(minutes)) return props.session.time;
  if (minutes < 1) return t('sidebar.now');
  if (minutes < 60) return t('sidebar.minutes', { count: minutes });
  if (minutes < 1440) return t('sidebar.hours', { count: Math.floor(minutes / 60) });
  if (minutes < 2880) return t('sidebar.yesterday');
  return t('sidebar.days', { count: Math.floor(minutes / 1440) });
});
const showSubIcon = computed(() => props.session.hostId !== undefined);
const showCompactPr = computed(
  () => props.compactPinned && !showSubRow.value && !renaming.value && Boolean(pullRequest.value),
);
const displayStatus = computed(() =>
  renaming.value
    ? ('idle' as const)
    : sessionDisplayStatus({
        busy: props.session.busy,
        unread: props.unread,
        questionCount: props.questionCount,
        approvalCount: props.approvalCount,
        pendingInteraction: props.session.pendingInteraction,
        lastTurnReason: props.session.lastTurnReason,
      }),
);
const showQuestionBadge = computed(() => displayStatus.value === 'awaiting-question');
const showApprovalBadge = computed(() => displayStatus.value === 'awaiting-approval');
const showAbortedBadge = computed(() => displayStatus.value === 'aborted');
const environment = computed(() => renaming.value ? undefined : props.session.environment ?? sessionEnvironmentTag(source.value));
const settingUp = computed(() => environment.value === 'settingUp');
const environmentLabel = computed(() => {
  if (environment.value === 'invalid') return t('worktreeSession.rowInvalid');
  if (environment.value === 'settingUp') return t('worktreeSession.rowSettingUp');
  return t('worktreeSession.rowWorktree');
});
const showBusySpinner = computed(
  () =>
    displayStatus.value === 'running' ||
    (settingUp.value && (displayStatus.value === 'idle' || displayStatus.value === 'unread')),
);
const showUnreadDot = computed(() => props.unread && !renaming.value && !showBusySpinner.value);

const {
  open: hoverCardOpen,
  cardStyle: hoverCardStyle,
  setCardEl: setHoverCardEl,
  scheduleOpen: scheduleHoverCard,
  cancelClose: cancelHoverCardClose,
  scheduleClose: scheduleHoverCardClose,
  close: closeHoverCard,
} = useSessionHoverCard();

function onRowEnter(event: MouseEvent): void {
  onTitleEnter();
  if (renaming.value || menuOpen.value || pickerOpen.value) return;
  scheduleHoverCard(event.currentTarget as HTMLElement);
}

function onRowSelect(): void {
  closeHoverCard();
  emit('select', props.session.id);
}

function onRowDragStart(event: DragEvent): void {
  closeHoverCard();
  emit('dragstart', props.session.id, event);
}
const hasBadge = computed(
  () => showQuestionBadge.value || showApprovalBadge.value || showAbortedBadge.value,
);

const menuOpen = ref(false);
const menuRef = ref<InstanceType<typeof Menu> | null>(null);
const menuStyle = ref<Record<string, string>>({});
const rowButton = ref<HTMLButtonElement | null>(null);
const menuButton = ref<InstanceType<typeof IconButton> | null>(null);
const { focusMenu, onMenuKeydown } = useSidebarMenu(closeMenu);
const optionsLabel = computed(() => t('sidebar.sessionOptions', { title: props.session.title || displayText.value }));

function onOuterScroll(event: Event): void {
  if (event.target instanceof Node && menuRef.value?.el?.contains(event.target)) return;
  closeMenu();
}

function onDocClick(e: MouseEvent): void {
  const target = e.target as Node;
  if (menuRef.value?.el?.contains(target) || menuButton.value?.el?.contains(target)) return;
  closeMenu();
}

let openMenuTimer: ReturnType<typeof setTimeout> | null = null;
let copyCloseTimer: ReturnType<typeof setTimeout> | null = null;

function clearMenuTimers(): void {
  if (openMenuTimer !== null) {
    clearTimeout(openMenuTimer);
    openMenuTimer = null;
  }
  if (copyCloseTimer !== null) {
    clearTimeout(copyCloseTimer);
    copyCloseTimer = null;
  }
}

async function openMenu(): Promise<void> {
  closePicker();
  closeHoverCard();
  clearMenuTimers();
  menuOpen.value = true;
  openMenuTimer = setTimeout(() => {
    openMenuTimer = null;
    if (menuOpen.value) document.addEventListener('mousedown', onDocClick);
  }, 0);
  window.addEventListener('resize', closeMenu);
  document.addEventListener('scroll', onOuterScroll, true);
  await nextTick();
}
function closeMenu(): void {
  menuOpen.value = false;
  clearMenuTimers();
  document.removeEventListener('mousedown', onDocClick);
  window.removeEventListener('resize', closeMenu);
  document.removeEventListener('scroll', onOuterScroll, true);
}

onUnmounted(() => {
  clearMenuTimers();
  document.removeEventListener('mousedown', onDocClick);
  document.removeEventListener('mousedown', onPickerDocClick);
  window.removeEventListener('keydown', onPickerKeydown, true);
  window.removeEventListener('resize', closeMenu);
  document.removeEventListener('scroll', onOuterScroll, true);
  window.removeEventListener('resize', closePicker);
});

const emojiSplit = computed(() => splitSessionEmoji(props.session.title));
const untitled = computed(() => props.session.title.trim().length === 0);
const displayText = computed(() => {
  if (untitled.value) return t('sidebar.untitledSession');
  const e = emojiSplit.value.emoji;
  return e ? props.session.title.slice(e.length) : props.session.title;
});
const titleRef = ref<HTMLElement | null>(null);
const titleInnerRef = ref<HTMLElement | null>(null);
function onTitleEnter(): void {
  const box = titleRef.value;
  const inner = titleInnerRef.value;
  if (box === null || inner === null) return;
  const over = inner.scrollWidth - box.clientWidth;
  if (over <= 2) {
    box.classList.remove('scrollable');
    return;
  }
  const fade = parseFloat(getComputedStyle(box).getPropertyValue('--sb-fade'));
  const distance = over + (Number.isFinite(fade) ? fade : 0) + 8;
  box.style.setProperty('--sb-scroll-d', `${-distance}px`);
  box.style.setProperty('--sb-scroll-dur', `${Math.round(distance * 25)}ms`);
  box.classList.add('scrollable');
}
const pickerOpen = ref(false);
const pickerVia = ref<'menu' | 'icon'>('menu');
const pickerRef = ref<InstanceType<typeof SessionEmojiPicker> | null>(null);
const pickerStyle = ref<Record<string, string>>({});
let pickerAnchor: HTMLElement | null = null;

function positionPicker(r: DOMRect, side: 'left' | 'right', originX?: number): void {
  const panel = pickerRef.value?.el;
  const gap = 4;
  const margin = 8;
  const panelH = panel?.offsetHeight ?? 0;
  const panelW = panel?.offsetWidth ?? 0;
  let top = r.bottom + gap;
  let flipped = false;
  if (top + panelH > window.innerHeight - margin) {
    top = Math.max(margin, r.top - panelH - gap);
    flipped = true;
  }
  const wantLeft = originX ?? (side === 'left' ? r.left : r.right - panelW);
  const left = Math.max(margin, Math.min(wantLeft, window.innerWidth - panelW - margin));
  const originXPart =
    originX === undefined ? side : `${Math.round(Math.min(Math.max(originX - left, 0), panelW))}px`;
  pickerStyle.value = {
    top: `${Math.round(top)}px`,
    left: `${Math.round(left)}px`,
    transformOrigin: `${originXPart} ${flipped ? 'bottom' : 'top'}`,
    '--menu-pop-shift': flipped ? '2px' : '-2px',
  };
}

async function openPicker(
  anchor: HTMLElement | undefined,
  rect?: DOMRect,
  side: 'left' | 'right' = 'left',
  originX?: number,
): Promise<void> {
  const r = rect ?? anchor?.getBoundingClientRect();
  if (!r) return;
  if (pickerOpen.value) {
    closePicker();
    return;
  }
  closeMenu();
  closeHoverCard();
  pickerAnchor = anchor ?? null;
  pickerOpen.value = true;
  setTimeout(() => document.addEventListener('mousedown', onPickerDocClick), 0);
  window.addEventListener('keydown', onPickerKeydown, true);
  window.addEventListener('resize', closePicker);
  await nextTick();
  positionPicker(r, side, originX);
}

function closePicker(): void {
  pickerOpen.value = false;
  pickerAnchor = null;
  document.removeEventListener('mousedown', onPickerDocClick);
  window.removeEventListener('keydown', onPickerKeydown, true);
  window.removeEventListener('resize', closePicker);
}

function onPickerDocClick(e: MouseEvent): void {
  const target = e.target as Node;
  if (pickerRef.value?.el?.contains(target)) return;
  if (pickerAnchor?.contains(target)) return;
  closePicker();
}

function onPickerKeydown(e: KeyboardEvent): void {
  if (e.key !== 'Escape') return;
  if (pickerRef.value?.isImeKeyEvent(e)) return;
  e.preventDefault();
  e.stopPropagation();
  closePicker();
}

function pointRect(e: MouseEvent): DOMRect | undefined {
  return e.clientX || e.clientY ? new DOMRect(e.clientX, e.clientY, 0, 0) : undefined;
}

function openPickerFromRow(e: Event): void {
  e.stopPropagation();
  pickerVia.value = 'icon';
  const me = e as MouseEvent;
  void openPicker(me.currentTarget as HTMLElement, pointRect(me), 'left', me.clientX || undefined);
}

function openPickerFromMenu(e: Event): void {
  pickerVia.value = 'menu';
  const anchor = menuRef.value?.el;
  const me = e as MouseEvent;
  const rect = pointRect(me) ?? anchor?.getBoundingClientRect();
  closeMenu();
  void openPicker(anchor, rect, 'left', me.clientX || undefined);
}

function applyEmoji(emoji: string | null, method?: 'random'): void {
  closePicker();
  if (emoji === emojiSplit.value.emoji) return;
  const newTitle = applySessionEmoji(props.session.title, emoji);
  if (newTitle && newTitle !== props.session.title) {
    track('session_emoji_changed', {
      action: emoji === null ? 'remove' : method === 'random' ? 'random' : 'set',
      via: pickerVia.value,
    });
    emit('rename', props.session.id, newTitle);
  }
}

const renaming = ref(false);
const renameValue = ref('');
const renameInputRef = ref<HTMLInputElement | null>(null);
const renameWrapRef = ref<HTMLElement | null>(null);
const generatingTitle = ref(false);
let beforeGenTitle = '';
let lastGenFilledTitle: string | null = null;
async function startRename(): Promise<void> {
  closeMenu();
  closePicker();
  closeHoverCard();
  renaming.value = true;
  renameValue.value = props.session.title;
  await nextTick();
  try {
    renameInputRef.value?.focus();
    renameInputRef.value?.select();
  } catch {
    // jsdom may not implement focus/select
  }
}
function finishRename(): void {
  if (!renaming.value) return;
  const newTitle = renameValue.value.trim();
  if (newTitle && newTitle !== lastGenFilledTitle && newTitle !== props.session.title) {
    emit('rename', props.session.id, newTitle);
  }
  renaming.value = false;
}
function commitRename(): void {
  if (generatingTitle.value) return;
  finishRename();
}
function onRenameEnter(e: KeyboardEvent): void {
  if (isImeKeyEvent(e)) return;
  if (generatingTitle.value) return;
  finishRename();
}
function onRenameEscape(e: KeyboardEvent): void {
  if (isImeKeyEvent(e)) return;
  cancelRename();
}
function cancelRename(): void {
  generatingTitle.value = false;
  renaming.value = false;
}

function onGlobalPointerDown(e: PointerEvent): void {
  const wrap = renameWrapRef.value;
  if (wrap === null || !(e.target instanceof Node) || wrap.contains(e.target)) return;
  if (generatingTitle.value) {
    generatingTitle.value = false;
    renaming.value = false;
    return;
  }
  finishRename();
}
watch(renaming, (editing) => {
  if (editing) document.addEventListener('pointerdown', onGlobalPointerDown, true);
  else document.removeEventListener('pointerdown', onGlobalPointerDown, true);
});
onUnmounted(() => document.removeEventListener('pointerdown', onGlobalPointerDown, true));

function onGenTitle(): void {
  if (generatingTitle.value) return;
  generatingTitle.value = true;
  beforeGenTitle = renameValue.value;
  lastGenFilledTitle = null;
  renameValue.value = '';
  emit('generateTitle', props.session.id, (title) => {
    generatingTitle.value = false;
    if (!renaming.value) return;
    renameValue.value = title ?? beforeGenTitle;
    lastGenFilledTitle = title;
    void nextTick(() => {
      try {
        renameInputRef.value?.focus();
        renameInputRef.value?.select();
      } catch {
        // jsdom may not implement focus/select
      }
    });
  });
}

async function startGenerateTitle(): Promise<void> {
  await startRename();
  onGenTitle();
}

watch(renaming, (editing) => {
  emit('renameStateChange', editing);
});

async function onRowContextMenu(e: MouseEvent): Promise<void> {
  if (renaming.value) return;
  e.preventDefault();
  e.stopPropagation();
  if (menuOpen.value) closeMenu();
  await openMenu();
  positionMenuAtCursor(e);
  focusMenu(menuRef.value?.el, rowButton.value);
}

async function toggleRowMenu(): Promise<void> {
  if (menuOpen.value) {
    closeMenu();
    return;
  }
  const trigger = menuButton.value?.el;
  if (!trigger) return;
  const rect = trigger.getBoundingClientRect();
  await openMenu();
  positionMenuAtCursor({ clientX: rect.right + 6, clientY: rect.top });
  focusMenu(menuRef.value?.el, trigger);
}

function positionMenuAtCursor(e: Pick<MouseEvent, 'clientX' | 'clientY'>): void {
  const menu = menuRef.value?.el;
  const margin = 8;
  const menuH = menu?.offsetHeight ?? 0;
  const menuW = menu?.offsetWidth ?? 0;
  let top = Math.max(margin, e.clientY);
  let flippedY = false;
  if (top + menuH > window.innerHeight - margin) {
    top = Math.max(margin, e.clientY - menuH);
    flippedY = true;
  }
  let left = Math.max(margin, e.clientX);
  let flippedX = false;
  if (left + menuW > window.innerWidth - margin) {
    left = Math.max(margin, e.clientX - menuW);
    flippedX = true;
  }
  menuStyle.value = {
    top: `${Math.round(top)}px`,
    left: `${Math.round(left)}px`,
    transformOrigin: `${flippedY ? 'bottom' : 'top'} ${flippedX ? 'right' : 'left'}`,
    '--menu-pop-shift': flippedY ? '2px' : '-2px',
  };
}

const sessionLinkCopyable = sessionLinksSupported();
type CopyTarget = 'id' | 'link';
const copied = ref<CopyTarget | null>(null);
const copyFailed = ref<CopyTarget | null>(null);
async function copyFromMenu(target: CopyTarget): Promise<void> {
  const ok = await copyTextToClipboard(target === 'id' ? props.session.id : sessionLink(props.session.id));
  copied.value = ok ? target : null;
  copyFailed.value = ok ? null : target;
  if (copyCloseTimer !== null) clearTimeout(copyCloseTimer);
  copyCloseTimer = setTimeout(() => {
    copyCloseTimer = null;
    copied.value = null;
    copyFailed.value = null;
    closeMenu();
  }, 1500);
}

function copyLabel(target: CopyTarget, idleLabel: string): string {
  if (copyFailed.value === target) return t('sidebar.copyFailed');
  return copied.value === target ? t('sidebar.copied') : idleLabel;
}

function forkRow(): void {
  closeMenu();
  emit('fork', props.session.id);
}

function reloadRow(): void {
  closeMenu();
  emit('reload', props.session.id);
}

function exportRow(): void {
  closeMenu();
  emit('export', props.session.id);
}

function togglePinRow(): void {
  closeMenu();
  emit('pin', props.session.id);
}

function toggleUnreadRow(): void {
  closeMenu();
  if (props.unread) sessionViewsStore().clearUnread(props.session.id);
  else sessionViewsStore().markManualUnread(props.session.id);
}

function startArchive(): void {
  closeMenu();
  emit('archive', props.session.id);
}

function startRestore(): void {
  closeMenu();
  emit('restore', props.session.id);
}

function startDelete(): void {
  closeMenu();
  emit('delete', props.session.id);
}

defineExpose({ closeMenu });

function openPullRequest(): void {
  const url = pullRequest.value?.url;
  const record = sessionsStore().sessions.find((item) => item.id === props.session.id);
  if (isWorktreeSession(record)) {
    track('worktree_artifact_opened', { target: 'pr', source: 'session_row', outcome: url ? 'ok' : 'error' });
  } else {
    track('session_menu_action', { action: 'openPr' });
  }
  if (url) window.open(url, '_blank', 'noopener');
}
</script>

<template>
  <div
    class="se"
    :class="{
      on: active,
      unread,
      'menu-open': menuOpen,
      flat: isFlat,
      'compact-pinned': compactPinned,
      'has-sub': showSubRow,
      'has-compact-pr': showCompactPr,
      'has-badge': hasBadge,
      'env-invalid': environment === 'invalid',
    }"
    @click="onRowSelect"
    @contextmenu="onRowContextMenu"
    @dragstart="onRowDragStart"
    @mouseenter="onRowEnter"
    @mouseleave="scheduleHoverCardClose"
  >
    <div class="row">
      <Tooltip :text="compactWorkspaceTooltip">
        <div class="row-main">
          <span class="lead">
            <Spinner v-if="showBusySpinner" size="sm" />
            <StatusDot v-else-if="showUnreadDot" status="unread" data-testid="session-unread" />
            <Icon v-else-if="stateTag === 'done'" class="done-icon" name="check" :label="t('sidebar.tabDone')" />
            <Icon v-else-if="compactPinned" class="lead-icon" name="message" />
            <Icon v-else-if="session.pinned" class="lead-icon" name="pin" />
            <Tooltip v-if="showQuestionBadge" :text="t('workspace.awaitingAnswerTitle')">
              <Badge variant="info" size="sm">{{ t('workspace.awaitingAnswer') }}</Badge>
            </Tooltip>
            <Tooltip v-if="showApprovalBadge" :text="t('workspace.awaitingPermissionTitle')">
              <Badge variant="warning" size="sm">{{ t('sidebar.pendingApproval') }}</Badge>
            </Tooltip>
            <Tooltip v-if="showAbortedBadge" :text="t('workspace.abortedTitle')">
              <Badge variant="danger" size="sm">{{ t('sidebar.aborted') }}</Badge>
            </Tooltip>
          </span>

          <div class="left">
            <div
              v-if="renaming"
              ref="renameWrapRef"
              class="rename-wrap"
              :class="{ generating: generatingTitle }"
              @click.stop
            >
              <input
                ref="renameInputRef"
                v-model="renameValue"
                class="rename-input"
                :readonly="generatingTitle"
                @keydown.enter.stop="onRenameEnter"
                @keydown.esc.stop="onRenameEscape"
                @blur="commitRename"
              />
              <span v-if="generatingTitle" class="gen-dots" aria-hidden="true"><i /><i /><i /></span>
              <Tooltip v-if="config?.autoSessionTitle !== false" :text="t('sidebar.genTitle')">
                <IconButton
                  class="gen-title-btn"
                  size="sm"
                  :label="t('sidebar.genTitle')"
                  :disabled="generatingTitle"
                  @mousedown.prevent.stop
                  @click.stop="onGenTitle"
                >
                  <Icon name="gen-title" />
                </IconButton>
              </Tooltip>
            </div>
            <span v-else ref="titleRef" class="t" :class="{ untitled }" @dblclick.stop="startRename"><span ref="titleInnerRef" class="t-inner"><button
              v-if="emojiSplit.emoji"
              type="button"
              class="emoji"
              :aria-label="t('sidebar.setEmoji')"
              @click.stop="openPickerFromRow"
              @dblclick.stop
            >{{ emojiSplit.emoji }}</button><button
              ref="rowButton"
              class="se-open"
              type="button"
              :aria-current="active || undefined"
              :aria-label="session.title || displayText"
              @click.stop="onRowSelect"
              @keydown.shift.f10.prevent.stop="toggleRowMenu"
              @keydown.f2.prevent.stop="startRename"
            >{{ displayText }}</button></span></span>
            <div v-if="showSubRow" class="sub" :class="{ 'sub--pinned': compactPinned }">
              <WorkspaceIcon v-if="showSubIcon" class="sub-icon" :host-id="session.hostId" size="sm" status="none" />
              <Tooltip v-if="showPinnedSubRow && !renaming" :text="subLabel">
                <span class="sub-text">{{ subLabel }}</span>
              </Tooltip>
              <span v-else-if="isFlat || showPinnedSubRow" class="sub-text">{{ subLabel }}</span>
              <SessionWorktreeIcon
                v-if="environment"
                class="wt"
                size="sm"
                :slashed="environment === 'invalid'"
                :label="environmentLabel"
                :data-environment="environment"
              />
              <button
                v-if="pullRequest && !(compactPinned && renaming)"
                type="button"
                class="pr"
                :class="`pr--${pullRequestStateKey(pullRequest.state)}`"
                :aria-label="`PR #${pullRequest.number}`"
                @click.stop="openPullRequest"
              >
                <Icon :name="pullRequestIcon(pullRequest.state)" size="sm" />
                <span>#{{ pullRequest.number }}</span>
              </button>
            </div>
          </div>
        </div>
      </Tooltip>

      <button
        v-if="showCompactPr && pullRequest"
        type="button"
        class="pr compact-pr"
        :class="`pr--${pullRequestStateKey(pullRequest.state)}`"
        :aria-label="`PR #${pullRequest.number}`"
        @click.stop="openPullRequest"
      >
        <Icon :name="pullRequestIcon(pullRequest.state)" size="sm" />
        <span>#{{ pullRequest.number }}</span>
      </button>

      <span v-if="!renaming" class="act">
        <SessionWorktreeIcon v-if="environment && !showSubRow" class="wt" size="sm" :slashed="environment === 'invalid'" :label="environmentLabel" :data-environment="environment" />
        <time class="ts" :datetime="session.updatedAt">{{ timeLabel }}</time>
        <span class="ha">
          <template v-if="stateTag === 'done'">
            <Tooltip :text="t('sidebar.reopen')">
              <IconButton
                class="reopen-btn"
                size="sm"
                :label="t('sidebar.reopen')"
                @click.stop="startRestore"
              >
                <Icon name="undo" />
              </IconButton>
            </Tooltip>
          </template>
          <template v-else>
            <Tooltip :text="session.pinned ? t('sidebar.unpin') : t('sidebar.pin')">
              <IconButton
                class="pin-btn"
                size="sm"
                :label="session.pinned ? t('sidebar.unpin') : t('sidebar.pin')"
                @click.stop="togglePinRow"
              >
                <Icon :name="session.pinned ? 'unpin' : 'pin'" />
              </IconButton>
            </Tooltip>
            <Tooltip :text="sidebarTabs ? t('sidebar.complete') : t('sidebar.archive')">
              <IconButton
                :class="sidebarTabs ? 'complete-btn' : 'archive-btn'"
                size="sm"
                :label="sidebarTabs ? t('sidebar.complete') : t('sidebar.archive')"
                @click.stop="startArchive"
              >
                <Icon :name="sidebarTabs ? 'state-done' : 'archive'" />
              </IconButton>
            </Tooltip>
          </template>
          <IconButton
            ref="menuButton"
            class="session-more"
            size="sm"
            :label="optionsLabel"
            aria-haspopup="menu"
            :aria-expanded="menuOpen"
            @click.stop="toggleRowMenu"
          >
            <Icon name="dots-horizontal" />
          </IconButton>
        </span>
      </span>
    </div>

    <!-- Right-click dropdown — teleported to <body> and position:fixed so it
         escapes the `overflow: hidden` on the collapsing `.group-sessions` list. -->
    <Teleport to="body">
      <Transition name="ui-menu-pop">
        <Menu ref="menuRef" v-if="menuOpen" class="menu sidebar-menu ui-menu-floating" :style="menuStyle" :aria-label="optionsLabel" @keydown="onMenuKeydown" @click.stop>
        <MenuItem @click="openPickerFromMenu">
          <Icon name="emoji" size="sm" />
          {{ t('sidebar.setEmoji') }}
        </MenuItem>
        <MenuItem @click="toggleUnreadRow">
          <Icon name="mail" size="sm" />
          {{ t(unread ? 'sidebar.markRead' : 'sidebar.markUnread') }}
        </MenuItem>
        <MenuItem @click="forkRow">
          <Icon name="git-fork" size="sm" />
          {{ t('sidebar.fork') }}
        </MenuItem>
        <MenuItem v-if="stateTag !== 'done'" @click="reloadRow">
          <Icon name="refresh" size="sm" />
          {{ t('sidebar.reload') }}
        </MenuItem>
        <MenuItem v-if="stateTag !== 'done'" @click="togglePinRow">
          <Icon :name="session.pinned ? 'unpin' : 'pin'" size="sm" />
          {{ session.pinned ? t('sidebar.unpin') : t('sidebar.pin') }}
        </MenuItem>
        <MenuItem v-if="stateTag === 'done'" @click="startRestore">
          <Icon name="undo" size="sm" />
          {{ t('sidebar.reopen') }}
        </MenuItem>
        <MenuItem v-else @click="startArchive">
          <Icon :name="sidebarTabs ? 'state-done' : 'archive'" size="sm" />
          {{ sidebarTabs ? t('sidebar.markDone') : t('sidebar.archive') }}
        </MenuItem>
        <MenuItem @click="startRename">
          <Icon name="pencil" size="sm" />
          {{ t('sidebar.rename') }}
        </MenuItem>
        <MenuItem v-if="config?.autoSessionTitle !== false" @click="startGenerateTitle">
          <Icon name="gen-title" size="sm" />
          {{ t('sidebar.genTitle') }}
        </MenuItem>
        <MenuItem separator />
        <MenuItem :danger="copyFailed === 'id'" @click="copyFromMenu('id')">
          <Icon name="copy" size="sm" />
          {{ copyLabel('id', t('sidebar.copySessionId')) }}
        </MenuItem>
        <MenuItem v-if="sessionLinkCopyable" :danger="copyFailed === 'link'" @click="copyFromMenu('link')">
          <Icon name="link" size="sm" />
          {{ copyLabel('link', t('sidebar.copySessionLink')) }}
        </MenuItem>
        <MenuItem @click="exportRow">
          <Icon name="download" size="sm" />
          {{ t('sidebar.export') }}
        </MenuItem>
        <MenuItem separator />
        <MenuItem danger @click="startDelete">
          <Icon name="trash" size="sm" />
          {{ t('sidebar.delete') }}
        </MenuItem>
        </Menu>
      </Transition>
    </Teleport>

    <Teleport to="body">
      <SessionHoverCard
        v-if="hoverCardOpen"
        :ref="setHoverCardEl"
        :session="session"
        :style="hoverCardStyle"
        @mouseenter="cancelHoverCardClose"
        @mouseleave="scheduleHoverCardClose"
      />
    </Teleport>

    <!-- Emoji picker — teleported like the right-click menu so the collapsing
         `.group-sessions` list's `overflow: hidden` can't clip it. -->
    <Teleport to="body">
      <Transition name="ui-menu-pop">
        <SessionEmojiPicker
          v-if="pickerOpen"
          ref="pickerRef"
          class="picker ui-menu-floating"
          :style="pickerStyle"
          :current="emojiSplit.emoji"
          :removable="emojiSplit.rest.length > 0"
          @click.stop
          @pick="applyEmoji"
        />
      </Transition>
    </Teleport>
  </div>
</template>

<style scoped>
.se {
  display: grid;
  align-items: center;
  margin: 0;
  padding: 5px 6px 5px 9px;
  min-height: var(--sb-row, 36px);
  min-width: 0;
  box-sizing: border-box;
  border-radius: 8px;
  font-family: var(--font-ui);
  color: var(--color-text);
  cursor: pointer;
  position: relative;
}
.se:hover { background: var(--sb-hover, var(--color-hover)); color: var(--color-text); }
.se.on {
  background: var(--highlight);
  color: var(--accent);
  box-shadow: inset 2px 0 var(--accent);
}
.se:has(.se-open:focus-visible) { outline: 2px solid var(--accent); outline-offset: -2px; }
.se-open {
  padding: 0;
  font: inherit;
  border: none;
  background: transparent;
  color: inherit;
  cursor: pointer;
  outline: none;
}
.se:is(.on, .unread) .t { font-weight: 600; }
.se.on .t { color: var(--accent); }
.row {
  display: flex;
  align-items: center;
  gap: var(--sb-gap, 6px);
  min-width: 0;
}

.row-main {
  display: flex;
  align-items: center;
  gap: var(--sb-gap, 6px);
  flex: 1;
  min-width: 0;
}

.left {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 1px;
  flex: 1;
  min-width: 0;
}

.lead {
  width: var(--sb-gutter, 16px);
  flex: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
}
.lead-icon {
  color: var(--color-text-muted);
}
.has-badge .lead { width: auto; gap: 3px; }
.lead :deep(.ui-badge) { height: auto; padding: 1px 4px; font-size: 10px; line-height: 15px; }
.lead :deep(.ui-spinner) { color: var(--accent); }
.lead :deep(svg) { width: 14px; height: 14px; }
.lead .done-icon { color: var(--sea); }
.se.env-invalid .t {
  color: var(--color-text-faint);
}
.t.untitled {
  color: var(--color-text-muted);
}
.act .wt {
  color: var(--color-text-faint);
  transition: opacity var(--duration-fast) var(--ease-out);
}
.se:hover .act .wt {
  opacity: 0;
  visibility: hidden;
  transition:
    opacity var(--duration-fast) var(--ease-out),
    visibility 0s linear var(--duration-fast);
}
.ha .complete-btn:hover {
  color: var(--color-success);
}

.t {
  --sb-fade: 0px;
  --sb-fade-len: 16px;
  --sb-fade-l: 0px;
  color: inherit;
  font-size: var(--text-sm);
  font-weight: 400;
  line-height: 1.55;
  user-select: none;
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: clip;
  white-space: nowrap;
  -webkit-mask-image: linear-gradient(to right, transparent, var(--color-text-strong) var(--sb-fade-l), var(--color-text-strong) calc(100% - var(--sb-fade) - var(--sb-fade-len)), transparent calc(100% - var(--sb-fade)));
  mask-image: linear-gradient(to right, transparent, var(--color-text-strong) var(--sb-fade-l), var(--color-text-strong) calc(100% - var(--sb-fade) - var(--sb-fade-len)), transparent calc(100% - var(--sb-fade)));
}
.se:hover .t.scrollable {
  --sb-fade-l: 10px;
}
.t-inner {
  display: block;
  width: max-content;
  min-width: 100%;
  transition: transform 160ms linear;
}
.se:hover .t.scrollable .t-inner {
  transform: translateX(var(--sb-scroll-d, 0px));
  transition-duration: var(--sb-scroll-dur, 0ms);
  transition-delay: 300ms;
}
@media (prefers-reduced-motion: reduce) {
  .se:hover .t.scrollable .t-inner {
    transform: none;
    transition-delay: 0s;
  }
}

.t .emoji {
  padding: 0;
  background: transparent;
  border: none;
  cursor: pointer;
}
.t .emoji:focus-visible { outline: none; box-shadow: var(--p-focus-ring); }

.sub {
  display: flex;
  align-items: center;
  min-width: 0;
  gap: 5px;
  color: var(--muted);
  font-size: var(--text-xs);
  line-height: 1.55;
  user-select: none;
}
.sub .wt { width: 12px; height: 12px; }
.se.env-invalid .sub .wt { color: var(--red); }
.sub .pr { margin-left: auto; }
.pr :deep(svg) { width: 11px; height: 11px; }
.sub-icon {
  flex: none;
  color: var(--color-text-muted);
}

.pr {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  flex: none;
  min-height: 18px;
  padding: 0 5px;
  border: 1px solid var(--line);
  border-radius: 6px;
  background: transparent;
  color: var(--color-text-muted);
  font-family: var(--font-ui);
  font-size: var(--text-2xs);
  font-weight: var(--weight-medium);
  line-height: 1;
  cursor: pointer;
}
.pr:hover {
  border-color: var(--color-line-strong);
}
.pr:focus-visible {
  outline: none;
  box-shadow: var(--p-focus-ring);
}
.pr--open { color: var(--color-pr-open); }
.pr--merged { color: var(--sea); }
.pr:hover { background: var(--dim); color: var(--fg); }
.pr--closed,
.pr--closed:hover,
.pr--draft,
.pr--draft:hover,
.pr--unknown,
.pr--unknown:hover {
  background: var(--color-pr-draft-soft);
  border-color: var(--color-pr-draft-bd);
  color: var(--color-pr-draft);
}
.sub-text {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: clip;
  -webkit-mask-image: linear-gradient(to right, var(--color-text-strong) calc(100% - 16px), transparent);
  mask-image: linear-gradient(to right, var(--color-text-strong) calc(100% - 16px), transparent);
}

.ts {
  color: var(--muted);
  white-space: nowrap;
  font: 400 var(--text-xs)/1.55 'Segoe UI', var(--font-ui);
  font-variant-numeric: tabular-nums;
  text-align: right;
}

.act {
  position: relative;
  flex: none;
  align-self: stretch;
  display: inline-flex;
  align-items: center;
  justify-content: flex-end;
  gap: var(--sb-gap, 6px);
  min-width: 34px;
}
.act .ha {
  position: absolute;
  right: 0;
  display: inline-flex;
  align-items: center;
  gap: 2px;
  opacity: 0;
  pointer-events: none;
  transition: opacity var(--duration-fast) var(--ease-out);
}
.se:is(:hover, :focus-within, .menu-open) .ha { opacity: 1; pointer-events: auto; }
.se:is(:hover, :focus-within, .menu-open) .act .ts { visibility: hidden; }
.ha .session-more { width: var(--sb-btn, 30px); height: var(--sb-btn, 30px); }
@container sidebar-col (min-width: 310px) {
  .se:is(:hover, :focus-within, .menu-open) .act { min-width: 88px; }
}
@container sidebar-col (max-width: 309px) {
  .ha :deep(.ui-tip) { display: none; }
}
@media (pointer: coarse), (hover: none) {
  .act .ha { opacity: 1; pointer-events: auto; }
  .ha :deep(.ui-tip), .act .ts { display: none; }
}

.rename-wrap {
  position: relative;
  display: flex;
  align-items: center;
  flex: 1;
  min-width: 0;
  background: var(--color-bg);
  border: var(--p-hairline) solid var(--color-accent);
  border-radius: var(--radius-xs);
}
.rename-input {
  flex: 1;
  font-family: var(--font-ui);
  font-size: var(--text-sm);
  color: var(--color-text);
  background: transparent;
  border: none;
  padding: 1px 4px;
  outline: none;
  min-width: 0;
}
.rename-wrap.generating .rename-input {
  visibility: hidden;
}
.gen-dots {
  position: absolute;
  left: 6px;
  top: 50%;
  transform: translateY(-50%);
  display: inline-flex;
  align-items: center;
  gap: 3px;
  pointer-events: none;
}
.gen-dots i {
  width: 3px;
  height: 3px;
  border-radius: var(--radius-full, 50%);
  background: var(--color-accent);
  animation: gen-title-dot 0.9s var(--ease-out) infinite;
}
.gen-dots i:nth-child(2) {
  animation-delay: 0.15s;
}
.gen-dots i:nth-child(3) {
  animation-delay: 0.3s;
}
@keyframes gen-title-dot {
  0%,
  60%,
  100% {
    opacity: 0.3;
    transform: translateX(0);
  }
  30% {
    opacity: 1;
    transform: translateX(2px);
  }
}
.gen-title-btn {
  flex: none;
  margin-right: 1px;
  color: var(--color-accent);
}
.gen-title-btn:hover:not(:disabled) {
  color: var(--color-accent-hover);
  background: transparent;
}

.sessions .se .rename-input { border-radius: var(--radius-sm); font-family: var(--font-ui); }
</style>

<style src="./lib/anchored-menu.css"></style>
<style scoped src="./sidebar/sidebar-menu.css"></style>
