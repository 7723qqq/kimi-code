import type { Scope } from '@moonshot-ai/agent-core-v2';

import { legacyPromptSubmissionSchema } from '../protocol/rest-prompt';
import { ActivateSkillRequest } from '../protocol/rest-skill';
import type { HeldPromptDispatcher } from '../services/worktrees/heldPrompts';
import { runPromptSubmission } from './prompts';
import { runSkillActivation } from './skills';

export function heldPromptDispatcher(core: Scope): HeldPromptDispatcher {
  return async (sessionId, held, request) => {
    if (request.route === 'prompts') {
      const body = request.body;
      const { delivery, ...submission } = body;
      await runPromptSubmission(
        core,
        sessionId,
        legacyPromptSubmissionSchema.parse(submission),
        held.prompt_id,
        delivery === 'steer',
        undefined,
        { clientKind: request.client_kind },
      );
      return;
    }
    await runSkillActivation(
      core,
      sessionId,
      request.skill_id,
      ActivateSkillRequest.parse(request.body),
      held.prompt_id,
      { requestId: held.prompt_id },
    );
  };
}
