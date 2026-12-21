import Anthropic from '@anthropic-ai/sdk';

import type { ResolvedEndpoint } from '@moonshot-ai/core/llm/endpoint';
import {
  anthropicProtocol,
  buildDefaultHeaders,
} from '@moonshot-ai/core/llm/builtin/protocol/anthropic/index';
import { createRequester } from '@moonshot-ai/core/llm/requester';

function createClient(endpoint: ResolvedEndpoint): Anthropic {
  const defaultHeaders = buildDefaultHeaders(endpoint.headers);
  if (defaultHeaders['authorization'] === null) delete defaultHeaders['authorization'];
  return new Anthropic({
    apiKey: null,
    authToken: endpoint.apiKey ?? null,
    baseURL: endpoint.baseUrl ?? null,
    defaultHeaders,
    maxRetries: 0,
    fetch: endpoint.fetch,
  });
}

export const bedrockAnthropicProtocol = anthropicProtocol.with({
  client: createClient,
});

export const bedrockAnthropicRequester = createRequester().with({
  protocol: { base: bedrockAnthropicProtocol },
});
