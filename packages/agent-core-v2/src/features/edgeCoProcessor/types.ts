export type EdgeCoreSlot = 'core' | `core:${string}`;

export type EdgeLangSlot = `lang:${string}`;

export type EdgeTaskSlot =
  | 'memory'
  | 'micro-review'
  | 'thought-edit'
  | `project-style:${string}`;

export type EdgeModuleSlot = EdgeCoreSlot | EdgeLangSlot | EdgeTaskSlot;

export interface EdgeNoulQuestion {
  readonly kind: 'noul';
  readonly id: string;
  readonly prompt: string;
  readonly falseLabel?: string;
  readonly trueLabel?: string;
}

export interface EdgeChoiceQuestion {
  readonly kind: 'choice';
  readonly id: string;
  readonly prompt: string;
  readonly options: readonly string[];
}

export interface EdgeScoreQuestion {
  readonly kind: 'score';
  readonly id: string;
  readonly prompt: string;
  readonly levels: readonly string[];
}

export type EdgeDecisionQuestion = EdgeNoulQuestion | EdgeChoiceQuestion | EdgeScoreQuestion;

export interface EdgeDecisionAnswer {
  readonly id: string;
  readonly probs: readonly number[];
  readonly selected: number | undefined;
  readonly expectedScore: number | undefined;
  readonly confidence: number;
}

export interface EdgeShortEditRequest {
  readonly system: string;
  readonly state: string;
  readonly prompt: string;
  readonly schema: Readonly<Record<string, unknown>>;
  readonly schemaName?: string;
  readonly allowedSourceRefs?: readonly string[];
  readonly maxTokens?: number;
  readonly temperature?: number;
}

export interface EdgeShortEditResult<T> {
  readonly value: T;
  readonly verifiedSourceRefs: readonly string[];
  readonly rejectedSourceRefs: readonly string[];
}

export type EdgeBackendMode = 'llama-server' | 'sidecar' | 'native';

export interface EdgeCoProcessorOptions {
  readonly enabled: boolean;
  readonly baseUrl: string;
  readonly apiKey: string;
  readonly model: string;
  readonly mode: EdgeBackendMode;
  readonly decideTimeoutMs: number;
  readonly editTimeoutMs: number;
  readonly temperatureScale: number;
  readonly debiasNoul: boolean;
  readonly circuitFailureThreshold?: number;
  readonly circuitCooldownMs?: number;
}

export interface IEdgeCoProcessorClient {
  decide(
    slot: EdgeTaskSlot,
    state: string,
    questions: readonly EdgeDecisionQuestion[],
  ): Promise<readonly EdgeDecisionAnswer[]>;
  editShort<T>(
    slot: EdgeTaskSlot,
    request: EdgeShortEditRequest,
    validate?: (raw: unknown) => T,
  ): Promise<EdgeShortEditResult<T>>;
}
