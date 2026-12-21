import { anthropicProtocol } from '@moonshot-ai/core/llm/builtin/protocol/anthropic/index';
import { createRequester } from '@moonshot-ai/core/llm/requester';

export {
  BUDGET_THINKING_EFFORTS,
  matchKnownAnthropicModelProfile,
  matchUnknownClaudeProfile,
} from '@moonshot-ai/core/llm/builtin/protocol/anthropic/legalize';

export const anthropicRequester = createRequester().with({
  protocol: { base: anthropicProtocol },
});
