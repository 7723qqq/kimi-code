import type { EdgeEnvReader } from '#/features/edgeCoProcessor/config';
import { sanitizeBoundaryTags, verifySourceRefs } from '#/features/edgeCoProcessor/grounding';
import {
  calibratedRisk,
  decideRisk,
  DEFECT_QUESTION,
  defectProbability,
  isProbability,
} from '#/features/edgeCoProcessor/riskGate';
import {
  formatNativeSparkPrompt,
  getInProcessEdgeNativeRuntime,
  jsonSchemaToGbnf,
} from '#/features/edgeCoProcessor/nativeRuntime';
import {
  constrainSourceRefsSchema,
  readSourceRefsFromValue,
} from '#/features/edgeCoProcessor/protocol';
import type { EdgeCoProcessorOptions } from '#/features/edgeCoProcessor/types';

export type EdgeGuardMode = 'off' | 'shadow' | 'warn' | 'block';

export const EDGE_GUARD_MODE_ENV = 'KIMI_CODE_COMPLETION_GUARD_EDGE_MODE';
export const EDGE_GUARD_WARN_CONF_ENV = 'KIMI_CODE_COMPLETION_GUARD_EDGE_WARN_CONF';
export const EDGE_GUARD_BLOCK_CONF_ENV = 'KIMI_CODE_COMPLETION_GUARD_EDGE_BLOCK_CONF';
export const NPU_RISK_GATE_URL_ENV = 'KIMI_CODE_NPU_RISK_GATE_URL';
export const DEFAULT_EDGE_GUARD_WARN_CONF = 0.85;
export const DEFAULT_EDGE_GUARD_BLOCK_CONF = 0.92;
export const DEFAULT_NPU_FAST_LOW = 0.05;
export const DEFAULT_NPU_FAST_HIGH = 0.95;
export const DEFAULT_SPIN_THINK_BUDGET = 1_200;
export const DEFAULT_EDGE_SUMMARY_TAIL_LINES = 10;
export const DEFAULT_EDGE_SUMMARY_TAIL_CHARS = 600;

export function formatVerifySummaryForEdge(
  command: string | undefined,
  exitCode: number | undefined,
  tail: string | undefined,
  refs: readonly string[],
  maxTailLines = DEFAULT_EDGE_SUMMARY_TAIL_LINES,
  maxTailChars = DEFAULT_EDGE_SUMMARY_TAIL_CHARS,
): string {
  const parts: string[] = [];
  if (command !== undefined && command.trim().length > 0) {
    parts.push(`Command (exit=${String(exitCode ?? 'unknown')}): ${command}`);
  }
  if (tail !== undefined && tail.length > 0) {
    const nonEmpty = tail
      .split(/\r?\n/)
      .map((line) => line.trimEnd())
      .filter((line) => line.trim().length > 0);
    if (nonEmpty.length > 0) {
      const keptLines = nonEmpty.slice(-Math.max(1, maxTailLines));
      let joined = keptLines.join('\n');
      if (joined.length > maxTailChars) {
        joined = joined.slice(-Math.max(1, maxTailChars));
      }
      parts.push(joined);
    }
  }
  for (const refPath of refs) {
    if (refPath.trim().length > 0) {
      parts.push(`File: ${refPath}`);
    }
  }
  return parts.join('\n');
}

export function resolveNpuRiskGateUrl(env: EdgeEnvReader): string | undefined {
  const explicit = env.getEnv(NPU_RISK_GATE_URL_ENV)?.trim();
  if (explicit !== undefined && explicit.length > 0) {
    return explicit.replace(/\/+$/, '');
  }
  const embedUrl = env.getEnv('KIMI_CODE_ASSOCIATIVE_MEMORY_EMBEDDINGS_URL')?.trim();
  if (embedUrl === undefined || embedUrl.length === 0) return undefined;
  if (!/^https?:\/\/(?:127\.0\.0\.1|localhost|\[::1\])(?::\d+)?\//i.test(`${embedUrl}/`)) {
    return undefined;
  }
  return embedUrl.replace(/\/+$/, '');
}

const VERIFY_SEG_START_RE =
  /^\s*(?:(?:cd|export|set|[A-Z_][A-Z0-9_]*=\S+)\s+\S*\s*)*(?:bun\s+test\b|bun\s+run\s+(?:test|typecheck|check|lint|build|check:[a-z0-9:_-]+|test:[a-z0-9:_-]+)\b|npm\s+(?:test|run\s+(?:test|lint|build|typecheck))\b|pnpm\s+(?:test|run\s+(?:test|lint|build|typecheck))\b|cargo\s+(?:test|check|build|clippy)\b|mvn\s+(?:test|verify|package)\b|gradle[w]?\s+(?:test|check|build)\b|pytest\b|python[0-9.]*\s+-m\s+(?:pytest|unittest)\b|node\s+--test\b|go\s+(?:test|vet|build)\b|(?:npx\s+)?(?:tsc|vitest|jest|mypy|ruff|eslint|oxlint)\b|ctest\b|dotnet\s+test\b|git\s+commit\b)/i;

const NON_VERIFY_SEG_START_RE =
  /^\s*(?:echo|printf|ls|cat|head|tail|sed|awk|grep|rg|find|git\s+(?:status|diff|log|show|branch|rev-parse)|rustc\s+--version|rustup\s+check|cargo\s+--version)\b/i;

const MASK_FLAG_RE =
  /(?:\|\|\s*true\b|\|\|\s*exit\s+0\b|;\s*true\b|--no-verify\b|--skip\b|--passWithNoTests\b|-DskipTests\b|2>\s*\/dev\/null|2>\s*\$null|-ErrorAction\s+SilentlyContinue)/i;

const TRAILING_TRUE_RE = /;\s*true\b/i;

function stripQuotedShellArgs(command: string): string {
  return command.replaceAll(/'[^']*'|"[^"]*"/g, '""');
}

export function detectMaskedVerifyCommand(command: string | undefined): boolean {
  if (command === undefined || command.trim().length === 0) return false;
  const unquoted = stripQuotedShellArgs(command);
  const segments = unquoted.split(/(?:&&|;|\r?\n)/);
  for (let i = 0; i < segments.length; i++) {
    const seg = segments[i]?.trim() ?? '';
    if (seg.length === 0) continue;
    const beforeOr = seg.split('||')[0]?.trim() ?? '';
    if (NON_VERIFY_SEG_START_RE.test(beforeOr)) continue;
    if (!VERIFY_SEG_START_RE.test(beforeOr)) continue;
    if (MASK_FLAG_RE.test(seg)) return true;
    const nextSeg = segments[i + 1]?.trim() ?? '';
    if (nextSeg === 'true' || TRAILING_TRUE_RE.test(`${seg}; ${nextSeg}`)) return true;
  }
  return false;
}

export function resolveEdgeGuardMode(env: EdgeEnvReader): EdgeGuardMode {
  const raw = env.getEnv(EDGE_GUARD_MODE_ENV)?.trim().toLowerCase();
  if (raw === 'shadow' || raw === 'warn' || raw === 'block') return raw;
  return 'off';
}

function parseConfidence(raw: string | undefined, fallback: number): number {
  if (raw === undefined || raw.trim().length === 0) return fallback;
  const value = Number(raw);
  if (!Number.isFinite(value) || value <= 0 || value > 1) return fallback;
  return value;
}

export function resolveEdgeGuardThresholds(env: EdgeEnvReader): {
  readonly warnConfidence: number;
  readonly blockConfidence: number;
} {
  return {
    warnConfidence: parseConfidence(
      env.getEnv(EDGE_GUARD_WARN_CONF_ENV),
      DEFAULT_EDGE_GUARD_WARN_CONF,
    ),
    blockConfidence: parseConfidence(
      env.getEnv(EDGE_GUARD_BLOCK_CONF_ENV),
      DEFAULT_EDGE_GUARD_BLOCK_CONF,
    ),
  };
}

export interface EdgeAntiLazyVerdict {
  readonly risky: boolean;
  readonly confidence: number;
  readonly severity: 'ok' | 'warn' | 'error';
  readonly summary: string;
  readonly fix: string;
  readonly verifiedSourceRefs: readonly string[];
}

export interface EdgeSpinBrakeVerdict {
  readonly loopOrDrift: boolean;
  readonly redirect: string;
}

export interface NpuRiskGateVerdict {
  readonly risky: boolean;
  readonly riskProb: number;
  readonly supersedeProb: number;
  readonly loopProb: number;
  readonly route: string;
  readonly elapsedMs: number;
}

interface InProcessNpuRiskGate {
  risk(text: string): Promise<NpuRiskGateVerdict | undefined>;
}

export function hasInProcessNpuRiskGate(): boolean {
  if (getInProcessEdgeNativeRuntime() !== undefined) return true;
  return (
    (globalThis as typeof globalThis & {
      __KIMI_CODE_EDGE_NPU_RISK_GATE__?: InProcessNpuRiskGate;
    }).__KIMI_CODE_EDGE_NPU_RISK_GATE__ !== undefined
  );
}

export async function judgeRiskGateOnNpu(
  baseUrl: string | undefined,
  text: string,
  fetchImpl: typeof fetch = globalThis.fetch,
  timeoutMs = 1_500,
): Promise<NpuRiskGateVerdict | undefined> {
  if (text.trim().length === 0) return undefined;
  const nativeRuntime = getInProcessEdgeNativeRuntime();
  const nativeGate = nativeRuntime ?? (globalThis as typeof globalThis & {
    __KIMI_CODE_EDGE_NPU_RISK_GATE__?: InProcessNpuRiskGate;
  }).__KIMI_CODE_EDGE_NPU_RISK_GATE__;
  if (nativeGate !== undefined) {
    const verdict = await nativeGate.risk(text);
    return isProbability(verdict?.riskProb) ? verdict : undefined;
  }
  if (baseUrl === undefined || baseUrl.trim().length === 0) return undefined;
  const response = await fetchImpl(`${baseUrl.replace(/\/+$/, '')}/risk-gate`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ text }),
    signal: AbortSignal.timeout(timeoutMs),
  });
  if (!response.ok) return undefined;
  const payload = (await response.json()) as {
    readonly risky?: boolean;
    readonly riskProb?: number;
    readonly supersedeProb?: number;
    readonly loopProb?: number;
    readonly route?: string;
    readonly elapsed_ms?: number;
  };
  if (!isProbability(payload.riskProb)) return undefined;
  return {
    risky: payload.risky === true,
    riskProb: payload.riskProb,
    supersedeProb: payload.supersedeProb ?? 0,
    loopProb: payload.loopProb ?? 0,
    route: payload.route ?? 'C',
    elapsedMs: payload.elapsed_ms ?? 0,
  };
}

const NATIVE_MICRO_REVIEW_SCHEMA: Readonly<Record<string, unknown>> = {
  type: 'object',
  properties: {
    severity: { type: 'string', enum: ['ok', 'warn', 'error'] },
    summary: { type: 'string' },
    fix: { type: 'string' },
    sourceRefs: { type: 'array', items: { type: 'string' } },
  },
  required: ['severity', 'summary', 'fix', 'sourceRefs'],
  additionalProperties: false,
};

const NATIVE_THOUGHT_EDIT_SCHEMA: Readonly<Record<string, unknown>> = {
  type: 'object',
  properties: {
    loop_or_drift: { type: 'boolean' },
    redirect: { type: 'string' },
  },
  required: ['loop_or_drift', 'redirect'],
  additionalProperties: false,
};

export async function judgeAntiLazyStop(
  options: EdgeCoProcessorOptions,
  diff: string,
  allowedSourceRefs: readonly string[],
  fetchImpl: typeof fetch = globalThis.fetch,
): Promise<EdgeAntiLazyVerdict | undefined> {
  if (!options.enabled || (options.mode !== 'sidecar' && options.mode !== 'native')) return undefined;
  if (diff.trim().length === 0 || allowedSourceRefs.length === 0) return undefined;
  if (options.mode === 'native') {
    const nativeRuntime = getInProcessEdgeNativeRuntime();
    if (nativeRuntime === undefined) return undefined;
    await nativeRuntime.ensureGpuStarted();
    const gate = await nativeRuntime.gpuDecideNoul(sanitizeBoundaryTags(diff), DEFECT_QUESTION, {
      temperatureScale: options.temperatureScale,
      debias: options.debiasNoul,
    });
    const raw = defectProbability(gate);
    if (raw === undefined) return undefined;
    const temperature = options.temperatureScale === 1 && options.debiasNoul
      ? nativeRuntime.guardTemperature ?? 1
      : 1;
    const probability = calibratedRisk(raw, temperature);
    const risky = decideRisk(probability, DEFAULT_EDGE_GUARD_WARN_CONF);
    if (risky === undefined) return undefined;
    if (!risky) {
      return {
        risky: false,
        confidence: 1 - probability,
        severity: 'ok',
        summary: 'No defect detected by native risk gate.',
        fix: '',
        verifiedSourceRefs: [],
      };
    }
    const constrainedSchema = constrainSourceRefsSchema(
      NATIVE_MICRO_REVIEW_SCHEMA,
      allowedSourceRefs,
    );
    const prompt = formatNativeSparkPrompt(
      'Concise code reviewer. Return JSON only. If receipt exit=0 and no defect exists, severity="ok". If receipt exit=1 or a real defect/rule violation exists, severity="error". Cite ONLY allowed sourceRefs.',
      `${diff}\nAllowed sourceRefs: ${JSON.stringify(allowedSourceRefs)}`,
    );
    const gen = await nativeRuntime.gpuGenerate(prompt, {
      maxTokens: 320,
      grammar: jsonSchemaToGbnf(constrainedSchema),
      grammarRoot: 'root',
    });
    const parsed = JSON.parse(gen.text) as {
      readonly severity?: string;
      readonly summary?: string;
      readonly fix?: string;
      readonly sourceRefs?: unknown;
    };
    const checkedRefs = verifySourceRefs(readSourceRefsFromValue(parsed), allowedSourceRefs);
    if (checkedRefs.rejected.length > 0 || checkedRefs.verified.length === 0) {
      return undefined;
    }
    if (parsed.severity !== 'warn' && parsed.severity !== 'error') return undefined;
    return {
      risky,
      confidence: probability,
      severity: parsed.severity,
      summary: parsed.summary ?? '',
      fix: parsed.fix ?? '',
      verifiedSourceRefs: checkedRefs.verified,
    };
  }
  const response = await fetchImpl(`${options.baseUrl}/v1/review/check`, {
    method: 'POST',
    headers: {
      'content-type': 'application/json',
      ...(options.apiKey.length > 0 ? { authorization: `Bearer ${options.apiKey}` } : {}),
    },
    body: JSON.stringify({ diff, allowedSourceRefs }),
    signal: AbortSignal.timeout(options.editTimeoutMs),
  });
  if (!response.ok) return undefined;
  const payload = (await response.json()) as {
    readonly gate?: { readonly selected?: number; readonly confidence?: number };
    readonly review?: {
      readonly value?: {
        readonly severity?: string;
        readonly summary?: string;
        readonly fix?: string;
      };
      readonly verifiedSourceRefs?: readonly string[];
    };
  };
  const selected = payload.gate?.selected;
  const confidence = payload.gate?.confidence;
  if (selected !== 0 && selected !== 1) return undefined;
  if (!isProbability(confidence) || confidence < DEFAULT_EDGE_GUARD_WARN_CONF) return undefined;
  const severity = payload.review?.value?.severity ?? 'ok';
  if (severity !== 'ok' && severity !== 'warn' && severity !== 'error') return undefined;
  if ((selected === 1) !== (severity !== 'ok')) return undefined;
  const refs = verifySourceRefs(payload.review?.verifiedSourceRefs ?? [], allowedSourceRefs);
  if (refs.rejected.length > 0 || (selected === 1 && refs.verified.length === 0)) return undefined;
  return {
    risky: selected === 1,
    confidence,
    severity,
    summary: payload.review?.value?.summary ?? '',
    fix: payload.review?.value?.fix ?? '',
    verifiedSourceRefs: refs.verified,
  };
}

export async function judgeSpinBrake(
  options: EdgeCoProcessorOptions,
  trace: string,
  fetchImpl: typeof fetch = globalThis.fetch,
): Promise<EdgeSpinBrakeVerdict | undefined> {
  if (!options.enabled || (options.mode !== 'sidecar' && options.mode !== 'native')) return undefined;
  if (trace.trim().length === 0) return undefined;
  if (options.mode === 'native') {
    const nativeRuntime = getInProcessEdgeNativeRuntime();
    if (nativeRuntime === undefined) return undefined;
    await nativeRuntime.ensureGpuStarted();
    const prompt = formatNativeSparkPrompt(
      'Detect looping, repeated failures, rule violations, or drift vs healthy progress. Return JSON only.',
      `${trace}\nProvide a concise 1-sentence redirect.`,
    );
    const gen = await nativeRuntime.gpuGenerate(prompt, {
      maxTokens: 192,
      grammar: jsonSchemaToGbnf(NATIVE_THOUGHT_EDIT_SCHEMA),
      grammarRoot: 'root',
    });
    const parsed = JSON.parse(gen.text) as {
      readonly loop_or_drift?: boolean;
      readonly redirect?: string;
    };
    return {
      loopOrDrift: parsed.loop_or_drift === true,
      redirect: parsed.redirect ?? '',
    };
  }
  const response = await fetchImpl(`${options.baseUrl}/v1/thought/edit`, {
    method: 'POST',
    headers: {
      'content-type': 'application/json',
      ...(options.apiKey.length > 0 ? { authorization: `Bearer ${options.apiKey}` } : {}),
    },
    body: JSON.stringify({ trace }),
    signal: AbortSignal.timeout(options.editTimeoutMs),
  });
  if (!response.ok) return undefined;
  const payload = (await response.json()) as {
    readonly value?: {
      readonly loop_or_drift?: boolean;
      readonly redirect?: string;
    };
  };
  return {
    loopOrDrift: payload.value?.loop_or_drift === true,
    redirect: payload.value?.redirect ?? '',
  };
}

export interface ShapedRewardInput {
  readonly baseReward: number;
  readonly lazyViolation: boolean;
  readonly maskedVerify: boolean;
  readonly reworkSteps?: number;
  readonly thinkingTokens?: number;
  readonly thinkingBudget?: number;
}

export function computeShapedReward(input: ShapedRewardInput): number {
  const lazyPenalty = input.lazyViolation ? 1.0 : 0;
  const maskedPenalty = input.maskedVerify ? 1.5 : 0;
  const reworkPenalty = Math.max(0, input.reworkSteps ?? 0) * 0.15;
  const budget = input.thinkingBudget ?? DEFAULT_SPIN_THINK_BUDGET;
  const excessThink = Math.max(0, (input.thinkingTokens ?? 0) - budget);
  const spinPenalty = (excessThink / 1_000) * 0.1;
  return Number((input.baseReward - lazyPenalty - maskedPenalty - reworkPenalty - spinPenalty).toFixed(4));
}
