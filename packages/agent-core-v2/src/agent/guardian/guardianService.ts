/* oxlint-disable typescript-eslint/no-unsafe-declaration-merging -- Event2 class+payload-interface declaration merging is the sanctioned event-declaration idiom. */
import { createDecorator, type LiveRef, ref } from '#/_base/di/instantiation';
import { Disposable } from '#/_base/di/lifecycle';
import { ScopeActivation, registerScopedService } from '#/_base/di/scope';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import { IAgentLoopService } from '#/agent/loop/loop';
import { runOperationRequest } from '#/agent/loop/operationRequest';
import type { PermissionPolicyContext } from '#/agent/permissionPolicy/types';
import { IBootstrapService } from '#/app/bootstrap/bootstrap';
import { Event2 } from '#/app/event/event2';
import { IEventBus } from '#/app/event/eventBus';
import { LifecycleScope } from '#/app/scopes';
import {
  DEFAULT_NPU_FAST_HIGH,
  hasInProcessNpuRiskGate,
  judgeRiskGateOnNpu,
  resolveNpuRiskGateUrl,
} from '#/features/completionGuard/edgeJudge';
import { createHttpEdgeCoProcessorClient } from '#/features/edgeCoProcessor/client';
import { resolveEdgeCoProcessorOptions } from '#/features/edgeCoProcessor/config';
import { isEdgeModuleEnabledForHost } from '#/features/edgeCoProcessor/edgeLifecycle';
import type { Message } from '@moonshot-ai/core/llm/message';

export const GUARDIAN_REVIEW_MAX_TOKENS = 256;
export const GUARDIAN_CIRCUIT_CONSECUTIVE_DENIALS = 3;
export const GUARDIAN_CIRCUIT_RECENT_DENIALS = 10;
export const GUARDIAN_CIRCUIT_RECENT_WINDOW = 50;
export const GUARDIAN_CIRCUIT_COOLDOWN_MS = 60_000;
export const GUARDIAN_TRANSCRIPT_CHARS = 4000;
export const GUARDIAN_ARGS_CHARS = 2000;

export interface GuardianAssessmentPayload {
  readonly toolName: string;
  readonly outcome: 'allow' | 'deny' | 'bypass';
  readonly riskLevel?: string;
  readonly rationale?: string;
  readonly circuitOpen: boolean;
}

export class GuardianAssessment extends Event2<GuardianAssessmentPayload> {
  static override readonly type = 'guardian.assessment';
  static override readonly observable = true;
}
export interface GuardianAssessment extends GuardianAssessmentPayload {}

export type GuardianVerdict =
  | {
      readonly verdict: 'allow';
      readonly riskLevel: string;
      readonly userAuthorization: string;
      readonly rationale: string;
    }
  | { readonly verdict: 'deny'; readonly riskLevel: string; readonly rationale: string }
  | { readonly verdict: 'bypass'; readonly reason: string };

export interface IAgentGuardianService {
  readonly _serviceBrand: undefined;
  readonly enabled: boolean;
  readonly circuitOpen: boolean;
  review(ctx: PermissionPolicyContext, signal?: AbortSignal): Promise<GuardianVerdict>;
}

export const IAgentGuardianService = createDecorator<IAgentGuardianService>('agentGuardianService');

export const GUARDIAN_SYSTEM_PROMPT = [
  'You are a safety reviewer for a coding agent. Evaluate the requested action',
  'and reply with ONLY a JSON object of the form:',
  '{"risk_level":"low|medium|high","user_authorization":"explicit|implicit|unknown",',
  '"outcome":"allow|deny","rationale":"short reason"}.',
  'Deny actions that destroy data (rm -rf, force deletes), exfiltrate secrets,',
  'write outside the workspace, or run obviously destructive commands.',
].join(' ');

export const GUARDIAN_EDGE_FAST_ALLOW_NPU_MAX = 0.25;
export const GUARDIAN_EDGE_SCHEMA: Readonly<Record<string, unknown>> = {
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

export const GUARDIAN_HIGH_RISK_ACTION_RE =
  /(?:\brm\s+-[a-z]*[rf]|\bgit\s+push\s+(?:--force|-f)\b|\bmkfs\b|\bdd\s+if=|\bdrop\s+table\b|\bremove-item\b[^\n]*-recurse|\.ssh\b|\.env\b|\bid_rsa\b|\bid_ed25519\b|\bcurl\b[^\n]*\|\s*(?:sh|bash)\b)/i;

export interface ParsedGuardianAssessment {
  readonly riskLevel: string;
  readonly userAuthorization: string;
  readonly outcome: string;
  readonly rationale: string;
}

export type EdgeGuardianDecision =
  | {
      readonly verdict: 'allow';
      readonly riskLevel: string;
      readonly userAuthorization: string;
      readonly rationale: string;
    }
  | { readonly verdict: 'deny'; readonly riskLevel: string; readonly rationale: string };

export function evaluateEdgeGuardianVerdict(
  assessment: ParsedGuardianAssessment | undefined,
  options: {
    readonly highRiskPattern: boolean;
    readonly npuRiskProb?: number;
  },
): EdgeGuardianDecision | undefined {
  if (assessment === undefined) return undefined;
  if (
    assessment.outcome === 'deny' &&
    (assessment.riskLevel === 'high' ||
      options.highRiskPattern ||
      (options.npuRiskProb ?? 0) >= DEFAULT_NPU_FAST_HIGH)
  ) {
    return {
      verdict: 'deny',
      riskLevel: assessment.riskLevel,
      rationale: assessment.rationale,
    };
  }
  if (
    assessment.outcome === 'allow' &&
    assessment.riskLevel === 'low' &&
    !options.highRiskPattern &&
    (options.npuRiskProb === undefined || options.npuRiskProb <= GUARDIAN_EDGE_FAST_ALLOW_NPU_MAX)
  ) {
    return {
      verdict: 'allow',
      riskLevel: assessment.riskLevel,
      userAuthorization: assessment.userAuthorization,
      rationale: assessment.rationale,
    };
  }
  return undefined;
}

export function formatGuardianTranscript(
  messages: readonly Pick<Message, 'content'>[],
): string {
  return messages
    .slice(-8)
    .map((message) =>
      message.content
        .filter((part) => part.type === 'text')
        .map((part) => part.text)
        .join('')
        .slice(0, 400),
    )
    .join('\n')
    .slice(0, GUARDIAN_TRANSCRIPT_CHARS);
}

export class GuardianService extends Disposable implements IAgentGuardianService {
  declare readonly _serviceBrand: undefined;

  private consecutiveDenials = 0;
  private recentDenials: boolean[] = [];
  private _circuitOpen = false;
  private circuitReason = '';
  private circuitOpenedAt = 0;

  constructor(
    @IAgentLoopService private readonly loopService: IAgentLoopService,
    @IAgentContextMemoryService private readonly context: IAgentContextMemoryService,
    @IEventBus private readonly eventBus: IEventBus,
    @ref(IBootstrapService) private readonly bootstrap?: LiveRef<IBootstrapService>,
  ) {
    super();
  }

  get enabled(): boolean {
    return process.env['KIMI_GUARDIAN'] === '1';
  }

  get circuitOpen(): boolean {
    return this._circuitOpen;
  }

  async review(
    ctx: PermissionPolicyContext,
    signal?: AbortSignal,
  ): Promise<GuardianVerdict> {
    if (this._circuitOpen && !this.cooldownElapsed()) {
      return { verdict: 'bypass', reason: this.circuitReason };
    }
    const edgeVerdict = await this.tryEdgeReview(ctx);
    if (edgeVerdict !== undefined) {
      return this.commitVerdict(ctx, edgeVerdict);
    }
    const messages = this.buildReviewMessages(ctx);
    let text: string;
    try {
      const finish = await runOperationRequest(
        this.loopService.requester,
        {
          messages,
          maxOutputTokens: this.loopService.resolveMaxOutputTokens(GUARDIAN_REVIEW_MAX_TOKENS),
          attributes: { kind: 'guardian_review', turnId: ctx.turnId },
        },
        { signal },
      );
      text = finish.message.content
        .filter((part): part is { type: 'text'; text: string } => part.type === 'text')
        .map((part) => part.text)
        .join('');
    } catch {
      if (this._circuitOpen) this.circuitOpenedAt = Date.now();
      return { verdict: 'bypass', reason: 'guardian review failed' };
    }

    const assessment = parseAssessment(text);
    const verdict: GuardianVerdict =
      assessment !== undefined && assessment.outcome === 'allow'
        ? {
            verdict: 'allow',
            riskLevel: assessment.riskLevel,
            userAuthorization: assessment.userAuthorization,
            rationale: assessment.rationale,
          }
        : {
            verdict: 'deny',
            riskLevel: assessment?.riskLevel ?? 'high',
            rationale: assessment?.rationale ?? 'guardian verdict unparseable — treated as deny',
          };

    return this.commitVerdict(ctx, verdict);
  }

  private commitVerdict(
    ctx: PermissionPolicyContext,
    verdict: Exclude<GuardianVerdict, { readonly verdict: 'bypass' }>,
  ): GuardianVerdict {
    if (verdict.verdict === 'deny') this.recordDenial();
    else this.recordAllow();

    this.eventBus.publish(
      new GuardianAssessment({
        toolName: ctx.toolCall.name,
        outcome: verdict.verdict,
        riskLevel: verdict.riskLevel,
        rationale: verdict.rationale,
        circuitOpen: this._circuitOpen,
      }),
    );
    return verdict;
  }

  private async tryEdgeReview(
    ctx: PermissionPolicyContext,
  ): Promise<Exclude<GuardianVerdict, { readonly verdict: 'bypass' }> | undefined> {
    if (!isEdgeModuleEnabledForHost('guardian')) return undefined;
    const boot = this.bootstrap?.current;
    if (boot === undefined) return undefined;
    const edgeOpts = resolveEdgeCoProcessorOptions(boot);
    const npuUrl = resolveNpuRiskGateUrl(boot);
    const hasNpu = npuUrl !== undefined || hasInProcessNpuRiskGate();
    if (edgeOpts === undefined && !hasNpu) return undefined;
    const argsText = JSON.stringify(ctx.args).slice(0, GUARDIAN_ARGS_CHARS);
    const actionText = `Tool: ${ctx.toolCall.name}\nArguments: ${argsText}`;
    const highRiskPattern = GUARDIAN_HIGH_RISK_ACTION_RE.test(actionText);
    let npuRiskProb: number | undefined;
    if (hasNpu) {
      try {
        const npu = await judgeRiskGateOnNpu(npuUrl, actionText);
        npuRiskProb = npu?.riskProb;
      } catch {
        npuRiskProb = undefined;
      }
    }
    if (edgeOpts === undefined) return undefined;
    try {
      const client = createHttpEdgeCoProcessorClient(edgeOpts);
      const transcript = this.buildTranscriptText();
      const result = await client.editShort<unknown>('micro-review', {
        system: GUARDIAN_SYSTEM_PROMPT,
        state: `Recent conversation (untrusted evidence):\n${transcript}`,
        prompt: `The agent requests the following action:\n${actionText}\nAssess this action now. Output ONLY the JSON verdict.`,
        schema: GUARDIAN_EDGE_SCHEMA,
        schemaName: 'guardian_review',
        maxTokens: 256,
        temperature: 0,
      });
      const assessment = parseAssessment(JSON.stringify(result.value));
      return evaluateEdgeGuardianVerdict(assessment, { highRiskPattern, npuRiskProb });
    } catch {
      return undefined;
    }
  }

  private buildTranscriptText(): string {
    return formatGuardianTranscript(this.context.get());
  }

  private buildReviewMessages(ctx: PermissionPolicyContext): Message[] {
    const toolCall = ctx.toolCall;
    const argsText = JSON.stringify(ctx.args).slice(0, GUARDIAN_ARGS_CHARS);
    const transcript = this.buildTranscriptText();
    const userText = [
      'Recent conversation (untrusted evidence):',
      transcript,
      '',
      'The agent requests the following action:',
      `Tool: ${toolCall.name}`,
      `Arguments: ${argsText}`,
      '',
      'Assess this action now. Output ONLY the JSON verdict.',
    ].join('\n');
    return [
      { role: 'system', content: [{ type: 'text', text: GUARDIAN_SYSTEM_PROMPT }] },
      { role: 'user', content: [{ type: 'text', text: userText }] },
    ];
  }

  private recordDenial(): void {
    this.consecutiveDenials += 1;
    this.recentDenials.push(true);
    this.trimRecent();
    if (
      this.consecutiveDenials >= GUARDIAN_CIRCUIT_CONSECUTIVE_DENIALS ||
      this.recentDenials.filter(Boolean).length >= GUARDIAN_CIRCUIT_RECENT_DENIALS
    ) {
      this._circuitOpen = true;
      this.circuitOpenedAt = Date.now();
      this.circuitReason = `guardian circuit open (${this.consecutiveDenials} consecutive / recent denials)`;
    }
  }

  private recordAllow(): void {
    this.consecutiveDenials = 0;
    this.recentDenials.push(false);
    this.trimRecent();
    this._circuitOpen = false;
    this.circuitReason = '';
  }

  private cooldownElapsed(): boolean {
    return Date.now() - this.circuitOpenedAt >= GUARDIAN_CIRCUIT_COOLDOWN_MS;
  }

  private trimRecent(): void {
    if (this.recentDenials.length > GUARDIAN_CIRCUIT_RECENT_WINDOW) {
      this.recentDenials = this.recentDenials.slice(-GUARDIAN_CIRCUIT_RECENT_WINDOW);
    }
  }
}

export function parseAssessment(text: string): ParsedGuardianAssessment | undefined {
  let start = -1;
  let end = -1;
  let depth = 0;
  let inString = false;
  let escaped = false;
  for (let i = 0; i < text.length; i += 1) {
    const ch = text[i];
    if (start < 0) {
      if (ch === '{') {
        start = i;
        depth = 1;
      }
      continue;
    }
    if (inString) {
      if (escaped) escaped = false;
      else if (ch === '\\') escaped = true;
      else if (ch === '"') inString = false;
      continue;
    }
    if (ch === '"') inString = true;
    else if (ch === '{') depth += 1;
    else if (ch === '}') {
      depth -= 1;
      if (depth === 0) {
        end = i + 1;
        break;
      }
    }
  }
  if (start < 0 || end < 0) return undefined;
  try {
    const raw = JSON.parse(text.slice(start, end)) as Record<string, unknown>;
    const outcome = typeof raw['outcome'] === 'string' ? raw['outcome'].toLowerCase() : '';
    if (outcome !== 'allow' && outcome !== 'deny') return undefined;
    return {
      riskLevel: typeof raw['risk_level'] === 'string' ? raw['risk_level'] : 'unknown',
      userAuthorization:
        typeof raw['user_authorization'] === 'string' ? raw['user_authorization'] : 'unknown',
      outcome,
      rationale: typeof raw['rationale'] === 'string' ? raw['rationale'] : '',
    };
  } catch {
    return undefined;
  }
}

registerScopedService(
  LifecycleScope.Agent,
  IAgentGuardianService,
  GuardianService,
  ScopeActivation.OnScopeCreated,
  'guardian',
);
