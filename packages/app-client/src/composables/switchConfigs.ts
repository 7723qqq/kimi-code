import type { ReadRequestOptions } from '@moonshot-ai/app-core/api';
import { EFFORT_SWITCH_CONFIG_NAME, MODEL_SWITCH_CONFIRM_CONFIG_NAME } from '@moonshot-ai/app-core/lib';
import { getKimiWebApi } from '../client/deps';
import { effortSwitchStore } from '../stores/effortSwitch';
import { modelSwitchConfirmStore } from '../stores/modelSwitchConfirm';

export async function refreshSwitchConfigs(options?: ReadRequestOptions): Promise<void> {
  let batch: Promise<Record<string, unknown>> | undefined;
  const load = () => (batch ??= getKimiWebApi().getClientConfigs(
    [MODEL_SWITCH_CONFIRM_CONFIG_NAME, EFFORT_SWITCH_CONFIG_NAME],
    options,
  ));
  await Promise.all([
    modelSwitchConfirmStore().refresh(options, load),
    effortSwitchStore().refresh(options, load),
  ]);
}
