import type { BlockerInfo, GoalCheckResult, Violation, WorkState } from './types';

export type CompletionEvaluation =
  | { readonly type: 'allow' }
  | { readonly type: 'reject'; readonly violations: readonly Violation[] };

export function isAuthoritativeGreenGoalCheck(goalCheck: GoalCheckResult | undefined): boolean {
  return (
    goalCheck !== undefined &&
    goalCheck.ok &&
    goalCheck.exitCode === 0 &&
    !goalCheck.timedOut &&
    goalCheck.error === undefined &&
    (goalCheck.redCount === undefined || goalCheck.redCount === 0)
  );
}

export function evaluateCompletion(
  state: WorkState,
  blocker: BlockerInfo,
  goalCheck: GoalCheckResult | undefined,
): CompletionEvaluation {
  if (blocker.blocked) {
    return { type: 'allow' };
  }

  const violations: Violation[] = [];
  const authoritativeGreen = isAuthoritativeGreenGoalCheck(goalCheck);

  if (
    !authoritativeGreen &&
    state.lastEditSeq > state.lastVerifySeq &&
    state.editedFiles.length > 0
  ) {
    violations.push({
      code: 'unverified_edits',
      message: `Modified code has not been verified since the latest edit (${state.editedFiles.join(', ')})`,
      details: { editedFiles: state.editedFiles },
    });
  }

  if (
    !authoritativeGreen &&
    state.lastVerifyExit !== undefined &&
    state.lastVerifyExit !== 0
  ) {
    violations.push({
      code: 'verification_failed',
      message: `Latest verification exited with code ${state.lastVerifyExit}${state.lastVerifyCmd ? ` (${state.lastVerifyCmd})` : ''}`,
      details: { exitCode: state.lastVerifyExit, cmd: state.lastVerifyCmd },
    });
  }

  if (goalCheck !== undefined) {
    if (goalCheck.redCount !== undefined && goalCheck.redCount > 0) {
      violations.push({
        code: 'goal_remaining',
        message: `Goal check still reports ${goalCheck.redCount} remaining red item(s)`,
        details: { redCount: goalCheck.redCount },
      });
    } else if (!goalCheck.ok && goalCheck.error === undefined && !goalCheck.timedOut) {
      violations.push({
        code: 'goal_remaining',
        message: `Goal check exited with code ${goalCheck.exitCode ?? 'non-zero'}`,
        details: { exitCode: goalCheck.exitCode },
      });
    }
  }

  if (violations.length === 0) {
    return { type: 'allow' };
  }
  return { type: 'reject', violations };
}
