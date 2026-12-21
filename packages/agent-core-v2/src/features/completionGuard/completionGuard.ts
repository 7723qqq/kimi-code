import { createDecorator } from '#/_base/di/instantiation';
import type {
  StepStartingDecision,
  StepStartingEvent,
  StepStoppingEvent,
  StepStoppingVerdict,
} from '@moonshot-ai/core/loop/contract/hook';

import type {
  AdaptiveModelStats,
  AdaptivePolicyOverrides,
  FactCard,
  HandoffBundle,
} from '#/features/returnShaping/types';
import type { CompletionGuardMode } from './completionGuardConfig';
import type { ExecutionLedgerSnapshot } from './ledger';

export interface CompletionGuardDiagnostics {
  readonly active: boolean;
  readonly mode: CompletionGuardMode;
  readonly provider: string;
  readonly model: string;
  readonly downgradedToMsgOnly: boolean;
  readonly prefillDisabled: boolean;
  readonly intercepts: number;
  readonly escalations: number;
  readonly proactiveCheckpoints: number;
  readonly compactionRehydrations: number;
  readonly hostVerifyInjections: number;
  readonly quarantinedCount: number;
  readonly recipeCount: number;
  readonly stateFile: string | undefined;
  readonly ledger: ExecutionLedgerSnapshot;
  readonly modelStats: AdaptiveModelStats | undefined;
  readonly adaptivePolicy: AdaptivePolicyOverrides;
  readonly recentFactCards: readonly FactCard[];
}

export const ICompletionGuardService = createDecorator<ICompletionGuardService>(
  'completionGuardService',
);

export interface ICompletionGuardService {
  readonly _serviceBrand: undefined;

  onStepStopping(
    event: StepStoppingEvent,
    signal: AbortSignal,
  ): Promise<StepStoppingVerdict | undefined>;

  onStepStarting(event: StepStartingEvent): StepStartingDecision | undefined;

  clearTurn(turnId: number): void;

  getDiagnostics(): CompletionGuardDiagnostics;

  exportLedgerSnapshot(): ExecutionLedgerSnapshot;

  restoreLedgerSnapshot(snapshot: ExecutionLedgerSnapshot): void;

  buildHandoffBundle(cue?: string): HandoffBundle;
}
