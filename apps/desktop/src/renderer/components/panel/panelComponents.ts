import type { Component } from 'vue';
import type { PanelTabType } from '@moonshot-ai/app-client/panel';
import {
  AgentPanel,
  CompactionPanel,
  ChangesPanel,
  FilePreviewPanel,
  FilesPanel,
  InspectorPane,
  SideChatPanel,
  TurnDiffPanel,
} from '@moonshot-ai/app-components';
import ContextPanel from '../../inspector/ContextPanel.vue';
import ActivityPanel from './ActivityPanel.vue';

export const panelComponents: Record<Exclude<PanelTabType, 'term' | 'browser'>, Component> = {
  file: FilePreviewPanel,
  files: FilesPanel,
  diff: ChangesPanel,
  'turn-diff': TurnDiffPanel,
  compaction: CompactionPanel,
  agent: AgentPanel,
  btw: SideChatPanel,
  inspector: InspectorPane,
  context: ContextPanel as Component,
  activity: ActivityPanel as Component,
};
