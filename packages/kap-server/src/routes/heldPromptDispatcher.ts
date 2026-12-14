import type { Scope } from '@moonshot-ai/agent-core-v2';

import { PromptSubmission } from '../protocol/rest-prompt';
import { ActivateSkillRequest } from '../protocol/rest-skill';
import type { HeldPromptDispatcher } from '../services/worktrees/heldPrompts';
import { runPromptSubmission } from './prompts';
import { runSkillActivation } from './skills';

export function heldPromptDispatcher(core: Scope): HeldPromptDispatcher {
  return async (sessionId, held, request) => {
    if (request.route === 'prompts') {
      await runPromptSubmission(
        core,
        sessionId,
        PromptSubmission.parse(request.body),
        held.prompt_id,
        false,
        () => undefined,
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
