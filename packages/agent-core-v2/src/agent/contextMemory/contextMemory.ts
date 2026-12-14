import { createDecorator } from '#/_base/di/instantiation';
import type { WireLineRange } from '#/wire/record';

import type { LoopRecordedEvent } from './loopEventFold';
import type { CompactionRetentionStrategy } from './compactionRetention';
import type { ContextMessage } from './types';

export interface ContextCompactionInput {
  readonly summary: string;
  readonly contextSummary?: string;
  readonly inFlightTurn?: readonly ContextMessage[];
  readonly compactedCount: number;
  readonly tokensBefore: number;
  readonly tokensAfter?: number;
  readonly summaryOutputTokens?: number;
  readonly requestOverheadTokens?: number;
  readonly keptUserMessageCount?: number;
  readonly keptHeadUserMessageCount?: number;
  readonly droppedCount?: number;
  readonly postCompactionBudget?: number;
  readonly protectedTailStart?: number;
  readonly retentionStrategy?: string;
  readonly wireLines?: WireLineRange;
}

export interface ContextCompactionResult {
  summary: string;
  contextSummary: string;
  compactedCount: number;
  tokensBefore: number;
  tokensAfter: number;
  keptUserMessageCount: number;
  keptHeadUserMessageCount?: number;
  appendedInjectionCount: number;
  droppedCount?: number;
  postCompactionBudget?: number;
  protectedTailStart?: number;
  retentionStrategy?: string;
  messages?: readonly ContextMessage[];
}

export interface IAgentContextMemoryService {
  readonly _serviceBrand: undefined;

  get(): readonly ContextMessage[];

  prefixRevision(): number;

  append(...messages: readonly ContextMessage[]): void;

  appendLoopEvent(event: LoopRecordedEvent): void;

  publishTrailingRemoval(previous: readonly ContextMessage[]): boolean;

  clear(): void;

  applyCompaction(
    input: ContextCompactionInput,
    retentionStrategy?: CompactionRetentionStrategy,
  ): ContextCompactionResult;
  history(): readonly ContextMessage[];
}

export const IAgentContextMemoryService = createDecorator<IAgentContextMemoryService>(
  'agentContextMemoryService',
);
