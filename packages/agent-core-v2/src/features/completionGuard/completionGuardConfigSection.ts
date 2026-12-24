import { type EnvBindings, envBindings, stripEnvBoundFields } from '#/app/config/config';
import { registerConfigSection } from '#/app/config/configSectionContributions';

import {
  type CompletionGuardConfig,
  CompletionGuardConfigSchema,
  CompletionGuardModeSchema,
  completionGuardFromToml,
  completionGuardToToml,
} from './completionGuardConfig';

export {
  ACTIVATION_TIERS,
  ActivationTierSchema,
  CHEAT_ROLLBACK_POLICIES,
  CheatRollbackPolicySchema,
  CompletionGuardChecksSchema,
  CompletionGuardConfigSchema,
  CompletionGuardModeSchema,
  DEFAULT_EDIT_TOOL_NAMES,
  DEFAULT_GOAL_CHECK_TIMEOUT_MS,
  DEFAULT_GOAL_RED_REGEX,
  DEFAULT_MAX_ATTEMPTS_PER_ITEM,
  DEFAULT_MAX_ROLLBACKS_PER_ITEM,
  DEFAULT_MAX_STOPS_WITHOUT_PROGRESS,
  DEFAULT_PROACTIVE_EDIT_THRESHOLD,
  DEFAULT_PROACTIVE_LINE_THRESHOLD,
  DEFAULT_PROVIDER_POLICIES,
  DEFAULT_READ_TOOL_NAMES,
  DEFAULT_REPEAT_ACTION_THRESHOLD,
  DEFAULT_SHELL_TOOL_NAMES,
  DEFAULT_VERIFY_PATTERNS,
  ProviderGuardPolicySchema,
  RewriteLanguageSchema,
  completionGuardFromToml,
  completionGuardToToml,
  resolveEffectivePolicy,
} from './completionGuardConfig';
export type {
  ActivationTier,
  CheatRollbackPolicy,
  CompletionGuardChecks,
  CompletionGuardConfig,
  CompletionGuardMode,
  EffectiveChecksConfig,
  EffectiveGuardPolicy,
  ProviderGuardPolicy,
  RewriteLanguage,
} from './completionGuardConfig';

export const COMPLETION_GUARD_SECTION = 'completionGuard';

export const COMPLETION_GUARD_ENABLED_ENV = 'KIMI_COMPLETION_GUARD_ENABLED';
export const COMPLETION_GUARD_MODE_ENV = 'KIMI_COMPLETION_GUARD_MODE';

function parseBoolEnv(raw: string): boolean | undefined {
  const lower = raw.trim().toLowerCase();
  if (lower === '1' || lower === 'true' || lower === 'yes' || lower === 'on') return true;
  if (lower === '0' || lower === 'false' || lower === 'no' || lower === 'off') return false;
  return undefined;
}

function parseModeEnv(raw: string) {
  const parsed = CompletionGuardModeSchema.safeParse(raw.trim().toLowerCase());
  return parsed.success ? parsed.data : undefined;
}

export const completionGuardEnvBindings: EnvBindings<CompletionGuardConfig> = envBindings(
  CompletionGuardConfigSchema,
  {
    enabled: { env: COMPLETION_GUARD_ENABLED_ENV, parse: parseBoolEnv },
    mode: { env: COMPLETION_GUARD_MODE_ENV, parse: parseModeEnv },
  },
);

export const stripCompletionGuardEnv = stripEnvBoundFields(completionGuardEnvBindings);

registerConfigSection(COMPLETION_GUARD_SECTION, CompletionGuardConfigSchema, {
  fromToml: completionGuardFromToml,
  toToml: completionGuardToToml,
  env: completionGuardEnvBindings,
  stripEnv: stripCompletionGuardEnv,
});
