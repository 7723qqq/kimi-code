import { googleGenAIProtocol } from '@moonshot-ai/core/llm/builtin/protocol/google-genai/index';
import { googleAIPlanProtocol } from '@moonshot-ai/core/llm/builtin/protocol/google-ai-plan/index';
import { createRequester } from '@moonshot-ai/core/llm/requester';

export const googleGenAIRequester = createRequester().with({
  protocol: { base: googleGenAIProtocol },
});

export const googleVertexRequester = createRequester().with({
  protocol: { base: googleGenAIProtocol, options: { vertexai: true } },
});

export const googleAIPlanRequester = createRequester().with({
  protocol: { base: googleAIPlanProtocol, name: 'google-genai' },
});
