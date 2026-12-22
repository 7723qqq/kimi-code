import { createHash } from 'node:crypto';
import { join } from 'pathe';

import { type LiveRef, ref } from '#/_base/di/instantiation';
import { Disposable } from '#/_base/di/lifecycle';
import { IBootstrapService } from '#/app/bootstrap/bootstrap';
import { ILogService } from '#/_base/log/log';
import { ScopeActivation, registerScopedService } from '#/_base/di/scope';
import { ContextSpliced } from '#/agent/contextMemory/contextEvents';
import { ContextUndone } from '#/agent/undo/undoService';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import type { ContextMessage } from '#/agent/contextMemory/types';
import { IAgentLoopService } from '#/agent/loop/loop';
import { IAgentProfileService } from '#/agent/profile/profile';
import { IAgentScopeContext, agentContextOfScope } from '#/agent/scopeContext/scopeContext';
import { IAgentStateService } from '#/agent/state/agentState';
import { IEventBus } from '#/app/event/eventBus';
import { IFlagService } from '#/app/flag/flag';
import { LifecycleScope } from '#/app/scopes';
import type { MicroCompactionFinishedEvent } from '#/app/telemetry/events';
import { ITelemetryService } from '#/app/telemetry/telemetry';
import { imagePricingForModel } from '#/llm-adapter/contract/modelFamily';
import {
  estimateTokensForContentParts,
  estimateTokensForMessages,
} from '#/llm-adapter/contract/tokens';
import { IHostClock } from '#/os/interface/hostClock';
import { ISessionContext } from '#/session/sessionContext/sessionContext';
import { ISessionTokenCountingService } from '#/features/tokenCounting/session/sessionTokenCounting';
import { IEventDispatcher } from '#/state/eventDispatcher';

import { MICRO_COMPACTION_FLAG_ID } from './flag';
import {
  DEFAULT_MICRO_COMPACTION_CONFIG,
  IAgentMicroCompactionService,
  type MicroCompactionConfig,
} from './microCompaction';
import {
  microCompactionKey,
  MicroCompactionApplied,
  MicroCompactionClamped,
} from './microCompactionOps';
import { ICompletionGuardService } from '#/features/completionGuard/completionGuard';
import { IProviderCatalogService } from '#/features/providerCatalog/catalog/providerCatalogService';
import { distillToolOutput } from '#/features/returnShaping/distiller';
import {
  loadEpochManifestSync,
  saveEpochManifestSync,
} from '#/features/returnShaping/epochManifest';
import {
  DEFAULT_HARD_WATERMARK_RATIO,
  estimateRemainingSteps,
  evaluateEpochFold,
  scanOptimalFoldCut,
  type FoldCandidateCut,
} from '#/features/returnShaping/epochScheduler';
import {
  buildFactCard,
  formatFactCard,
  isPinnedControlMessage,
} from '#/features/returnShaping/factCard';
import { FrozenReturnProjector } from '#/features/returnShaping/projector';
import { collectReturnReceipts } from '#/features/returnShaping/receipts';
import {
  AdaptiveCacheHitTracker,
  effectiveCacheCostParams,
  resolveProviderWireCapabilities,
} from '#/features/returnShaping/wireCapabilities';
import { isCacheReported } from '@moonshot-ai/core/llm/usage';
import type { Message as CoreMessage } from '@moonshot-ai/core/llm/message';
import { onUnexpectedError } from '#/_base/errors/unexpectedError';

const CONVERSATION_ROOT_HEAD_MESSAGES = 2;

interface TruncationEffect {
  readonly truncatedToolResultCount: number;
  readonly truncatedToolResultTokensBefore: number;
  readonly truncatedToolResultTokensAfter: number;
}

export class AgentMicroCompactionService
  extends Disposable
  implements IAgentMicroCompactionService
{
  declare readonly _serviceBrand: undefined;

  private _config: MicroCompactionConfig = { ...DEFAULT_MICRO_COMPACTION_CONFIG };
  private lastAssistantAt: number | null = null;
  private lastModelWireName: string | undefined;
  private lastSystemPromptHash: string | undefined;
  private pendingPiggybackFold = false;
  private lastProjectedCutoff = 0;
  private lastFrozenCompactPrefix: ContextMessage[] = [];
  private manifestLoaded = false;
  private manifestRootHash = '';
  private lastMutationEpoch = 0;
  private frozenFactCards: ReturnType<typeof buildFactCard>[] = [];
  private readonly frozenProjector = new FrozenReturnProjector();
  private readonly cacheHitTracker = new AdaptiveCacheHitTracker();
  private lastObservedUsageSig: string | undefined;

  constructor(
    @IFlagService private readonly flags: IFlagService,
    @IAgentContextMemoryService private readonly context: IAgentContextMemoryService,
    @IAgentScopeContext private readonly scopeContext: IAgentScopeContext,
    @ISessionTokenCountingService private readonly tokenCounting: ISessionTokenCountingService,
    @IAgentProfileService private readonly profile: IAgentProfileService,
    @IAgentLoopService private readonly loop: IAgentLoopService,
    @IAgentStateService private readonly agentState: IAgentStateService,
    @IEventDispatcher private readonly dispatcher: IEventDispatcher,
    @ITelemetryService private readonly telemetry: ITelemetryService,
    @IEventBus private readonly eventBus: IEventBus,
    @ISessionContext private readonly session: ISessionContext,
    @IHostClock private readonly clock: IHostClock,
    @ILogService private readonly log: ILogService,
    @ref(IBootstrapService) private readonly bootstrap?: LiveRef<IBootstrapService>,
    @ref(ICompletionGuardService)
    private readonly completionGuard?: LiveRef<ICompletionGuardService>,
    @ref(IProviderCatalogService)
    private readonly providerCatalog?: LiveRef<IProviderCatalogService>,
  ) {
    super();
    this.agentState.contributeState(microCompactionKey);
    this._register(
      this.loop.hooks.onWillBeginStep.register('micro-compaction', async (_ctx, next) => {
        this.detect();
        await next();
      }),
    );
    this._register(
      this.loop.hooks.onDidFinishStep.register('micro-compaction', async (_ctx, next) => {
        this.lastAssistantAt = this.clock.now().getTime();
        await next();
      }),
    );
    this._register(
      this.eventBus.subscribe(ContextSpliced, (event) => {
        if (event.deleteCount <= 0) return;
        if (event.start === 0) {
          this.resetFrozenState();
          return;
        }
        this.clampTo(event.start);
      }),
    );
    this._register(
      this.eventBus.subscribe(ContextUndone, () => {
        this.clampTo(this.context.get().length);
      }),
    );
    this._register(
      this.eventBus.subscribe((event) => {
        if (event.type !== 'core.loop.event') return;
        const payload = (event as { readonly agentId?: string; readonly event?: { readonly type?: string; readonly outcome?: { readonly type?: string } } });
        if (payload.agentId !== this.scopeContext.agentId) return;
        if (payload.event?.type === 'llm.ended' && payload.event.outcome?.type === 'done') {
          this.lastAssistantAt = this.clock.now().getTime();
        }
      }),
    );
  }

  private resetFrozenState(): void {
    this.lastProjectedCutoff = 0;
    this.lastFrozenCompactPrefix = [];
    this.frozenFactCards = [];
    this.pendingPiggybackFold = false;
    this.frozenProjector.restoreState({ epochRevision: 0, frozenWatermarkIndex: 0, prefixHashes: [] });
  }

  private resolveManifestPath(): string | undefined {
    const boot = this.bootstrap?.current;
    if (boot === undefined) return undefined;
    return join(boot.homeDir, this.scopeContext.scope('micro-compaction'), 'epoch-manifest.json');
  }

  private computeConversationRootHash(messages: readonly ContextMessage[]): string {
    const head = messages.slice(0, CONVERSATION_ROOT_HEAD_MESSAGES).map((message) => ({
      role: message.role,
      content: message.content,
      toolCallId: message.toolCallId,
    }));
    return createHash('sha256').update(JSON.stringify(head)).digest('hex').slice(0, 16);
  }

  private computeRawPrefixHash(messages: readonly ContextMessage[], cutoff: number): string {
    const slice = messages.slice(0, cutoff).map((message) => ({
      role: message.role,
      content: message.content,
      toolCalls: message.toolCalls,
      toolCallId: message.toolCallId,
    }));
    return createHash('sha256').update(JSON.stringify(slice)).digest('hex').slice(0, 16);
  }

  private ensureManifestLoaded(messages: readonly ContextMessage[]): void {
    const rootHash = this.computeConversationRootHash(messages);
    if (this.manifestLoaded) {
      this.manifestRootHash = rootHash;
      return;
    }
    this.manifestLoaded = true;
    this.manifestRootHash = rootHash;
    const path = this.resolveManifestPath();
    if (path === undefined) return;
    const manifest = loadEpochManifestSync(path, (error) => {
      this.log.warn('microCompaction.manifestLoadFailed', { path, error });
    });
    if (manifest === undefined) return;
    if (
      manifest.sessionId !== this.session.sessionId ||
      manifest.conversationRootHash !== rootHash
    ) {
      this.log.debug('microCompaction.manifestDiscarded', {
        path,
        reason: 'session_or_conversation_root_mismatch',
      });
      return;
    }
    if (
      manifest.rawPrefixHash !== undefined &&
      manifest.frozenWatermarkIndex <= messages.length &&
      this.computeRawPrefixHash(messages, manifest.frozenWatermarkIndex) !== manifest.rawPrefixHash
    ) {
      this.log.debug('microCompaction.manifestDiscarded', {
        path,
        reason: 'raw_prefix_mismatch',
      });
      return;
    }
    this.frozenProjector.restoreState({
      epochRevision: manifest.epochRevision,
      frozenWatermarkIndex: manifest.frozenWatermarkIndex,
      prefixHashes: manifest.prefixHashes,
    });
    this.lastProjectedCutoff = Math.max(0, manifest.frozenWatermarkIndex);
    this.lastMutationEpoch = manifest.workspaceMutationEpoch;
    this.frozenFactCards = [...manifest.frozenFactCards];
    if (
      manifest.frozenPrefix !== undefined &&
      manifest.frozenPrefix.length === this.lastProjectedCutoff
    ) {
      this.lastFrozenCompactPrefix = manifest.frozenPrefix as ContextMessage[];
    }
  }

  private persistManifest(
    rawMessages: readonly ContextMessage[],
    cutoff: number,
    foldedIndices: number[],
  ): void {
    const path = this.resolveManifestPath();
    if (path === undefined) return;
    const snap = this.frozenProjector.exportState();
    saveEpochManifestSync(
      path,
      {
        version: 1,
        updatedAt: new Date().toISOString(),
        sessionId: this.session.sessionId,
        conversationRootHash: this.manifestRootHash,
        rawPrefixHash: this.computeRawPrefixHash(rawMessages, cutoff),
        epochRevision: snap.epochRevision,
        frozenWatermarkIndex: cutoff,
        workspaceMutationEpoch: this.lastMutationEpoch,
        prefixHashes: snap.prefixHashes,
        frozenFactCards: this.frozenFactCards.slice(-8),
        foldedIndices,
        eligibleUnpinIndices: [],
        frozenPrefix: this.lastFrozenCompactPrefix,
      },
      (error) => {
        this.log.warn('microCompaction.manifestSaveFailed', { path, error });
      },
    );
  }

  get config(): MicroCompactionConfig {
    return this._config;
  }

  setConfig(config: Partial<MicroCompactionConfig>): void {
    this._config = { ...this._config, ...config };
  }

  detect(): void {
    if (!this.flags.enabled(MICRO_COMPACTION_FLAG_ID)) return;

    const config = this.config;
    const history = this.context.get();
    const lastAssistant = [...history].toReversed().find((m) => m.role === 'assistant');
    const observedUsage = lastAssistant?.usage;
    if (observedUsage !== undefined && isCacheReported(observedUsage)) {
      const usageSig = `${history.length}:${observedUsage.inputOther ?? 0}:${observedUsage.inputCacheRead ?? 0}:${observedUsage.inputCacheCreation ?? 0}`;
      if (usageSig !== this.lastObservedUsageSig) {
        this.lastObservedUsageSig = usageSig;
        this.cacheHitTracker.observeUsage({
          inputOther: observedUsage.inputOther ?? 0,
          inputCacheRead: observedUsage.inputCacheRead,
          inputCacheCreation: observedUsage.inputCacheCreation,
        });
      }
    }
    const cacheAgeMs =
      this.lastAssistantAt === null ? null : this.clock.now().getTime() - this.lastAssistantAt;
    const modelCapabilities = this.profile.data().modelCapabilities;
    const maxContextTokens =
      modelCapabilities.max_input_tokens ?? modelCapabilities.max_context_tokens;
    const contextTokens = this.tokenCounting.get(agentContextOfScope(this.scopeContext)).size;
    const contextUsageRatio =
      maxContextTokens !== undefined && maxContextTokens > 0 ? contextTokens / maxContextTokens : 0;
    const previousCutoff = this.cutoff;
    const nextCutoff = Math.max(0, history.length - config.keepRecentMessages);

    const wireCaps = this.resolveWireCapabilities();
    const modelName = this.profile.getModelWireName() ?? '';
    const currentModelWire = modelName;
    const currentSysHash = createHash('sha256')
      .update(this.profile.data().systemPrompt ?? '')
      .digest('hex')
      .slice(0, 12);
    const piggybackInvalidation =
      (this.lastModelWireName !== undefined && this.lastModelWireName !== currentModelWire) ||
      (this.lastSystemPromptHash !== undefined && this.lastSystemPromptHash !== currentSysHash);
    this.lastModelWireName = currentModelWire;
    this.lastSystemPromptHash = currentSysHash;
    if (piggybackInvalidation) {
      this.cacheHitTracker.reset();
    }
    if (nextCutoff <= previousCutoff) return;
    if (piggybackInvalidation) {
      this.pendingPiggybackFold = true;
    }

    let targetCutoff = nextCutoff;
    const cacheMissed = cacheAgeMs !== null && cacheAgeMs >= config.cacheMissedThresholdMs;
    if (cacheMissed || piggybackInvalidation) {
      if (cacheMissed && !piggybackInvalidation && contextUsageRatio < config.minContextUsageRatio) {
        return;
      }
    } else {
      const remainingRedCount = this.completionGuard?.current?.getDiagnostics().ledger.remainingCount;
      const remainingEstSteps = estimateRemainingSteps({
        remainingRedCount,
        currentStep: Math.floor(history.length / 2),
        maxSteps: 60,
      });
      const prevEffect = this.measureEffect(history, previousCutoff);
      const prevSavedTokens = Math.max(
        0,
        prevEffect.truncatedToolResultTokensBefore - prevEffect.truncatedToolResultTokensAfter,
      );
      const estEffect = this.measureEffect(history, nextCutoff);
      const estSavings = Math.max(
        0,
        estEffect.truncatedToolResultTokensBefore - estEffect.truncatedToolResultTokensAfter - prevSavedTokens,
      );
      const candidates: FoldCandidateCut[] = [];
      let prefixOffset = estimateTokensForContentParts([
        { type: 'text', text: this.profile.data().systemPrompt ?? '' },
      ]);
      for (let idx = 0; idx < nextCutoff && idx < history.length; idx += 1) {
        const msg = history[idx]!;
        const toolCallText =
          msg.role === 'assistant'
            ? msg.toolCalls.map((call) => `${call.name}:${call.arguments ?? ''}`).join('')
            : '';
        const msgTok =
          estimateTokensForContentParts(msg.content) +
          (toolCallText.length > 0 ? estimateTokensForContentParts([{ type: 'text', text: toolCallText }]) : 0);
        if (idx >= previousCutoff && msg.role === 'tool' && msg.toolCallId !== undefined) {
          const cutIdx = idx + 1;
          const eff = this.measureEffect(history, cutIdx);
          const gross = Math.max(
            0,
            eff.truncatedToolResultTokensBefore - eff.truncatedToolResultTokensAfter - prevSavedTokens,
          );
          if (gross > 0) {
            candidates.push({
              cutOffsetTokens: prefixOffset + msgTok,
              cutMessageIndex: cutIdx,
              grossRemovedTokens: gross,
              cardOverheadTokens: 120,
            });
          }
        }
        prefixOffset += msgTok;
      }
      const cacheCost = effectiveCacheCostParams(wireCaps, this.cacheHitTracker);
      const effectiveReadMult = cacheCost.cacheReadMultiplier;
      const optimal = scanOptimalFoldCut(candidates, {
        cachedPrefixTokens: contextTokens,
        remainingEstSteps,
        cacheWriteMultiplier: wireCaps.cacheWriteMultiplier,
        cacheReadMultiplier: effectiveReadMult,
      });
      const foldDecision = evaluateEpochFold({
        cacheAgeMs,
        cacheTtlMs: config.cacheMissedThresholdMs,
        contextUsageRatio,
        cachedPrefixTokens: contextTokens,
        mutationOffsetTokens: optimal?.best.cutOffsetTokens ?? 0,
        estimatedSavingsTokens: optimal?.netSavedTokens ?? estSavings,
        remainingEstSteps,
        cacheWriteMultiplier: wireCaps.cacheWriteMultiplier,
        cacheReadMultiplier: effectiveReadMult,
        minEpochGainTokens: cacheCost.minEpochGainTokens,
        contextPriceCliffTokens: wireCaps.contextPriceCliffTokens,
        hardWatermarkRatio: DEFAULT_HARD_WATERMARK_RATIO,
      });
      if (!foldDecision.shouldFold) return;
      if (
        optimal !== undefined &&
        foldDecision.reason !== 'hard_watermark' &&
        foldDecision.reason !== 'price_cliff' &&
        optimal.best.cutMessageIndex > previousCutoff &&
        optimal.best.cutMessageIndex <= nextCutoff
      ) {
        targetCutoff = optimal.best.cutMessageIndex;
      }
    }

    this.apply(targetCutoff);
    if (previousCutoff === targetCutoff) return;

    const effect = this.measureEffect(history, targetCutoff);
    const previousEffect = this.measureEffect(history, previousCutoff);
    const rawContextTokens = estimateTokensForMessages(
      history,
      imagePricingForModel(this.profile.getModelWireName()),
    );
    const tokensBefore =
      rawContextTokens -
      previousEffect.truncatedToolResultTokensBefore +
      previousEffect.truncatedToolResultTokensAfter;
    const tokensAfter =
      rawContextTokens -
      effect.truncatedToolResultTokensBefore +
      effect.truncatedToolResultTokensAfter;
    const properties: MicroCompactionFinishedEvent = {
      keep_recent_messages: config.keepRecentMessages,
      min_content_tokens: config.minContentTokens,
      cache_missed_threshold_ms: config.cacheMissedThresholdMs,
      truncated_marker: config.truncatedMarker,
      min_context_usage_ratio: config.minContextUsageRatio,
      truncated_tool_result_count: effect.truncatedToolResultCount,
      truncated_tool_result_tokens_before: effect.truncatedToolResultTokensBefore,
      truncated_tool_result_tokens_after: effect.truncatedToolResultTokensAfter,
      tokens_before: tokensBefore,
      tokens_after: tokensAfter,
      previous_cutoff: previousCutoff,
      cutoff: targetCutoff,
      message_count: history.length,
      cache_age_ms: cacheAgeMs,
      thinking_effort: this.profile.data().thinkingLevel,
    };
    this.telemetry.track2('micro_compaction_finished', properties);
  }

  private resolveWireCapabilities(): ReturnType<typeof resolveProviderWireCapabilities> {
    let provider = '';
    let modelName = '';
    let protocol: string | undefined;
    try {
      const ctx = this.profile.resolveModelContext();
      provider = ctx.model.provider;
      modelName = ctx.model.name;
      if (typeof ctx.modelAlias === 'string' && ctx.modelAlias.length > 0) {
        try {
          protocol = this.providerCatalog?.current?.get(ctx.modelAlias).protocol;
        } catch {
          protocol = undefined;
        }
      }
    } catch {
      modelName = this.profile.getModelWireName() ?? '';
    }
    return resolveProviderWireCapabilities(provider, modelName, protocol);
  }

  private stampFrozenCacheBoundary(
    messages: readonly ContextMessage[],
    cutoff: number,
    wireCaps: ReturnType<typeof resolveProviderWireCapabilities>,
  ): readonly ContextMessage[] {
    const targetIndex = cutoff - 1;
    if (!wireCaps.explicitCacheBreakpoints || targetIndex < 0 || targetIndex >= messages.length) {
      return messages;
    }
    let changed = false;
    const next = messages.map((message, index) => {
      const attributes = message.attributes as { readonly frozenCacheBoundary?: boolean } | undefined;
      const flagged = attributes?.frozenCacheBoundary === true;
      if (index === targetIndex) {
        if (flagged) return message;
        changed = true;
        return {
          ...message,
          attributes: { ...attributes, frozenCacheBoundary: true },
        } as ContextMessage;
      }
      if (!flagged) return message;
      changed = true;
      const { frozenCacheBoundary: _removed, ...rest } = attributes as Record<string, unknown>;
      return { ...message, attributes: rest } as ContextMessage;
    });
    return changed ? next : messages;
  }

  compact(messages: readonly ContextMessage[]): readonly ContextMessage[] {
    if (!this.flags.enabled(MICRO_COMPACTION_FLAG_ID)) return messages;
    this.ensureManifestLoaded(messages);

    const config = this.config;
    const cutoff = this.cutoff;
    if (cutoff <= 0) {
      if (this.lastProjectedCutoff > 0 || this.lastFrozenCompactPrefix.length > 0) {
        this.resetFrozenState();
      }
      return messages;
    }
    if (cutoff < this.lastProjectedCutoff) {
      this.resetFrozenState();
    }
    const wireCaps = this.resolveWireCapabilities();
    const prevProjectedCutoff = this.lastProjectedCutoff;
    const wasPiggyback = this.pendingPiggybackFold;
    const advanceEpoch = wasPiggyback || cutoff > prevProjectedCutoff;
    if (
      !advanceEpoch &&
      this.lastFrozenCompactPrefix.length === cutoff &&
      messages.length >= cutoff
    ) {
      return this.stampFrozenCacheBoundary(
        [...this.lastFrozenCompactPrefix, ...messages.slice(cutoff)],
        cutoff,
        wireCaps,
      );
    }
    const hotWindowMessages = Math.max(0, messages.length - cutoff);
    const projectedInput =
      config.semanticCompaction !== false
        ? (this.frozenProjector.project({
            step: messages.length,
            messages: messages as readonly CoreMessage[],
            advanceEpoch,
            options: {
              hotWindowMessages,
              minFoldChars: config.minContentTokens * 3,
              markSupersededReads: true,
              collapseDuplicateSearches: true,
              pruneClosedThinking: config.pruneClosedThinking === true,
              thinkingFoldStrategy: wireCaps.thinkingFoldStrategy,
              foldEligibleLedgers: advanceEpoch,
            },
          }) as {
            messages: readonly ContextMessage[];
            stats: {
              supersededReads: number;
              duplicateSearchesCollapsed: number;
              prunedThinkingBlocks: number;
              clearedToolResults: number;
            };
          })
        : {
            messages,
            stats: {
              supersededReads: 0,
              duplicateSearchesCollapsed: 0,
              prunedThinkingBlocks: 0,
              clearedToolResults: 0,
            },
          };
    if (advanceEpoch) {
      this.pendingPiggybackFold = false;
      this.lastProjectedCutoff = cutoff;
    }
    const workingMessages = projectedInput.messages;
    let changed =
      projectedInput.stats.supersededReads > 0 ||
      projectedInput.stats.duplicateSearchesCollapsed > 0 ||
      projectedInput.stats.prunedThinkingBlocks > 0 ||
      projectedInput.stats.clearedToolResults > 0;

    const callNameById = new Map<string, string>();
    for (const msg of workingMessages) {
      if (msg.role !== 'assistant') continue;
      for (const call of msg.toolCalls) {
        callNameById.set(call.id, call.name);
      }
    }

    let epochFactCardPrefix: string | undefined;
    if (config.semanticCompaction !== false) {
      const closedSlice = messages.slice(0, cutoff) as readonly CoreMessage[];
      const { receipts, workspaceMutationEpoch } = collectReturnReceipts(closedSlice);
      this.lastMutationEpoch = Math.max(this.lastMutationEpoch, workspaceMutationEpoch);
      if (receipts.some((r) => r.kind === 'edit' || r.kind === 'verify')) {
        const baseCard = buildFactCard({
          epochId: `mc_${cutoff}`,
          stepRange: [1, Math.max(1, cutoff)],
          createdAtMutationEpoch: workspaceMutationEpoch,
          receipts,
          openFacts: { unverifiedFiles: [], activeFails: [], quarantined: [] },
        });
        const verifiedPaths = new Set(baseCard.verifiedChanges.map((change) => change.path));
        const editedPaths: string[] = [];
        for (const receipt of receipts) {
          if (receipt.kind === 'edit' && !receipt.isError) editedPaths.push(receipt.path);
        }
        const unverifiedFiles = [...new Set(editedPaths)].filter(
          (path) => !verifiedPaths.has(path),
        );
        const card =
          unverifiedFiles.length > 0
            ? buildFactCard({
                epochId: `mc_${cutoff}`,
                stepRange: [1, Math.max(1, cutoff)],
                createdAtMutationEpoch: workspaceMutationEpoch,
                receipts,
                openFacts: { unverifiedFiles, activeFails: [], quarantined: [] },
              })
            : baseCard;
        if (
          card.verifiedChanges.length > 0 ||
          card.eliminatedHypotheses.length > 0 ||
          card.openFacts.unverifiedFiles.length > 0
        ) {
          epochFactCardPrefix = formatFactCard(card);
          if (advanceEpoch) {
            this.frozenFactCards.push(card);
            if (this.frozenFactCards.length > 8) {
              this.frozenFactCards.splice(0, this.frozenFactCards.length - 8);
            }
          }
        }
      }
    }
    const preserveFrozenPrefix =
      !wasPiggyback &&
      prevProjectedCutoff > 0 &&
      this.lastFrozenCompactPrefix.length === prevProjectedCutoff &&
      cutoff >= prevProjectedCutoff;
    if (preserveFrozenPrefix) changed = true;
    const foldedIndices: number[] = [];

    const result: ContextMessage[] = [];
    let i = 0;
    for (const message of workingMessages) {
      if (preserveFrozenPrefix && i < prevProjectedCutoff) {
        result.push(this.lastFrozenCompactPrefix[i]!);
        i++;
        continue;
      }
      if (
        i < cutoff &&
        !isPinnedControlMessage(
          message as {
            role: string;
            toolCallId?: string;
            content: readonly { type: string; text?: string }[];
            attributes?: Readonly<Record<string, unknown>>;
          },
        )
      ) {
        if (
          message.role === 'tool' &&
          message.toolCallId !== undefined &&
          estimateTokensForContentParts(message.content) >= config.minContentTokens
        ) {
          const existingText = message.content
            .filter((part) => part.type === 'text')
            .map((part) => part.text)
            .join('\n');
          if (
            existingText.startsWith('[SUPERSEDED read of ') ||
            existingText.startsWith('[DUPLICATE search collapsed')
          ) {
            result.push(message);
            i++;
            continue;
          }
          let replacement = config.truncatedMarker;
          if (config.semanticCompaction !== false) {
            const toolName = callNameById.get(message.toolCallId) ?? '';
            const digest = distillToolOutput({ toolName, outputText: existingText });
            if (digest.kind !== 'generic') {
              const candidate = `${digest.summary}\n${config.truncatedMarker}`;
              if (candidate.length < existingText.length) {
                replacement = candidate;
              }
            }
          }
          changed = true;
          foldedIndices.push(i);
          result.push({
            ...message,
            content: [{ type: 'text', text: replacement }],
          });
          i++;
          continue;
        }
      }
      result.push(message);
      i++;
    }
    if (epochFactCardPrefix !== undefined) {
      const limit = Math.min(cutoff, result.length);
      const isPinned = (candidate: ContextMessage): boolean =>
        isPinnedControlMessage(
          candidate as {
            role: string;
            toolCallId?: string;
            content: readonly { type: string; text?: string }[];
            attributes?: Readonly<Record<string, unknown>>;
          },
        );
      const findFactCardTarget = (minIndex: number): number => {
        for (const role of ['tool', 'user'] as const) {
          for (let j = limit - 1; j >= minIndex; j -= 1) {
            const candidate = result[j];
            if (candidate === undefined || candidate.role !== role || isPinned(candidate)) continue;
            return j;
          }
        }
        return -1;
      };
      const preferredMin = preserveFrozenPrefix ? prevProjectedCutoff : 0;
      const targetIndex = findFactCardTarget(preferredMin);
      if (targetIndex >= 0) {
        const target = result[targetIndex]!;
        const parts = target.content as readonly { readonly type: string; readonly text?: string }[];
        const textIndex = parts.findIndex((part) => part.type === 'text');
        const alreadyHasCard = parts.some(
          (part) => part.type === 'text' && (part.text ?? '').includes(epochFactCardPrefix),
        );
        if (!alreadyHasCard) {
          const nextContent =
            textIndex >= 0
              ? parts.map((part, index) =>
                  index === textIndex
                    ? { ...part, text: `${epochFactCardPrefix}\n${part.text ?? ''}` }
                    : part,
                )
              : [{ type: 'text', text: epochFactCardPrefix }, ...parts];
          result[targetIndex] = {
            ...target,
            content: nextContent,
          } as ContextMessage;
          changed = true;
        }
      }
    }
    const finalized = changed ? result : messages;
    if (finalized.length >= cutoff) {
      this.lastFrozenCompactPrefix = finalized.slice(0, cutoff);
      if (advanceEpoch) {
        this.persistManifest(messages, cutoff, foldedIndices);
      }
    }
    return this.stampFrozenCacheBoundary(finalized, cutoff, wireCaps);
  }

  private apply(cutoff: number): void {
    void this.dispatcher.dispatch(new MicroCompactionApplied({ cutoff })).catch(onUnexpectedError);
  }

  reset(maxCutoff = 0): void {
    this.clampTo(maxCutoff);
  }

  private clampTo(maxCutoff: number): void {
    if (maxCutoff < this.lastProjectedCutoff) {
      this.resetFrozenState();
    }
    void this.dispatcher
      .dispatch(new MicroCompactionClamped({ maxCutoff }))
      .catch((error: unknown) => {
        this.log.warn('microCompaction.dispatchFailed', { maxCutoff, error });
      });
  }

  private get cutoff(): number {
    return this.agentState.get(microCompactionKey).cutoff;
  }

  private measureEffect(messages: readonly ContextMessage[], cutoff: number): TruncationEffect {
    let markerTokenCount: number | undefined;
    let truncatedToolResultCount = 0;
    let truncatedToolResultTokensBefore = 0;
    let truncatedToolResultTokensAfter = 0;
    for (let i = 0; i < messages.length && i < cutoff; i++) {
      const message = messages[i];
      if (message?.role !== 'tool' || message.toolCallId === undefined) continue;
      if (
        isPinnedControlMessage(
          message as {
            role: string;
            toolCallId?: string;
            content: readonly { type: string; text?: string }[];
            attributes?: Readonly<Record<string, unknown>>;
          },
        )
      ) {
        continue;
      }

      const contentTokens = estimateTokensForContentParts(message.content);
      if (contentTokens < this.config.minContentTokens) continue;

      markerTokenCount ??= estimateTokensForContentParts([
        { type: 'text', text: this.config.truncatedMarker },
      ]);
      truncatedToolResultCount += 1;
      truncatedToolResultTokensBefore += contentTokens;
      truncatedToolResultTokensAfter += markerTokenCount;
    }
    return {
      truncatedToolResultCount,
      truncatedToolResultTokensBefore,
      truncatedToolResultTokensAfter,
    };
  }
}

registerScopedService(
  LifecycleScope.Agent,
  IAgentMicroCompactionService,
  AgentMicroCompactionService,
  ScopeActivation.OnScopeCreated,
  'microCompaction',
);
