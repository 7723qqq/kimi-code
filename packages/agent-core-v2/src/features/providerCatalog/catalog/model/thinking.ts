import type { Protocol } from '#/features/providerCatalog/catalog/protocol/protocol';
import { getProviderDefinitions } from '../provider/provider-definition';
import type { IProviderCatalogService } from '#/features/providerCatalog/catalog/providerCatalogService';

export { type ThinkingConfig, wireHasProtocolThinkingDisable } from '#/llm-adapter/model/thinking';

export function drivesThinkingThroughTraits(providerType: string | undefined): boolean {
  if (providerType === undefined) return false;
  return getProviderDefinitions(providerType).some(
    (definition) => definition.thinkingDriven === true,
  );
}

export function requiresStrictThinkingValidation(
  registry: IProviderCatalogService,
  protocol: Protocol,
  providerType?: string,
): boolean {
  if (providerType === undefined) return false;
  return registry.resolveAdapterIdentity(protocol, providerType).strictThinkingValidation === true;
}
