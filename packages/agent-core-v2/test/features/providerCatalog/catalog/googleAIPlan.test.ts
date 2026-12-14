import { describe, expect, it } from 'bun:test';

import { coreProviderRequesters, getProviderDefinition } from '#/features/providerCatalog/catalog/provider/provider-definition';
import { routeFor } from '#/features/providerCatalog/catalog/requester';

describe('google-ai-plan provider definition', () => {
  it('registers the plan requester and its per-user quota endpoint', () => {
    const definition = getProviderDefinition('google-ai-plan', 'google-genai');
    expect(definition).toBeDefined();
    expect(definition?.requester).toBe(coreProviderRequesters.googleAIPlan);
    expect(definition?.endpoint?.defaultBaseUrl).toBe(
      'https://generativelanguage.googleapis.com/v1beta',
    );
  });

  it('rejects antigravity models explicitly instead of misrouting them to the openai preset', () => {
    expect(() => routeFor({ protocol: 'antigravity', id: 'agy/model' } as never, coreProviderRequesters)).toThrow(
      'antigravity protocol',
    );
  });
});
