import type { ModelAlias, ThinkingEffort } from '@moonshot-ai/kimi-code-sdk';

import { DEFAULT_OAUTH_PROVIDER_NAME } from '#/constant/app';

/**
 * Project a thinking effort to the `[thinking]` config patch persisted to
 * config.toml. `'off'` disables thinking; `'on'` only persists `enabled`
 * (boolean models resolve back to `'on'` via `defaultThinkingEffortFor`).
 * A concrete effort persists as-is, except for Kimi subscription (OAuth)
 * models: there the persisted effort is capped at the model's declared
 * default effort (or the middle of `support_efforts` when undeclared), so
 * a pricier pick stays session-only instead of becoming the global default.
 */
export function thinkingEffortToConfig(
  effort: ThinkingEffort,
  model?: Pick<ModelAlias, 'provider' | 'supportEfforts' | 'defaultEffort'>,
): {
  enabled: boolean;
  effort?: string;
} {
  if (effort === 'off') return { enabled: false };
  if (effort === 'on') return { enabled: true };
  if (model?.provider !== DEFAULT_OAUTH_PROVIDER_NAME) return { enabled: true, effort };
  const efforts = model.supportEfforts ?? [];
  const picked = efforts.indexOf(effort);
  if (picked < 0) return { enabled: true, effort };
  const declared = model.defaultEffort === undefined ? -1 : efforts.indexOf(model.defaultEffort);
  const ceiling = declared < 0 ? Math.floor(efforts.length / 2) : declared;
  return { enabled: true, effort: picked >= ceiling ? efforts[ceiling]! : effort };
}

export function persistentFromConfig(
  config: { enabled?: boolean; persistent?: boolean } | undefined,
): boolean {
  if (config?.enabled === false) return false;
  return config?.persistent === true;
}

export function configuredPersistentFromConfig(
  config: { enabled?: boolean; persistent?: boolean } | undefined,
): boolean | undefined {
  if (config?.enabled === false) return false;
  return config?.persistent;
}

/**
 * Inverse of {@link thinkingEffortToConfig}: derive the runtime thinking effort
 * to activate a model with from the persisted `[thinking]` config. Returns
 * `'off'` when thinking is disabled, the configured concrete effort when set,
 * and `undefined` when thinking is enabled without a concrete effort so the
 * model's own default applies.
 */
export function thinkingEffortFromConfig(
  config: { enabled?: boolean; effort?: string } | undefined,
): ThinkingEffort | undefined {
  if (config?.enabled === false) return 'off';
  return config?.effort;
}
