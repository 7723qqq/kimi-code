export type ThinkingFoldStrategy =
  | 'drop_closed_turn'
  | 'strip_reasoning_content'
  | 'keep_encrypted_or_drop'
  | 'turn_fold_preserve_active_sig';

export type RefinerInjectionChannel = 'prefill_thinking' | 'tail_tool_result' | 'tail_user';

export interface ProviderWireCapabilities {
  readonly providerFamily: 'anthropic' | 'gemini' | 'openai_reasoning' | 'deepseek_reasoning' | 'kimi_reasoning' | 'longcat' | 'generic';
  readonly thinkingFoldStrategy: ThinkingFoldStrategy;
  readonly refinerInjectionChannel: RefinerInjectionChannel;
  readonly allowPrefillThinking: boolean;
  readonly supportsThinkingShaping: boolean;
  readonly supportsRequiredToolChoice: boolean;
  readonly explicitCacheBreakpoints: boolean;
  readonly cacheWriteMultiplier: number;
  readonly cacheReadMultiplier: number;
  readonly contextPriceCliffTokens?: number;
  readonly observedPrefixCacheEffective?: boolean;
}

export const CONTROL_ROUTING_MODES = {
  THINKING_AND_TOOL_CHOICE: 'thinking_and_tool_choice',
  THINKING_ONLY: 'thinking_only',
  REQUIRED_TOOL_CHOICE: 'required_tool_choice',
  APPEND_ONLY_TAIL: 'append_only_tail',
} as const;

export type ControlRoutingMode = (typeof CONTROL_ROUTING_MODES)[keyof typeof CONTROL_ROUTING_MODES];

export interface ControlRoutingDecision {
  readonly mode: ControlRoutingMode;
  readonly useThinkingShaping: boolean;
  readonly useRequiredToolChoice: boolean;
  readonly useAppendOnlyTail: boolean;
}

export interface ControlRoutingOptions {
  readonly thinkingShapingEnabled?: boolean;
  readonly requiredToolChoiceEnabled?: boolean;
  readonly thinkingDowngraded?: boolean;
  readonly toolChoiceDowngraded?: boolean;
}

export function resolveControlRouting(
  caps: ProviderWireCapabilities,
  options: ControlRoutingOptions = {},
): ControlRoutingDecision {
  const canShapeThinking =
    caps.supportsThinkingShaping &&
    options.thinkingShapingEnabled !== false &&
    options.thinkingDowngraded !== true;
  const canRequireTool =
    caps.supportsRequiredToolChoice &&
    options.requiredToolChoiceEnabled !== false &&
    options.toolChoiceDowngraded !== true;

  if (canShapeThinking && canRequireTool) {
    return {
      mode: CONTROL_ROUTING_MODES.THINKING_AND_TOOL_CHOICE,
      useThinkingShaping: true,
      useRequiredToolChoice: true,
      useAppendOnlyTail: false,
    };
  }
  if (canShapeThinking) {
    return {
      mode: CONTROL_ROUTING_MODES.THINKING_ONLY,
      useThinkingShaping: true,
      useRequiredToolChoice: false,
      useAppendOnlyTail: false,
    };
  }
  if (canRequireTool) {
    return {
      mode: CONTROL_ROUTING_MODES.REQUIRED_TOOL_CHOICE,
      useThinkingShaping: false,
      useRequiredToolChoice: true,
      useAppendOnlyTail: false,
    };
  }
  return {
    mode: CONTROL_ROUTING_MODES.APPEND_ONLY_TAIL,
    useThinkingShaping: false,
    useRequiredToolChoice: false,
    useAppendOnlyTail: true,
  };
}

export interface TokenUsageBillingInput {
  readonly inputTokens: number;
  readonly outputTokens: number;
  readonly cacheWriteTokens?: number;
  readonly cacheReadTokens?: number;
}

export interface ProviderPricingPerMillion {
  readonly inputPerM: number;
  readonly outputPerM: number;
  readonly cacheWriteMultiplier?: number;
  readonly cacheReadMultiplier?: number;
}

const CAPABILITIES_TABLE: Readonly<Record<ProviderWireCapabilities['providerFamily'], ProviderWireCapabilities>> = {
  anthropic: {
    providerFamily: 'anthropic',
    thinkingFoldStrategy: 'drop_closed_turn',
    refinerInjectionChannel: 'tail_tool_result',
    allowPrefillThinking: false,
    supportsThinkingShaping: false,
    supportsRequiredToolChoice: false,
    explicitCacheBreakpoints: true,
    cacheWriteMultiplier: 1.25,
    cacheReadMultiplier: 0.1,
    contextPriceCliffTokens: 200_000,
  },
  gemini: {
    providerFamily: 'gemini',
    thinkingFoldStrategy: 'turn_fold_preserve_active_sig',
    refinerInjectionChannel: 'tail_tool_result',
    allowPrefillThinking: false,
    supportsThinkingShaping: false,
    supportsRequiredToolChoice: true,
    explicitCacheBreakpoints: false,
    cacheWriteMultiplier: 1.0,
    cacheReadMultiplier: 0.25,
    contextPriceCliffTokens: 200_000,
  },
  openai_reasoning: {
    providerFamily: 'openai_reasoning',
    thinkingFoldStrategy: 'keep_encrypted_or_drop',
    refinerInjectionChannel: 'tail_tool_result',
    allowPrefillThinking: false,
    supportsThinkingShaping: false,
    supportsRequiredToolChoice: true,
    explicitCacheBreakpoints: false,
    cacheWriteMultiplier: 1.0,
    cacheReadMultiplier: 0.5,
  },
  deepseek_reasoning: {
    providerFamily: 'deepseek_reasoning',
    thinkingFoldStrategy: 'strip_reasoning_content',
    refinerInjectionChannel: 'prefill_thinking',
    allowPrefillThinking: true,
    supportsThinkingShaping: true,
    supportsRequiredToolChoice: false,
    explicitCacheBreakpoints: false,
    cacheWriteMultiplier: 1.0,
    cacheReadMultiplier: 0.1,
  },
  kimi_reasoning: {
    providerFamily: 'kimi_reasoning',
    thinkingFoldStrategy: 'strip_reasoning_content',
    refinerInjectionChannel: 'tail_tool_result',
    allowPrefillThinking: false,
    supportsThinkingShaping: false,
    supportsRequiredToolChoice: true,
    explicitCacheBreakpoints: false,
    cacheWriteMultiplier: 1.0,
    cacheReadMultiplier: 0.1,
  },
  longcat: {
    providerFamily: 'longcat',
    thinkingFoldStrategy: 'strip_reasoning_content',
    refinerInjectionChannel: 'tail_tool_result',
    allowPrefillThinking: false,
    supportsThinkingShaping: false,
    supportsRequiredToolChoice: false,
    explicitCacheBreakpoints: false,
    cacheWriteMultiplier: 1.0,
    cacheReadMultiplier: 0.1,
    observedPrefixCacheEffective: false,
  },
  generic: {
    providerFamily: 'generic',
    thinkingFoldStrategy: 'drop_closed_turn',
    refinerInjectionChannel: 'tail_tool_result',
    allowPrefillThinking: false,
    supportsThinkingShaping: false,
    supportsRequiredToolChoice: true,
    explicitCacheBreakpoints: false,
    cacheWriteMultiplier: 1.0,
    cacheReadMultiplier: 0.25,
  },
};

export function resolveProviderWireCapabilities(
  provider: string,
  model: string,
  protocol?: string,
): ProviderWireCapabilities {
  const p = provider.trim().toLowerCase();
  const m = model.trim().toLowerCase();
  const proto = protocol?.trim().toLowerCase() ?? '';

  if (
    p.includes('anthropic') ||
    (p.includes('bedrock') && (proto === 'anthropic' || proto === '' || m.includes('claude'))) ||
    m.includes('claude')
  ) {
    return CAPABILITIES_TABLE.anthropic;
  }
  if (p.includes('gemini') || p.includes('google') || m.includes('gemini')) {
    return CAPABILITIES_TABLE.gemini;
  }
  if (
    (p.includes('openai') && (/\bo[134](?:-|$)/.test(m) || m.includes('gpt-5'))) ||
    /(?:^|\/)o[134](?:-|$)/.test(m) ||
    /(?:^|\/)gpt-5(?:[-.]|$)/.test(m)
  ) {
    return CAPABILITIES_TABLE.openai_reasoning;
  }
  if (p.includes('longcat') || m.includes('longcat')) {
    return CAPABILITIES_TABLE.longcat;
  }
  if (
    p === 'minimax-cn-coding-plan' &&
    m.includes('deepseek')
  ) {
    return CAPABILITIES_TABLE.deepseek_reasoning;
  }
  if (m.includes('deepseek')) {
    return {
      ...CAPABILITIES_TABLE.deepseek_reasoning,
      allowPrefillThinking: false,
      supportsThinkingShaping: false,
      refinerInjectionChannel: 'tail_tool_result',
    };
  }
  if (p.includes('moonshot') || p.includes('kimi') || m.includes('kimi')) {
    return proto === 'anthropic'
      ? { ...CAPABILITIES_TABLE.kimi_reasoning, explicitCacheBreakpoints: true }
      : CAPABILITIES_TABLE.kimi_reasoning;
  }
  return proto === 'anthropic'
    ? { ...CAPABILITIES_TABLE.generic, explicitCacheBreakpoints: true }
    : CAPABILITIES_TABLE.generic;
}





export function computeCacheHitRatio(usage: {
  readonly inputTokens: number;
  readonly cacheWriteTokens?: number;
  readonly cacheReadTokens?: number;
}): number | undefined {
  const write = Math.max(0, usage.cacheWriteTokens ?? 0);
  const read = Math.max(0, usage.cacheReadTokens ?? 0);
  const uncached = Math.max(0, usage.inputTokens);
  const total = uncached + write + read;
  if (total <= 0) return undefined;
  return Number((read / total).toFixed(4));
}




export function computeRequestUsdCost(
  usage: TokenUsageBillingInput,
  pricing: ProviderPricingPerMillion,
): number {
  const writeMult = pricing.cacheWriteMultiplier ?? 1.0;
  const readMult = pricing.cacheReadMultiplier ?? 0.1;
  const inputUsd = (Math.max(0, usage.inputTokens) * pricing.inputPerM) / 1_000_000;
  const writeUsd = (Math.max(0, usage.cacheWriteTokens ?? 0) * pricing.inputPerM * writeMult) / 1_000_000;
  const readUsd = (Math.max(0, usage.cacheReadTokens ?? 0) * pricing.inputPerM * readMult) / 1_000_000;
  const outputUsd = (Math.max(0, usage.outputTokens) * pricing.outputPerM) / 1_000_000;
  return Number((inputUsd + writeUsd + readUsd + outputUsd).toFixed(8));
}

export const OBSERVED_CACHE_EWMA_ALPHA = 0.35;
export const ADAPTIVE_CACHE_MIN_SAMPLES = 2;
export const ADAPTIVE_CACHE_LOW_HIT_RATIO = 0.15;
export const ADAPTIVE_CACHE_HIGH_HIT_RATIO = 0.35;
export const ADAPTIVE_CACHE_INEFFECTIVE_READ_MULT = 0.9;
export const ADAPTIVE_CACHE_MIN_EPOCH_GAIN_TOKENS = 4_000;

export class AdaptiveCacheHitTracker {
  private ema: number | undefined;
  private samples = 0;

  observe(hitRatio: number | undefined): void {
    if (hitRatio === undefined || !Number.isFinite(hitRatio)) return;
    const clamped = Math.min(1, Math.max(0, hitRatio));
    this.ema =
      this.ema === undefined
        ? clamped
        : this.ema * (1 - OBSERVED_CACHE_EWMA_ALPHA) + clamped * OBSERVED_CACHE_EWMA_ALPHA;
    this.samples += 1;
  }

  observeUsage(
    usage:
      | {
          readonly inputOther: number;
          readonly inputCacheRead?: number;
          readonly inputCacheCreation?: number;
        }
      | undefined,
  ): void {
    if (usage === undefined) return;
    const total =
      usage.inputOther + (usage.inputCacheRead ?? 0) + (usage.inputCacheCreation ?? 0);
    if (total <= 0) return;
    this.observe((usage.inputCacheRead ?? 0) / total);
  }

  get estimate(): number | undefined {
    return this.ema;
  }

  get sampleCount(): number {
    return this.samples;
  }

  reset(): void {
    this.ema = undefined;
    this.samples = 0;
  }
}

export interface EffectiveCacheCostParams {
  readonly cacheReadMultiplier: number;
  readonly minEpochGainTokens: number | undefined;
  readonly observedHitRatio: number | undefined;
  readonly usingObserved: boolean;
}

export function effectiveCacheCostParams(
  wireCaps: ProviderWireCapabilities,
  tracker: AdaptiveCacheHitTracker,
): EffectiveCacheCostParams {
  const staticFallback = wireCaps.observedPrefixCacheEffective === false;
  const fallback = staticFallback
    ? {
        cacheReadMultiplier: ADAPTIVE_CACHE_INEFFECTIVE_READ_MULT,
        minEpochGainTokens: ADAPTIVE_CACHE_MIN_EPOCH_GAIN_TOKENS,
      }
    : {
        cacheReadMultiplier: wireCaps.cacheReadMultiplier,
        minEpochGainTokens: undefined,
      };
  const ema = tracker.estimate;
  if (ema === undefined || tracker.sampleCount < ADAPTIVE_CACHE_MIN_SAMPLES) {
    return { ...fallback, observedHitRatio: ema, usingObserved: false };
  }
  if (ema <= ADAPTIVE_CACHE_LOW_HIT_RATIO) {
    return {
      cacheReadMultiplier: ADAPTIVE_CACHE_INEFFECTIVE_READ_MULT,
      minEpochGainTokens: ADAPTIVE_CACHE_MIN_EPOCH_GAIN_TOKENS,
      observedHitRatio: ema,
      usingObserved: true,
    };
  }
  const baseReadMult = wireCaps.cacheReadMultiplier;
  if (ema >= ADAPTIVE_CACHE_HIGH_HIT_RATIO || baseReadMult >= ADAPTIVE_CACHE_INEFFECTIVE_READ_MULT) {
    return {
      cacheReadMultiplier: baseReadMult,
      minEpochGainTokens: undefined,
      observedHitRatio: ema,
      usingObserved: true,
    };
  }
  const t =
    (ema - ADAPTIVE_CACHE_LOW_HIT_RATIO) / (ADAPTIVE_CACHE_HIGH_HIT_RATIO - ADAPTIVE_CACHE_LOW_HIT_RATIO);
  const interpolated =
    ADAPTIVE_CACHE_INEFFECTIVE_READ_MULT + t * (baseReadMult - ADAPTIVE_CACHE_INEFFECTIVE_READ_MULT);
  return {
    cacheReadMultiplier: Number(interpolated.toFixed(3)),
    minEpochGainTokens: t >= 0.5 ? undefined : Math.round(ADAPTIVE_CACHE_MIN_EPOCH_GAIN_TOKENS * (1 - t * 2)),
    observedHitRatio: ema,
    usingObserved: true,
  };
}
