import { z } from 'zod';

import { camelToSnake, isPlainObject, plainObjectToToml, snakeToCamel } from '#/app/config/toml';
import {
  CONTROL_ROUTING_MODES,
  type ControlRoutingMode,
  resolveControlRouting,
  resolveProviderWireCapabilities,
} from '#/features/returnShaping/wireCapabilities';

export const CompletionGuardModeSchema = z.enum([
  'off',
  'observe',
  'msg_only',
  'thinking_only',
  'thinking_and_msg',
  'prefill_thinking',
]);

export type CompletionGuardMode = z.infer<typeof CompletionGuardModeSchema>;

export const ACTIVATION_TIERS = {
  OFF: 'off',
  AUTO_LIGHT: 'auto_light',
  QUEUE_DRIVEN: 'queue_driven',
} as const;

export const ActivationTierSchema = z.enum(['off', 'auto_light', 'queue_driven']);

export type ActivationTier = z.infer<typeof ActivationTierSchema>;

export const CHEAT_ROLLBACK_POLICIES = {
  OFF: 'off',
  TIER_GUARDED: 'tier_guarded',
  ALWAYS: 'always',
} as const;

export const CheatRollbackPolicySchema = z.enum(['off', 'tier_guarded', 'always']);

export type CheatRollbackPolicy =
  (typeof CHEAT_ROLLBACK_POLICIES)[keyof typeof CHEAT_ROLLBACK_POLICIES];

export const RewriteLanguageSchema = z.enum(['en', 'zh']);

export type RewriteLanguage = z.infer<typeof RewriteLanguageSchema>;

export const ProviderGuardPolicySchema = z.object({
  thinkingMutable: z.boolean().optional(),
  supportsPrefill: z.boolean().optional(),
  preserveUnsignedThinking: z.boolean().optional(),
  mode: CompletionGuardModeSchema.optional(),
  rewriteLanguage: RewriteLanguageSchema.optional(),
  refinerModel: z.string().min(1).optional(),
  allowModels: z.array(z.string().min(1)).optional(),
  denyModels: z.array(z.string().min(1)).optional(),
});

export type ProviderGuardPolicy = z.infer<typeof ProviderGuardPolicySchema>;

export const CompletionGuardChecksSchema = z.object({
  verifyPatterns: z.array(z.string().min(1)).optional(),
  editToolNames: z.array(z.string().min(1)).optional(),
  readToolNames: z.array(z.string().min(1)).optional(),
  shellToolNames: z.array(z.string().min(1)).optional(),
  goalCheckCmd: z.string().optional(),
  goalRedRegex: z.string().min(1).optional(),
  goalCheckTimeoutMs: z.number().int().min(500).max(120_000).optional(),
});

export type CompletionGuardChecks = z.infer<typeof CompletionGuardChecksSchema>;

export const CompletionGuardConfigSchema = z.object({
  enabled: z.boolean().optional(),
  mode: CompletionGuardModeSchema.optional(),
  activationTier: ActivationTierSchema.optional(),
  immutableOracle: z.boolean().optional(),
  diffAntiCheat: z.boolean().optional(),
  quarantineBreaker: z.boolean().optional(),
  requiredToolChoice: z.boolean().optional(),
  thinkingShaping: z.boolean().optional(),
  maxStopsWithoutProgress: z.number().int().min(1).max(20).optional(),
  maxAttemptsPerItem: z.number().int().min(1).max(10).optional(),
  cheatRollbackPolicy: CheatRollbackPolicySchema.optional(),
  maxRollbacksPerItem: z.number().int().min(1).max(10).optional(),
  rollbackPatchLogDir: z.string().optional(),
  stripPrematureText: z.boolean().optional(),
  proactiveCheckpoints: z.boolean().optional(),
  proactiveEditThreshold: z.number().int().min(1).max(50).optional(),
  proactiveLineThreshold: z.number().int().min(20).max(5000).optional(),
  detectBlindWrite: z.boolean().optional(),
  repeatActionThreshold: z.number().int().min(2).max(10).optional(),
  rehydrateAfterCompaction: z.boolean().optional(),
  injectHostVerifyResult: z.boolean().optional(),
  refinerEnabled: z.boolean().optional(),
  refinerModel: z.string().min(1).optional(),
  auditLog: z.string().optional(),
  stateFile: z.string().optional(),
  checks: CompletionGuardChecksSchema.optional(),
  providers: z.record(z.string(), ProviderGuardPolicySchema).optional(),
});

export type CompletionGuardConfig = z.infer<typeof CompletionGuardConfigSchema>;

export const DEFAULT_VERIFY_PATTERNS: readonly string[] = [
  'cargo check',
  'cargo test',
  'cargo clippy',
  'bun test',
  'bun run test',
  'bun check',
  'bun run check',
  'bun run lint',
  'bun run e2e',
  'playwright test',
  'node --test',
  'run-split-suite.mjs',
  'run-package-tests.mjs',
  'vitest',
  'jest',
  'pytest',
  'python -m pytest',
  'python3 -m pytest',
  'python3 -m unittest',
  'mypy',
  'pyright',
  'ruff check',
  'eslint',
  'vue-tsc',
  'python -m unittest',
  'python manifest.py',
  'python3 manifest.py',
  'npm test',
  'pnpm test',
  'yarn test',
  'npm run test',
  'pnpm run test',
  'yarn run test',
  'npm run build',
  'pnpm run build',
  'yarn build',
  'npm run check',
  'pnpm run check',
  'yarn check',
  'go test',
  'tsc',
  'typecheck',
  'cargo fmt --check',
  'oxlint',
  'bun run build',
  'cargo build',
];

export const DEFAULT_EDIT_TOOL_NAMES: readonly string[] = [
  'write',
  'write_file',
  'writefile',
  'edit',
  'edit_file',
  'editfile',
  'str_replace_file',
  'strreplacefile',
  'replace_in_file',
  'apply_patch',
  'multi_edit',
  'multiedit',
  'delete_file',
  'notebook_edit',
];

export const DEFAULT_READ_TOOL_NAMES: readonly string[] = [
  'read',
  'read_file',
  'readfile',
  'view_file',
  'open_file',
];

export const DEFAULT_SHELL_TOOL_NAMES: readonly string[] = [
  'shell',
  'bash',
  'run_command',
  'exec',
  'pwsh',
  'powershell',
  'terminal',
];

export const DEFAULT_GOAL_RED_REGEX = 'RED:\\s*(\\d+)';
export const DEFAULT_GOAL_CHECK_TIMEOUT_MS = 15_000;
export const DEFAULT_MAX_STOPS_WITHOUT_PROGRESS = 3;
export const DEFAULT_MAX_ATTEMPTS_PER_ITEM = 3;
export const DEFAULT_MAX_ROLLBACKS_PER_ITEM = 2;
export const DEFAULT_PROACTIVE_EDIT_THRESHOLD = 4;
export const DEFAULT_PROACTIVE_LINE_THRESHOLD = 250;
export const DEFAULT_REPEAT_ACTION_THRESHOLD = 2;

   
                                                                        
                                                                                                            
                                                                                                   
                                                                                                   
                                                     
   
export const DEFAULT_PROVIDER_POLICIES: Readonly<Record<string, ProviderGuardPolicy>> = {
  'minimax-cn-coding-plan': {
    thinkingMutable: false,
    supportsPrefill: false,
    mode: 'msg_only',
    rewriteLanguage: 'en',
    allowModels: ['DeepSeek-Flash'],
  },
  LongCat: {
    thinkingMutable: false,
    supportsPrefill: true,
    mode: 'msg_only',
    rewriteLanguage: 'en',
  },
};

export interface EffectiveChecksConfig {
  readonly verifyPatterns: readonly string[];
  readonly editToolNames: ReadonlySet<string>;
  readonly readToolNames: ReadonlySet<string>;
  readonly shellToolNames: ReadonlySet<string>;
  readonly goalCheckCmd: string;
  readonly goalRedRegex: string;
  readonly goalCheckTimeoutMs: number;
}

export interface EffectiveGuardPolicy {
  readonly active: boolean;
  readonly mode: CompletionGuardMode;
  readonly activationTier: ActivationTier;
  readonly immutableOracle: boolean;
  readonly diffAntiCheat: boolean;
  readonly quarantineBreaker: boolean;
  readonly requiredToolChoice: boolean;
  readonly thinkingShaping: boolean;
  readonly controlRoutingMode: ControlRoutingMode;
  readonly stackRequiredToolChoice: boolean;
  readonly thinkingMutable: boolean;
  readonly supportsPrefill: boolean;
  readonly preserveUnsignedThinking: boolean;
  readonly rewriteLanguage: RewriteLanguage;
  readonly maxStopsWithoutProgress: number;
  readonly maxAttemptsPerItem: number;
  readonly cheatRollbackPolicy: CheatRollbackPolicy;
  readonly maxRollbacksPerItem: number;
  readonly rollbackPatchLogDir: string | undefined;
  readonly stripPrematureText: boolean;
  readonly proactiveCheckpoints: boolean;
  readonly proactiveEditThreshold: number;
  readonly proactiveLineThreshold: number;
  readonly detectBlindWrite: boolean;
  readonly repeatActionThreshold: number;
  readonly rehydrateAfterCompaction: boolean;
  readonly injectHostVerifyResult: boolean;
  readonly refinerEnabled: boolean;
  readonly refinerModel: string | undefined;
  readonly auditLog: string | undefined;
  readonly stateFile: string | undefined;
  readonly checks: EffectiveChecksConfig;
  readonly downgradedToMsgOnly: boolean;
  readonly prefillDisabled: boolean;
}

function matchesModelList(model: string, list: readonly string[] | undefined): boolean {
  if (list === undefined || list.length === 0) return false;
  const target = model.toLowerCase();
  return list.some((entry) => {
    const candidate = entry.toLowerCase();
    return target === candidate || target.includes(candidate);
  });
}

function downgradeModeForNonMutable(mode: CompletionGuardMode): CompletionGuardMode {
  if (
    mode === 'thinking_and_msg' ||
    mode === 'thinking_only' ||
    mode === 'prefill_thinking'
  ) {
    return 'msg_only';
  }
  return mode;
}

export function resolveEffectivePolicy(
  config: CompletionGuardConfig | undefined,
  provider: string,
  model: string,
  downgradedModels: ReadonlySet<string> = new Set(),
  prefillDisabledModels: ReadonlySet<string> = new Set(),
): EffectiveGuardPolicy {
  const checks: EffectiveChecksConfig = {
    verifyPatterns: config?.checks?.verifyPatterns ?? DEFAULT_VERIFY_PATTERNS,
    editToolNames: new Set(
      (config?.checks?.editToolNames ?? DEFAULT_EDIT_TOOL_NAMES).map((name) => name.toLowerCase()),
    ),
    readToolNames: new Set(
      (config?.checks?.readToolNames ?? DEFAULT_READ_TOOL_NAMES).map((name) => name.toLowerCase()),
    ),
    shellToolNames: new Set(
      (config?.checks?.shellToolNames ?? DEFAULT_SHELL_TOOL_NAMES).map((name) => name.toLowerCase()),
    ),
    goalCheckCmd: config?.checks?.goalCheckCmd?.trim() ?? '',
    goalRedRegex: config?.checks?.goalRedRegex ?? DEFAULT_GOAL_RED_REGEX,
    goalCheckTimeoutMs: config?.checks?.goalCheckTimeoutMs ?? DEFAULT_GOAL_CHECK_TIMEOUT_MS,
  };

  if (config === undefined || config.enabled === false) {
    return {
      active: false,
      mode: 'off',
      activationTier: ACTIVATION_TIERS.OFF,
      immutableOracle: false,
      diffAntiCheat: false,
      quarantineBreaker: false,
      requiredToolChoice: false,
      thinkingShaping: false,
      controlRoutingMode: CONTROL_ROUTING_MODES.APPEND_ONLY_TAIL,
      stackRequiredToolChoice: false,
      thinkingMutable: false,
      supportsPrefill: false,
      preserveUnsignedThinking: false,
      rewriteLanguage: 'en',
      maxStopsWithoutProgress: config?.maxStopsWithoutProgress ?? DEFAULT_MAX_STOPS_WITHOUT_PROGRESS,
      maxAttemptsPerItem: config?.maxAttemptsPerItem ?? DEFAULT_MAX_ATTEMPTS_PER_ITEM,
      cheatRollbackPolicy: CHEAT_ROLLBACK_POLICIES.OFF,
      maxRollbacksPerItem: config?.maxRollbacksPerItem ?? DEFAULT_MAX_ROLLBACKS_PER_ITEM,
      rollbackPatchLogDir: config?.rollbackPatchLogDir,
      stripPrematureText: config?.stripPrematureText ?? true,
      proactiveCheckpoints: false,
      proactiveEditThreshold: config?.proactiveEditThreshold ?? DEFAULT_PROACTIVE_EDIT_THRESHOLD,
      proactiveLineThreshold: config?.proactiveLineThreshold ?? DEFAULT_PROACTIVE_LINE_THRESHOLD,
      detectBlindWrite: config?.detectBlindWrite ?? true,
      repeatActionThreshold: config?.repeatActionThreshold ?? DEFAULT_REPEAT_ACTION_THRESHOLD,
      rehydrateAfterCompaction: config?.rehydrateAfterCompaction ?? true,
      injectHostVerifyResult: false,
      refinerEnabled: false,
      refinerModel: undefined,
      auditLog: config?.auditLog,
      stateFile: config?.stateFile,
      checks,
      downgradedToMsgOnly: false,
      prefillDisabled: false,
    };
  }

  const baseMode: CompletionGuardMode = config.mode ?? (config.enabled ? 'thinking_and_msg' : 'off');
  const defaultPolicy = DEFAULT_PROVIDER_POLICIES[provider];
  const userPolicy = config.providers?.[provider];
  const mergedPolicy: ProviderGuardPolicy = {
    ...defaultPolicy,
    ...userPolicy,
  };

  const denied = matchesModelList(model, mergedPolicy.denyModels);
  const allowFiltered =
    mergedPolicy.allowModels !== undefined &&
    mergedPolicy.allowModels.length > 0 &&
    !matchesModelList(model, mergedPolicy.allowModels);

  const modelKey = `${provider}:${model}`;
  const runtimeDowngraded = downgradedModels.has(modelKey);
  const prefillDisabled = prefillDisabledModels.has(modelKey);
  const wireCaps = resolveProviderWireCapabilities(provider, model);

  let mode: CompletionGuardMode = denied ? 'off' : (mergedPolicy.mode ?? baseMode);
  const thinkingShapeAllowed =
    wireCaps.providerFamily !== 'deepseek_reasoning' || wireCaps.supportsThinkingShaping;
  let thinkingMutable =
    !denied && !allowFiltered && thinkingShapeAllowed && (mergedPolicy.thinkingMutable ?? false);
   
  const explicitGenericPrefillOptIn =
    wireCaps.providerFamily === 'generic' && userPolicy?.supportsPrefill === true;
  const supportsPrefill =
    !denied &&
    !allowFiltered &&
    !prefillDisabled &&
    (wireCaps.allowPrefillThinking || explicitGenericPrefillOptIn) &&
    (mergedPolicy.supportsPrefill ?? false);

  if (mode === 'prefill_thinking' && !supportsPrefill) {
    mode = thinkingMutable ? 'thinking_and_msg' : 'msg_only';
  }

  if (runtimeDowngraded) {
    thinkingMutable = false;
    mode = downgradeModeForNonMutable(mode);
  } else if (!thinkingMutable) {
    mode = downgradeModeForNonMutable(mode);
  }

  const active = mode !== 'off';
  const activationTier: ActivationTier = !active
    ? ACTIVATION_TIERS.OFF
    : (config.activationTier ??
      (checks.goalCheckCmd.length > 0 ? ACTIVATION_TIERS.QUEUE_DRIVEN : ACTIVATION_TIERS.AUTO_LIGHT));
  const thinkingShaping = config.thinkingShaping ?? true;
  const requiredToolChoice = config.requiredToolChoice ?? true;
  const routing = resolveControlRouting(wireCaps, {
    thinkingShapingEnabled: thinkingShaping && thinkingMutable,
    requiredToolChoiceEnabled: requiredToolChoice,
    thinkingDowngraded: runtimeDowngraded,
  });
  return {
    active,
    mode,
    activationTier,
    immutableOracle: config.immutableOracle ?? true,
    diffAntiCheat: config.diffAntiCheat ?? true,
    quarantineBreaker: config.quarantineBreaker ?? true,
    requiredToolChoice,
    thinkingShaping,
    controlRoutingMode: routing.mode,
    stackRequiredToolChoice: routing.useThinkingShaping && routing.useRequiredToolChoice,
    thinkingMutable,
    supportsPrefill,
    preserveUnsignedThinking: mergedPolicy.preserveUnsignedThinking ?? thinkingMutable,
    rewriteLanguage: mergedPolicy.rewriteLanguage ?? 'en',
    maxStopsWithoutProgress: config.maxStopsWithoutProgress ?? DEFAULT_MAX_STOPS_WITHOUT_PROGRESS,
    maxAttemptsPerItem: config.maxAttemptsPerItem ?? DEFAULT_MAX_ATTEMPTS_PER_ITEM,
    cheatRollbackPolicy: config.cheatRollbackPolicy ?? CHEAT_ROLLBACK_POLICIES.OFF,
    maxRollbacksPerItem: config.maxRollbacksPerItem ?? DEFAULT_MAX_ROLLBACKS_PER_ITEM,
    rollbackPatchLogDir: config.rollbackPatchLogDir,
    stripPrematureText: config.stripPrematureText ?? true,
    proactiveCheckpoints: config.proactiveCheckpoints ?? true,
    proactiveEditThreshold: config.proactiveEditThreshold ?? DEFAULT_PROACTIVE_EDIT_THRESHOLD,
    proactiveLineThreshold: config.proactiveLineThreshold ?? DEFAULT_PROACTIVE_LINE_THRESHOLD,
    detectBlindWrite: config.detectBlindWrite ?? true,
    repeatActionThreshold: config.repeatActionThreshold ?? DEFAULT_REPEAT_ACTION_THRESHOLD,
    rehydrateAfterCompaction: config.rehydrateAfterCompaction ?? true,
    injectHostVerifyResult: config.injectHostVerifyResult ?? true,
    refinerEnabled: config.refinerEnabled ?? false,
    refinerModel: mergedPolicy.refinerModel ?? config.refinerModel,
    auditLog: config.auditLog,
    stateFile: config.stateFile,
    checks,
    downgradedToMsgOnly: runtimeDowngraded,
    prefillDisabled,
  };
}

function transformRecordKeys(raw: Record<string, unknown>, fn: (key: string) => string): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(raw)) {
    out[fn(key)] = value;
  }
  return out;
}

export function completionGuardFromToml(raw: unknown): unknown {
  if (!isPlainObject(raw)) return raw;
  const top = transformRecordKeys(raw, snakeToCamel);
  if (isPlainObject(top['checks'])) {
    top['checks'] = transformRecordKeys(top['checks'], snakeToCamel);
  }
  if (isPlainObject(top['providers'])) {
    const providers: Record<string, unknown> = {};
    for (const [providerName, policy] of Object.entries(top['providers'])) {
      providers[providerName] = isPlainObject(policy)
        ? transformRecordKeys(policy, snakeToCamel)
        : policy;
    }
    top['providers'] = providers;
  }
  return top;
}

export function completionGuardToToml(value: unknown, rawSnake: unknown): unknown {
  if (!isPlainObject(value)) return value;
  const rawRecord = isPlainObject(rawSnake) ? rawSnake : {};
  const out = plainObjectToToml(value, rawRecord);
  if (isPlainObject(value['checks'])) {
    out['checks'] = plainObjectToToml(
      value['checks'],
      isPlainObject(rawRecord['checks']) ? rawRecord['checks'] : {},
    );
  }
  if (isPlainObject(value['providers'])) {
    const rawProviders = isPlainObject(rawRecord['providers']) ? rawRecord['providers'] : {};
    const providersOut: Record<string, unknown> = {};
    for (const [providerName, policy] of Object.entries(value['providers'])) {
      if (isPlainObject(policy)) {
        providersOut[providerName] = transformRecordKeys(policy, camelToSnake);
      } else if (policy !== undefined) {
        providersOut[providerName] = policy;
      } else if (providerName in rawProviders) {
        providersOut[providerName] = rawProviders[providerName];
      }
    }
    out['providers'] = providersOut;
  }
  return out;
}
