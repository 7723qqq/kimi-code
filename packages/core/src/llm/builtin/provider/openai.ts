import {
  createOpenAIResponsesBetaProtocol,
  openAIResponsesBackgroundRecovery,
  openAIResponsesProtocol,
  openAIResponsesToolOutputRecovery,
} from '@moonshot-ai/core/llm/builtin/protocol/openai-responses/index';
import { openAIProtocol } from '@moonshot-ai/core/llm/builtin/protocol/openai/index';
import { createRequester } from '@moonshot-ai/core/llm/requester';

export const openAIRequester = createRequester().with({
  protocol: { base: openAIProtocol },
});

export const openAIResponsesRequester = createRequester().with({
  protocol: { base: openAIResponsesProtocol },
  policy: { recoveries: [openAIResponsesToolOutputRecovery] },
});

export const openAIResponsesBetaRequester = createRequester().with({
  protocol: { base: createOpenAIResponsesBetaProtocol() },
  policy: {
    recoveries: [openAIResponsesBackgroundRecovery, openAIResponsesToolOutputRecovery],
  },
});
