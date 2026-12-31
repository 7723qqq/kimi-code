import {
  selectionDraftScope,
  type PromptAttachment,
  type useKimiWebClient,
} from '@moonshot-ai/app-client/client';
import { useWorkspaceTrust, type usePanelTabs } from '@moonshot-ai/app-client/composables';
import type { SelectionQuoteAnchor } from '@moonshot-ai/app-client/lib';
import type { BtwTabPayload, SideChatPeek } from '@moonshot-ai/app-client/panel';
import type { ComposerDocumentSnapshot } from '@moonshot-ai/app-composer/model';
import { computed, nextTick, onScopeDispose, shallowRef, watch } from 'vue';

interface SelectionThread {
  target: BtwTabPayload;
  peek: SideChatPeek;
}

export function useSideChatPeek(options: {
  client: ReturnType<typeof useKimiWebClient>;
  panel: ReturnType<typeof usePanelTabs>;
  activate: (tabId: string) => void;
  onError: (error: unknown) => void;
}) {
  const { client, panel } = options;
  const current = shallowRef<SelectionThread | null>(null);
  let pending: AbortController | undefined;

  function tabFor(target: BtwTabPayload) {
    const { parentId, agentId } = target;
    if (parentId !== client.activeSessionId.value || client.mainView.value !== 'chat') return;
    if (!client.sideChatTargetsOfSession(parentId).some(t => t.agentId === agentId)) return;
    return panel.selectionTab(parentId, agentId);
  }

  function dismiss(): void {
    pending?.abort();
    pending = undefined;
    current.value = null;
  }

  watch([client.activeSessionId, client.mainView, panel.panelInteractionVersion], dismiss, {
    flush: 'sync',
  });
  watch(() => current.value && tabFor(current.value.target), tab => {
    if (!tab) current.value?.peek.close();
  });
  onScopeDispose(dismiss);

  async function openSideChatPeek(anchor: SelectionQuoteAnchor, origin: HTMLElement): Promise<void> {
    dismiss();
    const controller = new AbortController();
    pending = controller;
    const capture = { capture: true, signal: controller.signal };
    window.addEventListener('pointerdown', dismiss, capture);
    window.addEventListener('keydown', dismiss, capture);
    window.addEventListener('blur', dismiss, { signal: controller.signal });
    try {
      const target = await panel.prepareSelectionSideChat(anchor.quote);
      if (controller.signal.aborted || !target || !tabFor(target)) return;
      const close = (restoreFocus = true): void => {
        if (current.value?.target !== target) return;
        dismiss();
        if (restoreFocus && origin.isConnected) origin.focus({ preventScroll: true });
      };
      const pin = async (): Promise<void> => {
        if (current.value?.target !== target) return;
        close();
        // Give the floating composer and scroll controller time to save their snapshots.
        await nextTick();
        const tab = tabFor(target);
        if (tab) options.activate(tab.id);
      };
      current.value = { target, peek: { anchor, close, pin: () => { void pin().catch(options.onError); } } };
    } catch (error) {
      if (!controller.signal.aborted) options.onError(error);
    } finally {
      controller.abort();
      if (pending === controller) pending = undefined;
    }
  }

  const floatingPanel = computed(() => {
    const target = current.value?.target;
    if (!target) return null;
    const tab = tabFor(target);
    // If this is the visible tab, its existing editor teleports to the selection.
    if (!tab || (panel.panelVisible.value && panel.activeTabId.value === tab.id)) return null;
    const { parentId, agentId } = target;
    const running = client.sideChatRunningOf(agentId);
    const sending = client.sideChatSendingOf(agentId);
    const turnError = client.sideChatTurnErrorOf(agentId);
    return {
      agentId,
      cwd: client.status.value.cwd,
      turns: client.sideChatTurnsOf(agentId),
      running,
      sending,
      turnError,
      turnFailed: turnError !== null && !running && !sending,
      onSend: (text: string, attachments?: PromptAttachment[], snapshot?: ComposerDocumentSnapshot) => {
        if (!tabFor(target) || !useWorkspaceTrust().gateSubmitForTrust()) return Promise.resolve(false);
        return client.sendSideChatPromptOn(parentId, agentId, { text, attachments, snapshot });
      },
      onInterrupt: () => client.cancelSideChatOn(parentId, agentId),
    };
  });

  return {
    openSideChatPeek,
    floatingPanel,
    dismiss,
    sideChatPeekOf: (agentId: string) =>
      current.value?.target.agentId === agentId ? current.value.peek : undefined,
    sideChatSelectionOf: (agentId: string) => {
      const parent = client.activeSessionId.value;
      if (!parent) return;
      const target = client.sideChatTargetsOfSession(parent).find(t => t.agentId === agentId);
      if (!target?.quote) return;
      return {
        quote: target.quote,
        draftScope: selectionDraftScope(parent, agentId),
        isLive: () => client.sideChatTargetsOfSession(parent).includes(target),
      };
    },
  };
}
