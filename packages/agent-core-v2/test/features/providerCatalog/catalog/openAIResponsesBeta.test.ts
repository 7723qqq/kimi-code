import { describe, expect, it } from 'bun:test';

import { openAIResponsesToolOutputRecovery } from '@moonshot-ai/core/llm/builtin/protocol/openai-responses/index';
import { kimiResponsesRequester } from '@moonshot-ai/core/llm/builtin/provider/index';
import { contentsOf } from '@moonshot-ai/core/llm/requester';
import { coreProviderRequesters } from '#/features/providerCatalog/catalog/provider/provider-definition';
import { ProviderCatalogService } from '#/features/providerCatalog/catalog/providerCatalogService';
import type { Model } from '#/features/providerCatalog/catalog/model/catalog';
import { routeFor } from '#/features/providerCatalog/catalog/requester';

function model(
  providerType = 'openai_responses',
  overrides: Partial<Pick<Model, 'providerName' | 'endpoint'>> = {},
): Model {
  return {
    id: 'gpt-6.3-astra',
    aliases: [],
    protocol: 'openai_responses',
    providerType,
    spec: {
      provider: 'openai-responses',
      name: 'gpt-6.3-astra',
      capability: { thinking: true, tool_use: true },
      thinking: { supportEfforts: ['max', 'xhigh'] },
      maxContextSize: 1000000,
    },
    endpoint: overrides.endpoint ?? { baseUrl: 'https://api.example.test/v1', headers: {} },
    providerName: overrides.providerName ?? 'OpenAI',
  };
}

describe('OpenAI Responses beta requester routing', () => {
  it('keeps the stable requester when the experimental flag is disabled', () => {
    const route = routeFor(model(), coreProviderRequesters);

    expect(route.requester).toBe(coreProviderRequesters.openAIResponses);
    expect(route.options).not.toHaveProperty('beta');
  });

  it('selects the beta requester and enables its parameter transform when flagged', () => {
    const route = routeFor(model(), coreProviderRequesters, true);

    expect(route.requester).toBe(coreProviderRequesters.openAIResponsesBeta);
    expect(route.options).toMatchObject({ beta: { enabled: true } });
  });

  it('selects the beta requester when an explicit persistent request opts in', () => {
    const route = routeFor(model(), coreProviderRequesters, false, true);

    expect(route.requester).toBe(coreProviderRequesters.openAIResponsesBeta);
    expect(route.options).toMatchObject({ beta: { enabled: true } });
  });

  it.each(['max', 'xhigh'] as const)(
    'routes a complete persistent %s request to the beta requester without changing effort',
    (effort) => {
      const requester = new ProviderCatalogService().createRequester(model(), {
        model: { thinking: { effort, persistent: true } },
      });
      const contents = contentsOf(requester);

      expect(contents.protocol?.options).toMatchObject({ beta: { enabled: true } });
      expect(contents.model?.thinking).toMatchObject({ effort, persistent: true });
    },
  );

  it('keeps the Kimi Responses requester and its tool-output recovery', () => {
    const kimiModel = model('kimi');
    const route = routeFor(kimiModel, coreProviderRequesters, true);
    const requester = new ProviderCatalogService().createRequester(kimiModel);

    expect(route.providerId).toBe('openai-responses');
    expect(route.requester).toBe(kimiResponsesRequester);
    expect(route.options).not.toHaveProperty('beta');
    expect(contentsOf(requester).policy?.recoveries).toContain(openAIResponsesToolOutputRecovery);
  });

  it('does not enable the Responses beta route for Bedrock', () => {
    const route = routeFor(model('bedrock'), coreProviderRequesters, true);

    expect(route.requester).toBe(coreProviderRequesters.openAIResponses);
    expect(route.options).not.toHaveProperty('beta');
  });

  it('does not enable the Responses beta route for OpenCode or OpenRouter gateways', () => {
    const byProviderName = routeFor(
      model('openai_responses', {
        providerName: 'opencode',
        endpoint: { baseUrl: 'https://api.example.test/v1', headers: {} },
      }),
      coreProviderRequesters,
      true,
      true,
    );
    expect(byProviderName.requester).toBe(coreProviderRequesters.openAIResponses);
    expect(byProviderName.options).not.toHaveProperty('beta');

    const byOpenCodeUrl = routeFor(
      model('openai_responses', {
        providerName: 'custom-gateway',
        endpoint: { baseUrl: 'https://opencode.ai/zen/v1', headers: {} },
      }),
      coreProviderRequesters,
      false,
      true,
    );
    expect(byOpenCodeUrl.requester).toBe(coreProviderRequesters.openAIResponses);
    expect(byOpenCodeUrl.options).not.toHaveProperty('beta');

    const byOpenRouterUrl = routeFor(
      model('openai_responses', {
        providerName: 'custom-gateway',
        endpoint: { baseUrl: 'https://openrouter.ai/api/v1', headers: {} },
      }),
      coreProviderRequesters,
      true,
      true,
    );
    expect(byOpenRouterUrl.requester).toBe(coreProviderRequesters.openAIResponses);
    expect(byOpenRouterUrl.options).not.toHaveProperty('beta');
  });
});
