export type GoalStatus =
  | 'active'
  | 'paused'
  | 'blocked'
  | 'complete'
  | 'budget_limited'
  | 'usage_limited';

export type GoalActor = 'user' | 'model' | 'runtime' | 'system';

export const GOAL_BUDGET_BLOCK_PREFIX = 'Blocked after goal budget reached';

export type GoalAccountingMode =
  | 'active_status_only'
  | 'active_only'
  | 'active_or_complete'
  | 'active_or_stopped';

export interface GoalBudgetLimits {
  readonly tokenBudget?: number;
  readonly turnBudget?: number;
  readonly wallClockBudgetMs?: number;
}

export interface GoalBudgetReport {
  readonly tokenBudget: number | null;
  readonly turnBudget: number | null;
  readonly wallClockBudgetMs: number | null;
  readonly remainingTokens: number | null;
  readonly remainingTurns: number | null;
  readonly remainingWallClockMs: number | null;
  readonly tokenBudgetReached: boolean;
  readonly turnBudgetReached: boolean;
  readonly wallClockBudgetReached: boolean;
  readonly overBudget: boolean;
  readonly inputTokensUsed: number;
  readonly outputTokensUsed: number;
}

export interface GoalSnapshot {
  readonly goalId: string;
  readonly objective: string;
  readonly completionCriterion?: string;
  readonly status: GoalStatus;
  readonly turnsUsed: number;

  readonly tokensUsed: number;

  readonly inputTokensUsed: number;

  readonly outputTokensUsed: number;
  readonly wallClockMs: number;
  readonly budget: GoalBudgetReport;
  readonly terminalReason?: string;
  readonly blockedStreak?: number;

  readonly createdAt: number;

  readonly updatedAt: number;
}

export interface GoalToolResult {
  readonly goal: GoalSnapshot | null;
}

export interface GoalChangeStats {
  readonly turnsUsed: number;
  readonly tokensUsed: number;
  readonly wallClockMs: number;
}

export type GoalChangeKind = 'lifecycle' | 'completion' | 'judge';

export type GoalJudgeMode = 'checkin' | 'completion';

export type GoalJudgePhase = 'started' | 'completed';

export type GoalJudgePath = 'subagent' | 'transcript';

export interface GoalChange {
  readonly kind: GoalChangeKind;
  readonly status?: GoalStatus;
  readonly reason?: string;
  readonly stats?: GoalChangeStats;
  readonly actor?: GoalActor;
  readonly judgePhase?: GoalJudgePhase;
  readonly judgeMode?: GoalJudgeMode;
  readonly judgePath?: GoalJudgePath;
  readonly judgeOk?: boolean;
  readonly judgeImpossible?: boolean;
  readonly judgeAgentId?: string;
}

export interface GoalJudgePhaseUpdate {
  readonly phase: GoalJudgePhase;
  readonly mode: GoalJudgeMode;
  readonly path?: GoalJudgePath;
  readonly ok?: boolean;
  readonly impossible?: boolean;
  readonly reason?: string;
  readonly agentId?: string;
}

export interface CreateGoalInput {
  readonly objective: string;
  readonly completionCriterion?: string;
  readonly replace?: boolean;
}

export interface EditGoalObjectiveInput {
  readonly objective: string;
  readonly completionCriterion?: string;
}
