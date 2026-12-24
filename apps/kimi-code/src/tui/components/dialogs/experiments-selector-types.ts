import type {
  BetaMasterSwitchState,
  ExperimentalFeatureState,
} from '@moonshot-ai/kimi-code-sdk/lite';

export interface ExperimentalFeatureDraftChange {
  readonly id: string;
  readonly enabled: boolean;
}

export interface ExperimentsSelectorOptions {
  readonly features: readonly ExperimentalFeatureState[];
  readonly betaState?: BetaMasterSwitchState;
  readonly onApply: (changes: readonly ExperimentalFeatureDraftChange[]) => void;
  readonly onCancel: () => void;
  readonly terminalRows?: () => number;
}
