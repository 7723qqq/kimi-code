import { registerErrorDomain, type ErrorDomain } from '#/_base/errors/codes';

export const GoalOptimizerErrors = {
  codes: {
    GOAL_OPTIMIZER_DISABLED: 'goal_optimizer.disabled',
    GOAL_OPTIMIZER_EMPTY_OBJECTIVE: 'goal_optimizer.empty_objective',
    GOAL_OPTIMIZER_INPUT_TOO_LONG: 'goal_optimizer.input_too_long',
    GOAL_OPTIMIZER_BUSY: 'goal_optimizer.busy',
    GOAL_OPTIMIZER_INVALID_OUTPUT: 'goal_optimizer.invalid_output',
    GOAL_OPTIMIZER_TIMEOUT: 'goal_optimizer.timeout',
  },
  retryable: ['goal_optimizer.busy', 'goal_optimizer.timeout', 'goal_optimizer.invalid_output'],
  info: {
    'goal_optimizer.disabled': {
      retryable: false,
      public: true,
    },
    'goal_optimizer.empty_objective': {
      retryable: false,
      public: true,
    },
    'goal_optimizer.input_too_long': {
      retryable: false,
      public: true,
    },
    'goal_optimizer.busy': {
      retryable: true,
      public: true,
    },
    'goal_optimizer.invalid_output': {
      retryable: true,
      public: true,
    },
    'goal_optimizer.timeout': {
      retryable: true,
      public: true,
    },
  },
} as const satisfies ErrorDomain;

registerErrorDomain(GoalOptimizerErrors);
