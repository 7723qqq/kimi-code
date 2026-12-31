
import type { InjectionKey } from 'vue';
import type { FilePreviewRequest, TurnFileChange } from '@moonshot-ai/app-core/client';
import type { SelectionQuoteAnchor } from '../lib/quoteSelection';
import type { ChangesPanelScope } from '../stores/changes';
import type { PanelTabType } from './panelRegistry';

export interface OpenChangesPanelOptions {
  scope?: ChangesPanelScope;
  turnNumber?: number | null;
  turnNumbers?: readonly number[];
  commitSha?: string | null;
  baseRef?: string | null;
}

export interface SideChatPeek {
  anchor: SelectionQuoteAnchor;
  close: (restoreFocus?: boolean) => void;
  pin: () => void;
}

export interface PanelApi {
  openFile: (req: FilePreviewRequest) => void;
  openAgent: (id: string) => void;
  openActivity?: () => void;
  openContext?: (role?: string) => void;
  compactContext?: (sessionId: string) => void;
  openTurnDiff: (payload: {
    turnId: string;
    daemonTurnId?: number;
    sessionId?: string;
    cwd?: string;
    change: TurnFileChange;
  }) => void;
  openCompaction?: (target: { turnId: string }) => void;
  isCompactionOpen?: (turnId: string) => boolean;
  openDiff: (options?: OpenChangesPanelOptions) => void;
  openBtw: () => void;
  openSideChatDraft?: (draft: string) => void;
  openSideChatPeek?: (anchor: SelectionQuoteAnchor, origin: HTMLElement) => void;
  sideChatPeekOf?: (agentId: string) => SideChatPeek | undefined;
  sideChatSelectionOf?: (agentId: string) => {
    quote: string;
    draftScope: string;
    isLive: () => boolean;
  } | undefined;
  openTerm: () => void;
  isVisible: () => boolean;
  isExpanded: () => boolean;
  activeTabType: () => PanelTabType | null;
  activeTabPurePreview: () => boolean;
  pfcHost: () => HTMLElement | null;
  togglePanel: () => void;
}

export const panelApiKey: InjectionKey<PanelApi | undefined> = Symbol('panelApi');
