import type {
  GoalJudgeMode,
  IAgentGoalJudgeService,
  JudgeVerdict,
} from '#/agent/goal/judge/goalJudgeService';
import type { IAgentGoalService } from '#/features/goal/goalService';
import type { GoalStatus } from '#/features/goal/types';
import type { IAgentSwarmService } from '#/features/swarm/agent/swarm';

export function stubGoalJudge(
  verdict: JudgeVerdict = { ok: true, reason: '' },
): IAgentGoalJudgeService {
  return {
    _serviceBrand: undefined,
    evaluate: () => Promise.resolve(verdict),
  };
}

export function stubGoalJudgeDynamic(
  next: (mode?: GoalJudgeMode) => JudgeVerdict | undefined,
): IAgentGoalJudgeService {
  return {
    _serviceBrand: undefined,
    evaluate: (_goal, options) => {
      const mode = options instanceof AbortSignal ? undefined : options?.mode;
      return Promise.resolve(
        next(mode) ??
          (mode === 'completion'
            ? { ok: true, reason: '' }
            : { ok: false, reason: 'stub judge: condition not met' }),
      );
    },
  };
}

export function stubAgentSwarm(): IAgentSwarmService {
  return {
    _serviceBrand: undefined,
    isActive: false,
    enter: () => undefined,
    exit: () => undefined,
  };
}

export function stubGoal(status?: GoalStatus): IAgentGoalService {
  return {
    getGoal: () => ({ goal: status === undefined ? null : { status } }),
  } as unknown as IAgentGoalService;
}
