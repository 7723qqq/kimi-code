import { registerAgentProfile } from '#/app/agentProfileCatalog/contribution';

import {
  GOAL_OPTIMIZER_PROFILE_NAME,
  GOAL_OPTIMIZER_SYSTEM_PROMPT,
  GOAL_OPTIMIZER_TOOLS,
} from './goalOptimizer';

registerAgentProfile({
  name: GOAL_OPTIMIZER_PROFILE_NAME,
  description: 'Improves a session goal and may ask clarifying questions before answering.',
  tools: GOAL_OPTIMIZER_TOOLS,
  systemPrompt: () => GOAL_OPTIMIZER_SYSTEM_PROMPT,
});
