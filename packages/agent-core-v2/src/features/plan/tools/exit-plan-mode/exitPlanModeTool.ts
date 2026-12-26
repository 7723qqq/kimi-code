import { createHash } from 'node:crypto';

import type { ToolExecuteContext, ToolPrepareContext, ToolPreparation, ToolReturn } from '@moonshot-ai/core/tool/types';
import type { AgentToolContext, AgentToolFields } from '#/agent/toolExecutor/toolExecutor';
import { toolResultToReturn, type AgentToolPrepared } from '#/agent/toolExecutor/toolPrepared';
import { IDraftReviewService, type DraftReviewVerdict } from '#/features/draftReview/draftReview';
import type { ToolInputDisplay } from '#/tool/toolInputDisplay';

import { RepoMutations, ToolSideEffects,  } from '#/tool/toolContract';
import { toInputJsonSchema } from '#/tool/input-schema';
import { IAgentPlanService } from '#/features/plan/plan';
import type { PlanData } from '#/features/plan/plan';

import DESCRIPTION from './exit-plan-mode.md?raw';
import {
  ExitPlanModeInputSchema,
  IExitPlanModeTool,
  type ExitPlanModeInput,
  type ExitPlanModePlanSource,
} from './exit-plan-mode';
import type { AgentToolResultData } from '#/agent/toolExecutor/toolResult';

type ResolvePlanResult =
  | { readonly ok: true; readonly plan: string; readonly path?: string | undefined }
  | { readonly ok: false; readonly error: AgentToolResultData };

type PlanReviewOption = NonNullable<ExitPlanModeInput['options']>[number];

interface PlanReviewApproval {
  readonly selectedLabel?: string;
  readonly planSha256?: string;
}

interface ExitPlanModePrepared extends AgentToolPrepared {
  readonly capture: ReviewCapture;
}

interface ReviewedPlan {
  readonly plan: string;
  readonly path?: string | undefined;
  readonly draftSha256: string;
  readonly verdict: DraftReviewVerdict | undefined;
  readonly verdictError: string | undefined;
}

type ReviewCapture =
  | { readonly kind: 'ready'; readonly reviewed: ReviewedPlan }
  | { readonly kind: 'failed'; readonly message: string }
  | { readonly kind: 'unavailable' };

function formatPlanPreflightFailure(
  verdict?: DraftReviewVerdict,
  error?: string,
): string {
  const lines = ['Plan preflight review did not pass. Fix the blocking findings and call ExitPlanMode again.'];
  if (verdict === undefined) {
    lines.push(`- ${error ?? 'preflight review is unavailable'}`);
    return lines.join('\n');
  }
  for (const finding of verdict.findings) {
    if (finding.severity !== 'blocking') continue;
    lines.push(`- [${finding.area}] ${finding.finding}`);
    lines.push(`  Required fix: ${finding.requiredFix}`);
  }
  if (lines.length === 1) lines.push(`- ${verdict.summary}`);
  return lines.join('\n');
}

function planReviewApproval(metadata: unknown): PlanReviewApproval | undefined {
  if (typeof metadata !== 'object' || metadata === null) return undefined;
  const review = (metadata as { planReview?: unknown }).planReview;
  if (typeof review !== 'object' || review === null) return undefined;
  const record = review as Record<string, unknown>;
  return {
    selectedLabel: typeof record['selectedLabel'] === 'string' ? record['selectedLabel'] : undefined,
    planSha256: typeof record['planSha256'] === 'string' ? record['planSha256'] : undefined,
  };
}

function selectedOption(
  options: readonly PlanReviewOption[] | undefined,
  label: string | undefined,
): PlanReviewOption | undefined {
  if (options === undefined || label === undefined) return undefined;
  return options.find((option) => option.label === label);
}

function sha256Of(content: string): string {
  return createHash('sha256').update(content).digest('hex');
}

export class ExitPlanModeTool implements IExitPlanModeTool {
  declare readonly _serviceBrand: undefined;
  readonly name = 'ExitPlanMode' as const;
  readonly sideEffect = ToolSideEffects.read;
  readonly repoMutation = RepoMutations.none;
  readonly description: string = DESCRIPTION;
  readonly parameters: Record<string, unknown> = toInputJsonSchema(ExitPlanModeInputSchema);

  constructor(
    @IAgentPlanService private readonly planMode: IAgentPlanService,
    @IDraftReviewService private readonly draftReview: IDraftReviewService,
  ) {}

  async prepare(
    { args, signal }: ToolPrepareContext<ExitPlanModeInput>,
  ): Promise<ToolPreparation<ExitPlanModePrepared>> {
    const capture = await this.captureReview({ signal });
    return {
      type: 'execute',
      prepared: {
        description: 'Presenting plan and exiting plan mode',
        display: capture.kind === 'ready' ? this.reviewDisplay(args, capture.reviewed) : undefined,
        approvalRule: this.name,
        capture,
      },
    };
  }

  async execute(
    ctx: ToolExecuteContext<ExitPlanModeInput, AgentToolContext, AgentToolFields, ExitPlanModePrepared>,
  ): Promise<ToolReturn> {
    const result = await this.execution(ctx.args, ctx, ctx.prepared.capture);
    return toolResultToReturn(result, this.name);
  }

  private async captureReview(context?: { readonly signal?: AbortSignal }): Promise<ReviewCapture> {
    let data: PlanData;
    try {
      data = await this.planMode.status();
    } catch (error) {
      const message = error instanceof Error ? error.message : 'Failed to read plan file.';
      return { kind: 'failed', message: `Failed to read plan file: ${message}` };
    }
    if (data === null || data.content.trim().length === 0) return { kind: 'unavailable' };
    try {
      await this.planMode.recordRevision();
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      return { kind: 'failed', message: `Failed to record the plan revision: ${message}` };
    }
    const draftSha256 = sha256Of(data.content);
    let verdict: DraftReviewVerdict | undefined;
    let verdictError: string | undefined;
    try {
      verdict = await this.draftReview.review({
        kind: 'plan',
        draft: data.content,
        draftSha256,
        signal: context?.signal,
      });
    } catch (error) {
      verdictError = error instanceof Error ? error.message : String(error);
    }
    return {
      kind: 'ready',
      reviewed: {
        plan: data.content,
        path: data.path ?? undefined,
        draftSha256,
        verdict,
        verdictError,
      },
    };
  }

  private reviewDisplay(
    args: ExitPlanModeInput,
    reviewed: ReviewedPlan,
  ): ToolInputDisplay {
    const preflight =
      reviewed.verdict === undefined
        ? {
            ok: false,
            summary: reviewed.verdictError ?? 'preflight review is unavailable',
            findings: [],
          }
        : {
            ok: reviewed.verdict.ok,
            summary: reviewed.verdict.summary,
            findings: reviewed.verdict.findings.map((finding) => ({
              severity: finding.severity,
              area: finding.area,
              finding: finding.finding,
              requiredFix: finding.requiredFix,
            })),
          };
    const display: ToolInputDisplay = {
      kind: 'plan_review',
      plan: reviewed.plan,
      path: reviewed.path,
      draftSha256: reviewed.draftSha256,
      preflight,
    };
    if (args.options !== undefined && args.options.length >= 2) {
      display.options = args.options;
    }
    return display;
  }

  private async execution(
    args: ExitPlanModeInput,
    ctx: { readonly context: AgentToolContext },
    capture: ReviewCapture,
  ): Promise<AgentToolResultData> {
    const status = await this.planMode.status();
    if (status === null) {
      return {
        isError: true,
        output:
          'ExitPlanMode can only be called while plan mode is active. Only the user can turn plan mode on.',
      };
    }

    if (capture.kind === 'failed') {
      return { isError: true, output: capture.message };
    }

    if (capture.kind === 'unavailable') {
      const resolvedPlan = await this.resolvePlan();
      if (!resolvedPlan.ok) return resolvedPlan.error;
      return {
        isError: true,
        output: formatPlanPreflightFailure(),
      };
    }

    const reviewed = capture.reviewed;
    if (sha256Of(status.content) !== reviewed.draftSha256) {
      return {
        isError: true,
        output:
          'The plan changed since it was reviewed. Call ExitPlanMode again to review the current plan.',
      };
    }

    if (reviewed.verdict === undefined || !reviewed.verdict.ok) {
      return {
        isError: true,
        output: formatPlanPreflightFailure(reviewed.verdict, reviewed.verdictError),
      };
    }

    const approval = planReviewApproval(ctx.context.metadata);
    if (approval === undefined) {
      return {
        isError: true,
        output:
          'The plan could not be shown to the user for review, so plan mode is still active. Call ExitPlanMode again.',
      };
    }
    if (approval.planSha256 !== undefined && approval.planSha256 !== reviewed.draftSha256) {
      return {
        isError: true,
        output:
          'The approved plan revision does not match the reviewed plan. Call ExitPlanMode again to review the current plan.',
      };
    }

    const failed = await this.exitPlanMode();
    if (failed !== undefined) return failed;

    const selected = selectedOption(args.options, approval.selectedLabel);
    const optionPrefix =
      selected === undefined
        ? ''
        : `Selected approach: ${selected.label}\nExecute ONLY the selected approach. Do not execute any unselected alternatives.\n\n`;
    const savedTo =
      reviewed.path !== undefined ? `Plan saved to: ${reviewed.path}\n\n` : '';
    return {
      isError: false,
      output: `Exited plan mode. ${optionPrefix}Plan mode deactivated. All tools are now available.\n${savedTo}## Approved Plan:\n${reviewed.plan}`,
    };
  }

  private async exitPlanMode(): Promise<AgentToolResultData | undefined> {
    try {
      await this.planMode.exit(undefined, true);
    } catch (error) {
      const message = error instanceof Error ? error.message : 'Failed to exit plan mode.';
      return {
        isError: true,
        output: `Failed to exit plan mode: ${message}`,
      };
    }
    return undefined;
  }

  private async resolvePlan(): Promise<ResolvePlanResult> {
    let source: ExitPlanModePlanSource | null;
    try {
      const data = await this.planMode.status();
      source = data === null ? null : { plan: data.content, path: data.path ?? undefined };
    } catch (error) {
      const message = error instanceof Error ? error.message : 'Failed to read plan file.';
      return {
        ok: false,
        error: { isError: true, output: `Failed to read plan file: ${message}` },
      };
    }

    if (source !== null && source.plan.trim().length > 0) {
      return {
        ok: true,
        plan: source.plan,
        path: source.path,
      };
    }

    const status = await this.planMode.status();
    const path = source?.path ?? status?.path ?? null;
    return {
      ok: false,
      error: {
        isError: true,
        output:
          path === null
            ? 'No plan file found. Write the plan to the current plan file first, then call ExitPlanMode.'
            : `No plan file found. Write your plan to ${path} first, then call ExitPlanMode.`,
      },
    };
  }
}
