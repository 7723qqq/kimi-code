import { registerAgentProfile } from '#/app/agentProfileCatalog/contribution';
import {
  renderSystemPromptResult,
  TASK_AGENT_ROLE_PREFIX,
} from '#/app/agentProfileCatalog/profile-shared';
import { type FlagDefinitionInput, registerFlagDefinition } from '#/app/flag/flagRegistry';

export const GOAL_VERIFIER_PROFILE_NAME = 'goal-verifier';
export const GOAL_SUBAGENT_VERIFIER_FLAG_ID = 'goal_subagent_verifier';
export const GOAL_SUBAGENT_VERIFIER_FLAG_ENV = 'KIMI_CODE_EXPERIMENTAL_GOAL_SUBAGENT_VERIFIER';

export const goalSubagentVerifierFlag: FlagDefinitionInput = {
  id: GOAL_SUBAGENT_VERIFIER_FLAG_ID,
  title: 'Goal subagent verifier',
  description:
    'Verify goal completion criteria using an isolated read-only subagent in the workspace instead of transcript-only evaluation.',
  env: GOAL_SUBAGENT_VERIFIER_FLAG_ENV,
  stages: {
    tui: 'ga',
    desktop: 'ga',
    web: 'ga',
  },
  effectTiming: 'immediate',
};

registerFlagDefinition(goalSubagentVerifierFlag);

const GOAL_VERIFIER_TOOLS = ['Read', 'Glob', 'Grep', 'Bash'] as const;

const GOAL_VERIFIER_ROLE = [
  TASK_AGENT_ROLE_PREFIX,
  '',
  'You are an independent, read-only verifier deciding whether a goal completion condition holds in the workspace.',
  'Do not modify, create, delete, or commit any files. Use Read, Glob, Grep, and read-only verification commands (tests, typechecks, lint, status checks) to gather direct evidence.',
  'Never trust prior claims without checking actual outputs. Return ONLY the requested JSON verdict object as your final answer; set "impossible": true only when direct evidence proves an unresolvable external blocker or impossibility.',
].join('\n');

registerAgentProfile({
  name: GOAL_VERIFIER_PROFILE_NAME,
  description: 'Independent, read-only verifier for goal completion conditions.',
  whenToUse:
    'Used internally by Goal mode to verify completion criteria directly against workspace files and command outputs.',
  tools: GOAL_VERIFIER_TOOLS,
  renderSystemPrompt: (context) =>
    renderSystemPromptResult(GOAL_VERIFIER_ROLE, context, {
      skillActive: false,
      readOnly: true,
    }),
});
