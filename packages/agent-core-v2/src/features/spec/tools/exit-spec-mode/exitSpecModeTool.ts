import { createHash } from 'node:crypto';

import { IAgentPermissionModeService } from '#/agent/permissionMode/permissionMode';
import type { SpecSubmittedEvent } from '#/app/telemetry/events';
import { ITelemetryService } from '#/app/telemetry/telemetry';
import { IDraftReviewService, type DraftReviewVerdict } from '#/features/draftReview/draftReview';
import {
  IAgentSpecService,
  SPEC_REQUIREMENTS_FILE,
  SPEC_REQUIRED_FILES,
  SPEC_TASKS_FILE,
  type SpecData,
} from '#/features/spec/spec';
import { validateSpecAcceptance, type SpecAcceptanceIssue } from '#/features/spec/run/specAcceptanceLint';
import { specFormatFromRequirements } from '#/features/spec/specFormat';
import { specRevisionBytes, specRevisionSha256 } from '#/features/spec/specRevision';
import type { ToolExecuteContext, ToolPrepareContext, ToolPreparation, ToolReturn } from '@moonshot-ai/core/tool/types';
import type { AgentToolContext, AgentToolFields } from '#/agent/toolExecutor/toolExecutor';
import {
  toolResultToReturn,
  type AgentToolPrepared,
} from '#/agent/toolExecutor/toolPrepared';
import { toInputJsonSchema } from '#/tool/input-schema';
import {
  RepoMutations,
  ToolSideEffects,
} from '#/tool/toolContract';
import type { ToolInputDisplay } from '#/tool/toolInputDisplay';

import type { IExitSpecModeTool } from './exit-spec-mode';
import { ExitSpecModeInputSchema, type ExitSpecModeInput } from './exit-spec-mode';
import DESCRIPTION from './exit-spec-mode.md?raw';
import type { AgentToolResultData } from '#/agent/toolExecutor/toolResult';

interface ReviewCapture {
  readonly display: ToolInputDisplay | undefined;
  readonly acceptanceIssues?: readonly SpecAcceptanceIssue[];
  readonly preflight?: DraftReviewVerdict;
  readonly preflightError?: string;
  readonly preparationError?: string;
  readonly draftSha256?: string;
}

export interface ExitSpecModePrepared extends AgentToolPrepared {
  readonly capture: ReviewCapture;
}

export class ExitSpecModeTool implements IExitSpecModeTool {
  declare readonly _serviceBrand: undefined;
  readonly name = 'ExitSpecMode' as const;
  readonly sideEffect = ToolSideEffects.read;
  readonly repoMutation = RepoMutations.none;
  readonly description: string = DESCRIPTION;
  readonly parameters: Record<string, unknown> = toInputJsonSchema(ExitSpecModeInputSchema);

  private preflightCache:
    | { readonly cacheKey: string; readonly verdict: DraftReviewVerdict }
    | undefined;
  private consecutivePreflightUnavailable = 0;

  constructor(
    @IAgentSpecService private readonly spec: IAgentSpecService,
    @IAgentPermissionModeService private readonly permissionMode: IAgentPermissionModeService,
    @ITelemetryService private readonly telemetry: ITelemetryService,
    @IDraftReviewService private readonly draftReview: IDraftReviewService,
  ) {}

  async prepare({
    args,
    signal,
  }: ToolPrepareContext<ExitSpecModeInput>): Promise<ToolPreparation<ExitSpecModePrepared>> {
    const capture = await this.captureReview({ signal });
    if (
      capture.display?.kind === 'spec_review' &&
      args.options !== undefined &&
      args.options.length >= 2
    ) {
      capture.display.options = args.options;
    }
    return {
      type: 'execute',
      prepared: {
        description: 'Presenting spec and exiting spec mode',
        display: capture.display,
        approvalRule: this.name,
        capture,
      },
    };
  }

  async execute(
    ctx: ToolExecuteContext<ExitSpecModeInput, AgentToolContext, AgentToolFields, ExitSpecModePrepared>,
  ): Promise<ToolReturn> {
    const result = await this.execution(ctx.prepared.capture);
    if (result.note !== undefined) ctx.set({ note: result.note });
    if (result.truncated !== undefined) ctx.set({ truncated: result.truncated });
    if (result.spill !== undefined) ctx.set({ spill: result.spill });
    return toolResultToReturn(result, this.name);
  }

  private async captureReview(context?: { readonly signal?: AbortSignal }): Promise<ReviewCapture> {
    let data: SpecData | null;
    try {
      data = await this.spec.status();
    } catch {
      return { display: undefined };
    }
    if (data === null || !data.complete) return { display: undefined };

    const requirements = data.files[SPEC_REQUIREMENTS_FILE] ?? '';
    const acceptanceIssues = validateSpecAcceptance(
      data.files[SPEC_TASKS_FILE] ?? '',
      requirements,
      { ledgerV1: specFormatFromRequirements(requirements) === 'ledger-v1' },
    );
    if (acceptanceIssues.length > 0) {
      return { display: undefined, acceptanceIssues };
    }

    const draftSha256 = createHash('sha256').update(specRevisionBytes(data.files)).digest('hex');
    let preflight: DraftReviewVerdict | undefined;
    let preflightError: string | undefined;
    let preparationError: string | undefined;
    try {
      const cacheKey = `${data.id}:${draftSha256}`;
      if (this.preflightCache?.cacheKey !== cacheKey) {
        const verdict = await this.draftReview.review({
          kind: 'spec',
          draft: specRevisionBytes(data.files).toString('utf8'),
          draftSha256,
          signal: context?.signal,
        });
        await this.spec.recordPreflight({
          id: data.id,
          draftSha256,
          ok: verdict.ok,
          summary: verdict.summary,
          report: formatPreflightReport(draftSha256, verdict),
        });
        this.preflightCache = { cacheKey, verdict };
      }
      preflight = this.preflightCache?.verdict;
    } catch (error) {
      preflightError = error instanceof Error ? error.message : String(error);
    }

    if (preflight?.ok === true) {
      try {
        await this.spec.prepareApproval(data.id);
      } catch (error) {
        preparationError = error instanceof Error ? error.message : String(error);
        preflightError = preparationError;
        preflight = undefined;
      }
    }

    const preflightDisplay =
      preflight === undefined
        ? {
            ok: false,
            summary: preflightError ?? 'preflight review is unavailable',
            findings: [],
          }
        : {
            ok: preflight.ok,
            summary: preflight.summary,
            findings: preflight.findings.map((finding) => ({
              severity: finding.severity,
              area: finding.area,
              finding: finding.finding,
            })),
          };

    return {
      acceptanceIssues,
      preflight,
      preflightError,
      preparationError,
      draftSha256,
      display: {
        kind: 'spec_review',
        dir: data.dir,
        draftSha256,
        documents: SPEC_REQUIRED_FILES.map((name) => ({
          name,
          content: data.files[name] ?? '',
        })),
        preflight: preflightDisplay,
      },
    };
  }

  private async execution(capture: ReviewCapture): Promise<AgentToolResultData> {
    const status = await this.spec.status();
    if (status === null) {
      return {
        isError: true,
        output:
          'ExitSpecMode can only be called while spec mode is active. Use EnterSpecMode (or /spec) first.',
      };
    }

    if (!status.complete) {
      return {
        isError: true,
        output: `The spec is incomplete. Write ${status.missing.join(', ')} in ${status.dir} before calling ExitSpecMode.`,
      };
    }

    if (capture.acceptanceIssues !== undefined && capture.acceptanceIssues.length > 0) {
      return {
        isError: true,
        output: formatAcceptanceIssues(capture.acceptanceIssues),
      };
    }

    if (
      capture.draftSha256 !== undefined &&
      specRevisionSha256(status.files) !== capture.draftSha256
    ) {
      return {
        isError: true,
        output:
          'The spec changed since it was reviewed. Call ExitSpecMode again to review the current spec.',
      };
    }

    if (capture.preflight === undefined) {
      this.consecutivePreflightUnavailable += 1;
      const exhausted = this.consecutivePreflightUnavailable >= 2;
      return {
        isError: true,
        output: exhausted
          ? `Spec preflight review is persistently unavailable (${capture.preflightError ?? 'review unavailable'}). Stop calling ExitSpecMode and report this infrastructure failure to the user.`
          : `Spec preflight review could not run: ${capture.preflightError ?? 'review unavailable'}. This is a reviewer failure, not necessarily a draft defect. Retry ExitSpecMode once; if it fails again, report the error to the user instead of editing the draft in a loop.`,
      };
    }
    this.consecutivePreflightUnavailable = 0;

    if (!capture.preflight.ok) {
      return {
        isError: true,
        output: formatPreflightFailure(capture.preflight),
      };
    }

    if (capture.preparationError !== undefined) {
      return {
        isError: true,
        output: `The spec cannot be approved: ${capture.preparationError}`,
      };
    }

    this.telemetry.track2('spec_submitted', {
      file_count: SPEC_REQUIRED_FILES.filter((name) => (status.files[name] ?? '').trim().length > 0)
        .length,
    } as SpecSubmittedEvent);

    const failed = this.approveSpec();
    if (failed !== undefined) return failed;

    if (this.permissionMode.mode === 'auto') {
      this.telemetry.track2('spec_resolved', { outcome: 'approved_without_review' });
      return {
        isError: false,
        output: `Spec approved without user review. The spec-goal run has already started at ${status.dir} and continues automatically until independent verification passes.\nNote: the user has NOT explicitly approved this spec. If the user asked you to stop, wait, or only summarize, do not perform implementation edits and ask the user to confirm or stop the spec run.`,
      };
    }

    this.telemetry.track2('spec_resolved', { outcome: 'approved' });
    return {
      isError: false,
      output: `Spec approved. The spec-goal run started at ${status.dir} and continues automatically until independent verification passes.`,
    };
  }

  private approveSpec(): AgentToolResultData | undefined {
    try {
      this.spec.approve();
      return undefined;
    } catch (error) {
      const message = error instanceof Error ? error.message : 'Failed to start the spec-goal run.';
      return { isError: true, output: `Failed to start the spec-goal run: ${message}` };
    }
  }
}

function formatAcceptanceIssues(issues: readonly SpecAcceptanceIssue[]): string {
  const lines = [
    'The spec cannot be approved: tasks.md does not meet the acceptance format.',
    'Every task needs a Covers: line and Verify:, Pass:, Evidence:, Report: fields.',
  ];
  for (const issue of issues) lines.push(`- ${issue.taskId}: ${issue.message}`);
  return lines.join('\n');
}

function formatPreflightFailure(verdict: DraftReviewVerdict): string {
  const lines = ['Spec preflight review did not pass. Fix the blocking findings and try again.'];
  for (const finding of verdict.findings) {
    if (finding.severity !== 'blocking') continue;
    lines.push(`- [${finding.area}] ${finding.finding}`);
    lines.push(`  Required fix: ${finding.requiredFix}`);
  }
  if (lines.length === 1) lines.push(`- ${verdict.summary}`);
  return lines.join('\n');
}

function formatPreflightReport(draftSha256: string, verdict: DraftReviewVerdict): string {
  const lines = [
    '# Spec Preflight Review',
    '',
    `- draft sha256: ${draftSha256}`,
    `- verdict: ${verdict.ok ? 'passed' : 'blocked'}`,
    `- summary: ${verdict.summary}`,
    '',
    '## Findings',
    '',
  ];
  if (verdict.findings.length === 0) {
    lines.push('(none)');
  } else {
    for (const finding of verdict.findings) {
      lines.push(
        `- [${finding.severity}] ${finding.area}: ${finding.finding} (required fix: ${finding.requiredFix})`,
      );
    }
  }
  lines.push('', '## Checked', '');
  if (verdict.checked.length === 0) lines.push('(none)');
  else for (const item of verdict.checked) lines.push(`- ${item}`);
  return `${lines.join('\n')}\n`;
}