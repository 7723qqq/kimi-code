import type { IBootstrapService } from '#/app/bootstrap/bootstrap';
import type { ClientKind } from '#/app/clientKind/clientKind';
import type { IConfigService } from '#/app/config/config';
import { registerConfigSection } from '#/app/config/configSectionContributions';

import { PromptPredictionConfigSchema, type PromptPredictionConfig } from './promptPredictionConfig';

export { PromptPredictionConfigSchema, type PromptPredictionConfig } from './promptPredictionConfig';

export const PROMPT_PREDICTION_SECTION = 'promptPrediction';

export const PROMPT_PREDICTION_DEFAULT_CLIENT_KINDS: ReadonlySet<ClientKind> = new Set([
  'cli',
  'cli/web',
  'cli/rc',
  'desktop',
  'desktop/rc',
]);

export function isPromptPredictionEnabled(
  config: IConfigService,
  bootstrap: Pick<IBootstrapService, 'clientKind'>,
): boolean {
  if (
    bootstrap.clientKind !== undefined &&
    !PROMPT_PREDICTION_DEFAULT_CLIENT_KINDS.has(bootstrap.clientKind)
  ) {
    const { managedValue, memoryValue, envValue, userValue } =
      config.inspect<PromptPredictionConfig>(PROMPT_PREDICTION_SECTION);
    for (const layer of [managedValue, memoryValue, envValue, userValue]) {
      if (layer?.enabled !== undefined) return layer.enabled;
    }
    return false;
  }
  return config.get<PromptPredictionConfig>(PROMPT_PREDICTION_SECTION)?.enabled === true;
}

registerConfigSection(PROMPT_PREDICTION_SECTION, PromptPredictionConfigSchema, {
  defaultValue: { enabled: true },
});
