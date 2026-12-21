import { z } from 'zod';

import type { EliminatedHypothesis } from './types';

export const MAX_REFINER_THINKING_TOKENS = 120;

export const RefinerOutputSchema = z.object({
  evidenceRefs: z.array(z.string().min(1)).min(1).max(12),
  rootCauseHypothesis: z.string().min(1).max(400),
  eliminatedApproaches: z.array(z.string().min(1).max(200)).max(6),
  nextAction: z.object({
    tool: z.string().min(1).max(60),
    target: z.string().min(1).max(240),
    why: z.string().min(1).max(240),
  }),
  rewrittenThinking: z.string().min(1).max(800).optional(),
});

export type RefinerOutput = z.infer<typeof RefinerOutputSchema>;

export type RefinerTriggerReason =
  | 'repeated_failure_loop'
  | 'regression_introduced'
  | 'complex_epoch_fold'
  | 'regex_location_miss'
  | 'model_handoff';

export interface RefinerTriggerInput {
  readonly consecutiveNoProgress: number;
  readonly failedEditCountInEpoch: number;
  readonly hasExtractedLocationOrItem: boolean;
  readonly regressedCount?: number;
  readonly isModelHandoff?: boolean;
}

export function shouldTriggerRefiner(input: RefinerTriggerInput): RefinerTriggerReason | undefined {
  if (input.isModelHandoff === true) return 'model_handoff';
  if ((input.regressedCount ?? 0) > 0) return 'regression_introduced';
  if (input.consecutiveNoProgress >= 2) return 'repeated_failure_loop';
  if (input.failedEditCountInEpoch >= 8) return 'complex_epoch_fold';
  if (!input.hasExtractedLocationOrItem) return 'regex_location_miss';
  return undefined;
}

export interface EvidenceFirewallContext {
   
  readonly allowedEvidenceTokens: ReadonlySet<string>;
   
  readonly hasFalsePassClaim?: (text: string) => boolean;
   
  readonly allowedTools?: ReadonlySet<string>;
   
  readonly validateTargetPath?: (target: string, tool: string) => boolean;
   
  readonly activeEliminated?: readonly EliminatedHypothesis[];
   
  readonly countTokens?: (text: string) => number;
   
  readonly maxThinkingTokens?: number;
}

export interface RefinerValidationResult {
  readonly ok: boolean;
  readonly output?: RefinerOutput;
  readonly rejectionReason?: string;
}

function normEvidence(raw: string): string {
  return raw.replaceAll('\\', '/').replace(/^\.\//, '').trim().toLowerCase();
}

function stripLineColSuffix(norm: string): string {
  return norm.replace(/:\d+(?::\d+)?$/, '');
}

function matchesEvidenceRef(target: string, allowed: string): boolean {
  if (target.length < 3 || allowed.length === 0) return false;
  const targetBase = stripLineColSuffix(target);
  const allowedBase = stripLineColSuffix(allowed);
  if (target === allowed || targetBase === allowedBase) return true;
  if (allowedBase.endsWith(`/${targetBase}`) || targetBase.endsWith(`/${allowedBase}`)) {
    return true;
  }
  return false;
}

function estimateSubwordTokens(text: string): number {
  const words = text.trim().split(/\s+/).filter(Boolean).length;
  const charEst = Math.ceil(text.length / 3.5);
  return Math.max(words, charEst);
}

export function validateRefinerOutput(
  raw: unknown,
  ctx: EvidenceFirewallContext,
): RefinerValidationResult {
  const parsed = RefinerOutputSchema.safeParse(raw);
  if (!parsed.success) {
    return {
      ok: false,
      rejectionReason: `schema_invalid: ${parsed.error.issues.map((i) => i.path.join('.')).join(',')}`,
    };
  }
  const output = parsed.data;
  const normalizedAllowed = [...ctx.allowedEvidenceTokens].map(normEvidence);

  for (const ref of output.evidenceRefs) {
    const target = normEvidence(ref);
    const matched = normalizedAllowed.some((allowed) => matchesEvidenceRef(target, allowed));
    if (!matched) {
      return {
        ok: false,
        rejectionReason: `ungrounded_evidence_ref: ${ref}`,
      };
    }
  }

   
  if (ctx.allowedTools !== undefined && ctx.allowedTools.size > 0) {
    const toolNorm = output.nextAction.tool.trim().toLowerCase();
    const okTool = [...ctx.allowedTools].some((t) => t.toLowerCase() === toolNorm);
    if (!okTool) {
      return {
        ok: false,
        rejectionReason: `disallowed_next_action_tool: ${output.nextAction.tool}`,
      };
    }
  }
  if (
    ctx.validateTargetPath !== undefined &&
    !ctx.validateTargetPath(output.nextAction.target, output.nextAction.tool)
  ) {
    return {
      ok: false,
      rejectionReason: `invalid_next_action_target: ${output.nextAction.target}`,
    };
  }

   
  if (ctx.activeEliminated !== undefined && ctx.activeEliminated.length > 0) {
    const targetNorm = normEvidence(output.nextAction.target);
    const whyNorm = output.nextAction.why.toLowerCase();
    for (const h of ctx.activeEliminated) {
      if (h.status === 'stale_hint') continue;
      const hTarget = normEvidence(h.target);
      const hSig = h.errorSig.toLowerCase().slice(0, 40);
      if (
        (targetNorm === hTarget || targetNorm.endsWith(`/${hTarget}`)) &&
        hSig.length >= 6 &&
        whyNorm.includes(hSig)
      ) {
        return {
          ok: false,
          rejectionReason: `collides_with_eliminated_hypothesis: ${h.target}`,
        };
      }
    }
  }

  if (
    ctx.hasFalsePassClaim?.(output.rootCauseHypothesis) === true ||
    ctx.hasFalsePassClaim?.(output.nextAction.why) === true
  ) {
    return {
      ok: false,
      rejectionReason: 'hallucinated_pass_in_refiner_output',
    };
  }

  if (output.rewrittenThinking !== undefined) {
    if (ctx.hasFalsePassClaim?.(output.rewrittenThinking) === true) {
      return {
        ok: false,
        rejectionReason: 'hallucinated_pass_in_refiner_output',
      };
    }
    const maxTokens = ctx.maxThinkingTokens ?? MAX_REFINER_THINKING_TOKENS;
    const tokenCount = (ctx.countTokens ?? estimateSubwordTokens)(output.rewrittenThinking);
    if (tokenCount > maxTokens) {
      return {
        ok: false,
        rejectionReason: `rewritten_thinking_over_budget: ${tokenCount}>${maxTokens}`,
      };
    }
  }

  return { ok: true, output };
}







export class RefinerController {
  private readonly usedErrorSigs = new Set<string>();
  private lastTriggerStep = -100;
  private attempts = 0;
  private fallbacks = 0;
  private circuitOpen = false;

  canTrigger(params: {
    readonly step: number;
    readonly errorSig?: string;
    readonly minStepGap?: number;
  }): { readonly allowed: boolean; readonly reason?: string } {
    if (this.circuitOpen) {
      return { allowed: false, reason: 'circuit_open' };
    }
    const gap = params.minStepGap ?? 5;
    if (params.step - this.lastTriggerStep < gap) {
      return { allowed: false, reason: 'global_cooldown' };
    }
    if (params.errorSig !== undefined && this.usedErrorSigs.has(params.errorSig)) {
      return { allowed: false, reason: 'error_sig_already_refined' };
    }
    return { allowed: true };
  }

  recordAttempt(params: {
    readonly step: number;
    readonly errorSig?: string;
    readonly usedRefiner: boolean;
  }): void {
    this.lastTriggerStep = params.step;
    if (params.errorSig !== undefined) this.usedErrorSigs.add(params.errorSig);
    this.attempts += 1;
    if (!params.usedRefiner) this.fallbacks += 1;
    if (this.attempts >= 4 && this.fallbacks / this.attempts > 0.5) {
      this.circuitOpen = true;
    }
  }

  getStats(): {
    readonly attempts: number;
    readonly fallbacks: number;
    readonly fallbackRate: number;
    readonly circuitOpen: boolean;
  } {
    return {
      attempts: this.attempts,
      fallbacks: this.fallbacks,
      fallbackRate: this.attempts === 0 ? 0 : Number((this.fallbacks / this.attempts).toFixed(4)),
      circuitOpen: this.circuitOpen,
    };
  }

  clear(): void {
    this.usedErrorSigs.clear();
    this.lastTriggerStep = -100;
    this.attempts = 0;
    this.fallbacks = 0;
    this.circuitOpen = false;
  }
}

export interface RunGatedRefinerParams {
  readonly timeoutMs?: number;
  readonly generate: (signal: AbortSignal) => Promise<unknown>;
  readonly firewall: EvidenceFirewallContext;
  readonly fallbackThinking: string;
}

export interface RunGatedRefinerOutcome {
  readonly thinking: string;
  readonly usedRefiner: boolean;
  readonly fallbackReason?: string;
  readonly refinerOutput?: RefinerOutput;
}





export async function runGatedRefiner(
  params: RunGatedRefinerParams,
): Promise<RunGatedRefinerOutcome> {
  const timeoutMs = params.timeoutMs ?? 6_000;
  const controller = new AbortController();
  const timer = setTimeout(() =>{  controller.abort(new Error('refiner_timeout')); }, timeoutMs);

  try {
    const raw = await params.generate(controller.signal);
    const validated = validateRefinerOutput(raw, params.firewall);
    if (!validated.ok || validated.output === undefined) {
      return {
        thinking: params.fallbackThinking,
        usedRefiner: false,
        fallbackReason: validated.rejectionReason ?? 'validation_failed',
      };
    }
    const o = validated.output;
    const synthesized =
      o.rewrittenThinking ??
      `Root cause (${o.evidenceRefs[0]}): ${o.rootCauseHypothesis}. Next: ${o.nextAction.tool} on ${o.nextAction.target} (${o.nextAction.why}).`;
    const maxTokens = params.firewall.maxThinkingTokens ?? MAX_REFINER_THINKING_TOKENS;
    const tokenCount = (params.firewall.countTokens ?? estimateSubwordTokens)(synthesized);
    if (tokenCount > maxTokens) {
      return {
        thinking: params.fallbackThinking,
        usedRefiner: false,
        fallbackReason: `synthesized_thinking_over_budget: ${tokenCount}>${maxTokens}`,
      };
    }
    return {
      thinking: synthesized,
      usedRefiner: true,
      refinerOutput: o,
    };
  } catch (error) {
    return {
      thinking: params.fallbackThinking,
      usedRefiner: false,
      fallbackReason: error instanceof Error ? error.message : String(error),
    };
  } finally {
    clearTimeout(timer);
  }
}

export function buildRefinerPrompt(input: {
  readonly trigger: string;
  readonly stateSummary: string;
  readonly allowedEvidenceTokens: readonly string[];
  readonly allowedTools?: readonly string[];
  readonly language?: 'en' | 'zh';
}): string {
  const langRule =
    input.language === 'zh'
      ? 'Write rootCauseHypothesis, nextAction.why, and rewrittenThinking in concise Chinese.'
      : 'Write rootCauseHypothesis, nextAction.why, and rewrittenThinking in concise English.';
  const focusRule =
    input.trigger === 'regression_introduced'
      ? 'Focus: the previous edit introduced a regression; isolate why it broke previously passing checks and choose an orthogonal fix or revert-and-inspect step.'
      : 'Focus: propose an orthogonal root-cause hypothesis and a single high-signal next tool action that does not repeat ruled-out approaches.';
  const lines = [
    'You are an evidence-locked execution refiner. Return ONLY a valid JSON object matching:',
    '{"evidenceRefs":["..."],"rootCauseHypothesis":"...","eliminatedApproaches":["..."],"nextAction":{"tool":"...","target":"...","why":"..."},"rewrittenThinking":"..."}',
    `Trigger: ${input.trigger}`,
    focusRule,
    `Allowed evidence tokens (EVERY item in evidenceRefs MUST match one): ${input.allowedEvidenceTokens.slice(0, 24).join(', ')}`,
  ];
  if (input.allowedTools !== undefined && input.allowedTools.length > 0) {
    lines.push(
      `Allowed nextAction.tool values (MUST pick one exact name): ${input.allowedTools.slice(0, 24).join(', ')}`,
    );
  }
  lines.push(
    'State summary:',
    input.stateSummary,
    `Rules: Do NOT invent file paths. Do NOT claim tests passed. Keep rewrittenThinking <= 120 tokens. ${langRule}`,
  );
  return lines.join('\n');
}

export function parseRefinerJson(rawText: string): unknown {
  const trimmed = rawText.trim();
  const fenced = /```(?:json)?\s*([\s\S]*?)```/i.exec(trimmed);
  const candidate = fenced?.[1]?.trim() ?? trimmed;
  try {
    return JSON.parse(candidate) as unknown;
  } catch {
    return undefined;
  }
}

export interface RefinerAdapterInput {
  readonly trigger: string;
  readonly stateSummary: string;
  readonly allowedEvidenceTokens: readonly string[];
  readonly allowedTools?: readonly string[];
  readonly language?: 'en' | 'zh';
  readonly modelAlias?: string;
  readonly signal: AbortSignal;
}

export function createRefinerAdapter(
  completeText: (prompt: string, signal: AbortSignal, modelAlias?: string) => Promise<string>,
): (input: RefinerAdapterInput) => Promise<unknown> {
  return async (input) => {
    const prompt = buildRefinerPrompt(input);
    const text = await completeText(prompt, input.signal, input.modelAlias);
    return parseRefinerJson(text);
  };
}
