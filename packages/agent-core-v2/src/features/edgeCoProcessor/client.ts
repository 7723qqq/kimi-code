import { sanitizeBoundaryTags, verifySourceRefs } from './grounding';
import {
  createNativeEdgeCoProcessorClient,
  getInProcessEdgeNativeRuntime,
} from './nativeRuntime';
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
const DEFAULT_FAILURE_THRESHOLD = 3;
const DEFAULT_COOLDOWN_MS = 30_000;
const DEFAULT_MAX_TOKENS = 256;

export interface EdgeClientDeps {
  readonly fetchImpl?: typeof fetch;
  readonly now?: () => number;
}

interface CompletionProbabilityItem {
  readonly token?: string;
  readonly logprob?: number;
}

interface LlamaCompletionResponse {
  readonly completion_probabilities?: readonly {
    readonly top_logprobs?: readonly CompletionProbabilityItem[];
  }[];
}

interface ChatCompletionResponse {
  readonly choices?: readonly {
    readonly message?: {
      readonly content?: string;
    };
  }[];
}

function formatSparkNoThink(system: string, user: string): string {
  return (
    `${SPARK_BOS}<|System|>\nyou are a helpful assistant.\n\n${sanitizeBoundaryTags(system)}${SPARK_EOS}` +
    `${SPARK_BOS}<|User|>${sanitizeBoundaryTags(user)}${SPARK_EOS}` +
    `${SPARK_BOS}<|Bot|></think>`
  );
}

function softmaxScaled(logits: readonly number[], temperatureScale: number): readonly number[] {
  const denom = Math.max(temperatureScale, 1e-4);
  const scaled = logits.map((value) => value / denom);
  const maxVal = Math.max(...scaled);
  const exps = scaled.map((value) => Math.exp(value - maxVal));
  const total = exps.reduce((sum, value) => sum + value, 0);
  return exps.map((value) => value / total);
}

function extractOptionLogits(
  response: LlamaCompletionResponse,
  labels: readonly string[],
): readonly number[] {
  const top = response.completion_probabilities?.[0]?.top_logprobs ?? [];
  const found = new Map<string, number>();
  for (const item of top) {
    const token = item.token;
    const logprob = item.logprob;
    if (token === undefined || logprob === undefined) continue;
    if (labels.includes(token) && !found.has(token)) {
      found.set(token, logprob);
    }
  }
  if (found.size === 0) return labels.map(() => -20);
  const floor = Math.min(...found.values()) - 12;
  return labels.map((label) => found.get(label) ?? floor);
}

function argmax(values: readonly number[]): number {
  let bestIndex = 0;
  let bestValue = values[0] ?? -Infinity;
  for (let i = 1; i < values.length; i += 1) {
    const current = values[i] ?? -Infinity;
    if (current > bestValue) {
      bestValue = current;
      bestIndex = i;
    }
  }
  return bestIndex;
}

function buildHeaders(apiKey: string): Record<string, string> {
  const headers: Record<string, string> = { 'content-type': 'application/json' };
  if (apiKey.length > 0) headers['authorization'] = `Bearer ${apiKey}`;
  return headers;
}

function readSourceRefsFromValue(raw: unknown): readonly string[] {
  if (typeof raw !== 'object' || raw === null) return [];
  const record = raw as Record<string, unknown>;
  const value = record['sourceRefs'];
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

export function createHttpEdgeCoProcessorClient(
  options: EdgeCoProcessorOptions,
  deps: EdgeClientDeps = {},
): IEdgeCoProcessorClient {
  if (options.mode === 'native') {
    const nativeRuntime = getInProcessEdgeNativeRuntime();
    if (nativeRuntime !== undefined) {
      return createNativeEdgeCoProcessorClient(nativeRuntime, options);
    }
  }
  const fetchFn = deps.fetchImpl ?? globalThis.fetch;
  const now = deps.now ?? (() => Date.now());
  const headers = buildHeaders(options.apiKey);
  const failureThreshold = options.circuitFailureThreshold ?? DEFAULT_FAILURE_THRESHOLD;
  const cooldownMs = options.circuitCooldownMs ?? DEFAULT_COOLDOWN_MS;
  let consecutiveFailures = 0;
  let circuitOpenUntil = 0;

  function ensureCircuitClosed(): void {
    if (now() < circuitOpenUntil) {
      throw new Error('edge coprocessor circuit breaker is open');
    }
  }

  function recordSuccess(): void {
    consecutiveFailures = 0;
    circuitOpenUntil = 0;
  }

  function recordFailure(): void {
    consecutiveFailures += 1;
    if (consecutiveFailures >= failureThreshold) {
      circuitOpenUntil = now() + cooldownMs;
    }
  }

  async function postJson<T>(path: string, body: unknown, timeoutMs: number): Promise<T> {
    ensureCircuitClosed();
    try {
      const response = await fetchFn(`${options.baseUrl}${path}`, {
        method: 'POST',
        headers,
        body: JSON.stringify(body),
        signal: AbortSignal.timeout(timeoutMs),
      });
      if (!response.ok) {
        throw new Error(`edge coprocessor request failed with status ${String(response.status)}`);
      }
      const data = (await response.json()) as T;
      recordSuccess();
      return data;
    } catch (error) {
      recordFailure();
      throw error;
    }
  }

  async function runCompletionLogits(
    system: string,
    user: string,
    labels: readonly string[],
  ): Promise<readonly number[]> {
    const prompt = formatSparkNoThink(system, user);
    const data = await postJson<LlamaCompletionResponse>(
      '/completion',
      {
        prompt,
        n_predict: 1,
        temperature: 0,
        n_probs: Math.max(64, labels.length * 8),
        cache_prompt: true,
      },
      options.decideTimeoutMs,
    );
    return extractOptionLogits(data, labels);
  }

  async function decideNoul(
    state: string,
    question: EdgeNoulQuestion,
  ): Promise<EdgeDecisionAnswer> {
    const falseToken = question.falseLabel ?? 'No';
    const trueToken = question.trueLabel ?? 'Yes';
    const fwdLogits = await runCompletionLogits(
      `Binary classifier. Output ${trueToken} or ${falseToken} only.`,
      `${state}\n${question.prompt}\nAnswer ${trueToken} or ${falseToken}.`,
      [falseToken, trueToken],
    );
    let combined = fwdLogits;
    if (options.debiasNoul) {
      const revLogits = await runCompletionLogits(
        `Binary classifier. Output ${falseToken} or ${trueToken} only.`,
        `${state}\n${question.prompt}\nAnswer ${falseToken} or ${trueToken}.`,
        [falseToken, trueToken],
      );
      combined = [
        0.5 * ((fwdLogits[0] ?? -20) + (revLogits[0] ?? -20)),
        0.5 * ((fwdLogits[1] ?? -20) + (revLogits[1] ?? -20)),
      ];
    }
    const probs = softmaxScaled(combined, options.temperatureScale);
    const selected = argmax(probs);
    return {
      id: question.id,
      probs,
      selected,
      expectedScore: probs[1] ?? 0,
      confidence: probs[selected] ?? 0,
    };
  }

  async function decideChoice(
    state: string,
    question: EdgeChoiceQuestion,
  ): Promise<EdgeDecisionAnswer> {
    if (question.options.length === 0 || question.options.length > OPTION_LETTERS.length) {
      throw new Error(`choice question '${question.id}' must have 1..${String(OPTION_LETTERS.length)} options`);
    }
    const labels = OPTION_LETTERS.slice(0, question.options.length);
    const formatted = question.options
      .map((option, index) => `${labels[index]}) ${option}`)
      .join('\n');
    const logits = await runCompletionLogits(
      `Classifier. Output exactly one letter: ${labels.join(', ')}.`,
      `${state}\n${question.prompt}\n${formatted}\nAnswer with ${labels.join(', ')} only.`,
      labels,
    );
    const probs = softmaxScaled(logits, options.temperatureScale);
    const selected = argmax(probs);
    return {
      id: question.id,
      probs,
      selected,
      expectedScore: undefined,
      confidence: probs[selected] ?? 0,
    };
  }

  async function decideScore(
    state: string,
    question: EdgeScoreQuestion,
  ): Promise<EdgeDecisionAnswer> {
    if (question.levels.length === 0 || question.levels.length > OPTION_LETTERS.length) {
      throw new Error(`score question '${question.id}' must have 1..${String(OPTION_LETTERS.length)} levels`);
    }
    const labels = OPTION_LETTERS.slice(0, question.levels.length);
    const formatted = question.levels
      .map((level, index) => `${labels[index]}) ${level}`)
      .join('\n');
    const logits = await runCompletionLogits(
      `Scorer. Output exactly one letter: ${labels.join(', ')}.`,
      `${state}\n${question.prompt}\n${formatted}\nAnswer with ${labels.join(', ')} only.`,
      labels,
    );
    const probs = softmaxScaled(logits, options.temperatureScale);
    const selected = argmax(probs);
    const expectedScore = probs.reduce((sum, p, index) => sum + p * index, 0);
    return {
      id: question.id,
      probs,
      selected,
      expectedScore,
      confidence: probs[selected] ?? 0,
    };
  }

  async function decide(
    slot: EdgeTaskSlot,
    state: string,
    questions: readonly EdgeDecisionQuestion[],
  ): Promise<readonly EdgeDecisionAnswer[]> {
    if (questions.length === 0) return [];
    if (options.mode === 'sidecar') {
      const response = await postJson<{ readonly answers?: readonly EdgeDecisionAnswer[] }>(
        '/v1/decide',
        { slot, state: sanitizeBoundaryTags(state), questions },
        options.decideTimeoutMs,
      );
      return response.answers ?? [];
    }
    const results: EdgeDecisionAnswer[] = [];
    for (const question of questions) {
      if (question.kind === 'noul') {
        results.push(await decideNoul(state, question));
      } else if (question.kind === 'choice') {
        results.push(await decideChoice(state, question));
      } else {
        results.push(await decideScore(state, question));
      }
    }
    return results;
  }

  async function editShort<T>(
    slot: EdgeTaskSlot,
    request: EdgeShortEditRequest,
    validate?: (raw: unknown) => T,
  ): Promise<EdgeShortEditResult<T>> {
    const effectiveSchema = constrainSourceRefsSchema(request.schema, request.allowedSourceRefs);
    let rawText: string;
    if (options.mode === 'sidecar') {
      const response = await postJson<{ readonly content?: string }>(
        '/v1/edit/short',
        {
          slot,
          system: sanitizeBoundaryTags(request.system),
          state: sanitizeBoundaryTags(request.state),
          prompt: sanitizeBoundaryTags(request.prompt),
          schema: effectiveSchema,
          maxTokens: request.maxTokens ?? DEFAULT_MAX_TOKENS,
          temperature: request.temperature ?? 0,
        },
        options.editTimeoutMs,
      );
      rawText = response.content ?? '';
    } else {
      const response = await postJson<ChatCompletionResponse>(
        '/v1/chat/completions',
        {
          model: options.model,
          messages: [
            { role: 'system', content: sanitizeBoundaryTags(request.system) },
            {
              role: 'user',
              content: sanitizeBoundaryTags(`${request.state}\n${request.prompt}`),
            },
          ],
          temperature: request.temperature ?? 0,
          max_tokens: request.maxTokens ?? DEFAULT_MAX_TOKENS,
          chat_template_kwargs: { enable_thinking: false },
          response_format: {
            type: 'json_schema',
            json_schema: {
              name: request.schemaName ?? 'edge_edit',
              strict: true,
              schema: effectiveSchema,
            },
          },
        },
        options.editTimeoutMs,
      );
      rawText = response.choices?.[0]?.message?.content ?? '';
    }
    const parsed: unknown = JSON.parse(rawText);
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
