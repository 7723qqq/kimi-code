import { sanitizeBoundaryTags, verifySourceRefs } from './grounding';
import {
  constrainSourceRefsSchema,
  DEFAULT_EDGE_MAX_TOKENS,
  formatSparkNoThink,
  OPTION_LETTERS,
  readSourceRefsFromValue,
} from './protocol';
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

export interface NativePointerResult {
  readonly scores: readonly number[];
  readonly probs: readonly number[];
  readonly selected: number;
  readonly confidence: number;
  readonly temperature: number;
  readonly calls: number;
  readonly prefixHits: number;
}

export interface NativePromptSegment {
  readonly kind: 'control' | 'literal';
  readonly text: string;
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
  readonly guardTemperature?: number;
  risk(text: string): Promise<NativeRiskVerdict | undefined>;
  embed(texts: readonly string[]): Promise<readonly (readonly number[])[]>;
  rerank(query: string, documents: readonly string[]): Promise<readonly number[]>;
  visionOcr?(input: { readonly imageBase64?: string; readonly imageUrl?: string }): Promise<{
    readonly sha256: string;
    readonly ocrText: string;
    readonly elapsedMs: number;
  }>;
  ensureGpuStarted(): Promise<void>;
  ensureSparkModelStarted?(model?: string): Promise<boolean>;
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
  gpuStopIfIdle?(idleMs: number): Promise<boolean>;
  sparkStart?(options: {
    readonly model: string;
    readonly draftModel: string;
    readonly tokenizer: string;
    readonly contextSize?: number;
    readonly mergeLora?: string;
    readonly mergeLoraScale?: number;
    readonly impPath?: string;
  }): Promise<{
    readonly pid: number;
    readonly spark: {
      readonly running: true;
      readonly maxCtx: number;
      readonly calls: number;
      readonly quant?: string;
    };
  }>;
  sparkStop?(): Promise<{
    readonly pid: number;
    readonly spark: { readonly running: false };
  }>;
  sparkClearCache?(): Promise<{
    readonly cleared: boolean;
    readonly cachedTokens: number;
  }>;
  sparkLoadLora?(name: string, path: string): Promise<readonly string[]>;
  sparkLoadPointerHead?(name: string, path: string): Promise<readonly string[]>;
  sparkSetLoras?(adapters: readonly NativeLoraSpec[]): Promise<{
    readonly active: number;
    readonly switchMs: number;
  }>;
  sparkSetLoraRoute?(
    name: string,
    routeEarlyId: number,
  ): Promise<{
    readonly name: string;
    readonly routeEarlyId: number;
  }>;
  sparkLogits?(
    prompt: string,
    loras?: readonly NativeLoraSpec[],
  ): Promise<readonly number[]>;
  sparkDecide?(
    prompt: string,
    candidates: readonly string[],
    temperatureScale?: number,
    loras?: readonly NativeLoraSpec[],
    segments?: readonly NativePromptSegment[],
  ): Promise<NativeDecideResult>;
  sparkDecidePointer?(
    head: string,
    state: string,
    prompt: string,
    options: readonly string[],
    loras?: readonly NativeLoraSpec[],
  ): Promise<NativePointerResult>;
  sparkDecideNoul?(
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
  sparkGenerate?(
    prompt: string,
    options?: {
      readonly segments?: readonly NativePromptSegment[];
      readonly maxTokens?: number;
      readonly temperature?: number;
      readonly topP?: number;
      readonly confThresh?: number;
      readonly loopEscape?: boolean;
      readonly escapeTemp?: number;
      readonly escapeBurst?: number;
      readonly repeatPenalty?: number;
      readonly grammar?: string;
      readonly grammarRoot?: string;
      readonly langVocab?: string;
      readonly stream?: boolean;
      readonly loras?: readonly NativeLoraSpec[];
    },
  ): Promise<{
    readonly text: string;
    readonly tokens: number;
    readonly wallMs: number;
    readonly tps: number;
    readonly stopReason: string;
    readonly steps: number;
    readonly drafted: number;
    readonly accepted: number;
    readonly m4Steps: number;
    readonly loopEscapes: number;
    readonly draftMs: number;
    readonly verifyMs: number;
    readonly injectMs: number;
    readonly prefillMs: number;
    readonly prefixReusedTokens?: number;
    readonly prefixCacheHit?: boolean;
    readonly calls: number;
  }>;
  streamPoll?(): Promise<{
    readonly chunks: readonly {
      readonly t_ms: number;
      readonly tok: number;
      readonly acc: number;
      readonly text: string;
    }[];
    readonly done: boolean;
  }>;
  stop(): Promise<void>;
}

export function getInProcessEdgeNativeRuntime(): InProcessEdgeNativeRuntime | undefined {
  return (globalThis as typeof globalThis & {
    [EDGE_NATIVE_RUNTIME_GLOBAL]?: InProcessEdgeNativeRuntime;
  })[EDGE_NATIVE_RUNTIME_GLOBAL];
}

export function formatNativeSparkPrompt(system: string, user: string): string {
  return formatSparkNoThink(system, user);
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
    if ('const' in node) {
      return allocRule('const', gbnfStringLiteral(JSON.stringify(node['const'])));
    }
    const variants = Array.isArray(node['anyOf'])
      ? node['anyOf']
      : Array.isArray(node['oneOf'])
        ? node['oneOf']
        : undefined;
    if (variants !== undefined && variants.length > 0) {
      const alts = variants
        .filter((item): item is Readonly<Record<string, unknown>> => typeof item === 'object' && item !== null)
        .map((item) => compile(item));
      if (alts.length > 0) return allocRule('union', `(${alts.join(' | ')})`);
    }
    const enumVals = node['enum'];
    if (Array.isArray(enumVals) && enumVals.length > 0) {
      const alts = enumVals.map((val) => gbnfStringLiteral(JSON.stringify(val)));
      return allocRule('enum', `(${alts.join(' | ')})`);
    }
    const kind = node['type'];
    if (Array.isArray(kind) && kind.length > 0) {
      const alts = kind
        .filter((entry): entry is string => typeof entry === 'string')
        .map((entry) => compile({ ...node, type: entry }));
      if (alts.length > 0) return allocRule('type', `(${alts.join(' | ')})`);
    }
    if (kind === 'string') return 'string';
    if (kind === 'boolean') return 'boolean';
    if (kind === 'integer') return 'integer';
    if (kind === 'number') return 'number';
    if (kind === 'null') return 'null';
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
      const allKeys = Object.keys(propRecord);
      if (allKeys.length === 0) return 'object';
      const reqList = Array.isArray(node['required'])
        ? node['required'].filter((x): x is string => typeof x === 'string' && x in propRecord)
        : allKeys;
      const reqSet = new Set(reqList);
      const optKeys = allKeys.filter((key) => !reqSet.has(key));
      const compileMember = (key: string): string => {
        const value = propRecord[key] ?? { type: 'string' };
        const valRule = compile(value);
        return `${gbnfStringLiteral(JSON.stringify(key))} ws ":" ws ${valRule}`;
      };
      const reqParts = reqList.map((key) => compileMember(key));
      const optParts = optKeys.map((key) => compileMember(key));
      if (optParts.length === 0) {
        return allocRule('obj', `"{" ws ${reqParts.join(' ws "," ws ')} ws "}"`);
      }
      if (reqParts.length > 0) {
        const suffix = optParts.map((part) => `(ws "," ws ${part})?`).join(' ');
        return allocRule('obj', `"{" ws ${reqParts.join(' ws "," ws ')} ${suffix} ws "}"`);
      }
      const optionalBody = optParts
        .map((part, idx) => {
          const rest = optParts.slice(idx + 1).map((next) => `(ws "," ws ${next})?`).join(' ');
          return rest.length > 0 ? `(${part} ${rest})` : part;
        })
        .join(' | ');
      return allocRule('obj', `"{" ws (${optionalBody})? ws "}"`);
    }
    return 'string';
  };

  const rootRef = compile(schema);
  return [
    `root ::= ${rootRef}`,
    ...rules,
    'ws ::= [ \\t\\n\\r]*',
    'string ::= "\\"" ([^"\\\\\\x00-\\x1F] | "\\\\" (["\\\\/bfnrt] | "u" [0-9a-fA-F]{4}))* "\\""',
    'boolean ::= "true" | "false"',
    'null ::= "null"',
    'integer ::= "-"? ([0-9] | [1-9] [0-9]*)',
    'number ::= "-"? ([0-9] | [1-9] [0-9]*) ("." [0-9]+)? ([eE] [+-]? [0-9]+)?',
    'object ::= "{" ws (string ws ":" ws string (ws "," ws string ws ":" ws string)*)? ws "}"',
  ].join('\n');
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
      expectedScore: result.probs[1] ?? 0,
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
    const safeState = sanitizeBoundaryTags(state);
    const safePrompt = sanitizeBoundaryTags(question.prompt);
    const safeFormatted = sanitizeBoundaryTags(formatted);
    const prompt = formatNativeSparkPrompt(
      `Classifier. Output exactly one letter: ${labels.join(', ')}.`,
      `${safeState}\n${safePrompt}\n${safeFormatted}\nAnswer with ${labels.join(', ')} only.`,
    );
    const result =
      runtime.sparkDecide !== undefined
        ? await runtime.sparkDecide(
            prompt,
            labels,
            options.temperatureScale,
            undefined,
            [
              { kind: 'control', text: '<｜start▁of▁sentence｜>' },
              { kind: 'control', text: '<|System|>' },
              { kind: 'literal', text: `\nyou are a helpful assistant.\n\nClassifier. Output exactly one letter: ${labels.join(', ')}.` },
              { kind: 'control', text: '<｜end▁of▁sentence｜>' },
              { kind: 'control', text: '<｜start▁of▁sentence｜>' },
              { kind: 'control', text: '<|User|>' },
              { kind: 'literal', text: `${state}\n${question.prompt}\n${formatted}\nAnswer with ${labels.join(', ')} only.` },
              { kind: 'control', text: '<｜end▁of▁sentence｜>' },
              { kind: 'control', text: '<｜start▁of▁sentence｜>' },
              { kind: 'control', text: '<|Bot|>' },
              { kind: 'control', text: '</think>' },
            ],
          )
        : await runtime.gpuDecide(prompt, labels, options.temperatureScale);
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
    const safeState = sanitizeBoundaryTags(state);
    const safePrompt = sanitizeBoundaryTags(question.prompt);
    const safeFormatted = sanitizeBoundaryTags(formatted);
    const prompt = formatNativeSparkPrompt(
      `Scorer. Output exactly one letter: ${labels.join(', ')}.`,
      `${safeState}\n${safePrompt}\n${safeFormatted}\nAnswer with ${labels.join(', ')} only.`,
    );
    const result =
      runtime.sparkDecide !== undefined
        ? await runtime.sparkDecide(
            prompt,
            labels,
            options.temperatureScale,
            undefined,
            [
              { kind: 'control', text: '<｜start▁of▁sentence｜>' },
              { kind: 'control', text: '<|System|>' },
              { kind: 'literal', text: `\nyou are a helpful assistant.\n\nScorer. Output exactly one letter: ${labels.join(', ')}.` },
              { kind: 'control', text: '<｜end▁of▁sentence｜>' },
              { kind: 'control', text: '<｜start▁of▁sentence｜>' },
              { kind: 'control', text: '<|User|>' },
              { kind: 'literal', text: `${state}\n${question.prompt}\n${formatted}\nAnswer with ${labels.join(', ')} only.` },
              { kind: 'control', text: '<｜end▁of▁sentence｜>' },
              { kind: 'control', text: '<｜start▁of▁sentence｜>' },
              { kind: 'control', text: '<|Bot|>' },
              { kind: 'control', text: '</think>' },
            ],
          )
        : await runtime.gpuDecide(prompt, labels, options.temperatureScale);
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
      maxTokens: request.maxTokens ?? DEFAULT_EDGE_MAX_TOKENS,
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
