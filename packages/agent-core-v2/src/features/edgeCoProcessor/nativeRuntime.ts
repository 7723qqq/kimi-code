import { sanitizeBoundaryTags, verifySourceRefs } from './grounding';
import type {
  EdgeChoiceQuestion,
  EdgeCoProcessorOptions,
  EdgeDecisionAnswer,
  EdgeDecisionQuestion,
  EdgeNoulQuestion,
  EdgeScoreQuestion,
  EdgeShortEditRequest,
  EdgeShortEditResult,
  EdgeTaskSlot,
  IEdgeCoProcessorClient,
} from './types';

const SPARK_BOS = '<｜start▁of▁sentence｜>';
const SPARK_EOS = '<｜end▁of▁sentence｜>';
const OPTION_LETTERS = ['A', 'B', 'C', 'D', 'E', 'F', 'G', 'H'] as const;
const DEFAULT_MAX_TOKENS = 256;

export const EDGE_NATIVE_RUNTIME_GLOBAL = '__KIMI_CODE_EDGE_NATIVE_RUNTIME__';

export interface NativeRiskVerdict {
  readonly risky: boolean;
  readonly riskProb: number;
  readonly supersedeProb: number;
  readonly loopProb: number;
  readonly route: string;
  readonly elapsedMs: number;
}

export interface NativeDecideResult {
  readonly logits: readonly number[];
  readonly probs: readonly number[];
  readonly selected: number;
  readonly confidence: number;
}

export interface NativeNoulResult {
  readonly probs: readonly number[];
  readonly selected: number;
  readonly confidence: number;
}

export interface NativeLoraSpec {
  readonly name: string;
  readonly scale?: number;
}

export interface NativeGenerateResult {
  readonly text: string;
  readonly tokens: number;
  readonly elapsedMs: number;
}

export interface InProcessEdgeNativeRuntime {
  risk(text: string): Promise<NativeRiskVerdict | undefined>;
  embed(texts: readonly string[]): Promise<readonly (readonly number[])[]>;
  rerank(query: string, documents: readonly string[]): Promise<readonly number[]>;
  ensureGpuStarted(): Promise<void>;
  gpuLoadLora?(name: string, path: string): Promise<readonly string[]>;
  gpuSetLoras?(adapters: readonly NativeLoraSpec[]): Promise<{
    readonly active: number;
    readonly switchMs: number;
  }>;
  gpuDecide(
    prompt: string,
    candidates: readonly string[],
    temperatureScale?: number,
    loras?: readonly NativeLoraSpec[],
  ): Promise<NativeDecideResult>;
  gpuDecideNoul(
    state: string,
    prompt: string,
    options?: {
      readonly falseLabel?: string;
      readonly trueLabel?: string;
      readonly temperatureScale?: number;
      readonly debias?: boolean;
      readonly loras?: readonly NativeLoraSpec[];
    },
  ): Promise<NativeNoulResult>;
  gpuGenerate(
    prompt: string,
    options?: {
      readonly maxTokens?: number;
      readonly grammar?: string;
      readonly grammarRoot?: string;
      readonly loras?: readonly NativeLoraSpec[];
    },
  ): Promise<NativeGenerateResult>;
  stop(): Promise<void>;
}

export function getInProcessEdgeNativeRuntime(): InProcessEdgeNativeRuntime | undefined {
  return (globalThis as typeof globalThis & {
    [EDGE_NATIVE_RUNTIME_GLOBAL]?: InProcessEdgeNativeRuntime;
  })[EDGE_NATIVE_RUNTIME_GLOBAL];
}

export function formatNativeSparkPrompt(system: string, user: string): string {
  return (
    `${SPARK_BOS}<|System|>\nyou are a helpful assistant.\n\n${sanitizeBoundaryTags(system)}${SPARK_EOS}` +
    `${SPARK_BOS}<|User|>${sanitizeBoundaryTags(user)}${SPARK_EOS}` +
    `${SPARK_BOS}<|Bot|></think>`
  );
}

function gbnfStringLiteral(raw: string): string {
  return `"${raw.replaceAll('\\', '\\\\').replaceAll('"', '\\"').replaceAll('\n', '\\n').replaceAll('\r', '\\r')}"`;
}

export function jsonSchemaToGbnf(schema: Readonly<Record<string, unknown>>): string {
  const rules: string[] = [];
  let seq = 0;

  const allocRule = (prefix: string, body: string): string => {
    seq += 1;
    const name = `${prefix}-${String(seq)}`;
    rules.push(`${name} ::= ${body}`);
    return name;
  };

  const compile = (node: Readonly<Record<string, unknown>>): string => {
    const enumVals = node['enum'];
    if (Array.isArray(enumVals) && enumVals.length > 0) {
      const alts = enumVals.map((val) => gbnfStringLiteral(JSON.stringify(val)));
      return allocRule('enum', `(${alts.join(' | ')})`);
    }
    const kind = node['type'];
    if (kind === 'string') return 'string';
    if (kind === 'boolean') return 'boolean';
    if (kind === 'integer') return 'integer';
    if (kind === 'number') return 'number';
    if (kind === 'array') {
      const rawItems = node['items'];
      const itemRule =
        typeof rawItems === 'object' && rawItems !== null
          ? compile(rawItems as Readonly<Record<string, unknown>>)
          : 'string';
      const minItems = typeof node['minItems'] === 'number' ? node['minItems'] : 0;
      if (minItems >= 1) {
        return allocRule('arr', `"[" ws ${itemRule} (ws "," ws ${itemRule})* ws "]"`);
      }
      return allocRule('arr', `"[" ws (${itemRule} (ws "," ws ${itemRule})*)? ws "]"`);
    }
    if (kind === 'object') {
      const props = node['properties'];
      if (typeof props !== 'object' || props === null) return 'object';
      const propRecord = props as Record<string, Readonly<Record<string, unknown>> | undefined>;
      const req = Array.isArray(node['required'])
        ? node['required'].filter((x): x is string => typeof x === 'string')
        : Object.keys(propRecord);
      const keys = req.filter((key) => key in propRecord);
      if (keys.length === 0) return 'object';
      const parts: string[] = [];
      for (const key of keys) {
        const value = propRecord[key];
        if (value === undefined) continue;
        const valRule = compile(value);
        const keyLit = gbnfStringLiteral(JSON.stringify(key));
        parts.push(`${keyLit} ws ":" ws ${valRule}`);
      }
      return allocRule('obj', `"{" ws ${parts.join(' ws "," ws ')} ws "}"`);
    }
    return 'string';
  };

  const rootRef = compile(schema);
  return [
    `root ::= ${rootRef}`,
    ...rules,
    'ws ::= [ \\t\\n\\r]*',
    'string ::= "\\"" ([^"\\\\] | "\\\\" (["\\\\/bfnrt] | "u" [0-9a-fA-F]{4}))* "\\""',
    'boolean ::= "true" | "false"',
    'integer ::= "-"? ([0-9] | [1-9] [0-9]*)',
    'number ::= "-"? ([0-9] | [1-9] [0-9]*) ("." [0-9]+)? ([eE] [+-]? [0-9]+)?',
    'object ::= "{" ws (string ws ":" ws string (ws "," ws string ws ":" ws string)*)? ws "}"',
  ].join('\n');
}

function readSourceRefsFromValue(raw: unknown): readonly string[] {
  if (typeof raw !== 'object' || raw === null) return [];
  const value = (raw as Record<string, unknown>)['sourceRefs'];
  if (!Array.isArray(value)) return [];
  return value.filter((item): item is string => typeof item === 'string');
}

function constrainSourceRefsSchema(
  schema: Readonly<Record<string, unknown>>,
  allowedSourceRefs: readonly string[] | undefined,
): Readonly<Record<string, unknown>> {
  if (allowedSourceRefs === undefined || allowedSourceRefs.length === 0) return schema;
  const props = schema['properties'];
  if (typeof props !== 'object' || props === null) return schema;
  const propRecord = props as Record<string, unknown>;
  if (!('sourceRefs' in propRecord)) return schema;
  return {
    ...schema,
    properties: {
      ...propRecord,
      sourceRefs: {
        type: 'array',
        items: { type: 'string', enum: [...allowedSourceRefs] },
        minItems: 1,
      },
    },
  };
}

export function createNativeEdgeCoProcessorClient(
  runtime: InProcessEdgeNativeRuntime,
  options: EdgeCoProcessorOptions,
): IEdgeCoProcessorClient {
  async function decideNoul(
    state: string,
    question: EdgeNoulQuestion,
  ): Promise<EdgeDecisionAnswer> {
    const result = await runtime.gpuDecideNoul(sanitizeBoundaryTags(state), sanitizeBoundaryTags(question.prompt), {
      falseLabel: question.falseLabel ?? 'No',
      trueLabel: question.trueLabel ?? 'Yes',
      temperatureScale: options.temperatureScale,
      debias: options.debiasNoul,
    });
    return {
      id: question.id,
      probs: result.probs,
      selected: result.selected,
      expectedScore: undefined,
      confidence: result.confidence,
    };
  }

  async function decideChoice(
    state: string,
    question: EdgeChoiceQuestion,
  ): Promise<EdgeDecisionAnswer> {
    const labels = OPTION_LETTERS.slice(0, question.options.length);
    const formatted = question.options
      .map((option, index) => `${labels[index]}) ${option}`)
      .join('\n');
    const prompt = formatNativeSparkPrompt(
      `Classifier. Output exactly one letter: ${labels.join(', ')}.`,
      `${state}\n${question.prompt}\n${formatted}\nAnswer with ${labels.join(', ')} only.`,
    );
    const result = await runtime.gpuDecide(prompt, labels, options.temperatureScale);
    return {
      id: question.id,
      probs: result.probs,
      selected: result.selected,
      expectedScore: undefined,
      confidence: result.confidence,
    };
  }

  async function decideScore(
    state: string,
    question: EdgeScoreQuestion,
  ): Promise<EdgeDecisionAnswer> {
    const labels = OPTION_LETTERS.slice(0, question.levels.length);
    const formatted = question.levels
      .map((level, index) => `${labels[index]}) ${level}`)
      .join('\n');
    const prompt = formatNativeSparkPrompt(
      `Scorer. Output exactly one letter: ${labels.join(', ')}.`,
      `${state}\n${question.prompt}\n${formatted}\nAnswer with ${labels.join(', ')} only.`,
    );
    const result = await runtime.gpuDecide(prompt, labels, options.temperatureScale);
    const expectedScore = result.probs.reduce((sum, p, index) => sum + p * index, 0);
    return {
      id: question.id,
      probs: result.probs,
      selected: result.selected,
      expectedScore,
      confidence: result.confidence,
    };
  }

  async function decide(
    slot: EdgeTaskSlot,
    state: string,
    questions: readonly EdgeDecisionQuestion[],
  ): Promise<readonly EdgeDecisionAnswer[]> {
    if (slot.trim().length === 0) throw new Error('Edge task slot must not be empty');
    if (questions.length === 0) return [];
    await runtime.ensureGpuStarted();
    const answers: EdgeDecisionAnswer[] = [];
    for (const question of questions) {
      if (question.kind === 'noul') {
        answers.push(await decideNoul(state, question));
      } else if (question.kind === 'choice') {
        answers.push(await decideChoice(state, question));
      } else {
        answers.push(await decideScore(state, question));
      }
    }
    return answers;
  }

  async function editShort<T>(
    slot: EdgeTaskSlot,
    request: EdgeShortEditRequest,
    validate?: (raw: unknown) => T,
  ): Promise<EdgeShortEditResult<T>> {
    if (slot.trim().length === 0) throw new Error('Edge task slot must not be empty');
    await runtime.ensureGpuStarted();
    const effectiveSchema = constrainSourceRefsSchema(request.schema, request.allowedSourceRefs);
    const grammar = jsonSchemaToGbnf(effectiveSchema);
    const prompt = formatNativeSparkPrompt(
      request.system,
      `${request.state}\n${request.prompt}`,
    );
    const generated = await runtime.gpuGenerate(prompt, {
      maxTokens: request.maxTokens ?? DEFAULT_MAX_TOKENS,
      grammar,
      grammarRoot: 'root',
    });
    const parsed: unknown = JSON.parse(generated.text);
    const candidateRefs = readSourceRefsFromValue(parsed);
    let verifiedSourceRefs: readonly string[] = candidateRefs;
    let rejectedSourceRefs: readonly string[] = [];
    if (request.allowedSourceRefs !== undefined) {
      const checked = verifySourceRefs(candidateRefs, request.allowedSourceRefs);
      verifiedSourceRefs = checked.verified;
      rejectedSourceRefs = checked.rejected;
      if (rejectedSourceRefs.length > 0) {
        throw new Error(
          `edge coprocessor emitted ungrounded sourceRefs: ${rejectedSourceRefs.join(', ')}`,
        );
      }
    }
    const value = validate !== undefined ? validate(parsed) : (parsed as T);
    return { value, verifiedSourceRefs, rejectedSourceRefs };
  }

  return { decide, editShort };
}
