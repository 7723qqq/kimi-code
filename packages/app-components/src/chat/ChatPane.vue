<script setup lang="ts">
import { useKimiWebClient } from '@moonshot-ai/app-client/client';
import {
  useActivityRunFolding,
  useConfirmDialog,
  useDebugContextOverlay,
  useIsMobile,
  useTurnFolding,
} from '@moonshot-ai/app-client/composables';
import {
  FetchTurnFileChangesKey,
  LatestNotifyToolCallIdKey,
  NotifyUserEnabledKey,
  PinScrollKey,
  SelectionContextMenuKey,
  SessionRatingKey,
} from '@moonshot-ai/app-client/contracts';
import { canUndoTurn, undoChoicePayloadOf, undoTurnSnapshotOf } from '@moonshot-ai/app-client/lib';
import { editRefillAttachments } from '@moonshot-ai/app-client/lib';
import {
  SELECTION_QUOTE_ENABLED,
  buildQuoteBlock,
  isContextClick,
  selectionHitByPointer,
  selectionOwnedByRoot,
  selectionQuoteAnchor,
  type SelectionActionPayload,
  type SelectionQuoteAnchor,
} from '@moonshot-ai/app-client/lib';
import { panelApiKey } from '@moonshot-ai/app-client/panel';
import {
  activityRunTailIndex as getActivityRunTailIndex,
  formatTokens,
  canCopyUserTurn,
  continuationChains,
  estimateUserTurnHeight,
  isoMs,
  flattenAssistantFold,
  latestNotifyToolCallId,
  latestSettledDaemonTurnIds,
  mergeChainFileChanges,
  renderBlockKey,
  splitAssistantFold,
  toolNoteCue,
  streamingTailIndex as getStreamingTailIndex,
  turnInteractionParked,
  turnActivitySeedMs,
  turnBlocks,
  turnHasOutput,
  turnToMarkdown,
  turnVisibleFinalText,
  userTurnDisplayText,
} from '@moonshot-ai/app-components';
import type { AssistantFold, AssistantRenderBlock } from '@moonshot-ai/app-components';
import {
  attachmentIconSvg,
  attachmentTargetFor,
  buildMessageCopyFlavor,
} from '@moonshot-ai/app-composer/features/attachment';
import {
  skillActivationEditText,
  skillActivationsBubbleText,
  skillActivationsEditText,
  skillActivationHasPill,
  startMentionSelectionSync,
  truncateMentionName,
} from '@moonshot-ai/app-composer/features/mention';
import {
  docToText,
  composerSnapshotDocument,
  parseComposerSnapshot,
  type ComposerDocumentSnapshot,
} from '@moonshot-ai/app-composer/model';
import {
  parseAttachmentLinks,
  serializeMention,
  stripAttachmentLinks,
} from '@moonshot-ai/app-composer/model';
import {
  ComposerText,
  copyComposerSnapshot,
  copyTextWithFlavor,
} from '@moonshot-ai/app-composer/transcript';
import type {
  AppSessionRatingResponse,
  AppSessionWorktree,
  CompactionStatus,
} from '@moonshot-ai/app-core/api';
import {
  collectTurnImages,
  formatProviderErrorMessage,
  turnAttachmentToMedia,
} from '@moonshot-ai/app-core/client';
import type {
  ChatTurn,
  ApprovalBlock,
  OpenMediaRequest,
  ToolMedia,
  QueuedPromptView,
  TurnAttachment,
  UIQuestion,
} from '@moonshot-ai/app-core/client/types';
import type { TurnFileChange } from '@moonshot-ai/app-core/client/types';
import type { ModelContextSnapshot } from '@moonshot-ai/app-core/conversation';
import { TranscriptScrollKey } from '@moonshot-ai/app-core/contracts';
import {
  copyTextToClipboard,
  formatMessageTime,
  sessionWorktreeHoldsPrompts,
} from '@moonshot-ai/app-core/lib';
import {
  createHistoryImageCache,
  HistoryImageCacheKey,
  Markdown,
  tableSelectionContextText,
} from '@moonshot-ai/app-markdown';
import { Icon, IconButton, Spinner, Button, Tooltip } from '@moonshot-ai/app-ui';
import {
  computed,
  inject,
  nextTick,
  onMounted,
  onUnmounted,
  provide,
  reactive,
  ref,
  watch,
  watchSyncEffect,
  type Component,
} from 'vue';
import { useI18n } from 'vue-i18n';

import { useBrowserReferenceDetails } from '../composer/browserReferenceDetails';
import BrowserReferenceDetails from '../composer/BrowserReferenceDetails.vue';
import {
  browserReferenceAnchor,
  useComposerBrowserReferenceHost,
} from '../composer/browserReferences';
import { editedFileCount } from '../lib/fileStaleness';
import CreateProgressBlock from '../worktree/CreateProgressBlock.vue';
import TurnFailedCard from './TurnFailedCard.vue';
import ActivityRun from './ActivityRun.vue';
import BlockList from './BlockList.vue';
import CronNotice from './CronNotice.vue';
import { openFileContextMenu } from './fileContextMenu';
import GoalNotice from './GoalNotice.vue';
import MediaLightbox from './MediaLightbox.vue';
import MediaRail from './MediaRail.vue';
import LiveCompactionRow from './LiveCompactionRow.vue';
import MessageTime from './MessageTime.vue';
import NotificationCard from './NotificationCard.vue';
import ContextCueRow from './ContextCueRow.vue';
import RequestDebugRow from './RequestDebugRow.vue';
import SessionContextPrelude from './SessionContextPrelude.vue';
import {
  retryDelayLabel,
  retryRawReason,
  retryTooltipText,
  type ChatTurnRetry,
} from './retryPresentation';
import SelectionActionBubble from './SelectionActionBubble.vue';
import SessionRatingRow from './SessionRatingRow.vue';
import { settledSteerTurnIdsFor, syncSettledSteerTurnIds } from './steerContinuationState';
import TableSelectionContextMenu from './TableSelectionContextMenu.vue';
import ThinkingBlock from './ThinkingBlock.vue';
import BrowserSources from './tool-calls/browser/BrowserSources.vue';
import { BrowserToolContextKey } from './tool-calls/browserToolContext';
import { browserToolContexts } from './tool-calls/browserToolPresentation';
import { CronToolContextKey, cronToolContexts } from './tool-calls/cronToolContext';
import ToolCall from './ToolCall.vue';
import TranscriptList from './TranscriptList.vue';
import { createChatFilePathResolver, turnToolFilePaths } from './turnFilePathIndex';
import TurnFilesSummary from './TurnFilesSummary.vue';
import TurnFold from './TurnFold.vue';
import { useTurnFileStats } from './useTurnFileStats';
import WorkingIndicator from './WorkingIndicator.vue';

const { t, locale } = useI18n();
const mediaLabels = computed(() => ({
  image: t('composer.attachmentImage'),
  video: t('composer.attachmentVideo'),
}));
const pastedTextMeta = (lineCount: number): string => t('composer.pastedTextLines', { n: lineCount }, lineCount);

const isMobile = useIsMobile();
const queueSteerLabel = computed(() => t(isMobile.value ? 'composer.queueSteerMobile' : 'composer.queueSteer'));

const client = useKimiWebClient();
const browserReferenceHost = useComposerBrowserReferenceHost();

const { confirm } = useConfirmDialog();

const { turnFolding } = useTurnFolding();
const { activityRunFolding } = useActivityRunFolding();
const { debugModeEnabled, showDebugContext } = useDebugContextOverlay();
const contextPrelude = computed(() => {
  const snapshot = showDebugContext.value ? props.modelContext : null;
  return snapshot?.system_prompt !== undefined || (snapshot?.tools?.length ?? 0) > 0 ? snapshot : null;
});

onUnmounted(() => {
  if (copiedTimer !== null) {
    clearTimeout(copiedTimer);
    copiedTimer = null;
  }
  if (copiedConversationTimer !== null) {
    clearTimeout(copiedConversationTimer);
    copiedConversationTimer = null;
  }
  if (undoFallbackTimer !== null) {
    clearTimeout(undoFallbackTimer);
    undoFallbackTimer = null;
  }
});

const worktreeAnchorTurnId = computed<string | null>(() => {
  if (props.worktree === null || props.hasMoreMessages) return null;
  return props.turns.find((turn) => turn.role === 'user')?.id ?? null;
});
const worktreeHoldsPrompts = computed(() =>
  sessionWorktreeHoldsPrompts({ worktree: props.worktree ?? undefined }),
);

defineSlots<{
  'assistant-mark'?: () => unknown;
  'assistant-reply-actions'?: (props: { turn: ChatTurn | undefined }) => unknown;
  'assistant-reply-status'?: (props: { turn: ChatTurn | undefined }) => unknown;
}>();

const props = withDefaults(
  defineProps<{
    turns: ChatTurn[];
    sessionId?: string | null;
    forkEnabled?: boolean;
    forkPending?: boolean;
    cwd?: string;
    worktree?: AppSessionWorktree | null;
    turnFilesInteractive?: boolean;
    approvals?: {
      approvalId: string;
      block: ApprovalBlock;
      agentName?: string;
      toolCallId?: string;
    }[];
    questions?: UIQuestion[];
    turnActive?: boolean;
    working?: boolean;
    sessionLoading?: boolean;
    compaction?: CompactionStatus | null;
    pendingCompaction?: { promptId: string; instruction?: string } | null;
    hasMoreMessages?: boolean;
    loadingMore?: boolean;
    loadingMoreError?: boolean;
    isFollowing?: boolean;
    readOnly?: boolean;
    undoable?: boolean;
    selectionActions?: boolean;
    inspector?: boolean;
    workbench?: boolean;
    compactReplies?: boolean;
    windowHistory?: boolean;
    renderAllHistory?: boolean;
    historyState?: Map<string, unknown>;
    queued?: QueuedPromptView[];
    queueHost?: HTMLElement | null;
    queueBusy?: boolean;
    interruptedTurnId?: string | null;
    turnFailed?: boolean;
    turnError?: {
      code?: string;
      message?: string;
      statusCode?: number;
      requestId?: string;
      endReason?: string;
    } | null;
    turnRetry?: ChatTurnRetry | null;
    modelContext?: ModelContextSnapshot | null;
  }>(),
  {
    approvals: () => [],
    questions: () => [],
    worktree: null,
    turnFilesInteractive: true,
    turnActive: false,
    working: false,
    compaction: null,
    pendingCompaction: null,
    hasMoreMessages: false,
    loadingMore: false,
    loadingMoreError: false,
    isFollowing: false,
    readOnly: false,
    undoable: true,
    selectionActions: true,
    forkEnabled: false,
    forkPending: false,
    inspector: false,
    windowHistory: false,
    renderAllHistory: false,
    queued: () => [],
    interruptedTurnId: null,
    turnFailed: false,
    turnError: null,
    turnRetry: null,
    modelContext: null,
  },
);

const topSentinelRef = ref<HTMLElement | null>(null);
let topSentinelObserver: IntersectionObserver | null = null;

function historyScrollRoot(el: HTMLElement): HTMLElement | null {
  let node = el.parentElement;
  while (node) {
    const overflowY = getComputedStyle(node).overflowY;
    if (overflowY === 'auto' || overflowY === 'scroll') return node;
    node = node.parentElement;
  }
  return null;
}

function observeTopSentinel(): void {
  if (!topSentinelRef.value || typeof IntersectionObserver === 'undefined') return;
  topSentinelObserver?.disconnect();
  const root = historyScrollRoot(topSentinelRef.value);
  topSentinelObserver = new IntersectionObserver(
    (entries) => {
      const entry = entries[0];
      if (
        entry?.isIntersecting &&
        props.hasMoreMessages &&
        !props.loadingMore &&
        !props.loadingMoreError &&
        !props.sessionLoading &&
        !props.isFollowing
      ) {
        emit('loadOlderMessages');
      }
    },
    { root, rootMargin: `${root?.clientHeight ?? 0}px 0px 0px 0px`, threshold: 0 },
  );
  topSentinelObserver.observe(topSentinelRef.value);
}

onMounted(observeTopSentinel);
onUnmounted(() => {
  topSentinelObserver?.disconnect();
  topSentinelObserver = null;
});

const chatRootRef = ref<HTMLElement | null>(null);
let stopMentionSelectionSync: (() => void) | null = null;
onMounted(() => {
  stopMentionSelectionSync = startMentionSelectionSync(() => chatRootRef.value);
});
onUnmounted(() => {
  stopMentionSelectionSync?.();
  stopMentionSelectionSync = null;
});
watch(
  () => [props.hasMoreMessages, props.loadingMore, props.loadingMoreError],
  () => {
    void nextTick().then(observeTopSentinel);
  },
);

function turnStateSettled(state: ChatTurn['daemonTurnState']): boolean {
  return state === 'completed' || state === 'failed' || state === 'cancelled';
}

const streamingTurnId = computed<string | null>(() => {
  if (!props.turnActive || props.turns.length === 0) return null;
  const last = props.turns.at(-1)!;
  return last.role === 'assistant' && !turnStateSettled(last.daemonTurnState) ? last.id : null;
});

const assistantTurnGroups = computed(() => {
  const groups = new Map<string, ChatTurn[]>();
  for (const turn of props.turns) {
    if (turn.role !== 'assistant') continue;
    const key = turn.daemonTurnId !== undefined ? `d${turn.daemonTurnId}` : turn.id;
    const group = groups.get(key);
    if (group) group.push(turn);
    else groups.set(key, [turn]);
  }
  return groups;
});

const lastAssistantGroup = computed<ChatTurn[] | undefined>(() => {
  let last: ChatTurn[] | undefined;
  for (const group of assistantTurnGroups.value.values()) last = group;
  return last;
});

function groupSettled(group: readonly ChatTurn[]): boolean {
  const state = group.at(-1)?.daemonTurnState;
  if (state !== undefined) return turnStateSettled(state);
  if (group.some((turn) => turn.id === streamingTurnId.value)) return false;
  if (!props.working) return true;
  return lastAssistantGroup.value !== group;
}

const assistantTurnChains = computed(() => continuationChains(assistantTurnGroups.value.values()));

function chainSettled(chain: readonly ChatTurn[][]): boolean {
  const tail = chain.at(-1);
  if (tail === undefined || tail.at(-1)?.daemonTurnContinuation === 'turn') return false;
  return groupSettled(tail);
}

function forkEntryAvailable(turn: ChatTurn): boolean {
  if (!props.forkEnabled || props.readOnly || props.inspector || turn.daemonTurnId === undefined || turn.forkTurnIndex === undefined) return false;
  if (turn.daemonTurnContinuation === 'turn') return false;
  const group = assistantTurnGroups.value.get(`d${turn.daemonTurnId}`);
  return group?.at(-1)?.id === turn.id && groupSettled(group);
}

function forkAssistantRun(turn: ChatTurn): void {
  if (props.forkPending || !forkEntryAvailable(turn) || turn.forkTurnIndex === undefined) return;
  emit('forkTurn', { turnIndex: turn.forkTurnIndex });
}

const liveTurnKeys = new Set<string>();
function liveTurnKey(turnId: number): string {
  return `${props.sessionId ?? ''}:${turnId}`;
}
watchSyncEffect(() => {
  const prefix = `${props.sessionId ?? ''}:`;
  for (const key of [...liveTurnKeys]) {
    if (!key.startsWith(prefix)) liveTurnKeys.delete(key);
  }
  for (const group of assistantTurnGroups.value.values()) {
    const turnId = group[0]!.daemonTurnId;
    if (turnId !== undefined && !groupSettled(group)) liveTurnKeys.add(liveTurnKey(turnId));
  }
});

const turnFileChangesById = computed(() => {
  const map = new Map<string, { changes: TurnFileChange[]; daemonTurnId: number; expected?: number }>();
  if (props.inspector) return map;
  for (const chain of assistantTurnChains.value) {
    if (!chainSettled(chain)) continue;
    const segmentIds = chain.flatMap((group) => {
      const turnId = group[0]!.daemonTurnId;
      return turnId === undefined ? [] : [turnId];
    });
    const daemonTurnId = segmentIds.at(-1);
    if (daemonTurnId === undefined) continue;
    const anchorId = chain.at(-1)!.at(-1)!.id;
    const fetchedSegments = segmentIds.map((turnId) => fetchedFileStats.value.get(turnId));
    if (fetchedSegments.some((fetched) => fetched === 'pending')) {
      if (!segmentIds.some((turnId) => liveTurnKeys.has(liveTurnKey(turnId)))) continue;
      const expected = editedFileCount(chain.flat(), props.cwd);
      if (expected > 0) map.set(anchorId, { changes: [], daemonTurnId, expected });
      continue;
    }
    const changes = mergeChainFileChanges(segmentIds.flatMap((turnId, index) => {
      const fetched = fetchedSegments[index];
      return Array.isArray(fetched) ? [{ turnId, changes: fetched }] : [];
    }));
    if (changes.length === 0) continue;
    map.set(anchorId, { changes, daemonTurnId });
  }
  return map;
});

const fetchTurnFileChanges = inject(FetchTurnFileChangesKey);
const sessionRating = inject(SessionRatingKey);
const ratingTurnId = computed(() => {
  const last = props.turns.at(-1);
  return last?.role === 'assistant' ? last.id : undefined;
});
const ratingView = computed(() => {
  if (sessionRating === undefined || !props.sessionId || props.inspector) return;
  const view = sessionRating.view(props.sessionId);
  return view.phase === 'closed' ? undefined : view;
});

function ratingShown(appearanceId: string): void {
  if (!props.sessionId) return;
  sessionRating?.shown(props.sessionId, appearanceId);
}

function selectRating(response: AppSessionRatingResponse): void {
  if (!sessionRating || !props.sessionId || ratingView.value === undefined) return;
  sessionRating.select(props.sessionId, ratingView.value.appearanceId, response);
}

function undoRating(): void {
  if (!sessionRating || !props.sessionId || ratingView.value === undefined) return;
  sessionRating.undo(props.sessionId, ratingView.value.appearanceId);
}

const ratingStandalone = computed(() => {
  if (ratingView.value === undefined) return false;
  if (ratingTurnId.value === undefined) return true;
  const index = props.turns.length - 1;
  const turn = props.turns[index]!;
  if (turn.id === streamingTurnId.value || forkEntryAvailable(turn)) return false;
  return (
    !assistantRunHasOutput(index) ||
    (assistantRunFinalText(index).trim().length === 0 && turnTimeLabel(turn) === '')
  );
});
const TURN_FILE_STATS_LIMIT = 3;
const fetchedFileStats = useTurnFileStats(
  () => latestSettledDaemonTurnIds(assistantTurnChains.value, groupSettled, TURN_FILE_STATS_LIMIT),
  () => !props.inspector,
  fetchTurnFileChanges,
);

const showWorking = computed(() => props.working);

const sessionLoadingVisible = ref(false);
let sessionLoadingTimer: ReturnType<typeof setTimeout> | null = null;
watch(
  () => props.sessionLoading,
  (loading) => {
    if (sessionLoadingTimer) {
      clearTimeout(sessionLoadingTimer);
      sessionLoadingTimer = null;
    }
    if (loading) {
      sessionLoadingTimer = setTimeout(() => {
        sessionLoadingTimer = null;
        sessionLoadingVisible.value = true;
      }, 250);
    } else {
      sessionLoadingVisible.value = false;
    }
  },
  { immediate: true },
);
onUnmounted(() => {
  if (sessionLoadingTimer) clearTimeout(sessionLoadingTimer);
});
const isCompacting = computed(() => props.compaction?.status === 'running');
const showMascot = computed(() =>
  !isCompacting.value && (showWorking.value || (!props.workbench && !props.compactReplies && props.turns.length > 0)),
);
const showLiveCompaction = computed(
  () => isCompacting.value || (props.pendingCompaction !== null && props.pendingCompaction !== undefined),
);
const liveCompactionBeforeIndex = computed(() => {
  if (!showLiveCompaction.value) return -1;
  let index = props.turns.length;
  while (index > 0) {
    const turn = props.turns[index - 1];
    if (
      turn !== undefined &&
      turn.role === 'user' &&
      turn.steered === true &&
      (turn.steerPhase === 'sending' || turn.steerPhase === 'accepted')
    ) {
      index -= 1;
      continue;
    }
    break;
  }
  return index;
});

const localSettledSteerTurnIds = reactive(new Set<string>());

function hasFollowingAssistantOutput(index: number): boolean {
  return (
    index >= 0 &&
    props.turns.slice(index + 1).some((turn) => turn.role === 'assistant' && turnHasOutput(turn))
  );
}

function isSteerSettled(turnId: string): boolean {
  return settledSteerTurnIdsFor(props.sessionId, localSettledSteerTurnIds).has(turnId);
}

watch(
  () => [props.sessionId, props.turns, props.sessionLoading] as const,
  ([sessionId, turns, sessionLoading]) => {
    syncSettledSteerTurnIds(sessionId, localSettledSteerTurnIds, turns, sessionLoading);
  },
  { immediate: true, flush: 'sync' },
);

const latestSteer = computed(() => {
  for (let i = props.turns.length - 1; i >= 0; i--) {
    const turn = props.turns[i]!;
    if (turn.role !== 'user' || turn.steered !== true || turn.steerPhase === undefined) continue;
    for (let j = i + 1; j < props.turns.length; j++) {
      const after = props.turns[j]!;
      if (after.role === 'user' && after.steered !== true) return;
    }
    return { turn, index: i, phase: turn.steerPhase };
  }
  return;
});

function steerContinuationStarted(index: number): boolean {
  if (index < 0) return false;
  const turn = props.turns[index];
  if (turn !== undefined && isSteerSettled(turn.id)) return true;
  return hasFollowingAssistantOutput(index);
}

function steerReceiptPhase(turn: ChatTurn): 'sending' | 'accepted' | 'injected' | undefined {
  if (turn.role !== 'user' || turn.steered !== true) return undefined;
  if (turn.steerPhase !== 'injected') return turn.steerPhase;
  if (isSteerSettled(turn.id)) return undefined;
  return steerContinuationStarted(props.turns.indexOf(turn)) ? undefined : 'injected';
}

function steerReceiptText(turn: ChatTurn): string {
  const phase = steerReceiptPhase(turn);
  if (phase === undefined) return '';
  return t(phase === 'injected' ? 'conversation.steerRead' : 'conversation.steerUnread');
}

function steerReceiptTooltip(turn: ChatTurn): string {
  const phase = steerReceiptPhase(turn);
  return t(phase === 'injected' ? 'conversation.steerInjectedTooltip' : 'conversation.steerWaitingTooltip');
}

const activeRetry = computed(() =>
  showWorking.value && !isCompacting.value ? (props.turnRetry ?? null) : null,
);
const isRetrying = computed(() => activeRetry.value !== null);
const retryNow = ref(0);
let retryDeadline = 0;
let retryCountdownTimer: ReturnType<typeof setInterval> | null = null;

function clearRetryCountdown(): void {
  if (retryCountdownTimer !== null) {
    clearInterval(retryCountdownTimer);
    retryCountdownTimer = null;
  }
}

watch(
  () => {
    const retry = activeRetry.value;
    if (!retry) return null;
    return [
      retry.nextAttempt,
      retry.maxAttempts,
      retry.delayMs ?? '',
      retry.statusCode ?? '',
      retry.errorName ?? '',
      retry.errorMessage ?? '',
    ].join(':');
  },
  (key) => {
    clearRetryCountdown();
    retryDeadline = 0;
    const retry = activeRetry.value;
    if (key === null || !retry || retry.delayMs === undefined || retry.delayMs <= 0) return;
    const start = Date.now();
    retryNow.value = start;
    retryDeadline = start + retry.delayMs;
    retryCountdownTimer = setInterval(() => {
      retryNow.value = Date.now();
      if (retryNow.value >= retryDeadline) clearRetryCountdown();
    }, 1000);
  },
  { immediate: true },
);
onUnmounted(clearRetryCountdown);

const displayRetry = computed<ChatTurnRetry | null>(() => {
  const retry = activeRetry.value;
  if (!retry || retry.delayMs === undefined || retry.delayMs <= 0 || retryDeadline === 0) return retry;
  return { ...retry, delayMs: Math.max(0, retryDeadline - retryNow.value) };
});
const retryReason = computed(() => (displayRetry.value ? retryRawReason(displayRetry.value) : ''));
const retryTooltip = computed(() => (displayRetry.value ? retryTooltipText(displayRetry.value, t, locale.value) : ''));

// The accessible status stays stable while the visual countdown ticks once per second,
// so the `role="status"` live region does not re-announce every second.
const workingLabelDetail = computed(() => {
  const retry = displayRetry.value;
  return retry === null ? null : retryDelayLabel(retry, t, locale.value);
});

const workingLabel = computed(() => {
  const retry = activeRetry.value;
  if (retry !== null) {
    return t('conversation.workingRetry', { n: retry.nextAttempt, max: retry.maxAttempts });
  }
  const steer = latestSteer.value;
  if (steer !== undefined) {
    if (steer.phase === 'sending') return t('conversation.steerSending');
    if (steer.phase === 'accepted') return t('conversation.steerWaiting');
    if (!steerContinuationStarted(steer.index)) return t('conversation.steerInjected');
  }
  const last = props.turns.at(-1);
  const hasOutput =
    last?.role === 'assistant' &&
    (last.text.trim().length > 0 ||
      (last.thinking?.trim().length ?? 0) > 0 ||
      (last.tools?.length ?? 0) > 0);
  return t(hasOutput ? 'conversation.working' : 'conversation.requesting');
});

provide(BrowserToolContextKey, computed(() => browserToolContexts(props.turns)));
provide(CronToolContextKey, computed(() => cronToolContexts(props.turns)));
provide(LatestNotifyToolCallIdKey, computed(() => latestNotifyToolCallId(props.turns)));
const notifyUserEnabled = computed(() => client.experimentalFlags.value['notify_user'] === true);
provide(NotifyUserEnabledKey, notifyUserEnabled);

const emit = defineEmits<{
  openMedia: [payload: OpenMediaRequest];
  copyConversationCopied: [];
  editMessage: [
    payload: {
      text: string;
      attachments?: TurnAttachment[];
      snapshot?: ComposerDocumentSnapshot;
      turnId: string;
    },
  ];
  loadOlderMessages: [options?: { manual?: boolean }];
  queueAction: [id: string, action: 'edit' | 'remove' | 'insert'];
  resumeTurn: [];
  forkTurn: [payload: { turnIndex: number }];
  quoteAction: [payload: SelectionActionPayload];
}>();

const panelApi = inject(panelApiKey);

const onOpenMedia = (payload: OpenMediaRequest) =>
  emit('openMedia', { ...payload, images: payload.images ?? collectTurnImages(props.turns) });
const onDetach = (toolCallId: string) => void client.detachTask(toolCallId);

const selectionContextMenu = inject(SelectionContextMenuKey);
const tableSelectionMenuRef = ref<InstanceType<typeof TableSelectionContextMenu> | null>(null);
const selectionBubble = ref<SelectionQuoteAnchor | null>(null);
const selectionKeyboard = ref(false);
const selectionActionsOn = computed(() => props.selectionActions && SELECTION_QUOTE_ENABLED);
let selectionPointerDown = false;
let selectionDismissed = false;

function refreshSelectionBubble(pointer?: { x: number; y: number }): void {
  if (!SELECTION_QUOTE_ENABLED) return;
  setTimeout(() => {
    const selection = window.getSelection();
    const anchor = !selectionDismissed && selectionOwnedByRoot(selection, chatRootRef.value)
      ? selectionQuoteAnchor(selection) : null;
    if (anchor !== null) {
      const prev = selectionBubble.value;
      const carry =
        prev !== null && prev.quote === anchor.quote && prev.x === anchor.x && prev.y === anchor.y && prev.bottom === anchor.bottom ? prev : null;
      const px = pointer?.x ?? carry?.px;
      const py = pointer?.y ?? carry?.py;
      if (px !== undefined && py !== undefined) {
        anchor.px = px;
        anchor.py = py;
      }
    }
    selectionBubble.value = anchor;
  }, 0);
}

function onChatMouseup(e: MouseEvent): void {
  if (selectionContextMenu !== undefined && isContextClick(e)) return;
  selectionKeyboard.value = false;
  refreshSelectionBubble(e.clientX || e.clientY ? { x: e.clientX, y: e.clientY } : undefined);
}

function onChatPointerdown(): void {
  selectionPointerDown = true;
  selectionKeyboard.value = false;
}

function onChatContextMenu(event: MouseEvent): void {
  openFileContextMenu(event, props.cwd);
  if (event.defaultPrevented) {
    if (selectionBubble.value !== null) onSelectionBubbleClose();
    return;
  }
  const target = event.target;
  if (target instanceof HTMLElement && target.isContentEditable) return;
  const tableSelection = tableSelectionContextText(target);
  if (tableSelection !== null && target instanceof Element) {
    const wrapper = target.closest<HTMLElement>('.table-node-wrapper');
    if (wrapper) {
      event.preventDefault();
      selectionPointerDown = false;
      if (selectionBubble.value !== null) onSelectionBubbleClose();
      void tableSelectionMenuRef.value?.show(wrapper, event.clientX, event.clientY);
      return;
    }
  }
  if (selectionContextMenu === undefined) return;
  const selection = window.getSelection();
  if (!selectionOwnedByRoot(selection, chatRootRef.value, event) || !selectionHitByPointer(selection, event)) return;
  event.preventDefault();
  selectionPointerDown = false;
  refreshSelectionBubble(selectionBubble.value === null ? { x: event.clientX, y: event.clientY } : undefined);
  selectionContextMenu(selection!.toString());
}

function onDocPointerUp(e: PointerEvent): void {
  if (!selectionPointerDown) return;
  selectionPointerDown = false;
  if (e.button !== 0) return;
  refreshSelectionBubble();
}

function onChatKeyup(e: KeyboardEvent): void {
  if (e.key === 'Escape') return;
  selectionKeyboard.value = true;
  refreshSelectionBubble();
}

const SELECTION_CHANGE_DEBOUNCE_MS = 250;
let selectionChangeTimer: ReturnType<typeof setTimeout> | null = null;

function onDocSelectionChange(): void {
  selectionDismissed = false;
  if (selectionChangeTimer !== null) clearTimeout(selectionChangeTimer);
  selectionChangeTimer = setTimeout(() => {
    selectionChangeTimer = null;
    const active = document.activeElement;
    if (active instanceof Element && active.closest('.sab')) return;
    const sel = window.getSelection();
    if (sel && !sel.isCollapsed && !selectionOwnedByRoot(sel, chatRootRef.value)) {
      selectionBubble.value = null;
      return;
    }
    if (selectionPointerDown) return;
    refreshSelectionBubble();
  }, SELECTION_CHANGE_DEBOUNCE_MS);
}

onMounted(() => {
  if (selectionActionsOn.value) {
    document.addEventListener('selectionchange', onDocSelectionChange);
    document.addEventListener('pointerup', onDocPointerUp);
    document.addEventListener('pointercancel', onDocPointerUp);
  }
});
onUnmounted(() => {
  document.removeEventListener('selectionchange', onDocSelectionChange);
  document.removeEventListener('pointerup', onDocPointerUp);
  document.removeEventListener('pointercancel', onDocPointerUp);
  if (selectionChangeTimer !== null) {
    clearTimeout(selectionChangeTimer);
    selectionChangeTimer = null;
  }
});

function onSelectionBubbleClose(): void {
  selectionBubble.value = null;
  selectionDismissed = true;
  if (selectionChangeTimer !== null) {
    clearTimeout(selectionChangeTimer);
    selectionChangeTimer = null;
  }
}

function askSideChat(quote: string): void {
  onSelectionBubbleClose();
  window.getSelection()?.removeAllRanges();
  panelApi?.openSideChatDraft?.(buildQuoteBlock(quote));
}

function openSelectionPeek(anchor: SelectionQuoteAnchor | null, origin: HTMLElement | null): void {
  if (!anchor || !origin) {
    client.notify({ severity: 'info', title: t('selection.selectFirst') });
    return;
  }
  onSelectionBubbleClose();
  window.getSelection()?.removeAllRanges();
  panelApi?.openSideChatPeek?.(anchor, origin);
}

function askAboutSelection(event: MouseEvent): void {
  const selection = window.getSelection();
  const anchor = selectionOwnedByRoot(selection, chatRootRef.value) ? selectionQuoteAnchor(selection) : null;
  openSelectionPeek(anchor, event.currentTarget instanceof HTMLElement ? event.currentTarget : chatRootRef.value);
}

function askFromBubble(): void {
  openSelectionPeek(selectionBubble.value, chatRootRef.value);
}

function onSelectionAction(payload: SelectionActionPayload): void {
  selectionBubble.value = null;
  window.getSelection()?.removeAllRanges();
  emit('quoteAction', payload);
}

function onTableSelectionQuote(markdown: string): void {
  onSelectionAction({ action: 'quote', quote: markdown });
}

const queueCollapsed = ref(false);
const dragFrom = ref<QueuedPromptView | null>(null);
const dragOver = ref<{ id: string; after: boolean } | null>(null);
watch(() => props.queued.length, (count) => {
  if (count === 0) {
    queueCollapsed.value = false;
    onQueueDragEnd();
  }
});

const browserDetails = useBrowserReferenceDetails(() => JSON.stringify([client.activeSessionId.value, props.cwd, props.turns[0]?.sessionId]));
const queueSnapshotCache = new WeakMap<QueuedPromptView, ComposerDocumentSnapshot | null>();

function turnSnapshot(turn: ChatTurn): ComposerDocumentSnapshot | undefined {
  return undoTurnSnapshotOf(turn, { defaultSkillPath });
}

function queueSnapshot(item: QueuedPromptView): ComposerDocumentSnapshot | undefined {
  if (!queueSnapshotCache.has(item)) queueSnapshotCache.set(item, parseComposerSnapshot(item.snapshot));
  return queueSnapshotCache.get(item) ?? undefined;
}

interface TurnResolvers {
  key: string;
  fn: ReturnType<typeof createChatFilePathResolver>;
  imageFn: (src: string) => Promise<string>;
}

const turnResolverSignatures = new WeakMap<ChatTurn, string>();
const turnResolverCache = new Map<string, TurnResolvers>();

function turnResolverId(turn: ChatTurn): string {
  return `${turn.sessionId ?? ''}:${turn.id}`;
}

watch(
  () => props.turns,
  (turns) => {
    const live = new Set(turns.map(turnResolverId));
    for (const id of turnResolverCache.keys()) {
      if (!live.has(id)) turnResolverCache.delete(id);
    }
  },
);

function finishedToolCount(turn: ChatTurn): number {
  let count = 0;
  for (const block of turn.blocks ?? []) {
    if (block.kind === 'tool' && block.tool.status !== 'running') count += 1;
  }
  for (const tool of turn.tools ?? []) {
    if (tool.status !== 'running') count += 1;
  }
  return count;
}

function turnResolverSignature(turn: ChatTurn): string {
  let signature = turnResolverSignatures.get(turn);
  if (signature === undefined) {
    signature = `${finishedToolCount(turn)}\0${turnToolFilePaths(turn).join('\0')}`;
    turnResolverSignatures.set(turn, signature);
  }
  return signature;
}

function turnResolvers(turn: ChatTurn): TurnResolvers {
  const cwd = props.cwd ?? '';
  const key = `${cwd}\0${turnResolverSignature(turn)}`;
  const id = turnResolverId(turn);
  const hit = turnResolverCache.get(id);
  if (hit?.key === key) return hit;
  const fn = createChatFilePathResolver(turn, cwd);
  const imageFn = (src: string): Promise<string> => {
    const resolved = fn(src);
    return resolved !== null && !resolved.assumed ? client.resolveImageUrl(resolved.path) : client.resolveImageUrl(src);
  };
  const entry = { key, fn, imageFn };
  turnResolverCache.set(id, entry);
  return entry;
}

function turnFilePathResolver(turn: ChatTurn): ReturnType<typeof createChatFilePathResolver> {
  return turnResolvers(turn).fn;
}

function turnImageResolver(turn: ChatTurn): (src: string) => Promise<string> {
  return turnResolvers(turn).imageFn;
}

function ordinaryMedia(attachments: readonly TurnAttachment[], snapshot?: ComposerDocumentSnapshot): MediaTurnAttachment[] {
  const hidden = new Set(snapshot?.attachments.filter((entry) => entry.purpose === 'browser-screenshot').map((entry) => `${entry.sessionId ?? ''}:${entry.fileId}`));
  const result = attachments.filter(isMediaAttachment).filter((entry) => !hidden.has(`${entry.sessionId ?? ''}:${entry.fileId}`));
  return hidden.size === 0 ? result : result.map((entry, index) => ({ ...entry, mediaOrdinal: index + 1 }));
}

async function openTurnBrowserReference(turn: ChatTurn, id: string, anchor?: HTMLElement): Promise<void> {
  const snapshot = turnSnapshot(turn);
  const reference = snapshot?.browserReferences?.find((entry) => entry.id === id);
  const capture = snapshot?.browserCaptures?.find((entry) => entry.id === reference?.captureId);
  if (reference === undefined || capture === undefined) { client.notify({ severity: 'warning', title: t('browserReference.missing') }); return; }
  const thumbnail = snapshot?.attachments.find((entry) => entry.attId === capture.screenshot?.attachmentId)?.thumbnailUrl;
  if (browserReferenceHost === null) {
    await browserDetails.open({ reference, capture, thumbnail, readOnly: true });
    return;
  }
  const response = await browserReferenceHost.edit(reference, capture, thumbnail, true, undefined, browserReferenceAnchor(anchor));
  if (response?.locate && !(await browserReferenceHost.locate(capture))) client.notify({ severity: 'warning', title: t('browserReference.stale') });
}

function queueMediaAttachments(item: QueuedPromptView): TurnAttachment[] {
  return ordinaryMedia(item.attachments ?? [], queueSnapshot(item));
}

function queueFileAttachments(item: QueuedPromptView): TurnAttachment[] {
  return queueStripAttachments(item).filter((attachment) => attachment.kind === 'file');
}

function stripInlineAttachments(text: string, atts: TurnAttachment[]): TurnAttachment[] {
  const links = parseAttachmentLinks(text);
  if (links.length === 0) return atts;
  const hiddenFiles = new Set<number>();
  for (const link of links) {
    if (attachmentTargetFor(link.attrs.attId, atts) === undefined) continue;
    if (/^[1-9]\d*$/.test(link.attrs.attId)) hiddenFiles.add(Number(link.attrs.attId));
  }
  if (hiddenFiles.size === 0) return atts;
  let filePosition = 0;
  return atts.filter((att) => {
    if (att.kind === 'file') {
      filePosition += 1;
      return !hiddenFiles.has(filePosition);
    }
    return true;
  });
}

function queueStripAttachments(item: QueuedPromptView): TurnAttachment[] {
  return stripInlineAttachments(item.text, item.attachments ?? []);
}

function stripSnapshotAttachments(snapshot: ComposerDocumentSnapshot, atts: TurnAttachment[]): TurnAttachment[] {
  const hidden = new Set<TurnAttachment>();
  composerSnapshotDocument(snapshot).descendants((node) => {
    if (node.type.name !== 'attachment') return;
    const target = attachmentTargetFor(node.attrs.attId as string, atts, snapshot.attachments);
    if (target !== undefined) hidden.add(target);
  });
  return atts.filter((att) => !hidden.has(att));
}

function queueDisabled(item: QueuedPromptView): boolean {
  return props.queueBusy || item.source === 'sending';
}

function onQueueBodyTap(item: QueuedPromptView): void {
  if (!window.matchMedia('(hover: none)').matches) emit('queueAction', item.id, 'edit');
}

function onQueueDragStart(item: QueuedPromptView, event: DragEvent): void {
  if (queueDisabled(item) || !event.dataTransfer) return event.preventDefault();
  dragFrom.value = item;
  event.dataTransfer.effectAllowed = 'move';
  event.dataTransfer.setData('application/x-kimi-queued-prompt', item.id);
  const row = (event.currentTarget as HTMLElement).closest<HTMLElement>('.q-turn');
  if (row) event.dataTransfer.setDragImage(row, 16, 16);
}

function onQueueDragOver(item: QueuedPromptView, event: DragEvent): void {
  if (!dragFrom.value || queueDisabled(item) || dragFrom.value.source !== item.source) {
    dragOver.value = null;
    return;
  }
  event.preventDefault();
  if (event.dataTransfer) event.dataTransfer.dropEffect = 'move';
  const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
  dragOver.value = { id: item.id, after: event.clientY >= rect.top + rect.height / 2 };
}

function moveQueueItem(from: QueuedPromptView, target: QueuedPromptView, after: boolean): void {
  if (queueDisabled(from) || target.source !== from.source || target.id === from.id) return;
  if (client.activeSessionId.value !== props.sessionId) return;
  const group = props.queued.filter((entry) => entry.source === from.source);
  const start = group.findIndex((entry) => entry.id === from.id);
  const end = group.findIndex((entry) => entry.id === target.id);
  if (start < 0 || end < 0) return;
  const before = group[after ? end + 1 : end];
  if (before === group[start] || before === group[start + 1]) return;
  void client.reorderQueue(from.id, before?.id);
}

function queueNeighbor(item: QueuedPromptView, offset: number): QueuedPromptView | undefined {
  const group = props.queued.filter((entry) => entry.source === item.source);
  return group[group.findIndex((entry) => entry.id === item.id) + offset];
}

function moveByOffset(item: QueuedPromptView, offset: number): void {
  const target = queueNeighbor(item, offset);
  if (target === undefined) return;
  moveQueueItem(item, target, offset > 0);
}

function moveByKey(item: QueuedPromptView, offset: number, event: KeyboardEvent): void {
  const target = props.queued[props.queued.indexOf(item) + offset];
  if (!target) return;
  const handle = event.currentTarget as HTMLElement;
  moveQueueItem(item, target, offset > 0);
  void nextTick(() => {
    handle.focus();
    handle.scrollIntoView({ block: 'nearest' });
  });
}

function onQueueDrop(item: QueuedPromptView, event: DragEvent): void {
  const from = dragFrom.value;
  if (!from) return;
  onQueueDragOver(item, event);
  if (dragOver.value) moveQueueItem(from, item, dragOver.value.after);
  onQueueDragEnd();
}

function onQueueDragEnd(): void {
  dragFrom.value = null;
  dragOver.value = null;
}

const undoableTurnIds = computed(() => {
  const afterCompaction = props.turns.slice(
    props.turns.findLastIndex((turn) => turn.role === 'compaction' && turn.compaction?.error === undefined) + 1,
  );
  return new Set(afterCompaction.flatMap((turn) => (turn.undoTurnId === undefined ? [] : [turn.id])));
});

function defaultSkillPath(name: string): string | undefined {
  return client.skills.value.find((skill) => skill.name.toLowerCase() === name.toLowerCase())?.path;
}

function canEditTurn(turn: ChatTurn): boolean {
  return (
    !props.readOnly &&
    props.undoable &&
    !props.working &&
    undoableTurnIds.value.has(turn.id) &&
    canUndoTurn(turn, { defaultSkillPath })
  );
}

function canOpenCompactionSummary(turn: ChatTurn): boolean {
  return Boolean(turn.text && panelApi?.openCompaction !== undefined);
}

function isCompactionSummaryOpen(turn: ChatTurn): boolean {
  return canOpenCompactionSummary(turn) && panelApi?.isCompactionOpen?.(turn.id) === true;
}

function compactionBaseLabel(turn: ChatTurn): string {
  return turn.compaction?.trigger === 'auto'
    ? t('conversation.compactedAuto')
    : t('conversation.compactedPlain');
}

function compactionFailedTitle(turn: ChatTurn): string {
  return turn.compaction?.trigger === 'auto'
    ? t('conversation.compactionFailedAuto')
    : t('conversation.compactionFailed');
}

function compactionFailureDetail(turn: ChatTurn): string {
  const error = turn.compaction?.error;
  if (!error) return '';
  const meta = [error.code];
  if (error.statusCode !== undefined) meta.push(`HTTP ${error.statusCode}`);
  if (error.requestId !== undefined && error.requestId.length > 0) meta.push(error.requestId);
  return `${formatProviderErrorMessage(error.message)}\n${meta.join(' · ')}`;
}

function compactionTokenDelta(turn: ChatTurn): string {
  const c = turn.compaction;
  if (typeof c?.tokensBefore !== 'number' || typeof c?.tokensAfter !== 'number') return '';
  return t('conversation.compactedTokens', {
    before: formatTokens(c.tokensBefore),
    after: formatTokens(c.tokensAfter),
  });
}

function compactionSavedLabel(turn: ChatTurn): string {
  const c = turn.compaction;
  if (typeof c?.tokensBefore !== 'number' || typeof c?.tokensAfter !== 'number') return '';
  const saved = c.tokensBefore - c.tokensAfter;
  if (saved <= 0) return '';
  return `-${formatTokens(saved)}`;
}

const copiedTurn = ref<string | null>(null);

function turnTimeLabel(turn: ChatTurn): string {
  const startMs = turn.createdAt === undefined ? NaN : Date.parse(turn.createdAt);
  const stamp =
    turn.endedAt ??
    (Number.isFinite(startMs) && turn.durationMs !== undefined
      ? new Date(startMs + turn.durationMs).toISOString()
      : turn.createdAt);
  return stamp === undefined ? '' : formatMessageTime(stamp, t('conversation.yesterday'));
}

const undoingTurnId = ref<string | null>(null);
let undoFallbackTimer: ReturnType<typeof setTimeout> | null = null;
const UNDO_FALLBACK_MS = 2500;

async function onUndo(turn: ChatTurn): Promise<void> {
  if (
    await confirm({
      title: t('conversation.undo'),
      message: t('conversation.undoConfirm'),
      variant: 'primary',
    })
  ) {
    confirmEditMessage(turn);
  }
}

function confirmEditMessage(turn: ChatTurn): void {
  if (undoingTurnId.value !== null) return;
  const turnId = turn.undoTurnId;
  if (turnId === undefined) return;
  undoingTurnId.value = turn.id;
  emit('editMessage', {
    ...undoChoicePayloadOf(turn, { defaultSkillPath }),
    turnId,
  });
  undoFallbackTimer = setTimeout(() => {
    undoFallbackTimer = null;
    undoingTurnId.value = null;
  }, UNDO_FALLBACK_MS);
}

watch(
  () => props.turns,
  (turns) => {
    if (undoingTurnId.value === null) return;
    if (turns.some((t) => t.id === undoingTurnId.value)) return;
    undoingTurnId.value = null;
    if (undoFallbackTimer !== null) {
      clearTimeout(undoFallbackTimer);
      undoFallbackTimer = null;
    }
  },
  { flush: 'post' },
);

const copiedConversation = ref(false);
let copiedConversationTimer: ReturnType<typeof setTimeout> | null = null;

function copyConversation(onCopied?: (ok: boolean) => void): void {
  if (props.turns.length === 0) {
    onCopied?.(false);
    return;
  }
  const lines: string[] = [];
  for (const turn of props.turns) {
    if (turn.role === 'compaction' || turn.role === 'cron' || turn.role === 'goal') continue;
    const roleLabel = turn.role === 'user' ? 'User' : 'Assistant';
    const content = turnToMarkdown(turn);
    if (content.trim()) {
      lines.push(`**${roleLabel}**\n\n${content}`);
    }
  }
  const markdown = lines.join('\n\n---\n\n');
  void copyTextToClipboard(markdown).then((ok) => {
    onCopied?.(ok);
    if (!ok) return;
    copiedConversation.value = true;
    emit('copyConversationCopied');
    if (copiedConversationTimer !== null) clearTimeout(copiedConversationTimer);
    copiedConversationTimer = setTimeout(() => {
      copiedConversationTimer = null;
      copiedConversation.value = false;
    }, 2000);
  }).catch(() => {
    onCopied?.(false);
  });
}

function assistantRunEndingAt(index: number): ChatTurn[] {
  const run: ChatTurn[] = [];
  for (let i = index; i >= 0; i--) {
    const turn = props.turns[i];
    if (!turn || turn.role !== 'assistant') break;
    run.unshift(turn);
  }
  return run;
}

const assistantRunCache = new WeakMap<ChatTurn, ChatTurn[]>();

function stableAssistantRun(index: number): ChatTurn[] {
  const run = assistantRunEndingAt(index);
  const last = run.at(-1);
  if (last === undefined) return run;
  const known = assistantRunCache.get(last);
  if (known !== undefined && known.length === run.length && known.every((turn, position) => turn === run[position])) return known;
  assistantRunCache.set(last, run);
  return run;
}

function assistantRunFinalText(index: number): string {
  const run = assistantRunEndingAt(index);
  for (let i = run.length - 1; i >= 0; i -= 1) {
    const text = turnVisibleFinalText(run[i]!);
    if (text) return text;
  }
  return '';
}

function assistantRunHasOutput(index: number): boolean {
  return assistantRunEndingAt(index).some(turnHasOutput);
}

function assistantRunFinalTurn(index: number): ChatTurn | undefined {
  return assistantRunEndingAt(index).at(-1);
}

function finalSummaryText(): string {
  for (let i = props.turns.length - 1; i >= 0; i -= 1) {
    if (props.turns[i]?.role === 'assistant') return assistantRunFinalText(i);
  }
  return '';
}

function copyFinalSummary(onCopied?: (ok: boolean) => void): void {
  const text = finalSummaryText();
  if (!text.trim()) {
    onCopied?.(false);
    return;
  }
  void copyTextToClipboard(text).then((ok) => {
    onCopied?.(ok);
    if (!ok) return;
    copiedConversation.value = true;
    emit('copyConversationCopied');
    if (copiedConversationTimer !== null) clearTimeout(copiedConversationTimer);
    copiedConversationTimer = setTimeout(() => {
      copiedConversationTimer = null;
      copiedConversation.value = false;
    }, 2000);
  }).catch(() => {
    onCopied?.(false);
  });
}

if (props.windowHistory) provide(HistoryImageCacheKey, createHistoryImageCache());
const historyState = props.historyState ?? new Map<string, unknown>();
const transcriptHost = inject(TranscriptScrollKey, null);
const transcriptList = props.windowHistory && transcriptHost !== null;
const transcriptAuxRefs = new Map<string, (el: unknown) => void>();
function transcriptAux(id: string): (el: unknown) => void {
  let bind = transcriptAuxRefs.get(id);
  if (!bind) {
    bind = (el: unknown) => {
      const node = el && typeof el === 'object' && '$el' in el ? el.$el : el;
      transcriptHost?.observeAux('tail', node instanceof HTMLElement ? node : null, id);
    };
    transcriptAuxRefs.set(id, bind);
  }
  return bind;
}
if (transcriptList) watch(topSentinelRef, transcriptAux('sentinel'), { flush: 'sync' });
function historyTurnKey(turn: ChatTurn): string {
  return turn.id;
}
function historyTurnKind(turn: ChatTurn): string {
  return turn.role;
}
function historyTurnEstimate(turn: ChatTurn): number {
  return estimateTurnHeight(turn) + (turn.role === 'assistant' ? 10 : 16);
}
const historyList = computed<{ is: Component; key: string; props: Record<string, unknown> }>(() =>
  transcriptList
    ? {
        is: TranscriptList,
        key: `v2:${props.sessionId ?? 'empty'}`,
        props: {
          scope: props.sessionId ?? 'empty',
          state: historyState,
          items: props.turns,
          itemKey: historyTurnKey,
          estimate: historyTurnEstimate,
          kind: historyTurnKind,
          renderAll: props.renderAllHistory,
        },
      }
    : {
        is: BlockList,
        key: `blocks:${props.sessionId ?? 'empty'}`,
        props: { items: props.turns, itemKey: historyTurnKey },
      },
);
const historyRef = ref<{
  reveal: (key: string) => Promise<HTMLElement | null>;
  release: () => void;
} | null>(null);
async function revealTurn(id: string): Promise<HTMLElement | null> {
  return (await historyRef.value?.reveal(id)) ?? null;
}
defineExpose({ copyConversation, copyFinalSummary, revealTurn });

function isAssistantRunEnd(index: number): boolean {
  const turn = props.turns[index];
  if (!turn || turn.role !== 'assistant') return false;
  const next = props.turns[index + 1];
  return !next || next.role !== 'assistant';
}

let copiedTimer: ReturnType<typeof setTimeout> | null = null;
function copyAssistantRun(index: number): void {
  const turn = props.turns[index];
  if (!turn) return;
  const text = assistantRunFinalText(index);
  if (!text.trim()) return;
  void copyTextToClipboard(text).then((ok) => {
    if (!ok) return;
    copiedTurn.value = turn.id;
    if (copiedTimer !== null) clearTimeout(copiedTimer);
    copiedTimer = setTimeout(() => {
      copiedTimer = null;
      copiedTurn.value = null;
    }, 1400);
  }).catch(() => {/* ignore */});
}

function copyUserMessage(turn: ChatTurn): void {
  const snapshot = turnSnapshot(turn);
  const copy = snapshot === undefined ? null : copyComposerSnapshot(snapshot);
  const text = copy?.plain ?? userTurnDisplayText(turn);
  if (!text.trim()) return;
  void copyTextWithFlavor(
    copy?.plain ?? stripAttachmentLinks(text),
    copy?.flavor ?? buildMessageCopyFlavor(text, turn.inlineAttachments),
  ).then((ok) => {
    if (!ok) return;
    copiedTurn.value = turn.id;
    if (copiedTimer !== null) clearTimeout(copiedTimer);
    copiedTimer = setTimeout(() => {
      copiedTimer = null;
      copiedTurn.value = null;
    }, 1400);
  }).catch(() => {/* ignore */});
}

const USER_TEXT_CLAMP_LINES = 6;

const clampableUserTurns = reactive(new Set<string>());
const expandedUserTurns = reactive(new Set<string>());

const userTextEls = new Map<string, HTMLElement>();
const userTextTurnIds = new WeakMap<HTMLElement, string>();
const pinScroll = inject(PinScrollKey, () => {});

const userTextObserver = new ResizeObserver((entries) => {
  for (const entry of entries) {
    const el = entry.target as HTMLElement;
    const turnId = userTextTurnIds.get(el);
    if (turnId !== undefined) measureUserText(turnId, el);
  }
});
onUnmounted(() => userTextObserver.disconnect());

function measureUserText(turnId: string, el: HTMLElement): void {
  const lineHeight = parseFloat(getComputedStyle(el).lineHeight);
  if (!Number.isFinite(lineHeight) || lineHeight <= 0) return;
  const text = el.textContent ?? '';
  const trailingBlanks = text.match(/\n+$/)?.[0].length ?? 0;
  const contentHeight = el.scrollHeight - Math.max(0, trailingBlanks - 1) * lineHeight;
  if (contentHeight > lineHeight * USER_TEXT_CLAMP_LINES + 1) {
    clampableUserTurns.add(turnId);
  } else {
    clampableUserTurns.delete(turnId);
  }
}

function registerUserTextEl(turnId: string, el: unknown): void {
  if (!(el instanceof HTMLElement)) {
    const previous = userTextEls.get(turnId);
    if (previous) userTextObserver.unobserve(previous);
    userTextEls.delete(turnId);
    return;
  }
  if (userTextEls.get(turnId) === el) return;
  const prev = userTextEls.get(turnId);
  if (prev !== undefined) userTextObserver.unobserve(prev);
  userTextEls.set(turnId, el);
  userTextTurnIds.set(el, turnId);
  userTextObserver.observe(el);
  measureUserText(turnId, el);
}

function queueClampId(item: QueuedPromptView): string {
  return `queue:${item.id}`;
}

watch(
  () => props.turns,
  () => {
    const ids = new Set(props.turns.map((t) => t.id));
    for (const [id, el] of userTextEls) {
      if (ids.has(id)) continue;
      userTextObserver.unobserve(el);
      userTextEls.delete(id);
    }
    for (const id of clampableUserTurns) if (!ids.has(id)) clampableUserTurns.delete(id);
    for (const id of expandedUserTurns) if (!ids.has(id)) expandedUserTurns.delete(id);
  },
);

function userTextContent(turn: ChatTurn): string | null {
  const snapshot = turnSnapshot(turn);
  if (snapshot !== undefined) return docToText(composerSnapshotDocument(snapshot)) || null;
  if (turn.skillActivation) {
    const act = turn.skillActivation;
    if (skillActivationHasPill(act)) {
      return (
        skillActivationEditText(act, {
          revivePill: true,
          defaultPath: defaultSkillPath(act.name),
        }) ??
        act.args ??
        null
      );
    }
    const pill = serializeMention({ kind: 'skill', name: act.name, path: act.path ?? '' });
    return act.args ? `${pill} ${act.args}` : pill;
  }
  if (turn.skillActivations && turn.skillActivations.length > 0) {
    const text = skillActivationsEditText(turn.skillActivations, turn.text, {
      revivePill: true,
      defaultPath: defaultSkillPath,
    }) ?? turn.text;
    return skillActivationsBubbleText(turn.skillActivations, text) || null;
  }
  if (turn.pluginCommand) return turn.pluginCommand.args || null;
  return turn.text || null;
}
function isCommandArgs(turn: ChatTurn): boolean {
  return turn.pluginCommand !== undefined;
}

function isUserTextClamped(turnId: string): boolean {
  return clampableUserTurns.has(turnId) && !expandedUserTurns.has(turnId);
}

function toggleUserText(turnId: string, event: MouseEvent): void {
  const collapsing = expandedUserTurns.has(turnId);
  if (collapsing && event.currentTarget instanceof HTMLElement) {
    pinScroll(event.currentTarget);
  }
  if (collapsing) expandedUserTurns.delete(turnId);
  else expandedUserTurns.add(turnId);
}

type MediaTurnAttachment = TurnAttachment & { kind: 'image' | 'video' };

function isMediaAttachment(att: TurnAttachment): att is MediaTurnAttachment {
  return att.kind === 'image' || att.kind === 'video';
}

function mediaAttachments(turn: ChatTurn): MediaTurnAttachment[] {
  return ordinaryMedia(turn.attachments ?? [], turnSnapshot(turn));
}

function fileAttachments(turn: ChatTurn): TurnAttachment[] {
  const atts = turn.attachments ?? [];
  const snapshot = turnSnapshot(turn);
  return (snapshot === undefined ? stripInlineAttachments(turn.text, atts) : stripSnapshotAttachments(snapshot, atts))
    .filter((att) => !isMediaAttachment(att));
}

const mediaLightbox = ref<ToolMedia | null>(null);
const mediaLightboxImg = ref<HTMLImageElement | null>(null);
const mediaLightboxIndex = ref<number | undefined>(undefined);

const railImageAttachments = computed(() =>
  [
    props.turns.flatMap((turn) => mediaAttachments(turn).map((attachment) => ({ attachment, sourceId: turn.id }))),
    props.queued.flatMap((item) =>
      queueMediaAttachments(item).map((attachment) => ({ attachment, sourceId: queueClampId(item) })),
    ),
  ]
    .flat()
    .filter(({ attachment }) => attachment.kind === 'image'),
);

const railImages = computed<ToolMedia[]>(() => railImageAttachments.value.map(({ attachment }) => railMedia(attachment)));

function railImageIndex(attachment: TurnAttachment, sourceId: string): number | undefined {
  const list = railImageAttachments.value;
  const byRef = list.findIndex((entry) => entry.attachment === attachment);
  if (byRef !== -1) return byRef;
  const matches = list
    .map((entry, index) => ({ entry, index }))
    .filter(
      ({ entry }) =>
        entry.sourceId === sourceId &&
        entry.attachment.fileId === attachment.fileId &&
        entry.attachment.url === attachment.url &&
        entry.attachment.name === attachment.name &&
        entry.attachment.size === attachment.size,
    );
  if (matches.length === 0) return undefined;
  const byOrdinal = matches.find(
    ({ entry }) =>
      attachment.mediaOrdinal !== undefined && entry.attachment.mediaOrdinal === attachment.mediaOrdinal,
  );
  return (byOrdinal ?? matches[0]!).index;
}

function railMedia(attachment: TurnAttachment): ToolMedia {
  return turnAttachmentToMedia(attachment as TurnAttachment & { kind: 'image' | 'video' });
}

function openRailMedia(attachment: TurnAttachment, img: HTMLImageElement | null, sourceId = ''): void {
  if (attachment.kind !== 'image' && attachment.kind !== 'video') return;
  mediaLightboxIndex.value = railImageIndex(attachment, sourceId);
  mediaLightbox.value = railMedia(attachment);
  mediaLightboxImg.value = img;
}

function isStreamingRenderBlock(turn: ChatTurn, block: { sourceIndex: number }): boolean {
  return block.sourceIndex === streamingTailIndex(turn);
}

function isStreamingActivityRun(turn: ChatTurn, block: { items: { sourceIndex: number }[] }): boolean {
  const last = block.items.at(-1);
  return last !== undefined && last.sourceIndex === streamingTailIndex(turn);
}

function isLiveActivityRun(turn: ChatTurn, block: { items: { sourceIndex: number }[] }): boolean {
  const last = block.items.at(-1);
  return last !== undefined && last.sourceIndex === activityRunTailIndex(turn);
}

function activityRunTailIndex(turn: ChatTurn): number | null {
  return getActivityRunTailIndex(turn, streamingTurnId.value, props.approvals, props.questions);
}

function turnParked(turn: ChatTurn): boolean {
  return turnInteractionParked(turn, streamingTurnId.value, props.approvals, props.questions);
}

const EMPTY_FOLD: AssistantFold = { folded: [], visible: [] };
function assistantFold(turn: ChatTurn): AssistantFold {
  if (turn.role !== 'assistant') return EMPTY_FOLD;
  return splitAssistantFold(turn, { notifyUserEnabled: notifyUserEnabled.value });
}

function assistantVisibleBlocks(turn: ChatTurn): AssistantRenderBlock[] {
  const fold = assistantFold(turn);
  const blocks = props.inspector || !turnFolding.value ? flattenAssistantFold(fold) : fold.visible;
  return blocks.filter((block) => block.kind !== 'text' || block.text);
}

function estimateTurnHeight(turn: ChatTurn): number {
  if (turn.role === 'user') {
    const attachments = (turn.attachments?.length ?? 0) + (turn.inlineAttachments?.length ?? 0);
    return estimateUserTurnHeight(userTextContent(turn), attachments, expandedUserTurns.has(turn.id), USER_TEXT_CLAMP_LINES);
  }
  if (turn.role !== 'assistant') return 60;
  const fold = assistantFold(turn);
  const folded = !props.inspector && turnFolding.value && fold.folded.length > 0 && turn.id !== streamingTurnId.value;
  const visible = folded ? fold.visible : flattenAssistantFold(fold);
  let height = 30 + (folded ? 28 : 0);
  for (const block of visible) {
    if (block.kind === 'text' && block.text) height += Math.max(24, Math.ceil(block.text.length / 50) * 24);
    else if (block.kind === 'activity-run') height += (props.inspector || !activityRunFolding.value ? block.items.length : 1) * 28;
    else if (block.kind === 'thinking' || block.kind === 'tool' || block.kind === 'notification' || block.kind === 'context') height += 28;
  }
  return height;
}

function streamingTailIndex(turn: ChatTurn): number | null {
  return getStreamingTailIndex(turn, streamingTurnId.value, props.approvals, props.questions);
}

</script>

<template>
  <div class="chat" :class="{ 'chat-unwindowed': !windowHistory, workbench }" data-testid="chat" :data-first-kind="turns[0]?.role" ref="chatRootRef" tabindex="-1" @mouseup="onChatMouseup" @keyup="onChatKeyup" @pointerdown="onChatPointerdown" @contextmenu="onChatContextMenu">
    <BrowserReferenceDetails :state="browserDetails.state.value" @resolve="browserDetails.finish" />
    <div v-if="sessionLoadingVisible" :ref="transcriptAux('loading')" class="chat-loading">
      <Spinner size="sm" />
      <span class="chat-loading-text">{{ t('conversation.loading') }}</span>
    </div>
    <SessionContextPrelude v-if="!sessionLoading && turns.length === 0 && contextPrelude" :snapshot="contextPrelude" />
    <div v-if="!sessionLoading && turns.length === 0 && (!approvals || approvals.length === 0)" class="chat-empty" />

    <div
      v-if="hasMoreMessages || loadingMore"
      ref="topSentinelRef"
      class="top-sentinel"
      :class="{ 'top-sentinel-loading': loadingMore }"
    >
      <Button
        v-if="!loadingMore"
        class="top-sentinel-btn"
        variant="secondary"
        size="xs"
        @click="emit('loadOlderMessages', { manual: true })"
      >
        {{ t('conversation.loadOlder') }}
      </Button>
      <span v-else class="top-sentinel-text">
        <Spinner size="sm" />
        {{ t('conversation.loadingOlder') }}
      </span>
    </div>

    <component :is="historyList.is" ref="historyRef" :key="historyList.key" v-bind="historyList.props">
      <template #default="{ item: turn, index: ti }: { item: ChatTurn; index: number }">
      <LiveCompactionRow
        v-if="showLiveCompaction && ti === liveCompactionBeforeIndex && liveCompactionBeforeIndex < turns.length"
        :ref="transcriptAux('compaction')"
        class="compact-divider--before-steer"
        :compacting="isCompacting"
        :instruction="pendingCompaction?.instruction"
        :started-at="compaction?.startedAt"
        @cancel="void client.cancelScheduledCompaction()"
      />
      <div class="chat-row" :data-row-kind="turn.role" :data-row-key="windowHistory ? undefined : turn.id">
      <SessionContextPrelude v-if="ti === 0 && !hasMoreMessages && contextPrelude" :snapshot="contextPrelude" />
      <div v-if="turn.contextBefore?.length" class="context-cues context-cues--before">
        <ContextCueRow v-for="cue in turn.contextBefore" :key="cue.id" :cue="cue" />
      </div>
      <template v-if="turn.role === 'user'">
        <div class="u-turn">
          <div class="u-bub turn-anchor" :class="{ undoing: undoingTurnId === turn.id }" :data-turn-id="turn.id">
            <MediaRail
              v-if="mediaAttachments(turn).length > 0"
              class="u-media-rail"
              :attachments="mediaAttachments(turn)"
              :label="t('composer.mediaAttachments')"
              @activate="(att, img) => openRailMedia(att, img, turn.id)"
            />
            <div v-if="fileAttachments(turn).length > 0" class="u-atts">
              <template v-for="(att, ai) in fileAttachments(turn)" :key="ai">
                <button
                  v-if="att.url !== ''"
                  type="button"
                  class="attachment-pill attachment-file"
                  :data-attachment-id="att.fileId ?? att.name ?? ''"
                  data-attachment-kind="file"
                  :data-attachment-name="att.name ?? ''"
                  :data-attachment-url="att.url"
                  :data-attachment-file-id="att.fileId"
                  :data-attachment-media-type="att.mediaType"
                  :data-attachment-size="att.size"
                  :aria-label="att.name"
                ><span class="attachment-pill-icon" aria-hidden="true" v-html="attachmentIconSvg()" /><span class="attachment-pill-name">{{ truncateMentionName(att.name ?? '') }}</span></button>
                <span
                  v-else
                  class="attachment-pill attachment-file"
                  :data-attachment-id="att.fileId ?? att.name ?? ''"
                  data-attachment-kind="file"
                  :data-attachment-name="att.name ?? ''"
                  :data-attachment-file-id="att.fileId"
                  :data-attachment-media-type="att.mediaType"
                  :data-attachment-size="att.size"
                  :aria-label="att.name"
                ><span class="attachment-pill-icon" aria-hidden="true" v-html="attachmentIconSvg()" /><span class="attachment-pill-name">{{ truncateMentionName(att.name ?? '') }}</span></span>
              </template>
            </div>
            <!-- Plugin command card (replaces expanded body) -->
            <div v-if="turn.pluginCommand" class="skill-act">
              <div class="skill-act-head">
                <span class="skill-act-arrow">▶</span>
                <span>/{{ turn.pluginCommand.pluginId }}:{{ turn.pluginCommand.commandName }}</span>
              </div>
            </div>
            <!-- User text verbatim (pre-wrap), never Markdown; a skill
                 activation's args ARE the original text (the pill's link form
                 revives in place), a plugin command's args follow its card;
                 skipped when empty AND attachment-less — an inline-attachment
                 turn still mounts the block so its pills render. Overlong
                 content clamps with a fade + toggle. -->
                <div
                  v-if="userTextContent(turn) !== null || (turn.inlineAttachments?.length ?? 0) > 0"
                  class="u-text-wrap"
                  :class="{
                    'is-clamped': isUserTextClamped(turn.id),
                    'u-text-wrap-args': isCommandArgs(turn),
                  }"
                >
                  <div
                    :class="isCommandArgs(turn) ? 'skill-act-args' : 'u-text'"
                    :ref="(el) => registerUserTextEl(turn.id, el)"
                  >
                    <ComposerText
                      :text="userTextContent(turn) ?? ''"
                      :snapshot="turnSnapshot(turn)"
                      :open-file="panelApi?.openFile"
                      :attachments="editRefillAttachments(turn)"
                      :media-labels="mediaLabels"
                      :pasted-text-meta="pastedTextMeta"
                      :open-browser-reference="
                        (id, anchor) => openTurnBrowserReference(turn, id, anchor)
                      "
                    />
                  </div>
                  <button
                    v-if="clampableUserTurns.has(turn.id)"
                    type="button"
                    class="u-text-toggle"
                    :aria-expanded="!isUserTextClamped(turn.id)"
                    @click="toggleUserText(turn.id, $event)"
                  >
                    <span>{{
                      isUserTextClamped(turn.id)
                        ? t('conversation.userMessage.expand')
                        : t('conversation.userMessage.collapse')
                    }}</span>
                    <Icon
                      class="u-text-toggle-car"
                      name="chevron-down"
                      size="sm"
                      aria-hidden="true"
                    />
                  </button>
                </div>
              </div>
              <div
                v-if="turn.createdAt || canEditTurn(turn) || steerReceiptPhase(turn)"
                class="u-meta"
              >
                <Tooltip v-if="steerReceiptPhase(turn)" :text="steerReceiptTooltip(turn)">
                  <span
                    class="u-steer-receipt"
                    :class="`is-${steerReceiptPhase(turn)}`"
                    role="status"
                    tabindex="0"
                  >
                    <span>{{ steerReceiptText(turn) }}</span>
                  </span>
                </Tooltip>
                <Tooltip :text="t('filePreview.copy')">
                  <IconButton
                    v-if="canCopyUserTurn(turn)"
                    class="u-copy"
                    size="xs"
                    :label="t('filePreview.copy')"
                    @click.stop="copyUserMessage(turn)"
                  >
                    <Icon v-if="copiedTurn !== turn.id" name="copy" size="sm" />
                    <Icon v-else name="check" size="sm" />
                  </IconButton>
                </Tooltip>
                <div
                  v-if="canEditTurn(turn)"
                  class="u-edit-wrap"
                  :class="{ undoing: undoingTurnId === turn.id }"
                >
                  <Tooltip :text="t('conversation.undoTooltip')">
                    <IconButton
                      class="u-edit"
                      size="xs"
                      :label="t('conversation.undoTooltip')"
                      @click="onUndo(turn)"
                    >
                      <Icon name="undo" size="sm" />
                    </IconButton>
                  </Tooltip>
                </div>
                <MessageTime v-if="turn.createdAt" :time="turn.createdAt" />
              </div>
              <CreateProgressBlock
                v-if="worktree && turn.id === worktreeAnchorTurnId"
                :worktree="worktree"
                :session-id="sessionId"
              />
            </div>
          </template>

      <!-- Compaction divider — prior turns stay untouched; summary opens in
           the right-side panel on click. The entry needs the provider's
           compaction lookup: where the API is blanked (an embedded subagent
           transcript, whose turns the root lookup cannot resolve) the label
           stays a plain inert divider. -->
          <div
            v-else-if="turn.role === 'compaction' && turn.compaction?.error"
            class="compact-divider compact-divider--failed turn-anchor"
            :data-turn-id="turn.id"
            role="separator"
          >
            <span class="cd-card cd-failed" :title="compactionFailureDetail(turn)">
              <span class="cd-chip" aria-hidden="true">
                <Icon name="collapse" size="sm" />
              </span>
              <span class="cd-title">{{ compactionFailedTitle(turn) }}</span>
              <span class="cd-reason">{{
                formatProviderErrorMessage(turn.compaction.error.message)
              }}</span>
            </span>
          </div>
          <div
            v-else-if="turn.role === 'compaction'"
            class="compact-divider compact-divider--compacted turn-anchor"
            :class="{ 'compact-divider-windowed': windowHistory }"
            :data-turn-id="turn.id"
            role="separator"
          >
            <component
              :is="canOpenCompactionSummary(turn) ? 'button' : 'span'"
              v-bind="
                canOpenCompactionSummary(turn)
                  ? { type: 'button', 'aria-expanded': isCompactionSummaryOpen(turn) }
                  : {}
              "
              class="cd-card"
              :class="{
                'cd-btn': canOpenCompactionSummary(turn),
                'cd-open': isCompactionSummaryOpen(turn),
              }"
              @click="
                canOpenCompactionSummary(turn)
                  ? panelApi?.openCompaction?.({ turnId: turn.id })
                  : undefined
              "
            >
              <span class="cd-chip" aria-hidden="true">
                <Icon name="collapse" size="sm" />
              </span>
              <span class="cd-body">
                <span class="cd-title">{{ compactionBaseLabel(turn) }}</span>
                <span
                  v-if="compactionTokenDelta(turn) || compactionSavedLabel(turn)"
                  class="cd-metrics"
                >
                  <span v-if="compactionTokenDelta(turn)" class="cd-tokens">{{
                    compactionTokenDelta(turn)
                  }}</span>
                  <span v-if="compactionSavedLabel(turn)" class="cd-saved">{{
                    compactionSavedLabel(turn)
                  }}</span>
                </span>
              </span>
              <span v-if="canOpenCompactionSummary(turn)" class="cd-chevron" aria-hidden="true">
                <Icon name="chevron-right" size="sm" />
              </span>
            </component>
          </div>

      <!-- Cron notice — a turn triggered by a scheduled reminder, rendered as
           a lightweight in-transcript notice rather than a user bubble. -->
      <CronNotice v-else-if="turn.role === 'cron'" :text="turn.text" :cron="turn.cron" :turn-id="turn.id" :created-at="turn.createdAt" />

      <GoalNotice v-else-if="turn.role === 'goal'" :text="turn.text" :turn-id="turn.id" :created-at="turn.createdAt" />

      <!-- Assistant turn → left-aligned with a byline. Everything before
           the final text block folds into a TurnFold row once the turn
           settles; the final text (and any trailing blocks) stays visible. -->
      <div v-else class="a-msg turn-anchor" :data-turn-id="turn.id">
        <!-- 基准 .byline（workbench.html:14）：助手署名行 = 29px 标记 + 16px 名称。
             页脚 meta 保留时间与操作；回合折叠由下方 TurnFold 承担，不新增重复开关。 -->
        <div v-if="!inspector && !compactReplies" class="byline">
          <slot name="assistant-mark"><Icon class="byline-mark" name="kimi" size="lg" aria-hidden="true" /></slot>
          <strong class="byline-name">Kimi Code</strong>
        </div>
        <TurnFold
          v-if="!inspector && turnFolding && assistantFold(turn).folded.length > 0"
          data-block-key="fold"
          :items="assistantFold(turn).folded"
          mobile
          :streaming-tail-index="streamingTailIndex(turn)"
          :activity-run-tail-index="activityRunTailIndex(turn)"
          :live="turn.id === streamingTurnId"
          :parked="turnParked(turn)"
          :seed-ms="turnActivitySeedMs(turnBlocks(turn))"
          :created-ms="isoMs(turn.createdAt)"
          :ended-ms="isoMs(turn.endedAt)"
          :duration-ms="turn.durationMs"
          :resolve-file-path="turnFilePathResolver(turn)"
          :resolve-image="turnImageResolver(turn)"
          @open-media="onOpenMedia"
          @detach="onDetach"
        />
        <BlockList :items="assistantVisibleBlocks(turn)" :item-key="renderBlockKey" :enabled="windowHistory" scope="visible-blocks"><template #default="{ item: blk, index: bi }">
          <ThinkingBlock v-if="blk.kind === 'thinking'" :data-block-key="renderBlockKey(blk, bi)" :text="blk.thinking" mobile :streaming="isStreamingRenderBlock(turn, blk)" :started-at="blk.startedAt" :duration-ms="blk.durationMs" :instant-reveal="inspector" />
          <div v-else-if="blk.kind === 'text' && blk.text" class="msg" :data-block-key="renderBlockKey(blk, bi)">
            <Markdown
              :text="blk.text"
              :workbench="workbench"
              :streaming="isStreamingRenderBlock(turn, blk)"
              :state-key="renderBlockKey(blk, bi)"
              :open-file="panelApi?.openFile"
              :resolve-file-path="turnFilePathResolver(turn)"
              :resolve-image="turnImageResolver(turn)"
            />
          </div>
          <ActivityRun
            v-else-if="blk.kind === 'activity-run'"
            :data-block-key="renderBlockKey(blk, bi)"
            :items="blk.items"
            mobile
            :live="isLiveActivityRun(turn, blk)"
            :streaming="isStreamingActivityRun(turn, blk)"
            :force-open="inspector"
            :resolve-file-path="turnFilePathResolver(turn)"
            :resolve-image="turnImageResolver(turn)"
            @open-media="onOpenMedia"
            @detach="onDetach"
          />
          <template v-else-if="blk.kind === 'tool'">
            <ToolCall :data-block-key="renderBlockKey(blk, bi)" :tool="blk.tool" mobile :resolve-file-path="turnFilePathResolver(turn)" :resolve-image="turnImageResolver(turn)" @open-media="onOpenMedia" @detach="onDetach" />
            <ContextCueRow v-if="showDebugContext && blk.tool.note" :cue="toolNoteCue(blk.tool)!" />
          </template>
          <NotificationCard v-else-if="blk.kind === 'notification'" :data-block-key="renderBlockKey(blk, bi)" :items="blk.items" />
          <ContextCueRow v-else-if="blk.kind === 'context'" :data-block-key="renderBlockKey(blk, bi)" :cue="blk.cue" />
          <template v-if="debugModeEnabled && (blk.kind === 'thinking' || blk.kind === 'text' || blk.kind === 'tool')"><RequestDebugRow v-for="(debug, di) in blk.debug ?? []" :key="di" :debug="debug" /></template>
        </template></BlockList>
        <BrowserSources
          v-if="!inspector && turn.id !== streamingTurnId && isAssistantRunEnd(ti) && turn.daemonTurnContinuation !== 'turn'"
          :turns="stableAssistantRun(ti)"
        />
        <!-- Per-turn file-change summary — suppressed in inspector mode: the
             sub-agent detail view stays a pure trajectory, no diff card. -->
            <TurnFilesSummary
              v-if="!inspector && turnFileChangesById.get(turn.id)"
              data-block-key="files"
              :changes="turnFileChangesById.get(turn.id)!.changes"
              :turn-id="turn.id"
              :daemon-turn-id="turnFileChangesById.get(turn.id)!.daemonTurnId"
              :expected="turnFileChangesById.get(turn.id)!.expected"
              :session-id="turn.sessionId"
              :cwd="props.cwd"
              :interactive="turnFilesInteractive"
            />
            <div
              v-if="
                !inspector &&
                turn.id !== streamingTurnId &&
                isAssistantRunEnd(ti) &&
                turn.daemonTurnContinuation !== 'turn' &&
                (props.turns[ti + 1]?.steered !== true || forkEntryAvailable(turn)) &&
                (assistantRunHasOutput(ti) || forkEntryAvailable(turn)) &&
                (assistantRunFinalText(ti).trim().length > 0 ||
                  turnTimeLabel(turn) ||
                  forkEntryAvailable(turn))
              "
              class="a-msg-ft"
              data-block-key="footer"
            >
              <div class="a-msg-meta">
                <template v-if="assistantRunFinalText(ti).trim().length > 0">
                  <button
                    v-if="selectionActionsOn && !readOnly && panelApi?.openSideChatPeek"
                    type="button"
                    class="a-cpbtn a-ask"
                    :aria-label="t('selection.askSelection')"
                    @mousedown.prevent.stop
                    @click="askAboutSelection"
                  >
                    <Icon name="message" size="sm" />
                    {{ t('selection.askSelection') }}
                  </button>
                  <Tooltip :text="t('filePreview.copy')">
                    <button
                      type="button"
                      class="a-cpbtn"
                      :aria-label="t('filePreview.copy')"
                      @click="copyAssistantRun(ti)"
                    >
                      <Icon v-if="copiedTurn !== turn.id" name="copy" size="sm" />
                      <Icon v-else name="check" size="sm" />
                      <span v-if="selectionActionsOn && panelApi?.openSideChatDraft">{{ t('selection.copyReply') }}</span>
                    </button>
                  </Tooltip>
                </template>
                <Tooltip v-if="forkEntryAvailable(turn)" :text="t('conversation.forkFromHere')">
                  <button
                    class="a-cpbtn"
                    :aria-label="t('conversation.forkFromHere')"
                    :disabled="forkPending"
                    @click="forkAssistantRun(turn)"
                  >
                    <Icon name="git-fork" size="sm" />
                  </button>
                </Tooltip>
                <div v-if="$slots['assistant-reply-actions']" class="a-reply-actions">
                  <slot name="assistant-reply-actions" :turn="assistantRunFinalTurn(ti)" />
                </div>
                <span v-if="turnTimeLabel(turn)" class="a-time">{{ turnTimeLabel(turn) }}</span>
                <slot
                  v-if="$slots['assistant-reply-status']"
                  name="assistant-reply-status"
                  :turn="assistantRunFinalTurn(ti)"
                />
              </div>
              <Transition name="sr-fade">
                <SessionRatingRow
                  v-if="ratingView && turn.id === ratingTurnId"
                  :key="ratingView.appearanceId"
                  :view="ratingView"
                  @shown="ratingShown"
                  @select="selectRating"
                  @undo="undoRating"
                />
              </Transition>
            </div>
          </div>

          <!-- Manually stopped latest turn (Esc) — from the session's lastTurnReason. -->
          <div
            v-if="turn.role === 'assistant' && turn.id === interruptedTurnId"
            class="compact-divider compact-divider-interrupted"
            role="separator"
          >
            <span class="cd-line" aria-hidden="true" />
            <span class="cd-label" role="status">{{ t('conversation.turnInterrupted') }}</span>
            <span class="cd-line" aria-hidden="true" />
          </div>
          <div v-if="turn.contextAfter?.length" class="context-cues context-cues--after">
            <ContextCueRow v-for="cue in turn.contextAfter" :key="cue.id" :cue="cue" />
          </div>
        </div>
      </template>
    </component>

    <!-- Model-request failure (e.g. provider 429 after retry exhaustion): the
         turn died and nothing resumes it on its own — a persistent card, since
         the transient error toast alone leaves a silently dead session. -->
    <TurnFailedCard
      v-if="turnFailed"
      :ref="transcriptAux('failed')"
      :error="turnError ?? null"
      :read-only="readOnly"
      @resume="emit('resumeTurn')"
    />

    <Transition name="sr-fade">
      <div v-if="ratingStandalone && ratingView" :ref="transcriptAux('rating')" class="sr-tailrow">
        <SessionRatingRow
          :key="ratingView.appearanceId"
          :view="ratingView"
          standalone
          @shown="ratingShown"
          @select="selectRating"
          @undo="undoRating"
        />
      </div>
    </Transition>

    <!-- Pending approvals are rendered in the bottom dock (ConversationPane),
         alongside questions, so both blocking prompts share one position. -->

    <div
      v-if="showMascot"
      :ref="transcriptAux('working')"
      class="sending-placeholder"
      :class="{ 'sending-placeholder--retry': showWorking && isRetrying }"
    >
      <Tooltip :text="retryTooltip" :max-lines="8">
        <WorkingIndicator
          :label="showWorking ? workingLabel : ''"
          :label-detail="showWorking ? workingLabelDetail : null"
          :idle="!showWorking"
        >
          <span v-if="showWorking && isRetrying" class="sending-retry-reason">{{ retryReason }}</span>
        </WorkingIndicator>
      </Tooltip>
    </div>

    <LiveCompactionRow
      v-if="showLiveCompaction && liveCompactionBeforeIndex === turns.length"
      :ref="transcriptAux('compaction')"
      :compacting="isCompacting"
      :instruction="pendingCompaction?.instruction"
      :started-at="compaction?.startedAt"
      @cancel="void client.cancelScheduledCompaction()"
    />

    <Teleport v-if="queueHost && queued.length" :to="queueHost">
      <section class="q-stack" :aria-label="t('composer.queueLabel')">
        <button type="button" class="q-head" :aria-expanded="!queueCollapsed" @click="queueCollapsed = !queueCollapsed">
          <Icon name="mail" size="sm" />
          <span>{{ t('composer.queuePending', { n: queued.length }) }}</span>
          <Icon :name="queueCollapsed ? 'chevron-down' : 'chevron-up'" size="sm" />
        </button>
        <div v-show="!queueCollapsed" class="q-list" :aria-busy="queueBusy">
          <div
            v-for="(item, qi) in queued"
            :key="item.id"
            class="q-turn"
            :class="{
              'q-dragging': dragFrom?.id === item.id,
              'drop-before': dragOver?.id === item.id && !dragOver.after,
              'drop-after': dragOver?.id === item.id && dragOver.after,
            }"
            @dragover="onQueueDragOver(item, $event)"
            @drop="onQueueDrop(item, $event)"
          >
            <button
              type="button" class="q-grip" :title="t('composer.queueDragTitle')"
              :aria-label="t('composer.queueDragTitle')" aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown"
              :disabled="queueDisabled(item) || queued.length < 2"
              :draggable="!queueDisabled(item) && queued.length > 1"
              @dragstart="onQueueDragStart(item, $event)" @dragend="onQueueDragEnd"
              @keydown.alt.up.stop.prevent="moveByKey(item, -1, $event)"
              @keydown.alt.down.stop.prevent="moveByKey(item, 1, $event)"
            >
              <Icon name="grip" size="sm" />
            </button>
            <MediaRail
              v-if="queueMediaAttachments(item).length" class="q-media-rail"
              :attachments="queueMediaAttachments(item)" :label="t('composer.mediaAttachments')"
              @activate="(att, img) => openRailMedia(att, img, queueClampId(item))"
            />
            <button
              type="button" class="q-body" :disabled="queueDisabled(item)"
              :title="item.editText ?? item.text" @click="onQueueBodyTap(item)"
            >
              <ComposerText v-if="item.text" :text="item.text" :snapshot="queueSnapshot(item)"
                :interactive="false" :attachments="item.attachments" :media-labels="mediaLabels"
                :pasted-text-meta="pastedTextMeta" />
              <span v-else>{{ t('composer.queuedAttachments', { n: item.attachmentCount }) }}</span>
              <span v-for="(att, ai) in queueFileAttachments(item)" :key="ai" class="q-file">
                <Icon name="file" size="sm" />{{ att.name ?? att.fileId }}
              </span>
            </button>
            <button
              type="button" class="q-move"
              :disabled="queueDisabled(item) || queueNeighbor(item, -1) === undefined"
              :title="t('composer.queueMoveUp')" :aria-label="t('composer.queueMoveUp')"
              @click="moveByOffset(item, -1)"
            >
              <Icon name="chevron-up" size="sm" />
            </button>
            <button
              type="button" class="q-move"
              :disabled="queueDisabled(item) || queueNeighbor(item, 1) === undefined"
              :title="t('composer.queueMoveDown')" :aria-label="t('composer.queueMoveDown')"
              @click="moveByOffset(item, 1)"
            >
              <Icon name="chevron-down" size="sm" />
            </button>
            <span v-if="item.source === 'sending'" class="q-sending" role="status">
              <Spinner size="sm" />{{ t('composer.starting') }}
            </span>
            <template v-else>
              <button v-if="item.kind !== 'compact' && !worktreeHoldsPrompts" type="button" class="q-send"
                :disabled="queueBusy" :title="qi === 0 ? queueSteerLabel : t('composer.queueSteerMobile')"
                :aria-label="t('composer.queueInsert')" @click="emit('queueAction', item.id, 'insert')">
                <Icon name="arrow-up-right" size="sm" /><span>{{ t('composer.queueInsert') }}</span>
              </button>
              <button type="button" class="q-edit" :disabled="queueBusy" :title="t('composer.editQueued')"
                :aria-label="t('composer.queueEdit')" @click="emit('queueAction', item.id, 'edit')">
                <Icon name="pencil" size="sm" /><span>{{ t('composer.queueEdit') }}</span>
              </button>
              <button type="button" class="q-rm" :disabled="queueBusy" :title="t('composer.queueWithdraw')"
                :aria-label="t('composer.queueWithdraw')" @click="emit('queueAction', item.id, 'remove')">
                <Icon name="close" size="sm" />
              </button>
            </template>
          </div>
        </div>
      </section>
    </Teleport>
  </div>

  <!-- Floating preview for user-bubble media thumbnails (image/video). -->
  <MediaLightbox
    v-if="mediaLightbox"
    :media="mediaLightbox"
    :origin-img="mediaLightboxImg"
    :images="railImages"
    :index="mediaLightboxIndex"
    @close="
      mediaLightbox = null;
      mediaLightboxImg = null;
      mediaLightboxIndex = undefined;
    "
  />

  <!-- Selection quote bubble (划词) — teleports to body, anchored to the
       selection inside an assistant message. Disabled in transcript-only
       embeds (side chat, agent detail) and by the release gate
       (SELECTION_QUOTE_ENABLED). -->
  <SelectionActionBubble
    v-if="selectionActionsOn"
    :visible="selectionBubble !== null"
    :x="selectionBubble?.x ?? 0"
    :y="selectionBubble?.y ?? 0"
    :bottom="selectionBubble?.bottom ?? 0"
    :px="selectionBubble?.px"
    :py="selectionBubble?.py"
    :quote="selectionBubble?.quote ?? ''"
    :ask-selection="!readOnly && panelApi?.openSideChatPeek ? askFromBubble : undefined"
    :ask-side-chat="!readOnly && panelApi?.openSideChatDraft ? askSideChat : undefined"
    :focus-on-open="selectionKeyboard"
    :focus-return-el="chatRootRef"
    :boundary-el="chatRootRef"
    :keep-on-context-click="selectionContextMenu !== undefined"
    @action="onSelectionAction"
    @close="onSelectionBubbleClose"
  />
  <TableSelectionContextMenu ref="tableSelectionMenuRef" :allow-quote="selectionActionsOn" @quote="onTableSelectionQuote" />
</template>

<style scoped>
.chat-empty {
  flex: 1;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 10px;
  padding: 24px 16px;
  color: var(--color-text-quaternary);
  text-align: center;
}
.chat-empty-text { font-size: var(--text-sm); }

.chat-loading {
  flex: 1;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  padding: 24px 16px;
  color: var(--color-text-faint);
}
.chat-loading-text { font-size: var(--text-sm); }

.chat {
  text-autospace: normal;
  --markdown-image-max-height: 22.5rem;
  --chat-turn-gap: 16px;
  /* 基准 .question margin-bottom 26px（workbench.html:14）。 */
  --chat-question-gap: 26px;
  --chat-assistant-gap: 10px;
  --chat-block-gap: 10px;
  --chat-strip-gap: 12px;
  --chat-group-gap: 6px;
  --chat-strip-tight: 4px;
  display: flex;
  flex-direction: column;
  gap: 0;
  padding: 16px 14px 20px;
  flex: 1;
  min-height: 0;
  position: relative;
}
.chat :deep(pre),
.chat :deep(code) { text-autospace: no-autospace; }
.chat .chat-empty { align-self: stretch; }

.chat-row {
  width: 100%;
  padding-top: var(--chat-turn-gap);
}
.context-cues {
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.context-cues--before {
  margin-bottom: var(--space-2);
}
.context-cues--after {
  margin-top: var(--space-2);
}
.chat-row[data-row-kind='assistant'] {
  padding-top: var(--chat-assistant-gap);
}
.chat-row[data-row-kind='user'] {
  padding-bottom: var(--chat-question-gap);
}
.chat-row[data-row-kind='user']:has(.u-meta) {
  padding-bottom: 0;
}
.chat > .chat-row:first-child {
  padding-top: 0;
}
.chat[data-first-kind] > :is(.block-list, .transcript-list) {
  margin-top: calc(-1 * var(--chat-turn-gap));
}
.chat[data-first-kind='assistant'] > :is(.block-list, .transcript-list) {
  margin-top: calc(-1 * var(--chat-assistant-gap));
}
.chat > .top-sentinel + :is(.block-list, .transcript-list) {
  margin-top: 0;
}

.chat > .sending-placeholder,
.chat > :deep(.activity-notice) {
  margin-top: var(--chat-turn-gap);
}
.chat > .sending-placeholder:first-child,
.chat > :deep(.activity-notice:first-child) {
  margin-top: 0;
}

.chat-unwindowed .u-turn,
.chat-unwindowed .a-msg > :is(.think, .activity-run),
.chat-unwindowed :deep(.ar-body-inner > *) {
  content-visibility: auto;
  contain-intrinsic-block-size: auto var(--chat-block-placeholder-h);
  overflow-clip-margin: var(--space-2);
}

.u-turn {
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  align-self: flex-start;
  width: 100%;
  /* 基准 .question-wrap（workbench.html:230）：右对齐列 + 4px 间距。 */
  gap: 4px;
}

.u-bub {
  align-self: flex-end;
  /* 基准 .question（workbench.html:14）：86% 上限 / 12px 18px 内边距。 */
  max-width: 86%;
  background: var(--color-user-bubble-bg);
  color: var(--color-text);
  border-radius: var(--r-bubble);
  padding: 12px 18px;
  font-size: var(--content-font-size);
  line-height: var(--leading-normal);
}
.u-meta {
  align-self: flex-end;
  display: flex;
  flex-wrap: wrap;
  justify-content: flex-end;
  align-items: center;
  /* 基准 .msg-actions（workbench.html:227/232）：gap 2px / margin-top 0。 */
  gap: 2px;
  max-width: 86%;
  margin-top: 0;
  user-select: none;
}
.u-steer-receipt {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  color: var(--color-text-muted);
  font-size: var(--text-base);
  line-height: 20px;
  white-space: nowrap;
}
.u-steer-receipt.is-accepted { color: var(--color-accent); }
.u-meta .u-edit {
  min-height: 22px;
  box-sizing: border-box;
}
/* 基准 .msg-actions button（workbench.html:228-229）：22px 迷你按钮 / muted /
   aria-pressed 强调。 */
.u-meta :deep(.ui-icon-button) {
  width: 22px;
  height: 22px;
  color: var(--muted);
}
.u-meta :deep(.ui-icon-button[aria-pressed='true']) {
  color: var(--accent);
  background: var(--highlight);
}
.u-meta :deep(.msg-time) {
  min-height: 20px;
  padding: 0 0 0 3px;
  /* 基准 .msg-time（workbench.html:14）：11px / muted。 */
  color: var(--muted);
  font-size: 11px;
  font-weight: var(--weight-regular);
  line-height: 20px;
  opacity: 1;
}
.u-text {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

.u-text-wrap {
  position: relative;
  display: flex;
  flex-direction: column;
}
.u-text-wrap-args {
  margin-top: var(--space-1);
}
.u-text-wrap.is-clamped::before {
  content: '';
  width: 120px;
  max-width: 100%;
}
.u-text-wrap.is-clamped > .u-text,
.u-text-wrap.is-clamped > .skill-act-args {
  /* 基准 .question.clamp（workbench.html:780）：6 行截断。 */
  max-height: calc(6 * 1lh);
  overflow: hidden;
  mask-image: linear-gradient(to bottom, black calc(100% - 2lh), transparent calc(100% - 0.5lh));
  -webkit-mask-image: linear-gradient(to bottom, black calc(100% - 2lh), transparent calc(100% - 0.5lh));
}
.u-text-toggle {
  margin-top: var(--space-2);
  padding: var(--space-2) var(--space-4);
}
.u-text-wrap.is-clamped .u-text-toggle {
  position: absolute;
  bottom: 0;
  left: 50%;
  transform: translateX(-50%);
  margin-top: 0;
}
.u-text-toggle-car {
  transition: transform var(--duration-base) var(--ease-out);
}
.u-text-toggle[aria-expanded='true'] .u-text-toggle-car {
  transform: rotate(180deg);
}

.u-meta .u-edit:hover:not(:disabled),
.u-meta .u-copy:hover:not(:disabled) { color: var(--color-accent); }
.a-cpbtn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 3px;
  background: none;
  border: none;
  border-radius: var(--radius-xs);
  color: var(--color-text-muted);
  font: inherit;
  font-size: var(--text-base);
  line-height: 1;
  cursor: pointer;
  transition: opacity 0.12s, color 0.12s, background-color 0.12s;
  min-height: 20px;
  box-sizing: border-box;
}
.a-cpbtn:hover { opacity: 1; color: var(--color-accent); background: var(--color-hover); }
.u-edit-wrap { display: flex; justify-content: flex-end; }

.compact-divider {
  display: flex;
  align-items: center;
  gap: 10px;
  align-self: stretch;
  width: 100%;
  margin: 0;
  user-select: none;
}
.compact-divider-interrupted {
  margin-top: var(--chat-turn-gap);
}
.cd-line {
  flex: 1;
  height: 1px;
  background: var(--color-line);
}
.cd-label {
  flex: none;
  display: inline-flex;
  align-items: center;
  gap: 8px;
  max-width: 80%;
  font-size: var(--text-base);
  color: var(--color-text-faint);
  white-space: nowrap;
}
.cd-card {
  box-sizing: border-box;
  appearance: none;
  display: inline-flex;
  align-items: center;
  gap: 7px;
  min-width: 0;
  max-width: 100%;
  overflow: hidden;
  padding: 4px 8px 4px 5px;
  border: var(--p-hairline) solid var(--color-line);
  border-radius: var(--radius-md);
  background: var(--color-bg);
  font: var(--text-xs)/1.25 var(--font-ui);
  color: var(--color-text-muted);
  text-align: left;
  white-space: nowrap;
}
.cd-chip {
  flex: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 20px;
  height: 20px;
  border-radius: 5px;
  background: color-mix(in srgb, var(--color-context-compaction) 13%, transparent);
  color: var(--color-context-compaction);
}
.cd-body {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  column-gap: 7px;
  row-gap: 3px;
  min-width: 0;
}
.cd-metrics {
  display: inline-flex;
  flex-wrap: wrap;
  align-items: center;
  column-gap: 7px;
  row-gap: 3px;
  min-width: 0;
}
.cd-title {
  min-width: 0;
  color: var(--color-text);
  font-weight: var(--weight-medium);
  white-space: normal;
  overflow-wrap: anywhere;
}
.cd-tokens {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  font-variant-numeric: tabular-nums;
}
.cd-saved {
  flex: none;
  padding: 1px 5px;
  border-radius: var(--radius-xs);
  background: var(--color-success-soft);
  color: var(--color-success);
  font-size: 11px;
  font-weight: var(--weight-medium);
  font-variant-numeric: tabular-nums;
}
.cd-failed .cd-chip {
  background: var(--color-danger-soft);
  color: var(--color-danger);
}
.cd-failed .cd-title {
  color: var(--color-danger);
}
.cd-reason {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}
.cd-chevron {
  flex: none;
  display: inline-flex;
  color: var(--color-text-faint);
}
.cd-btn {
  cursor: pointer;
}
.cd-card.cd-btn:hover {
  background: var(--color-hover);
  border-color: var(--color-line-strong);
}
.cd-card.cd-open {
  border-color: var(--color-line-strong);
}
.cd-card.cd-open .cd-chevron {
  color: var(--color-text);
}
.cd-card.cd-btn:focus-visible {
  outline: 2px solid var(--color-accent);
  outline-offset: 1px;
}

.chat > .turn-failed {
  margin-top: var(--chat-turn-gap);
}
.chat > .turn-failed:first-child {
  margin-top: 0;
}
.a-msg {
  align-self: flex-start;
  min-width: 0;
  max-width: 94%;
  width: 94%;
  /* 基准 .response{padding:10px 0 23px}（workbench.html:14）；顶部 10px 由
     .chat-row[data-row-kind='assistant'] 的 --chat-assistant-gap 承担。 */
  padding-bottom: 23px;
}
/* 基准 .byline / .response .byline（workbench.html:14）：14px / gap 9px /
   名称 16px / 标记 29px / margin-bottom 5px。 */
.byline {
  display: flex;
  align-items: center;
  gap: 9px;
  margin-bottom: 5px;
  font-size: 14px;
  color: var(--muted);
}
.byline-name {
  font-size: 16px;
  font-weight: 600;
  color: var(--fg);
}
.byline-mark {
  width: 29px;
  height: 29px;
  flex: none;
}
.a-msg-ft {
  display: flex;
  justify-content: flex-start;
  align-items: center;
  gap: 6px;
  height: auto;
  margin-top: 6px;
  overflow: visible;
  user-select: none;
}
.a-msg-meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}
.a-msg-meta:has(.a-ask) .a-cpbtn {
  gap: 6px;
  padding: 5px 6px;
  font-size: var(--text-sm);
}
.a-ask { color: var(--accent); }
@container (width < 400px) {
  .a-cpbtn > span { display: none; }
}
.a-msg-meta:has(> .a-reply-actions > *) {
  gap: 2px;
}
.a-reply-actions {
  display: flex;
  align-items: center;
  gap: 2px;
}
.chat > .sr-tailrow {
  margin-top: 6px;
}
.sr-tailrow {
  display: flex;
  align-items: center;
  min-height: 20px;
}
.sr-fade-leave-active {
  transition: opacity var(--duration-slow) var(--ease-out);
}
.sr-fade-leave-to {
  opacity: 0;
}
.a-time {
  display: inline-flex;
  align-items: center;
  font-size: var(--text-base);
  color: var(--color-text-muted);
  line-height: 20px;
}

.a-cpbtn svg {
  display: block;
  flex: none;
}
@media (hover: none) {
  .a-msg-ft {
    height: auto;
    margin-top: 6px;
  }
  .a-cpbtn {
    font-size: var(--text-sm);
    padding: 8px 10px;
    margin: -4px -6px;
  }
}
.a-msg .msg {
  font-size: var(--reading-size);
  line-height: var(--lh);
  color: var(--fg);
  font-weight: 400;
}
.a-msg .msg :deep(h2) {
  font-size: calc(var(--reading-size) + 5px);
  letter-spacing: -0.03em;
}
.a-msg .msg :deep(h3) {
  font-size: calc(var(--reading-size) + 1px);
}
@media (max-width: 640px) {
  .a-msg .msg :deep(h2) { font-size: calc(var(--reading-size) + 3px); }
}
.a-msg > :deep(.think),
.a-msg > :deep(.block-list > .history-row > .think),
.a-msg > :deep(.tool-group),
.a-msg > :deep(.block-list > .history-row > .tool-group),
.a-msg > :deep(.activity-run),
.a-msg > :deep(.block-list > .history-row > .activity-run),
.a-msg > :deep(.agent-group),
.a-msg > :deep(.block-list > .history-row > .agent-group),
.a-msg > :deep(.tool-line),
.a-msg > :deep(.block-list > .history-row > .tool-line),
.a-msg > :deep(.media-tool),
.a-msg > :deep(.block-list > .history-row > .media-tool),
.a-msg > :deep(.ask-receipt),
.a-msg > :deep(.block-list > .history-row > .ask-receipt) {
  margin-top: var(--chat-block-gap);
}
.a-msg > :deep(.think),
.a-msg > :deep(.block-list > .history-row > .think),
.a-msg > :deep(.turn-fold),
.a-msg > :deep(.block-list > .history-row > .turn-fold),
.a-msg > :deep(.activity-run),
.a-msg > :deep(.block-list > .history-row > .activity-run) {
  margin-top: var(--chat-strip-gap);
}
.a-msg > :deep(.tool-line),
.a-msg > :deep(.block-list > .history-row > .tool-line),
.a-msg > :deep(.ntf-list),
.a-msg > :deep(.block-list > .history-row > .ntf-list) {
  margin-top: var(--chat-group-gap);
}
.a-msg > .msg + :deep(.tool-line),
.a-msg > :deep(.block-list > .history-row:has(> .msg) + .history-row > .tool-line),
.a-msg > .msg + :deep(.ntf-list),
.a-msg > :deep(.block-list > .history-row:has(> .msg) + .history-row > .ntf-list) {
  margin-top: var(--chat-strip-gap);
}
.a-msg > :deep(.tool-line + .tool-line),
.a-msg > :deep(.block-list > .history-row:has(> .tool-line) + .history-row > .tool-line),
.a-msg > :deep(.ntf-list + .tool-line),
.a-msg > :deep(.block-list > .history-row:has(> .ntf-list) + .history-row > .tool-line),
.a-msg > :deep(.tool-line + .ntf-list),
.a-msg > :deep(.block-list > .history-row:has(> .tool-line) + .history-row > .ntf-list) {
  margin-top: var(--chat-strip-tight);
}
.a-msg > :deep(.tool-line.open + .tool-line),
.a-msg > :deep(.block-list > .history-row:has(> .tool-line.open) + .history-row > .tool-line),
.a-msg > :deep(.ntf-list:has(.tool-line.open) + .tool-line),
.a-msg > :deep(.block-list > .history-row:has(> .ntf-list .tool-line.open) + .history-row > .tool-line),
.a-msg > :deep(.tool-line.open + .ntf-list),
.a-msg > :deep(.block-list > .history-row:has(> .tool-line.open) + .history-row > .ntf-list) {
  margin-top: var(--chat-group-gap);
}
.a-msg > :deep(.tool-line + .think),
.a-msg > :deep(.tool-line + .activity-run),
.a-msg > :deep(.ntf-list + .think),
.a-msg > :deep(.ntf-list + .activity-run),
.a-msg > :deep(.block-list > .history-row:has(> .tool-line) + .history-row > .think),
.a-msg > :deep(.block-list > .history-row:has(> .tool-line) + .history-row > .activity-run),
.a-msg > :deep(.block-list > .history-row:has(> .ntf-list) + .history-row > .think),
.a-msg > :deep(.block-list > .history-row:has(> .ntf-list) + .history-row > .activity-run) {
  margin-top: var(--chat-strip-tight);
}
.a-msg > :deep(.tool-line.open + .think),
.a-msg > :deep(.tool-line.open + .activity-run),
.a-msg > :deep(.ntf-list:has(.tool-line.open) + .think),
.a-msg > :deep(.ntf-list:has(.tool-line.open) + .activity-run),
.a-msg > :deep(.block-list > .history-row:has(> .tool-line.open) + .history-row > .think),
.a-msg > :deep(.block-list > .history-row:has(> .tool-line.open) + .history-row > .activity-run),
.a-msg > :deep(.block-list > .history-row:has(> .ntf-list .tool-line.open) + .history-row > .think),
.a-msg > :deep(.block-list > .history-row:has(> .ntf-list .tool-line.open) + .history-row > .activity-run) {
  margin-top: var(--chat-group-gap);
}

.a-msg > .msg:first-child,
.a-msg > :deep(.think:first-child),
.a-msg > :deep(.tool-group:first-child),
.a-msg > :deep(.activity-run:first-child),
.a-msg > :deep(.agent-group:first-child),
.a-msg > :deep(.tool-line:first-child),
.a-msg > :deep(.ntf-list:first-child),
.a-msg > :deep(.media-tool:first-child),
.a-msg > :deep(.ask-receipt:first-child),
.a-msg > :deep(.block-list:first-child > .history-row:first-child > .msg),
.a-msg > :deep(.block-list:first-child > .history-row:first-child > .think),
.a-msg > :deep(.block-list:first-child > .history-row:first-child > .tool-group),
.a-msg > :deep(.block-list:first-child > .history-row:first-child > .activity-run),
.a-msg > :deep(.block-list:first-child > .history-row:first-child > .agent-group),
.a-msg > :deep(.block-list:first-child > .history-row:first-child > .tool-line),
.a-msg > :deep(.block-list:first-child > .history-row:first-child > .ntf-list),
.a-msg > :deep(.block-list:first-child > .history-row:first-child > .media-tool),
.a-msg > :deep(.block-list:first-child > .history-row:first-child > .ask-receipt) {
  margin-top: 0;
}
.a-msg > :deep(.ntf-list),
.a-msg > :deep(.block-list > .history-row > .ntf-list) {
  margin-bottom: 0;
}
.a-msg > :deep(.block-list > .history-row > .agent-card) {
  margin: 0;
}
.a-msg > :deep(.block-list:last-child > .history-row:last-child > .agent-card) {
  margin-bottom: var(--space-1);
}
.a-msg :deep(:not(pre) > code:not(.md code)) {
  font: 0.9em var(--font-mono);
  background: var(--color-inline-code-bg);
  border: var(--p-hairline) solid var(--color-line);
  border-radius: var(--radius-sm);
  padding: 1px 6px;
  color: var(--color-accent-hover);
}

@container (min-width: 760px) {
  .a-msg .msg :deep(.markstream-vue.markdown-renderer:has(.md-table-actions)) {
    content-visibility: visible;
  }

  .a-msg .msg :deep(.table-node-wrapper.md-table-wide) {
    margin-left: calc(-0.5 * max(0px, (var(--markdown-code-action-size) + var(--markdown-code-action-gap)) - (var(--md-table-wide-full) - var(--md-table-wide-width))));
  }

  .a-msg .msg :deep(.table-node-wrapper:not(.md-table-wide)) {
    --table-cell-cap: min(var(--p-table-cell-max), 36cqi);
  }
}

/* 基准 .question-attachments（workbench.html:233-234）：右对齐 / gap 4px，
   小标 11px / 5px 圆角 / 1px 5px / soft 底 + 1px 线。 */
.u-atts {
  display: flex;
  flex-wrap: wrap;
  justify-content: flex-end;
  gap: 4px;
  margin-bottom: var(--space-2);
}
.u-media-rail {
  margin-bottom: var(--space-2);
}
.u-atts button.attachment-pill {
  appearance: none;
  border: none;
  background: none;
  padding-block: 0;
  font-family: inherit;
  font-size: inherit;
}
.u-atts .attachment-pill,
.u-atts button.attachment-pill {
  font-size: 11px;
  color: var(--muted);
  background: var(--soft);
  border: var(--p-hairline) solid var(--line);
  border-radius: 5px;
  padding: 1px 5px;
}

.sending-placeholder {
  box-sizing: border-box;
  align-self: flex-start;
  display: flex;
  align-items: center;
  min-height: 48px;
  padding: 0;
  user-select: none;
}
.sending-placeholder .working-indicator {
  align-self: center;
}

.sending-placeholder--retry {
  min-width: 0;
  max-width: 100%;
}
.sending-placeholder--retry :deep(.working-indicator) {
  flex-wrap: nowrap;
  column-gap: 0;
  max-width: 100%;
  min-width: 0;
}
.sending-placeholder--retry :deep(.wi-label) {
  flex-shrink: 0;
  margin-left: var(--space-3);
  font-variant-numeric: tabular-nums;
}
.sending-retry-reason {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-variant-numeric: tabular-nums;
  animation: ui-breathe 1.6s var(--ease-in-out) infinite;
}
.sending-retry-reason::before {
  content: '·';
  margin: 0 4px;
}
@media (prefers-reduced-motion: reduce) {
  .sending-retry-reason {
    animation: none;
  }
}

.skill-act {
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.skill-act-head {
  font-size: var(--text-sm);
  font-weight: 500;
  color: var(--p-pill-fg);
  display: flex;
  align-items: center;
  gap: 6px;
}
.skill-act-arrow {
  color: var(--p-pill-icon);
  font-size: var(--text-base);
}
.skill-act-args {
  font-size: var(--text-base);
  color: var(--color-text-faint);
  padding-left: 17px;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

@media (max-width: 640px) {
  .chat {
    box-sizing: border-box;
    width: 100%;
    padding: 14px max(12px, var(--safe-right)) 18px max(12px, var(--safe-left));
  }
  .u-bub {
    /* 基准 ≤640：.reading .question{max-width:96%}。 */
    max-width: min(96%, calc(100vw - 52px));
  }
  .chat-row[data-row-kind='user'] {
    /* 基准 ≤640：.reading .question{margin-bottom:18px}。 */
    padding-bottom: 18px;
  }
  .a-msg {
    width: 100%;
    max-width: 100%;
  }
  .a-msg :deep(.md),
  .a-msg :deep(.markdown-renderer),
  .a-msg :deep(.code-block-container),
  .a-msg :deep(.diff-wrap),
  .a-msg :deep(pre) {
    max-width: 100%;
  }
  .a-msg :deep(.code-block-container pre),
  .a-msg :deep(.diff-pre) {
    overflow-x: auto;
    -webkit-overflow-scrolling: touch;
  }
  .a-msg :deep(.media-tool.mob) {
    width: min(44vw, 160px);
  }
  .cd-label {
    min-width: 0;
    max-width: calc(100% - 48px);
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .cd-card {
    flex-wrap: wrap;
    white-space: normal;
    row-gap: 4px;
  }
  .u-edit-confirm {
    flex-wrap: wrap;
    justify-content: flex-end;
    max-width: calc(100vw - 28px);
  }
  .ts {
    font-size: var(--text-sm);
  }
  .chat-empty-text,
  .chat-loading-text {
    font-size: var(--ui-b1);
  }
  .cd-label {
    font-size: var(--text-base);
  }
}

.top-sentinel {
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 12px 0;
  min-height: 28px;
  user-select: none;
}
.top-sentinel-loading {
  opacity: 0.8;
}
.top-sentinel-text {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  color: var(--color-text-faint);
  font-size: var(--text-sm);
}

.chat { background: transparent; }
.chat {
  gap: 0;
  padding: 30px var(--chat-inline, 20px) 28px;
  --content-font-size: var(--reading-size);
  --markdown-body-font-size: var(--reading-size);
  --markdown-body-line-height: var(--lh, 1.78);
  --markdown-block-space-before: 8px;
  --markdown-heading-space-before: 14px;
  --markdown-paragraph-gap: 13px;
  --markdown-text-color: var(--fg);
}
.chat.workbench {
  --chat-assistant-gap: 0px;
}
.workbench .a-msg .msg {
  --markdown-h2-line-height: var(--lh);
  --markdown-h3-line-height: var(--lh);
  --markdown-heading-space-before: 18px;
  --markdown-code-line-height: 1.72;
  --markdown-code-font-family: var(--user-font-mono, Consolas), var(--mono);
  --markdown-code-header-font-size: calc(13px * var(--markdown-font-scale));
  --markdown-code-header-min-height: 42px;
  --markdown-code-header-padding-end: 10px;
  --markdown-code-action-size: 32px;
  --markdown-syntax-keyword-color: var(--accent);
  --markdown-syntax-function-color: var(--sea);
}
.workbench .msg :deep(.node-slot:has(> .node-content > h2)) { padding-top: 8px; }
.workbench .msg :deep(.node-slot:has(> .node-content > h3) + .node-slot:has(> .node-content > p)) {
  padding-top: 7px;
}
.workbench .msg :deep(.node-slot:has(> .node-content > .code-block-container)) {
  padding-top: 16px;
}
.workbench .msg :deep(.code-block-container) {
  --markdown-border-color: var(--line);
  --markdown-secondary-icon-color: var(--muted);
  background: var(--side);
  border-color: var(--line);
}
.workbench .msg :deep(.code-block-header) {
  box-shadow: inset 0 -1px var(--line);
}
@media (hover: hover) {
  .workbench .msg :deep(.code-block-container:not(:hover, :focus-within) .code-block-header:has(.code-open-file) .code-action-btn) {
    opacity: 0;
  }
}
.workbench .msg :deep(.code-block-shell-content) {
  padding-top: var(--markdown-code-padding-bottom);
  background: var(--side);
}
.workbench .msg :deep(.code-block-header .code-header-title) {
  font-size: var(--markdown-code-header-font-size);
  font-weight: 600;
}
.workbench .a-msg-ft { margin-top: 13px; }
.workbench .a-msg-meta .a-cpbtn { min-height: 33px; font-size: 13px; }
.workbench .a-time { font-size: 12px; }
@media (max-width: 640px) {
  .workbench .a-msg .msg {
    --markdown-code-font-size: calc(13px * var(--markdown-font-scale));
    --markdown-code-padding-inline: 10px;
    --markdown-code-padding-bottom: 10px;
    --markdown-code-header-padding-start: 10px;
    --markdown-code-header-padding-end: 5px;
  }
}
.u-bub {
  border-radius: 16px 16px 4px 16px;
  line-height: var(--lh, 1.78);
}
@media (max-width: 859px) {
  .chat { padding-top: 20px; }
}
.a-msg {
  max-width: 100%;
  width: 100%;
}

.q-stack {
  --queue-row: max(34px, calc(var(--text-sm) * 2.4));
  container: pending-queue / inline-size;
  padding: 3px 6px;
  border: var(--p-hairline) solid var(--color-line);
  border-radius: var(--radius-2xl);
  background: var(--color-dock-panel-bg);
  backdrop-filter: var(--p-menu-backdrop);
  box-shadow: var(--shadow-xs);
  color: var(--color-text-muted);
  font-size: var(--text-xs);
}
.q-stack button {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 4px;
  min-height: 24px;
  min-width: 24px;
  padding: 2px 5px;
  border: none;
  border-radius: var(--radius-md);
  background: transparent;
  font: inherit;
  color: inherit;
  cursor: pointer;
  white-space: nowrap;
}
.q-stack button:disabled { opacity: 0.55; cursor: default; }
.q-stack button:focus-visible { outline: 2px solid var(--color-accent); outline-offset: -2px; }
.q-stack button:hover:not(:disabled, .q-body) { background: var(--color-hover); }
.q-stack .q-head {
  width: 100%;
  min-height: 30px;
  gap: 7px;
  padding-inline: 9px;
  font-weight: var(--weight-medium);
  font-variant-numeric: tabular-nums;
  user-select: none;
}
.q-head span { margin-right: auto; }
.q-list {
  max-height: calc(2 * var(--queue-row));
  overflow: hidden auto;
  overscroll-behavior: contain;
  scrollbar-width: thin;
}
/* 基准 .queue-item（workbench.html:221-222）：8px 圆角 / 3px 4px 3px 9px /
   12px muted / 1px 线 + soft 底；按钮 24px 迷你键。 */
.q-turn {
  display: flex;
  position: relative;
  height: var(--queue-row);
  align-items: center;
  gap: 6px;
  padding: 3px 4px 3px 9px;
  border: var(--p-hairline) solid var(--line);
  border-radius: 8px;
  background: var(--soft);
  color: var(--muted);
  font-size: 12px;
}
.q-turn:hover, .q-turn:focus-within { background: var(--color-hover); }
.q-stack .q-body {
  display: block;
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  text-align: left;
  color: var(--color-text);
  font-size: 12px;
}
.q-stack .q-send {
  color: var(--color-accent);
  user-select: none;
}
.q-stack .q-grip {
  cursor: grab;
  color: var(--color-text-faint);
  user-select: none;
}
.q-grip svg { pointer-events: none; }
.q-stack .q-grip:active { cursor: grabbing; }
.q-stack .q-move { color: var(--color-text-faint); }
.q-stack .q-rm:hover { color: var(--color-danger); }
.q-media-rail {
  --p-composer-media-thumb: 24px;
  max-width: 24%;
}
.q-file, .q-sending {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  margin-inline: 5px;
  color: var(--color-text-muted);
  font-size: var(--text-xs);
  vertical-align: middle;
}
@container pending-queue (width < 420px) {
  .q-edit span, .q-send span { display: none; }
  .q-turn { gap: 0; }
}
@media (hover: none) {
  .q-stack { --queue-row: 42px; }
  .q-stack button { min-height: 36px; min-width: 34px; }
  .q-stack .q-grip { display: none; }
}
.q-turn.q-dragging { opacity: 0.5; }
.q-turn.drop-before::before,
.q-turn.drop-after::after {
  content: '';
  position: absolute;
  left: 0;
  right: 0;
  height: 2px;
  background: var(--color-accent);
  border-radius: var(--radius-full);
  z-index: 1;
}
.q-turn.drop-before::before {
  top: 0;
}
.q-turn.drop-after::after {
  bottom: 0;
}

</style>

<style scoped src="./clamp-toggle.css"></style>
<style scoped src="./markdown-wide-table.css"></style>
