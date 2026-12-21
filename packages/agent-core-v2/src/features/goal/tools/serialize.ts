import { GOAL_BUDGET_BLOCK_PREFIX, type GoalSnapshot, type GoalToolResult } from '#/features/goal/types';

export function goalForModel(goal: GoalSnapshot): Omit<GoalSnapshot, 'goalId' | 'budget'> {
  const { goalId: _goalId, budget: _budget, ...rest } = goal;
  if (rest.terminalReason?.startsWith(GOAL_BUDGET_BLOCK_PREFIX) === true) {
    const { terminalReason: _terminalReason, ...withoutReason } = rest;
    return withoutReason;
  }
  return rest;
}

export function goalResultForModel(result: GoalToolResult): {
  goal: Omit<GoalSnapshot, 'goalId' | 'budget'> | null;
} {
  return { goal: result.goal === null ? null : goalForModel(result.goal) };
}
