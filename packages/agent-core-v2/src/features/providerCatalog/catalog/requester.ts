import type { LlmRequest } from '@moonshot-ai/core/llm/request';
import type { LlmRequester } from '@moonshot-ai/core/llm/requester';
import type { Model } from '#/features/providerCatalog/catalog/model/catalog';
import type { Protocol } from '#/features/providerCatalog/catalog/protocol/protocol';
import { getProviderDefinition } from '#/features/providerCatalog/catalog/provider/provider-definition';

export type RequestModel = Pick<Model, 'id' | 'providerType' | 'protocol' | 'spec' | 'endpoint'>;

export function requestModelOf(request: LlmRequest): RequestModel {
  return {
    id: request.attributes?.modelAlias ?? request.model.spec.name,
    providerType: request.attributes?.providerType,
    protocol: request.protocol.name ?? protocolOfProviderId(request.model.spec.provider),
    spec: request.model.spec,
    endpoint: request.endpoint ?? {},
  };
}

function protocolOfProviderId(providerId: string): Protocol {
  switch (providerId) {
    case 'openai-responses':
      return 'openai_responses';
    case 'anthropic':
      return 'anthropic';
    case 'google_genai':
      return 'google-genai';
    default:
      return 'openai';
  }
}

interface AdapterRoute {
  readonly requester: LlmRequester<'protocol'>;
  readonly options?: unknown;
  readonly providerId: string;
}

function openAIReasoningKeyFor(model: Model): string | undefined {
  return model.providerOptions?.reasoningKey ?? model.reasoningKey;
}

const UNSUPPORTED_RESPONSES_BETA_PROVIDERS = new Set(['opencode', 'openrouter']);
const UNSUPPORTED_RESPONSES_BETA_DOMAINS = ['opencode.ai', 'openrouter.ai'] as const;

function matchesDomain(hostname: string, domain: string): boolean {
  return hostname === domain || hostname.endsWith(`.${domain}`);
}

export function supportsOpenAIResponsesBackgroundEndpoint(
  model: {
    readonly providerName?: string;
    readonly endpoint?: { readonly baseUrl?: string };
  },
): boolean {
  const providerName = model.providerName?.trim().toLowerCase();
  if (providerName !== undefined && UNSUPPORTED_RESPONSES_BETA_PROVIDERS.has(providerName)) {
    return false;
  }
  const baseUrl = model.endpoint?.baseUrl?.trim();
  if (baseUrl === undefined || baseUrl.length === 0) return true;
  try {
    const hostname = new URL(baseUrl).hostname.toLowerCase();
    return !UNSUPPORTED_RESPONSES_BETA_DOMAINS.some((domain) => matchesDomain(hostname, domain));
  } catch {
    return true;
  }
}

export function routeFor(
  model: Model,
  presets: ProviderRequesterPresets,
  responsesBetaEnabled = false,
  persistentRequested = false,
): AdapterRoute {
  const definition =
    model.providerType === undefined
      ? undefined
      : getProviderDefinition(model.providerType, model.protocol);
  switch (model.protocol) {
    case 'openai':
      return {
        requester: definition?.requester ?? presets.openAI,
        options: {
          reasoningKey:
            definition?.requester === undefined ? openAIReasoningKeyFor(model) : undefined,
          toolMessageConversion:
            model.providerOptions?.toolMessageConversion ??
            (definition?.requester === undefined ? undefined : 'keep_parts'),
        },
        providerId: 'openai',
      };
    case 'openai_responses': {
      const useBeta =
        (responsesBetaEnabled || persistentRequested) &&
        presets.openAIResponsesBeta !== undefined &&
        definition?.requester === undefined &&
        definition?.id !== 'bedrock' &&
        supportsOpenAIResponsesBackgroundEndpoint(model);
      return {
        requester:
          definition?.requester ??
          (useBeta ? presets.openAIResponsesBeta : presets.openAIResponses),
        options: {
          toolMessageConversion: model.providerOptions?.toolMessageConversion,
          ...(useBeta ? { beta: { enabled: true } } : {}),
        },
        providerId: 'openai-responses',
      };
    }
    case 'anthropic':
      return {
        requester: definition?.requester ?? presets.anthropic,
        options: { betaApi: model.providerOptions?.betaApi === true },
        providerId: 'anthropic',
      };
    case 'antigravity':
      if (definition?.requester !== undefined) {
        return { requester: definition.requester, providerId: 'antigravity' };
      }
      throw new Error(
        `Model '${model.id}' uses the antigravity protocol, which the core provider catalog cannot route; configure it through the v2 engine instead`,
      );
    case 'google-genai':
      if (definition?.requester !== undefined) {
        return {
          requester: definition.requester,
          providerId: model.providerType ?? 'google_genai',
        };
      }
      return model.providerOptions?.vertexai === true
        ? {
            requester: presets.googleVertex,
            options: {
              vertexai: true,
              project: model.providerOptions?.project,
              location: model.providerOptions?.location,
            },
            providerId: 'google_genai',
          }
        : {
            requester: presets.googleGenAI,
            providerId: 'google_genai',
          };
  }
}

export interface ProviderRequesterPresets {
  readonly openAI: LlmRequester<'protocol'>;
  readonly openAIResponses: LlmRequester<'protocol'>;
  readonly openAIResponsesBeta?: LlmRequester<'protocol'>;
  readonly anthropic: LlmRequester<'protocol'>;
  readonly googleGenAI: LlmRequester<'protocol'>;
  readonly googleVertex: LlmRequester<'protocol'>;
}

