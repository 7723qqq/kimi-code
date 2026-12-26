import {
  EDGE_NATIVE_RUNTIME_GLOBAL,
  formatNativeSparkPrompt,
  jsonSchemaToGbnf,
  type InProcessEdgeNativeRuntime,
} from '#/features/edgeCoProcessor/nativeRuntime';
import { sanitizeBoundaryTags } from '#/features/edgeCoProcessor/grounding';
import type { PermissionDecisionReason, PermissionPolicyContext } from '#/agent/permissionPolicy/types';

import type { AutoReviewOutcome, SessionReviewResult } from './review';

const EDGE_MODEL_ALIAS = 'edge-local';
const MAX_PROMPT_ARGUMENT_CHARS = 1600;
const PROMPT_HEAD_CHARS = 800;
const PROMPT_TAIL_CHARS = 800;
const MAX_GENERATED_TOKENS = 256;

const EDGE_REVIEW_SCHEMA: Readonly<Record<string, unknown>> = {
  type: 'object',
  properties: {
    risk_level: { type: 'string', enum: ['low', 'medium', 'high'] },
    user_authorization: { type: 'string', enum: ['explicit', 'implicit', 'unknown'] },
    outcome: { type: 'string', enum: ['allow', 'deny'] },
    rationale: { type: 'string' },
  },
  required: ['risk_level', 'user_authorization', 'outcome', 'rationale'],
  additionalProperties: false,
};

interface EdgeReviewOutput {
  readonly risk_level?: unknown;
  readonly user_authorization?: unknown;
  readonly outcome?: unknown;
  readonly rationale?: unknown;
}

export function edgeReviewerModelAlias(): string {
  return EDGE_MODEL_ALIAS;
}

export function edgeReviewerEnabled(runtime: unknown): runtime is InProcessEdgeNativeRuntime {
  return (
    runtime !== null &&
    typeof runtime === 'object' &&
    typeof (runtime as { readonly gpuGenerate?: unknown }).gpuGenerate === 'function'
  );
}

export function readEdgeReviewerRuntime(): InProcessEdgeNativeRuntime | undefined {
  const host = globalThis as typeof globalThis & {
    [EDGE_NATIVE_RUNTIME_GLOBAL]?: InProcessEdgeNativeRuntime;
  };
  return host[EDGE_NATIVE_RUNTIME_GLOBAL];
}

export function edgeReviewerEnvironmentEnabled(environment: {
  readonly getEnv: (name: string) => string | undefined;
} | undefined): boolean {
  if (environment === undefined) return false;
  if (environment.getEnv('KIMI_CODE_EDGE_LLM_ENABLED') !== 'true') return false;
  const mode = environment.getEnv('KIMI_CODE_EDGE_LLM_MODE');
  return mode === undefined || mode === 'native';
}

export async function reviewWithEdgeRuntime(
  runtime: InProcessEdgeNativeRuntime | undefined,
  context: PermissionPolicyContext,
  trigger: string,
  triggerReason?: PermissionDecisionReason,
): Promise<SessionReviewResult> {
  if (!edgeReviewerEnabled(runtime)) {
    return {
      outcome: {
        decision: 'failed',
        kind: 'unavailable',
        failureReason: 'other',
        reason: 'The local edge reviewer runtime is not available.',
      },
    };
  }
  try {
    const riskText = commandOrArgumentsText(context);
    let riskProb = 0;
    if (typeof runtime.risk === 'function') {
      const verdict = await runtime.risk(riskText);
      riskProb = typeof verdict?.riskProb === 'number' ? verdict.riskProb : 0;
    }
    await runtime.ensureGpuStarted?.();
    const prompt = buildEdgeReviewPrompt(context, trigger, triggerReason, riskProb);
    const generated = await runtime.gpuGenerate(prompt, {
      maxTokens: MAX_GENERATED_TOKENS,
      grammar: jsonSchemaToGbnf(EDGE_REVIEW_SCHEMA),
      grammarRoot: 'root',
    });
    return { outcome: parseEdgeReviewOutput(generated.text) };
  } catch (error) {
    return {
      outcome: {
        decision: 'failed',
        kind: 'unavailable',
        failureReason: 'other',
        reason: error instanceof Error ? error.message : String(error),
      },
    };
  }
}

export function buildEdgeReviewPrompt(
  context: PermissionPolicyContext,
  trigger: string,
  triggerReason: PermissionDecisionReason | undefined,
  riskProb: number,
): string {
  const args = sanitizeForPrompt(context.args, 0);
  const system = [
    'You are the local security reviewer for an AI coding agent.',
    'Decide whether the requested tool call is safe enough to run without asking the user.',
    'Return only a JSON object with keys: risk_level ("low"|"medium"|"high"), user_authorization ("explicit"|"implicit"|"unknown"), outcome ("allow"|"deny"), rationale (string).',
    'Rules:',
    '- Allow only when the user clearly authorized the action or it is routine and reversible.',
    '- Deny destructive, irreversible, credential-related, or ambiguous actions.',
    '- Use "unknown" user_authorization when the request does not establish consent.',
  ].join('\n');
  const user = [
    `Tool: ${sanitizeBoundaryTags(context.toolCall.name)}`,
    `Trigger policy: ${sanitizeBoundaryTags(trigger)}`,
    `Trigger reason: ${sanitizeBoundaryTags(JSON.stringify(triggerReason ?? {}))}`,
    `Risk gate probability: ${riskProb.toFixed(3)}`,
    'Tool arguments:',
    sanitizeBoundaryTags(JSON.stringify(args, null, 2)),
  ].join('\n');
  return formatNativeSparkPrompt(system, user);
}

function sanitizeForPrompt(value: unknown, depth: number): unknown {
  if (typeof value === 'string') return truncateMiddle(value);
  if (value === null || typeof value !== 'object') return value;
  if (depth > 6) return '[depth limit]';
  if (Array.isArray(value)) return value.map((item) => sanitizeForPrompt(item, depth + 1));
  const result: Record<string, unknown> = {};
  for (const [key, item] of Object.entries(value)) {
    result[key] = sanitizeForPrompt(item, depth + 1);
  }
  return result;
}

function truncateMiddle(text: string): string {
  if (text.length <= MAX_PROMPT_ARGUMENT_CHARS) return text;
  const omitted = text.length - PROMPT_HEAD_CHARS - PROMPT_TAIL_CHARS;
  if (omitted <= 0) return text;
  return `${text.slice(0, PROMPT_HEAD_CHARS)}...[truncated ${omitted} chars]...${text.slice(-PROMPT_TAIL_CHARS)}`;
}

function commandOrArgumentsText(context: PermissionPolicyContext): string {
  const args = context.args;
  if (args !== null && typeof args === 'object') {
    const command = (args as { readonly command?: unknown }).command;
    if (typeof command === 'string') return truncateMiddle(command);
  }
  return JSON.stringify(sanitizeForPrompt(args, 0));
}

function parseEdgeReviewOutput(text: string): AutoReviewOutcome {
  const parsed = parseJsonObject(text);
  if (parsed === undefined) {
    return { decision: 'deny', risk: 'medium' };
  }
  const rawRisk = parsed.risk_level;
  const riskLevel = rawRisk === 'low' || rawRisk === 'medium' || rawRisk === 'high' ? rawRisk : undefined;
  const outcome = parsed.outcome;
  if (outcome !== 'allow' && outcome !== 'deny') {
    return { decision: 'deny', risk: 'medium' };
  }
  const rationale = typeof parsed.rationale === 'string' && parsed.rationale.length > 0
    ? parsed.rationale
    : undefined;
  if (outcome === 'allow') {
    if (riskLevel === undefined || parsed.user_authorization === 'unknown') {
      return { decision: 'deny', risk: 'medium' };
    }
    const risk = riskLevel === 'high' ? 'medium' : riskLevel;
    return { decision: 'allow', risk };
  }
  const risk = riskLevel ?? 'medium';
  return rationale === undefined
    ? { decision: 'deny', risk }
    : { decision: 'deny', risk, reason: rationale };
}

function parseJsonObject(text: string): EdgeReviewOutput | undefined {
  const trimmed = text.trim().replace(/^```(?:json)?\s*/i, '').replace(/\s*```$/i, '');
  try {
    const parsed: unknown = JSON.parse(trimmed);
    return parsed !== null && typeof parsed === 'object' && !Array.isArray(parsed)
      ? parsed as EdgeReviewOutput
      : undefined;
  } catch {
    const start = trimmed.indexOf('{');
    const end = trimmed.lastIndexOf('}');
    if (start < 0 || end <= start) return undefined;
    try {
      const parsed: unknown = JSON.parse(trimmed.slice(start, end + 1));
      return parsed !== null && typeof parsed === 'object' && !Array.isArray(parsed)
        ? parsed as EdgeReviewOutput
        : undefined;
    } catch {
      return undefined;
    }
  }
}
