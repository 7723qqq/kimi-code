import type { BearerTokenProvider } from '@moonshot-ai/kimi-code-account';

import { createOAuthCredentialProvider } from '#/credentials/credentials';
import type { LlmCredentialProvider } from '#/llm/requester/requester';

export function createKimiOAuthCredentialProvider(
  tokens: BearerTokenProvider,
): LlmCredentialProvider {
  return createOAuthCredentialProvider((options) => tokens.getAccessToken(options));
}
