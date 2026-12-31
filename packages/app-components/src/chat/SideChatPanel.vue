<script lang="ts">
import { reactive } from 'vue';
import type { ScrollSnapshot } from '@moonshot-ai/app-core/lib';

const sideChatInflight = reactive(new Set<string>());
const sideChatScrollSnapshots = new Map<string, ScrollSnapshot>();
const activeComposers = new Map<string, InstanceType<typeof Composer>>();
</script>

<script setup lang="ts">
import { computed, inject, onMounted, onUnmounted, provide, ref, shallowRef, watch } from 'vue';
import { panelApiKey } from '@moonshot-ai/app-client/panel';
import { Icon, IconButton, isImeKeyEvent } from '@moonshot-ai/app-ui';
import { useSideChatPeekPosition } from './useSideChatPeekPosition';
import { useI18n } from 'vue-i18n';
import ChatPane from './ChatPane.vue';
import Composer from '../composer/Composer.vue';
import JumpToBottomPill from './JumpToBottomPill.vue';
import { sideChatDrafts } from '@moonshot-ai/app-client/client';
import { persistComposerDraftSnapshot } from '@moonshot-ai/app-client/lib';
import { useEscInterrupt, usePanelScroll } from '@moonshot-ai/app-client/composables';
import { draftAttachmentsStorageKey, draftStorageKey, safeGetJson, safeGetString, type TranscriptLayout } from '@moonshot-ai/app-core/lib';
import { FetchTurnFileChangesKey, PinScrollKey } from '@moonshot-ai/app-client/contracts';
import type { ChatTurn, OpenMediaRequest } from '@moonshot-ai/app-core/client/types';
import type { PromptAttachment, SideChatTurnError } from '@moonshot-ai/app-client/client';
import type { ComposerDocumentSnapshot } from '@moonshot-ai/app-composer/model';
import type { AttachmentEntry } from '@moonshot-ai/app-composer/features/attachment';

const props = defineProps<{
  turns: ChatTurn[];
  running: boolean;
  sending: boolean;
  agentId: string;
  turnFailed?: boolean;
  turnError?: SideChatTurnError | null;
  cwd?: string;
  onSend: (text: string, attachments?: PromptAttachment[], snapshot?: ComposerDocumentSnapshot) => Promise<boolean>;
  onInterrupt?: () => Promise<unknown> | void;
}>();

const emit = defineEmits<{
  openMedia: [payload: OpenMediaRequest];
}>();

const { t } = useI18n();

const SCROLL_FADE_PX = 48;

const composerRef = ref<InstanceType<typeof Composer> | null>(null);
const panelApi = inject(panelApiKey, null);
const peek = computed(() => panelApi?.sideChatPeekOf?.(props.agentId));
const selection = shallowRef(panelApi?.sideChatSelectionOf?.(props.agentId));
const scope = computed(() => selection.value?.draftScope ?? `sidechat:${props.agentId}`);
const quote = computed(() => selection.value?.quote);
watch([scope, composerRef], ([key, composer], previous, onCleanup) => {
  void previous;
  if (!composer) return;
  activeComposers.set(key, composer);
  onCleanup(() => {
    if (activeComposers.get(key) === composer) activeComposers.delete(key);
  });
}, { flush: 'sync' });
onUnmounted(() => {
  if (selection.value && !selection.value.isLive()) {
    sideChatScrollSnapshots.delete(scope.value);
    persistComposerDraftSnapshot(scope.value, '', []);
  }
});
const { root, style } = useSideChatPeekPosition(
  peek,
  focusInput,
  () => composerRef.value?.anyPopupOpen === true,
);

const composerH = ref(0);
const panelScroll = usePanelScroll({ identity: () => scope.value, snapshots: sideChatScrollSnapshots, applyLayout: applyDockLayout });
const bodyRef = panelScroll.scroller;
const showJump = panelScroll.showJump;
const onBodyScroll = panelScroll.onScroll;

function jumpToBottom(): void {
  panelScroll.follow();
}

function applyDockLayout(layout: TranscriptLayout): void {
  if (layout.dockHeight === composerH.value) return;
  composerH.value = layout.dockHeight;
  const el = bodyRef.value;
  if (!el) return;
  el.style.setProperty('--sc-composer-h', `${layout.dockHeight}px`);
  el.style.setProperty('--sc-dock-space', `${layout.dockHeight > 0 ? layout.dockHeight + SCROLL_FADE_PX : 0}px`);
}

const composerEl = panelScroll.dock;

const submitting = computed(() => sideChatInflight.has(scope.value));
const sideChatWorking = computed(() => props.running || props.sending);

const { armed: escInterruptArmed, press: pressEscInterrupt, reset: resetEscInterrupt } = useEscInterrupt({
  sessionId: () => scope.value,
  working: () => sideChatWorking.value,
  interrupt: handleInterrupt,
});

function handleInterrupt(): void {
  resetEscInterrupt();
  void props.onInterrupt?.();
}

function onRootKeydown(event: KeyboardEvent): void {
  if (peek.value) {
    if (composerRef.value?.anyPopupOpen) return;
    event.stopPropagation();
    if (event.defaultPrevented || isImeKeyEvent(event)) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      if (!event.repeat) peek.value.close();
    } else if (event.key === 'Tab' && root.value) {
      const items = [...root.value.querySelectorAll<HTMLElement>(
        'button:not(:disabled),[href],[contenteditable="true"],[tabindex="0"]',
      )].filter(el => el.tabIndex >= 0 && el.getClientRects().length > 0);
      if (document.activeElement === (event.shiftKey ? items[0] : items.at(-1))) {
        event.preventDefault();
        (event.shiftKey ? items.at(-1) : items[0])?.focus({ preventScroll: true });
      }
    }
    return;
  }
  if (
    event.key !== 'Escape' ||
    event.defaultPrevented ||
    event.isComposing ||
    !sideChatWorking.value ||
    composerRef.value?.anyPopupOpen === true
  ) {
    return;
  }
  event.preventDefault();
  event.stopPropagation();
  pressEscInterrupt();
}

type ComposerSubmitPayload = {
  text: string;
  restoreText: string;
  attachments: PromptAttachment[];
  restoreEntries: AttachmentEntry[];
  snapshot?: ComposerDocumentSnapshot;
};

function scopeDraftIsEmpty(scope: string): boolean {
  const text = safeGetString(draftStorageKey(scope));
  if (text !== null && text !== '') return false;
  const entries = safeGetJson<unknown>(draftAttachmentsStorageKey(scope));
  return !Array.isArray(entries) || entries.length === 0;
}

function restoreSubmitSnapshot(key: string, payload: ComposerSubmitPayload): void {
  const composer = activeComposers.get(key);
  if (!composer) {
    if (scopeDraftIsEmpty(key)) {
      persistComposerDraftSnapshot(key, payload.restoreText, payload.restoreEntries, payload.snapshot);
    }
    return;
  }
  if (composer.isEmpty() !== true) return;
  composer.loadForEdit(payload.restoreText, payload.snapshot);
  if (payload.snapshot === undefined) composer.restoreDraftEntries(payload.restoreEntries);
}

async function send(text: string, payload?: ComposerSubmitPayload): Promise<void> {
  const key = scope.value;
  const thread = selection.value;
  if (submitting.value || sideChatWorking.value) {
    if (payload) restoreSubmitSnapshot(key, payload);
    return;
  }
  sideChatInflight.add(key);
  jumpToBottom();
  let sent = false;
  try {
    sent = await props.onSend(text, payload?.attachments, payload?.snapshot);
  } finally {
    sideChatInflight.delete(key);
    if (!sent && payload && (!thread || thread.isLive())) restoreSubmitSnapshot(key, payload);
  }
}

async function onComposerSubmit(payload: ComposerSubmitPayload): Promise<void> {
  await send(payload.text, payload);
}

function onResumeTurn(): void {
  void send(t('conversation.turnFailedResumeText'));
}

function askExample(): void {
  focusInput();
  void send(t('selection.example'));
}

function seedDraftFromHandoff(agentId: string): void {
  if (selection.value) return;
  const seed = sideChatDrafts.get(agentId);
  if (seed === undefined) return;
  sideChatDrafts.delete(agentId);
  composerRef.value?.loadForEdit(seed);
}

onMounted(() => {
  seedDraftFromHandoff(props.agentId);
});

watch(() => props.agentId, (agentId) => {
  selection.value = panelApi?.sideChatSelectionOf?.(agentId);
  seedDraftFromHandoff(agentId);
});

provide(PinScrollKey, (el: HTMLElement, ms?: number) => panelScroll.hold(el, ms));

provide(FetchTurnFileChangesKey, undefined);

function focusInput(): void {
  composerRef.value?.focus();
}

defineExpose({ focusInput });
</script>

<template>
  <Teleport to="body" :disabled="!peek">
  <div
    ref="root"
    class="sc"
    :class="{ 'sc-peek': peek, 'sc-has-turns': turns.length > 0 }"
    :style="style"
    :data-testid="peek ? 'peek' : 'sideSlot'"
    :role="peek ? 'dialog' : undefined"
    :aria-label="peek ? t('selection.peekTitle') : undefined"
    @keydown="onRootKeydown"
  >
    <header v-if="peek" class="sc-peek-head">
      <Icon name="side-chat" size="sm" />
      <strong>{{ t('selection.peekTitle') }}</strong>
      <small>{{ t('selection.peekHint') }}</small>
      <IconButton size="sm" :label="t('selection.collapsePeek')" @click="peek.close()">
        <Icon name="close" size="sm" />
      </IconButton>
    </header>
    <blockquote v-if="quote" class="sc-quote" :data-testid="peek ? 'quote' : 'sideOrigin'">{{ quote }}</blockquote>
    <div ref="bodyRef" class="sc-body" :data-testid="peek ? 'replies' : 'sideMessages'" data-panel-content aria-live="polite" @scroll.passive="onBodyScroll">
      <p v-if="turns.length === 0 && !peek" class="sc-empty">{{ t('sideChat.empty') }}</p>
      <ChatPane
        v-if="turns.length > 0"
        :turns="turns"
        :compact-replies="Boolean(peek)"
        :approvals="[]"
        :turn-active="running"
        :working="sending || running"
        :turn-failed="turnFailed"
        :turn-error="turnError ?? null"
        :turn-files-interactive="false"
        :selection-actions="false"
        :undoable="false"
        :cwd="props.cwd"
        @open-media="emit('openMedia', $event)"
        @resume-turn="onResumeTurn"
      />
      <div v-if="turns.length > 0" class="sc-dock-space" aria-hidden="true" />
    </div>

    <div ref="composerEl" class="sc-composer">
      <Composer
        ref="composerRef"
        variant="side-chat"
        :working-override="sideChatWorking"
        :interrupt-armed="escInterruptArmed"
        :draft-scope-key="scope"
        :placeholder-text="peek ? t('selection.peekPlaceholder') : t('sideChat.placeholder')"
        :submit-disabled="running || sending || submitting"
        @submit="onComposerSubmit"
        @interrupt="handleInterrupt"
      />
      <footer v-if="peek" class="sc-peek-actions">
        <button type="button" :disabled="submitting || sideChatWorking" @click="askExample">
          {{ t('selection.tryExample', { question: t('selection.example') }) }}
        </button>
        <button type="button" @click="peek.pin()">
          <Icon name="side-chat" size="sm" />{{ t('selection.pinSide') }}
        </button>
      </footer>
      <div v-else class="sc-draft-hint">{{ t('sideChat.draftHint') }}</div>
    </div>

    <div class="sc-jump" :style="{ bottom: `${composerH}px` }">
      <JumpToBottomPill :show="showJump" @click="jumpToBottom()" />
    </div>
  </div>
  </Teleport>
</template>

<style scoped>
.sc {
  height: 100%;
  display: flex;
  flex-direction: column;
  min-height: 0;
  background: var(--color-bg);
  position: relative;
}
.sc-body {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  --sc-composer-h: 0px;
  mask-image: linear-gradient(
    to bottom,
    black calc(100% - var(--sc-composer-h) - 48px),
    transparent calc(100% - var(--sc-composer-h))
  );
  -webkit-mask-image: linear-gradient(
    to bottom,
    black calc(100% - var(--sc-composer-h) - 48px),
    transparent calc(100% - var(--sc-composer-h))
  );
}
.sc-empty {
  margin: 0 auto;
  padding: 40px 16px;
  max-width: 32em;
  text-align: center;
  text-wrap: balance;
  font: var(--text-sm)/1.6 var(--font-ui);
  color: var(--color-text-muted);
}
.sc-draft-hint {
  padding: 0 16px 12px;
  color: var(--color-text-muted);
  font: 12px/1.5 var(--font-ui);
}
.sc-dock-space {
  height: var(--sc-dock-space, 0px);
}

.sc-composer {
  position: absolute;
  left: 0;
  right: 0;
  bottom: 0;
  z-index: var(--z-sticky);
}

.sc-jump {
  position: absolute;
  left: 0;
  right: 0;
  height: 0;
  z-index: var(--z-sticky);
  pointer-events: none;
}
.sc-jump :deep(.jump-pill) {
  pointer-events: auto;
}
.sc-quote {
  flex: none;
  max-height: 95px;
  overflow: auto;
  overscroll-behavior: contain;
  margin: 12px 16px 0;
  padding: 8px 12px;
  border-inline-start: 2px solid var(--color-accent);
  border-radius: 0 8px 8px 0;
  background: var(--color-accent-soft);
  color: var(--color-text);
  font: 13px/1.55 var(--font-ui);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  user-select: text;
}
.sc-peek {
  position: fixed;
  z-index: var(--z-dropdown);
  box-sizing: border-box;
  width: min(390px, 100vw - 24px);
  height: auto;
  max-height: min(540px, 76dvh);
  padding: 12px 15px 15px;
  overflow: auto;
  overscroll-behavior: contain;
  border: 1px solid color-mix(in oklch, var(--color-line), var(--color-accent) 20%);
  border-radius: 16px;
  box-shadow: var(--shadow-lg);
  color: var(--color-text);
  font: 14px/1.5 var(--font-ui);
  -webkit-app-region: no-drag;
}
.sc-peek-head,
.sc-peek-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: none;
}
.sc-peek-head small {
  flex: 1;
  min-width: 0;
  overflow-wrap: anywhere;
  color: var(--color-text-muted);
}
.sc-peek .sc-quote {
  margin: 9px 0 0;
}
.sc-peek .sc-body {
  flex: 0 1 auto;
  max-height: 200px;
  overscroll-behavior: contain;
  overflow-wrap: anywhere;
  mask-image: none;
}
.sc-peek.sc-has-turns .sc-body {
  min-height: 64px;
}
.sc-peek .sc-dock-space {
  display: none;
}
.sc-peek .sc-composer {
  flex: none;
  position: relative;
}
.sc-peek :deep(.chat) {
  padding: 10px 0 0;
  --chat-question-gap: 10px;
  --chat-assistant-gap: 8px;
  --content-font-size: calc(14px + var(--md-shift, 0px));
  --markdown-body-font-size: var(--content-font-size);
  --markdown-body-line-height: 1.55;
}
.sc-peek :deep(.u-bub) { padding: 6px 10px; line-height: 1.55; }
.sc-peek :deep(.a-msg) { padding-bottom: 0; }
.sc-peek :deep(.composer) {
  padding: 10px 0;
}
.sc-peek-actions {
  justify-content: space-between;
  flex-wrap: wrap;
}
.sc-peek-actions button {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  min-height: 32px;
  padding: 4px 6px;
  border: 0;
  border-radius: 8px;
  background: transparent;
  color: var(--color-accent);
  font: 13px/1.4 var(--font-ui);
  cursor: pointer;
}
.sc-peek-actions button:hover:enabled { background: var(--dim); color: var(--fg); }
.sc-peek-actions button:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
@media (max-width: 640px), (hover: none) {
  .sc-peek-actions button { min-height: 44px; }
}
.sc-peek-actions button:disabled {
  color: var(--color-text-muted);
  cursor: default;
}
</style>
