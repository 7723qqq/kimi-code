import { onUnexpectedError } from '#/_base/errors/unexpectedError';
import { PlanReviewDecision, reviewDecisionFromLabel } from '#/features/interaction/reviewDecisions';
import type {
  ApprovalResponse,
  PermissionPolicyContext,
  PermissionPolicyResolution,
  ToolAuthorizationDecision,
} from '#/agent/permissionPolicy/types';
import type { IAgentToolApprovalService } from '#/agent/toolApproval/toolApproval';
import type { PlanResolvedEvent, PlanSubmittedEvent } from '#/app/telemetry/events';
import type { ITelemetryService } from '#/app/telemetry/telemetry';

import type { IAgentPlanService } from './plan';

function planPreflightResult(
  display: Extract<PermissionPolicyContext['execution']['display'], { kind: 'plan_review' }>,
): ToolAuthorizationDecision {
  const preflight = display.preflight;
  if (preflight === undefined) {
    return {
      kind: 'deny',
      result: {
        isError: true,
        output:
          'Plan preflight review is unavailable (reviewer failed or timed out). This is not necessarily a plan defect. Retry ExitPlanMode once; if it fails again, tell the user that plan review is unavailable instead of rewriting the plan in a loop.',
      },
    };
  }
  const lines = ['Plan preflight review did not pass. Fix the findings and call ExitPlanMode again.'];
  for (const finding of preflight.findings) {
    if (finding.severity !== 'blocking') continue;
    lines.push(`- [${finding.area}] ${finding.finding}`);
    if (finding.requiredFix !== undefined) {
      lines.push(`  Required fix: ${finding.requiredFix}`);
    }
  }
  if (lines.length === 1) lines.push(`- ${preflight.summary}`);
  return { kind: 'deny', result: { isError: false, output: lines.join('\n') } };
}

const PLAN_REVIEW_NON_INTERACTIVE_MESSAGE =
  'Nobody can review this plan in a non-interactive run, so plan mode stays active for the rest of this run and you cannot edit files other than the plan file.';

export class ExitPlanModeReview {
  private consecutivePreflightUnavailable = 0;

  constructor(
    private readonly plan: IAgentPlanService,
    private readonly toolApproval: IAgentToolApprovalService,
    private readonly telemetry: ITelemetryService,
  ) {}

  async requestApproval(
    context: PermissionPolicyContext,
  ): Promise<ToolAuthorizationDecision | undefined> {
    const display = context.execution.display;
    if (display?.kind !== 'plan_review') return undefined;
    if (display.plan.trim().length === 0) return undefined;
    if (display.preflight === undefined) {
      this.consecutivePreflightUnavailable += 1;
      const exhausted = this.consecutivePreflightUnavailable >= 2;
      return {
        kind: 'deny',
        result: {
          isError: true,
          output: exhausted
            ? 'Plan preflight review is persistently unavailable. Stop calling ExitPlanMode and report this failure to the user.'
            : 'Plan preflight review is unavailable (reviewer failed or timed out). This is not necessarily a plan defect. Retry ExitPlanMode once; if it fails again, tell the user that plan review is unavailable instead of rewriting the plan in a loop.',
        },
      };
    }
    this.consecutivePreflightUnavailable = 0;
    if (!display.preflight.ok) {
      return planPreflightResult(display);
    }
    this.trackPlanTelemetry('plan_submitted', {
      has_options: display.options !== undefined && display.options.length >= 2,
    });
    return this.toolApproval.requestToolApproval(
      context,
      {
        kind: 'ask',
        reviewable: 'never',
        reason: {
          has_options: display.options !== undefined,
        },
        resolveApproval: (result) => this.approvalResult(result, display.draftSha256),
        resolveApprovalError: () => {
          this.trackPlanTelemetry('plan_resolved', { outcome: 'error' });
          return {
            isError: true,
            output: 'Plan approval failed. Plan mode remains active.',
            stopTurn: true,
          };
        },
        resolveNonInteractive: () => ({ kind: 'deny', message: PLAN_REVIEW_NON_INTERACTIVE_MESSAGE }),
      },
      'exit-plan-mode-review-ask',
    );
  }

  private approvalResult(
    result: ApprovalResponse,
    planSha256?: string,
  ): PermissionPolicyResolution | undefined {
    if (result.decision !== 'approved') {
      return this.rejectedApprovalResult(result);
    }

    if (result.selectedLabel !== undefined && result.selectedLabel.length > 0) {
      this.trackPlanTelemetry('plan_resolved', {
        outcome: 'approved',
        chosen_option: result.selectedLabel,
      });
    } else {
      this.trackPlanTelemetry('plan_resolved', { outcome: 'approved' });
    }

    return {
      kind: 'approve',
      executionMetadata: {
        planReview: { selectedLabel: result.selectedLabel, planSha256 },
      },
    };
  }

  private rejectedApprovalResult(result: ApprovalResponse): PermissionPolicyResolution {
    this.trackRejectedPlanResolution(result);

    if (result.decision === 'cancelled') {
      return {
        kind: 'result',
        result: {
          isError: false,
          output: 'Plan approval dismissed. Plan mode remains active.',
        },
      };
    }

    const decision = reviewDecisionFromLabel(result.selectedLabel);
    if (decision === PlanReviewDecision.REJECT_AND_EXIT) {
      void this.plan.exit().catch(onUnexpectedError);
      return {
        kind: 'result',
        result: {
          isError: true,
          stopTurn: true,
          output: 'Plan rejected by user. Plan mode deactivated.',
        },
      };
    }

    const feedback = result.feedback ?? '';
    if (decision === PlanReviewDecision.REVISE || feedback.length > 0) {
      return {
        kind: 'result',
        result: {
          isError: false,
          output:
            feedback.length > 0
              ? `User rejected the plan. Feedback:\n\n${feedback}`
              : 'User requested revisions. Plan mode remains active.',
        },
      };
    }

    return {
      kind: 'result',
      result: {
        isError: true,
        stopTurn: true,
        output: 'Plan rejected by user. Plan mode remains active.',
      },
    };
  }

  private trackRejectedPlanResolution(result: ApprovalResponse): void {
    if (result.decision === 'cancelled') {
      this.trackPlanTelemetry('plan_resolved', { outcome: 'dismissed' });
      return;
    }

    const decision = reviewDecisionFromLabel(result.selectedLabel);
    if (decision === PlanReviewDecision.REJECT_AND_EXIT) {
      this.trackPlanTelemetry('plan_resolved', { outcome: 'rejected_and_exited' });
      return;
    }

    const feedback = result.feedback ?? '';
    if (decision === PlanReviewDecision.REVISE || feedback.length > 0) {
      this.trackPlanTelemetry('plan_resolved', {
        outcome: 'revise',
        has_feedback: feedback.length > 0,
      });
      return;
    }

    this.trackPlanTelemetry('plan_resolved', { outcome: 'rejected' });
  }

  private trackPlanTelemetry(event: 'plan_submitted', properties: PlanSubmittedEvent): void;
  private trackPlanTelemetry(event: 'plan_resolved', properties: PlanResolvedEvent): void;
  private trackPlanTelemetry(
    event: 'plan_submitted' | 'plan_resolved',
    properties: PlanSubmittedEvent | PlanResolvedEvent,
  ): void {
    if (event === 'plan_submitted') {
      this.telemetry.track2('plan_submitted', properties as PlanSubmittedEvent);
    } else {
      this.telemetry.track2('plan_resolved', properties as PlanResolvedEvent);
    }
  }
}
