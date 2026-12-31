import { createLlmRequesterExecution } from '@moonshot-ai/core/llm/policy/policy';
import type { FullLoopLlmRequester } from '@moonshot-ai/core/loop/index';

import { type LiveRef, ref } from '#/_base/di/instantiation';
import { Disposable } from '#/_base/di/lifecycle';
import { ILogService } from '#/_base/log/log';
import { IAgentCheckpointService,
  ITEM_ROLLBACK_MODES,
  ITEM_ROLLBACK_STATUSES,
  type ItemRollbackMode,
  type ItemSnapshot,
} from '#/agent/checkpoint/checkpointService';
import { IBootstrapService } from '#/app/bootstrap/bootstrap';
import {
  formatNativeSparkPrompt,
  getInProcessEdgeNativeRuntime,
} from '#/features/edgeCoProcessor/nativeRuntime';
import { resolveEdgeCoProcessorOptions } from '#/features/edgeCoProcessor/config';
import { IAgentLoopService } from '#/agent/loop/loop';
import { runOperationRequest } from '#/agent/loop/operationRequest';
import { IAgentProfileService } from '#/agent/profile/profile';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { IConfigService } from '#/app/config/config';
import { IAgentGoalService } from '#/features/goal/goalService';
import { IAssociativeMemoryService } from '#/features/associativeMemory/service';
import { IGitMemoryService } from '#/features/gitMemory/gitMemoryService';
import { IProviderCatalogService } from '#/features/providerCatalog/catalog/providerCatalogService';
import { createVerifyReceipt } from '#/features/returnShaping/distiller';
import { buildFactCard } from '#/features/returnShaping/factCard';
import {
  CHEAT_HARD_CODES,
  ReturnMemoryBridge,
  deriveAdaptivePolicy,
  scanDiffAntiCheat,
  updateAdaptiveModelStats,
} from '#/features/returnShaping/memoryBridge';
import { collectReturnReceipts } from '#/features/returnShaping/receipts';
import {
  type RefinerAdapterInput,
  RefinerController,
  createRefinerAdapter,
  runGatedRefiner,
  shouldTriggerRefiner,
} from '#/features/returnShaping/refiner';
import { PrefixByteHashTracker } from '#/features/returnShaping/prefixHash';
import type {
  AdaptiveModelStats,
  HandoffBundle,
  VerifiedRecipe,
  VerifyDelta,
  VerifyReceipt,
} from '#/features/returnShaping/types';
import { ISessionMetadata } from '#/session/sessionMetadata/sessionMetadata';
import { createUserMessage, extractText, type Message } from '@moonshot-ai/core/llm/message';
import type {
  StepStartingDecision,
  StepStartingEvent,
  StepStoppingEvent,
  StepStoppingVerdict,
} from '@moonshot-ai/core/loop/contract/hook';

import { appendAuditEvent } from './audit';
import { ProgressBreaker, STALL_ACTIONS, computeProgressSig } from './breaker';
import { runGoalCheck } from './checks';
import { detectRealBlocker } from './classifier';
import { captureWorkspaceGitState } from './gitDiffCapture';
import { evaluateOracleGate } from './oracleGate';
import { EDGE_CONFIG_SECTION, type EdgeConfig } from '#/features/edgeCoProcessor/configSection';
import {
  DEFAULT_NPU_FAST_HIGH,
  DEFAULT_NPU_FAST_LOW,
  detectMaskedVerifyCommand,
  formatVerifySummaryForEdge,
  hasInProcessNpuRiskGate,
  judgeAntiLazyStop,
  judgeRiskGateOnNpu,
  judgeSpinBrake,
  resolveEdgeGuardMode,
  resolveEdgeGuardThresholds,
  resolveNpuRiskGateUrl,
} from './edgeJudge';
import { checkWiringAndOrphans } from './workGraph';
import { inferInferredVerify, inferredVerifyToGoalCheckResult } from './implicitVerify';
import type { CompletionGuardDiagnostics, ICompletionGuardService } from './completionGuard';
import {
  CHEAT_ROLLBACK_POLICIES,
  COMPLETION_GUARD_SECTION,
  type CompletionGuardConfig,
  type EffectiveChecksConfig,
  type EffectiveGuardPolicy,
  resolveEffectivePolicy,
} from './completionGuardConfigSection';
import { detectHallucinatedPass, detectTrajectoryInvariants } from './invariants';
import { ExecutionLedger, type ExecutionLedgerSnapshot } from './ledger';
import { evaluateCompletion, isAuthoritativeGreenGoalCheck } from './predicate';
import {
  applyRewritePlan,
  buildHostVerifyInjection,
  buildRewritePlan,
  buildStepGuidance,
  clampRewritePlanToPolicy,
  injectInlineLedgerIntoLastTool,
  trailingToolStart,
  isPrefillRejection,
  isThinkingTamperRejection,
} from './rewriter';
import {
  loadPersistedStateSync,
  makeLedgerScopeKey,
  resolveStateFilePath,
  savePersistedStateSync,
} from './stateStore';
import { deriveWorkState } from './tracker';
import { isNarrowVerifyCommand } from './verifyScope';
import {
  BLOCKER_KINDS,
  HARD_ROLLBACK_VIOLATION_CODES,
  type GuardAuditEvent,
  type RewritePlan,
  type RollbackReceipt,
  type VerifySource,
  type Violation,
  type ViolationCode,
} from './types';

interface AppliedRewriteRecord {
  readonly turnId: number;
  readonly injectedAtStep: number;
  readonly provider: string;
  readonly model: string;
  readonly usedThinkingRewrite: boolean;
  readonly usedPrefillOnly: boolean;
  readonly hostVerifyInjected: boolean;
  readonly progressSig: string;
  readonly remainingBefore: number | undefined;
  readonly cacheReadBefore: number | undefined;
  readonly injectedThinking: string | undefined;
  readonly lastErrorSig: string | undefined;
  readonly verifyCmd: string | undefined;
  readonly verifySource: VerifySource | undefined;
  readonly wasBlindWritePresent: boolean;
}

function violationCodes(violations: readonly { readonly code: ViolationCode }[]): ViolationCode[] {
  return violations.map((v) => v.code);
}

function normalizeDiffPath(relPath: string): string {
  const normalized = relPath.replaceAll('\\', '/').replace(/^\.\//, '').replace(/\/+$/, '');
  return process.platform === 'win32' ? normalized.toLowerCase() : normalized;
}

function collectRelevantDiffSections(
  diffText: string,
  editedFiles: readonly string[],
  initialUntracked: readonly string[],
): string {
  const hasShellEdit = editedFiles.some((f) => f.includes('<shell-edit>') || f.startsWith('<shell'));
  if (hasShellEdit) {
    return diffText;
  }
  const normalizedTargets = editedFiles.map(normalizeDiffPath);
  const initialUntrackedSet = new Set(initialUntracked.map(normalizeDiffPath));
  const sections = diffText.split(/(?=^diff --git )/m);
  const kept: string[] = [];
  for (const section of sections) {
    const match = /^diff --git a\/(.+?) b\/(.+)$/m.exec(section);
    if (match === null) continue;
    const rawPath = (match[2] ?? match[1] ?? '').trim();
    const relPath = normalizeDiffPath(rawPath);
    const isNewUntracked =
      section.includes('\nnew file mode ') &&
      section.includes('\n--- /dev/null\n') &&
      !initialUntrackedSet.has(relPath);
    if (isNewUntracked) {
      kept.push(section);
      continue;
    }
    const matched = normalizedTargets.some(
      (t) => relPath === t || relPath.endsWith(`/${t}`) || t.endsWith(`/${relPath}`),
    );
    if (matched) kept.push(section);
  }
  return kept.join('');
}

function userPromptAllowsTodo(messages: readonly StepStoppingEvent['messages'][number][]): boolean {
  for (let i = messages.length - 1; i >= 0; i -= 1) {
    const msg = messages[i];
    if (msg === undefined) continue;
    if (msg.role !== 'user') continue;
    if (msg.attributes?.source === 'completion_guard') continue;
    const text = extractText(msg);
    return /\bTODO\b/i.test(text) && /(?:leave|keep|add|write|preserve|保留|留|加|写)/i.test(text);
  }
  return false;
}

function firstUserAnchorOf(messages: readonly StepStartingEvent['messages'][number][]): string {
  for (const msg of messages) {
    if (msg.role !== 'user') continue;
    if (msg.attributes?.source === 'completion_guard') continue;
    return extractText(msg).trim().slice(0, 80);
  }
  return '';
}

function isHardRollbackViolation(code: ViolationCode): boolean {
  return (HARD_ROLLBACK_VIOLATION_CODES as readonly string[]).includes(code);
}

function resolveItemRollbackMode(policy: EffectiveGuardPolicy): ItemRollbackMode {
  return policy.activationTier === 'queue_driven'
    ? ITEM_ROLLBACK_MODES.QUEUE_DRIVEN
    : ITEM_ROLLBACK_MODES.AUTO_LIGHT;
}

function shouldAttemptCheatRollback(policy: EffectiveGuardPolicy): boolean {
  if (policy.cheatRollbackPolicy === CHEAT_ROLLBACK_POLICIES.OFF) return false;
  if (policy.cheatRollbackPolicy === CHEAT_ROLLBACK_POLICIES.ALWAYS) return true;
  return policy.activationTier === 'queue_driven';
}

function buildRefinerStateSummary(input: {
  readonly ledgerTag: string;
  readonly baseThinking: string;
  readonly verifyDelta?: VerifyDelta;
  readonly eliminatedApproaches?: readonly string[];
  readonly priorRecipeHint?: string;
}): string {
  const parts: string[] = [input.ledgerTag];
  if (input.verifyDelta !== undefined) {
    const segs: string[] = [];
    if (input.verifyDelta.regressed.length > 0) {
      segs.push(`regressed=[${input.verifyDelta.regressed.slice(0, 3).join(', ')}]`);
    }
    if (input.verifyDelta.fixed.length > 0) {
      segs.push(`fixed=[${input.verifyDelta.fixed.slice(0, 3).join(', ')}]`);
    }
    if (input.verifyDelta.unchanged.length > 0) {
      segs.push(`unchanged=${input.verifyDelta.unchanged.length}`);
    }
    if (segs.length > 0) {
      parts.push(`VerifyDelta: ${segs.join('; ')}`);
    }
  }
  if (input.eliminatedApproaches !== undefined && input.eliminatedApproaches.length > 0) {
    parts.push(`RuledOut: ${input.eliminatedApproaches.slice(0, 3).join(' | ')}`);
  }
  if (input.priorRecipeHint !== undefined && input.priorRecipeHint.trim().length > 0) {
    parts.push(`WeakPriorRecipe: ${input.priorRecipeHint.trim().slice(0, 140)}`);
  }
  parts.push(input.baseThinking);
  return parts.join('\n');
}

export class CompletionGuardService extends Disposable implements ICompletionGuardService {
  declare readonly _serviceBrand: undefined;

  private readonly breaker = new ProgressBreaker();
  private readonly ledger = new ExecutionLedger();
  private readonly memory = new ReturnMemoryBridge();
  private readonly refinerController = new RefinerController();
  private readonly prefixTracker = new PrefixByteHashTracker();
  private frozenMessageWatermark = 0;
  private readonly pendingPlans = new Map<number, RewritePlan>();
  private readonly lastAppliedByTurn = new Map<number, AppliedRewriteRecord>();
  private readonly downgradedModels = new Set<string>();
  private readonly prefillDisabledModels = new Set<string>();
  private readonly lastProactiveSeqByTurn = new Map<number, number>();
  private readonly lastProactivePayloadByTurn = new Map<number, string>();
  private readonly lastReceiptSeqByTurn = new Map<number, number>();
  private readonly lastInferredVerifySeqByTurn = new Map<number, number>();
  private readonly activeSnapshotKeyByTurn = new Map<number, string>();
  private readonly pendingSnapshotByTurn = new Map<number, Promise<void>>();
  private readonly editWatermarkSeqByTurn = new Map<number, number>();
  private lastObservedTurnId: number | undefined;
  private readonly rollbackCountByKey = new Map<string, number>();
  private readonly firstAnchorByTurn = new Map<number, string>();
  private snapshotSequence = 0;

  private lastSeenMessageCount = 0;
  private interceptCount = 0;
  private escalationCount = 0;
  private proactiveCount = 0;
  private compactionRehydrationCount = 0;
  private hostVerifyInjectionCount = 0;
  private epochCounter = 0;
  private lastVerifyReceipt: VerifyReceipt | undefined;
  private loadedStateFile: string | undefined;
  private ledgerByScope: Record<string, ExecutionLedgerSnapshot> = {};
  private modelStatsByKey: Record<string, AdaptiveModelStats> = {};
  private refinerGenerator: ((input: RefinerAdapterInput) => Promise<unknown>) | undefined;

  constructor(
    @IConfigService private readonly config: IConfigService,
    @IAgentProfileService private readonly profile: IAgentProfileService,
    @ISessionMetadata private readonly metadata: ISessionMetadata,
    @IAgentScopeContext private readonly scope: IAgentScopeContext,
    @ILogService private readonly logger: ILogService,
    @ref(IAgentGoalService) private readonly goal?: LiveRef<IAgentGoalService>,
    @ref(IGitMemoryService) private readonly gitMemory?: LiveRef<IGitMemoryService>,
    @ref(IAssociativeMemoryService) private readonly associativeMemory?: LiveRef<IAssociativeMemoryService>,
    @ref(IAgentLoopService) private readonly loop?: LiveRef<IAgentLoopService>,
    @ref(IProviderCatalogService) private readonly providerCatalog?: LiveRef<IProviderCatalogService>,
    @ref(IAgentCheckpointService) private readonly checkpoints?: LiveRef<IAgentCheckpointService>,
    @ref(IBootstrapService) private readonly bootstrap?: LiveRef<IBootstrapService>,
  ) {
    super();
    if (loop !== undefined || providerCatalog !== undefined) {
      this.refinerGenerator = createRefinerAdapter((prompt, signal, modelAlias) =>
        this.completeRefinerPrompt(prompt, signal, modelAlias),
      );
    }
  }

  private resolveRefinerRequester(modelAlias?: string): {
    readonly requester: FullLoopLlmRequester;
    readonly modelAlias: string | undefined;
    readonly providerType: string | undefined;
    readonly isHeterogeneous: boolean;
  } {
    const trimmedAlias = modelAlias?.trim();
    const catalog = this.providerCatalog?.current;
    if (trimmedAlias !== undefined && trimmedAlias.length > 0 && catalog !== undefined) {
      try {
        const model = catalog.get(trimmedAlias);
        const requester = catalog.createRequester(
          model,
          {},
          createLlmRequesterExecution(),
        ) as FullLoopLlmRequester;
        return {
          requester,
          modelAlias: trimmedAlias,
          providerType: model.providerType,
          isHeterogeneous: true,
        };
      } catch (error) {
        this.logger.warn('completionGuard refinerModel resolution failed, falling back to primary model', {
          modelAlias: trimmedAlias,
          error: error instanceof Error ? error.message : String(error),
        });
      }
    }
    const loop = this.loop?.current;
    if (loop === undefined) throw new Error('completionGuard refiner requester unavailable');
    return {
      requester: loop.requester,
      modelAlias: trimmedAlias !== undefined && trimmedAlias.length > 0 ? trimmedAlias : undefined,
      providerType: undefined,
      isHeterogeneous: false,
    };
  }

  private async completeRefinerPrompt(
    prompt: string,
    signal: AbortSignal,
    modelAlias?: string,
  ): Promise<string> {
    const localRefinerEnabled =
      this.config.get<EdgeConfig | undefined>(EDGE_CONFIG_SECTION)?.localRefiner === true;
    if (localRefinerEnabled && (modelAlias === undefined || modelAlias.trim().length === 0)) {
      const rt = getInProcessEdgeNativeRuntime();
      if (rt !== undefined) {
        try {
          await rt.ensureGpuStarted();
          const formatted = formatNativeSparkPrompt(
            'You are an evidence-locked execution refiner. Reply with one JSON object only; never invent file paths and never claim tests passed.',
            prompt,
          );
          const gen = await rt.gpuGenerate(formatted, { maxTokens: 512 });
          if (gen.text.trim().length > 0) return gen.text;
        } catch (error) {
          this.logger.warn('completionGuard local 4B refiner failed, falling back to cloud model', {
            error: error instanceof Error ? error.message : String(error),
          });
        }
      }
    }
    const target = this.resolveRefinerRequester(modelAlias);
    const requestInput = {
      messages: [createUserMessage(prompt)],
      profile: {
        systemPrompt:
          'You are an evidence-locked execution refiner. Reply with one JSON object only; never invent file paths and never claim tests passed.',
        tools: [],
      },
      maxOutputTokens: 1600,
      retry: { maxAttemptsPerStep: 1 },
    };
    try {
      const outcome = await runOperationRequest(
        target.requester,
        {
          ...requestInput,
          attributes: {
            kind: 'refiner',
            ...(target.modelAlias !== undefined ? { modelAlias: target.modelAlias } : {}),
            ...(target.providerType !== undefined ? { providerType: target.providerType } : {}),
          },
        },
        { signal },
      );
      return extractText(outcome.message);
    } catch (error) {
      const primaryLoop = this.loop?.current;
      if (!target.isHeterogeneous || signal.aborted || primaryLoop === undefined) {
        throw error;
      }
      this.logger.warn('completionGuard heterogeneous refinerModel request failed, falling back to primary model', {
        modelAlias: target.modelAlias,
        error: error instanceof Error ? error.message : String(error),
      });
      const fallbackOutcome = await runOperationRequest(
        primaryLoop.requester,
        {
          ...requestInput,
          attributes: { kind: 'refiner' },
        },
        { signal },
      );
      return extractText(fallbackOutcome.message);
    }
  }

  setRefiner(
    generator: ((input: RefinerAdapterInput) => Promise<unknown>) | undefined,
  ): void {
    this.refinerGenerator = generator;
  }

  private resolveModelIdentity(): { readonly provider: string; readonly model: string } {
    try {
      const ctx = this.profile.resolveModelContext();
      let configProvider: string | undefined;
      const alias = typeof ctx.modelAlias === 'string' ? ctx.modelAlias.trim() : '';
      if (alias.length > 0) {
        try {
          const modelRecord = this.providerCatalog?.current?.get(alias);
          if (modelRecord?.providerName !== undefined && modelRecord.providerName.trim().length > 0) {
            configProvider = modelRecord.providerName.trim();
          }
        } catch {
          configProvider = undefined;
        }
        if (configProvider === undefined && alias.includes('/')) {
          const prefix = alias.slice(0, alias.indexOf('/')).trim();
          if (prefix.length > 0) configProvider = prefix;
        }
      }
      return {
        provider: configProvider ?? ctx.model.provider,
        model: ctx.model.name,
      };
    } catch {
      return { provider: '', model: '' };
    }
  }

  private resolveActiveGoalObjective(): string | undefined {
    try {
      const snapshot = this.goal?.current?.getGoal().goal;
      return snapshot?.status === 'active' ? snapshot.objective : undefined;
    } catch {
      return undefined;
    }
  }

  private resolvePolicy(provider: string, model: string): EffectiveGuardPolicy {
    const raw = this.config.get<CompletionGuardConfig>(COMPLETION_GUARD_SECTION);
    const modelKey = `${provider}:${model}`;
    const basePolicy = resolveEffectivePolicy(
      raw,
      provider,
      model,
      this.downgradedModels,
      this.prefillDisabledModels,
    );
    const adaptive = deriveAdaptivePolicy(this.modelStatsByKey[modelKey], {
      proactiveEditThreshold: basePolicy.proactiveEditThreshold,
      proactiveLineThreshold: basePolicy.proactiveLineThreshold,
      maxAttemptsPerItem: basePolicy.maxAttemptsPerItem,
    });
    if (!basePolicy.active) return basePolicy;
    const mode =
      adaptive.disablePrefillForDrift && basePolicy.mode === 'prefill_thinking'
        ? basePolicy.thinkingMutable
          ? 'thinking_and_msg'
          : 'msg_only'
        : basePolicy.mode;
    return {
      ...basePolicy,
      mode,
      proactiveEditThreshold: adaptive.proactiveEditThreshold,
      proactiveLineThreshold: adaptive.proactiveLineThreshold,
      maxAttemptsPerItem: adaptive.maxAttemptsPerItem,
      injectHostVerifyResult: basePolicy.injectHostVerifyResult || adaptive.forceHostVerify,
      prefillDisabled: basePolicy.prefillDisabled || adaptive.disablePrefillForDrift,
    };
  }

  private getScopeKey(): string {
    return makeLedgerScopeKey(this.scope.agentId, this.metadata.effectiveCwd);
  }

  private turnScopedWatermark(turnId: number, messages: readonly Message[]): number | undefined {
    if (this.lastObservedTurnId !== turnId) {
      const firstObservation = this.lastObservedTurnId === undefined;
      const lastUserIndex = messages.findLastIndex((message) => {
        if (message.role !== 'user' || message.attributes?.source === 'completion_guard') return false;
        if (message.attributes?.source === 'async-tool' || message.attributes?.origin?.kind === 'task') return false;
        return !firstObservation || message.attributes?.promptId !== undefined;
      });
      if (lastUserIndex >= 0) {
        let priorCalls = 0;
        for (let i = 0; i < lastUserIndex; i += 1) {
          const message = messages[i];
          if (message?.role === 'assistant') priorCalls += message.toolCalls.length;
        }
        this.editWatermarkSeqByTurn.set(
          turnId,
          Math.max(this.editWatermarkSeqByTurn.get(turnId) ?? 0, priorCalls),
        );
      }
    }
    this.lastObservedTurnId = turnId;
    return this.editWatermarkSeqByTurn.get(turnId);
  }

  private observePrefix(
    step: number,
    messages: readonly Message[],
    cacheReadTokens: number | undefined,
  ): void {
    const observation = this.prefixTracker.observe({
      step,
      messages,
      frozenWatermarkIndex: this.frozenMessageWatermark,
      cacheReadTokens,
    });
    if (observation.mutatedInsideFrozenWindow) {
      this.logger.debug('completionGuard detected prefix mutation inside frozen window', {
        step,
        firstChangedIndex: observation.diff.firstChangedIndex,
      });
    }
    this.frozenMessageWatermark = messages.length;
  }

  private captureReceipts(
    turnId: number,
    messages: StepStoppingEvent['messages'],
    checks: EffectiveChecksConfig,
  ): void {
    const afterSeq = this.lastReceiptSeqByTurn.get(turnId) ?? 0;
    const { receipts, lastSeq } = collectReturnReceipts(messages, {
      afterSeq,
      readToolNames: checks.readToolNames,
      editToolNames: checks.editToolNames,
    });
    for (const receipt of receipts) {
      this.memory.recordReceipt(receipt);
    }
    if (lastSeq > afterSeq) {
      this.lastReceiptSeqByTurn.set(turnId, lastSeq);
    }
  }

  private ensureStateLoaded(policy: EffectiveGuardPolicy): string | undefined {
    const filePath = resolveStateFilePath(policy.stateFile, policy.auditLog);
    if (filePath === undefined) return undefined;
    if (this.loadedStateFile === filePath) return filePath;
    this.loadedStateFile = filePath;
    const loaded = loadPersistedStateSync(filePath, (error) => {
      this.logger.warn('completionGuard failed to load persisted state', { filePath, error });
    });
    if (loaded === undefined) return filePath;
    for (const m of loaded.downgradedModels) this.downgradedModels.add(m);
    for (const m of loaded.prefillDisabledModels) this.prefillDisabledModels.add(m);
    this.ledgerByScope = { ...loaded.ledgerByScope };
    this.modelStatsByKey = { ...loaded.modelStatsByKey };
    this.memory.restoreRecipes(loaded.verifiedRecipesByScope);
    const scoped = this.ledgerByScope[this.getScopeKey()];
    if (scoped !== undefined && this.ledger.exportSnapshot().items.length === 0) {
      this.ledger.restoreSnapshot(scoped);
    }
    return filePath;
  }

  private persistState(policy: EffectiveGuardPolicy): void {
    const filePath = resolveStateFilePath(policy.stateFile, policy.auditLog);
    if (filePath === undefined) return;
    this.ledgerByScope = {
      ...this.ledgerByScope,
      [this.getScopeKey()]: this.ledger.exportSnapshot(),
    };
    savePersistedStateSync(
      filePath,
      {
        version: 1,
        updatedAt: new Date().toISOString(),
        downgradedModels: [...this.downgradedModels],
        prefillDisabledModels: [...this.prefillDisabledModels],
        ledgerByScope: this.ledgerByScope,
        modelStatsByKey: this.modelStatsByKey,
        verifiedRecipesByScope: this.memory.exportRecipes(),
      },
      (error) => {
        this.logger.warn('completionGuard failed to persist state', { filePath, error });
      },
    );
  }

  private async emitAudit(policy: EffectiveGuardPolicy, event: GuardAuditEvent): Promise<void> {
    if (policy.auditLog === undefined) return;
    await appendAuditEvent(policy.auditLog, event, (error) => {
      this.logger.warn('completionGuard failed to append audit event', { error });
    });
  }

  async onStepStopping(
    event: StepStoppingEvent,
    signal: AbortSignal,
  ): Promise<StepStoppingVerdict | undefined> {
    const { provider, model } = this.resolveModelIdentity();
    const initialPolicy = this.resolvePolicy(provider, model);
    this.ensureStateLoaded(initialPolicy);
    const policy = this.resolvePolicy(provider, model);
    if (!policy.active) return undefined;

    const now = new Date().toISOString();
    const editWatermarkSeq = this.turnScopedWatermark(event.turnId, event.messages);
    const state = deriveWorkState(event.messages, policy.checks, {
      editWatermarkSeq,
      workspaceRoot: this.metadata.effectiveCwd,
    });
    this.lastSeenMessageCount = Math.max(this.lastSeenMessageCount, state.messageCount);
    this.captureReceipts(event.turnId, event.messages, policy.checks);

                                                                                      
    const previousApplied = this.lastAppliedByTurn.get(event.turnId);
    if (previousApplied !== undefined && event.step >= previousApplied.injectedAtStep) {
      this.lastAppliedByTurn.delete(event.turnId);
      const lastMsg =
        state.lastAssistantIndex >= 0 ? event.messages[state.lastAssistantIndex] : undefined;
      const nextTools =
        lastMsg !== undefined && lastMsg.role === 'assistant'
          ? lastMsg.toolCalls.map((call) => call.name)
          : [];
      const cacheReadAfter = state.lastAssistantUsage?.inputCacheRead;
      const key = `${previousApplied.provider}:${previousApplied.model}`;

      if (
        event.draft.type === 'failed' &&
        previousApplied.usedPrefillOnly &&
        isPrefillRejection(event.draft.error)
      ) {
        this.prefillDisabledModels.add(key);
        this.persistState(policy);
        this.logger.warn(
          'completionGuard auto-downgraded model from prefill_thinking after HTTP 400 rejection',
          { provider: previousApplied.provider, model: previousApplied.model },
        );
        await this.emitAudit(policy, {
          ts: now,
          agentId: this.scope.agentId,
          turnId: event.turnId,
          step: event.step,
          provider: previousApplied.provider,
          model: previousApplied.model,
          mode: policy.thinkingMutable ? 'thinking_and_msg' : 'msg_only',
          kind: 'auto_downgrade_from_prefill',
          reason:
            event.draft.error instanceof Error
              ? event.draft.error.message
              : String(event.draft.error),
        });
      } else if (
        event.draft.type === 'failed' &&
        previousApplied.usedThinkingRewrite &&
        isThinkingTamperRejection(event.draft.error)
      ) {
        this.downgradedModels.add(key);
        this.persistState(policy);
        this.logger.warn(
          'completionGuard auto-downgraded model to msg_only after HTTP 400 thinking rejection',
          { provider: previousApplied.provider, model: previousApplied.model },
        );
        await this.emitAudit(policy, {
          ts: now,
          agentId: this.scope.agentId,
          turnId: event.turnId,
          step: event.step,
          provider: previousApplied.provider,
          model: previousApplied.model,
          mode: 'msg_only',
          kind: 'auto_downgrade_msg_only',
          downgradedToMsgOnly: true,
          reason:
            event.draft.error instanceof Error
              ? event.draft.error.message
              : String(event.draft.error),
        });
      } else {
        const toolArgsText =
          lastMsg !== undefined && lastMsg.role === 'assistant'
            ? lastMsg.toolCalls.map((c) => c.arguments ?? '').join(' ')
            : '';
        const prefillDrifted =
          previousApplied.usedPrefillOnly &&
          (nextTools.length === 0 || /\b(?:ls\s+-|dir\s+\/|pwd\b|os\.walk)/i.test(toolArgsText));
        if (previousApplied.usedPrefillOnly) {
          this.modelStatsByKey[key] = updateAdaptiveModelStats(this.modelStatsByKey[key], {
            prefillDrifted,
          });
        }
        await this.emitAudit(policy, {
          ts: now,
          agentId: this.scope.agentId,
          turnId: event.turnId,
          step: event.step,
          provider: previousApplied.provider,
          model: previousApplied.model,
          mode: policy.mode,
          kind: 'followup_step',
          progressSig: previousApplied.progressSig,
          usedThinkingRewrite: previousApplied.usedThinkingRewrite,
          usedPrefillOnly: previousApplied.usedPrefillOnly,
          hostVerifyInjected: previousApplied.hostVerifyInjected,
          injectedThinking: previousApplied.injectedThinking,
          nextTools,
          remainingBefore: previousApplied.remainingBefore,
          cacheReadBefore: previousApplied.cacheReadBefore,
          cacheReadAfter,
          verifySource: previousApplied.verifySource,
        });
      }
    }

                                                                       
    if (event.draft.type !== 'done') return undefined;

    if (this.pendingPlans.has(event.turnId)) {
      this.pendingPlans.delete(event.turnId);
    }

    const explicitGoalCheck =
      policy.checks.goalCheckCmd.length > 0
        ? await runGoalCheck(
            policy.checks.goalCheckCmd,
            policy.checks.goalRedRegex,
            policy.checks.goalCheckTimeoutMs,
            this.metadata.effectiveCwd,
            signal,
          )
        : undefined;
    const inferredSignal =
      explicitGoalCheck === undefined ? inferInferredVerify(state, policy.checks) : undefined;
    const inferredFresh =
      inferredSignal !== undefined &&
      inferredSignal.seq > (this.lastInferredVerifySeqByTurn.get(event.turnId) ?? 0);
    if (inferredFresh && inferredSignal !== undefined) {
      this.lastInferredVerifySeqByTurn.set(event.turnId, inferredSignal.seq);
    }
    const inferredCanBeGreen =
      inferredSignal !== undefined &&
      inferredSignal.exitCode === 0 &&
      state.editedFiles.length === 0 &&
      !isNarrowVerifyCommand(inferredSignal.cmd);
    const inferredGoalCheck =
      inferredFresh &&
      inferredSignal !== undefined &&
      (inferredSignal.exitCode !== 0 || inferredCanBeGreen)
        ? inferredVerifyToGoalCheckResult(inferredSignal)
        : undefined;
    const goalCheck = explicitGoalCheck ?? inferredGoalCheck;
    const verifySource: VerifySource | undefined =
      explicitGoalCheck !== undefined
        ? 'goal_check'
        : inferredGoalCheck !== undefined
          ? 'inferred_verify'
          : undefined;
    const verifyCmd =
      explicitGoalCheck !== undefined
        ? policy.checks.goalCheckCmd
        : inferredGoalCheck !== undefined
          ? (inferredSignal?.cmd ?? '')
          : '';

    const activeGoalObjective = this.resolveActiveGoalObjective();
    const prevRemaining = this.ledger.exportSnapshot().remainingCount;
    this.ledger.syncFromGoalCheck(goalCheck, {
      unverifiedFiles: state.editedFiles,
      unverifiedLines: state.unverifiedLines,
      lastVerifyExit: state.lastVerifyExit,
      goalObjective: activeGoalObjective,
    });
    if (goalCheck !== undefined) {
      const verifyOutput = `${goalCheck.stdoutTail}\n${goalCheck.stderrTail}`.trim();
      const verifyReceipt = createVerifyReceipt({
        step: event.step,
        toolCallId: `cg_verify_${event.turnId}_${event.step}`,
        cmd: verifyCmd,
        outputText: verifyOutput,
        exitCode: goalCheck.exitCode ?? (goalCheck.ok ? 0 : 1),
        prevVerify: this.lastVerifyReceipt,
      });
      this.memory.recordReceipt(verifyReceipt);
      const improvedRed =
        prevRemaining !== undefined &&
        goalCheck.redCount !== undefined &&
        goalCheck.redCount < prevRemaining;
      const regressionFree =
        goalCheck.ok ||
        (verifyReceipt.deltaVsPrev !== undefined &&
          verifyReceipt.deltaVsPrev.regressed.length === 0 &&
          (goalCheck.redCount ?? 1) === 0);
      if (improvedRed) {
        const hintTarget = this.lastVerifyReceipt?.failedItems[0];
        this.memory.stageSessionRecipe({
          scopeKey: this.getScopeKey(),
          errorSig: hintTarget?.canonicalErrorSig ?? hintTarget?.signature ?? `red:${prevRemaining}`,
          hint: `Fixed via ${verifyCmd} (red ${prevRemaining} -> ${goalCheck.redCount})`,
          verifyCmd,
          filePath: hintTarget?.file,
          deltaRemaining: goalCheck.redCount - prevRemaining,
        });
      }
      if (regressionFree && this.memory.hasStagedRecipes(this.getScopeKey())) {
        const gitState = await captureWorkspaceGitState(this.metadata.effectiveCwd, { signal });
        const promoted: { promoted: VerifiedRecipe[]; rejectedReason?: string } = gitState.ok
          ? this.memory.promoteStagedRecipes({
              scopeKey: this.getScopeKey(),
              regressionFree: true,
              diffText: gitState.diff,
              treeHash: gitState.treeHash,
            })
          : { promoted: [], rejectedReason: `diff_unavailable:${gitState.reason}` };
        if (promoted.rejectedReason !== undefined) {
          await this.emitAudit(policy, {
            ts: now,
            agentId: this.scope.agentId,
            turnId: event.turnId,
            step: event.step,
            provider,
            model,
            mode: policy.mode,
            kind: 'recipe_promotion_rejected',
            reason: `anti-cheat diff scan: ${promoted.rejectedReason}`,
          });
        }
        for (const savedRecipe of promoted.promoted) {
          if (this.associativeMemory?.current !== undefined) {
            void this.associativeMemory.current
              .writeNote(
                `[verified_recipe] ${savedRecipe.errorSig} -> ${savedRecipe.hint}`,
                'project',
                'external',
              )
              .catch((error: unknown) => {
                this.logger.debug('completionGuard failed to write verified recipe note', { error });
              });
          }
        }
      }
      this.lastVerifyReceipt = verifyReceipt;
      if (goalCheck.ok || improvedRed || verifyReceipt.deltaVsPrev?.fixed.length) {
        this.epochCounter += 1;
        this.memory.recordFactCard(
          buildFactCard({
            epochId: `ep_${this.epochCounter}`,
            stepRange: [Math.max(1, event.step - 6), event.step],
            receipts: this.memory.recentReceipts(40),
            openFacts: {
              unverifiedFiles: state.editedFiles,
              activeFails: verifyReceipt.failedItems.map((i) => i.id),
              quarantined: this.ledger.quarantinedItems().map((i) => i.id),
            },
          }),
        );
      }
      this.persistState(policy);
    }

    const hasUnverifiedEdits = state.editedFiles.length > 0;
    const hasFailedVerify = state.lastVerifyExit !== undefined && state.lastVerifyExit !== 0;
    const hasGoalRemaining =
      goalCheck !== undefined && (!goalCheck.ok || (goalCheck.redCount ?? 0) > 0);
    const hasLedgerRemaining = (this.ledger.exportSnapshot().remainingCount ?? 0) > 0;
    const hasUnfinishedWork =
      hasUnverifiedEdits || hasFailedVerify || hasGoalRemaining || hasLedgerRemaining;

    const blocker = detectRealBlocker(state.lastAssistantText, state.lastErrorText, {
      hasUnfinishedWork,
    });
    if (blocker.blocked) {
      await this.emitAudit(policy, {
        ts: now,
        agentId: this.scope.agentId,
        turnId: event.turnId,
        step: event.step,
        provider,
        model,
        mode: policy.mode,
        kind: 'allow_blocker',
        blockerReason: blocker.reason,
      });
      this.clearTurn(event.turnId);
      return undefined;
    }

    const evaluation = evaluateCompletion(state, blocker, goalCheck);
    const authoritativeGreen = isAuthoritativeGreenGoalCheck(goalCheck);
    const hallucinated = detectHallucinatedPass(state, goalCheck?.redCount, authoritativeGreen);
    const violations: Violation[] =
      evaluation.type === 'reject' ? [...evaluation.violations] : [];
    if (blocker.kind === BLOCKER_KINDS.PSEUDO_BLOCKER_REJECTED && hasUnfinishedWork) {
      violations.push({
        code: 'pseudo_blocker_rejected',
        message:
          blocker.reason ?? 'Deferred unfinished work with a pseudo-blocker instead of continuing.',
      });
    }
    const pendingSnapshot = this.pendingSnapshotByTurn.get(event.turnId);
    if (pendingSnapshot !== undefined) {
      await pendingSnapshot;
    }
    const auditTargetFiles = state.allEditedFiles ?? state.editedFiles;
    const activeSnapshotKey = this.activeSnapshotKeyByTurn.get(event.turnId);
    const activeSnapshot: ItemSnapshot | undefined =
      activeSnapshotKey !== undefined
        ? this.checkpoints?.current?.getItemSnapshot(activeSnapshotKey)
        : undefined;
    const shouldScanDiff =
      (policy.immutableOracle || policy.diffAntiCheat) &&
      (auditTargetFiles.length > 0 || activeSnapshot !== undefined || policy.diffAntiCheat);
    const allowTodoComments = userPromptAllowsTodo(event.messages);
    if (shouldScanDiff) {
      const gitState = await captureWorkspaceGitState(this.metadata.effectiveCwd, { signal });
      const scopedDiff =
        gitState.ok && gitState.diff.length > 0
          ? collectRelevantDiffSections(
              gitState.diff,
              auditTargetFiles,
              activeSnapshot?.initialUntracked ?? [],
            )
          : '';
      if (scopedDiff.length > 0) {
        if (policy.immutableOracle) {
          const oracleVerdict = evaluateOracleGate(scopedDiff);
          if (!oracleVerdict.ok) {
            const oracleSummary = oracleVerdict.violations
              .map((v) => v.message)
              .filter((m) => m.length > 0)
              .join('; ');
            violations.unshift({
              code: 'oracle_tampering',
              message:
                oracleSummary.length > 0
                  ? oracleSummary
                  : 'Immutable oracle gate rejected test or config tampering.',
              details: {
                violationCount: oracleVerdict.violations.length,
                files: oracleVerdict.violations.map((v) => v.filePath),
              },
            });
          }
        }
        if (policy.diffAntiCheat) {
          const antiCheat = scanDiffAntiCheat(scopedDiff, { allowTodoComments });
          if (antiCheat.hardViolations.length > 0) {
            const hasStub = antiCheat.hardViolations.some(
              (f) => f.code === CHEAT_HARD_CODES.STUB_OR_SKELETON,
            );
            const hasCheat = antiCheat.hardViolations.some(
              (f) => f.code === CHEAT_HARD_CODES.SUPPRESSION_OR_SKIP,
            );
            if (hasStub) {
              violations.unshift({
                code: 'stub_or_skeleton_added',
                message:
                  antiCheat.reason ??
                  'Diff anti-cheat blocked stub or skeleton placeholder code.',
                details: {
                  findings: antiCheat.hardViolations.map(
                    (f) => `${f.code}@${f.filePath ?? 'unknown'}`,
                  ),
                },
              });
            }
            if (hasCheat) {
              violations.unshift({
                code: 'test_cheating_in_diff',
                message:
                  antiCheat.reason ??
                  'Diff anti-cheat blocked test skip or type suppression.',
                details: {
                  findings: antiCheat.hardViolations.map(
                    (f) => `${f.code}@${f.filePath ?? 'unknown'}`,
                  ),
                },
              });
            }
          }
        }
        if (policy.activationTier === 'queue_driven' && auditTargetFiles.length > 0) {
          const wiring = checkWiringAndOrphans(scopedDiff);
          if (!wiring.ok) {
            violations.unshift({
              code: 'orphan_unwired_module',
              message:
                wiring.orphanModules[0]?.reason ??
                'Newly added module is not imported or wired into any caller.',
              details: {
                orphanFiles: wiring.orphanModules.map((m) => m.filePath),
              },
            });
          }
        }
      }
    }
    if (hallucinated !== undefined) {
      violations.unshift({
        code: 'hallucinated_pass',
        message: hallucinated.message,
        details: hallucinated.details,
      });
    }

    const boot = this.bootstrap?.current;
    let edgeOnlyBlock = false;
    let edgeAuditFields: {
      readonly edgeGuardMode?: 'shadow' | 'warn' | 'block';
      readonly edgeRisky?: boolean;
      readonly edgeConfidence?: number;
      readonly edgeSource?: 'deterministic' | 'npu' | 'gpu';
      readonly edgeEscalated?: boolean;
      readonly edgeFix?: string;
      readonly edgeSpinLoop?: boolean;
      readonly edgeSpinRedirect?: string;
    } = {};
    if (boot !== undefined) {
      const configuredGuardMode = this.config.get<EdgeConfig | undefined>(EDGE_CONFIG_SECTION)?.guardMode;
      const edgeGuardMode =
        boot.getEnv('KIMI_CODE_COMPLETION_GUARD_EDGE_MODE')?.trim().length
          ? resolveEdgeGuardMode(boot)
          : (configuredGuardMode ?? resolveEdgeGuardMode(boot));
      if (edgeGuardMode !== 'off') {
        const maskedVerify = detectMaskedVerifyCommand(state.lastVerifyCmd);
        const edgeOpts = resolveEdgeCoProcessorOptions(boot);
        const npuUrl = resolveNpuRiskGateUrl(boot);
        const { warnConfidence, blockConfidence } = resolveEdgeGuardThresholds(boot);
        const refs =
          auditTargetFiles.length > 0 ? auditTargetFiles.slice(0, 6) : ['receipt:verify'];
        const summary = formatVerifySummaryForEdge(
          state.lastVerifyCmd,
          state.lastVerifyExit,
          state.lastVerifyTail,
          refs,
        );
        let edgeVerdict: Awaited<ReturnType<typeof judgeAntiLazyStop>>;
        let npuVerdict: Awaited<ReturnType<typeof judgeRiskGateOnNpu>>;
        let spinVerdict: Awaited<ReturnType<typeof judgeSpinBrake>>;
        let resolvedSource: 'deterministic' | 'npu' | 'gpu' | undefined = maskedVerify
          ? 'deterministic'
          : undefined;
        let risky = maskedVerify;
        let confidence = maskedVerify ? 1.0 : 0;
        let escalated = false;
        if (
          !maskedVerify &&
          (npuUrl !== undefined || hasInProcessNpuRiskGate()) &&
          summary.length > 0
        ) {
          try {
            npuVerdict = await judgeRiskGateOnNpu(npuUrl, summary);
            if (npuVerdict !== undefined) {
              const highClean = npuVerdict.riskProb <= DEFAULT_NPU_FAST_LOW;
              const highRisk = npuVerdict.riskProb >= DEFAULT_NPU_FAST_HIGH;
              if (highClean || highRisk) {
                resolvedSource = 'npu';
                risky = highRisk;
                confidence = highRisk ? npuVerdict.riskProb : 1 - npuVerdict.riskProb;
              } else {
                escalated = true;
              }
            }
          } catch (error) {
            this.logger.warn('completionGuard NPU risk gate failed open', { error });
          }
        }
        const hasVerifyOrEdit = state.lastVerifyCmd !== undefined || auditTargetFiles.length > 0;
        if (
          !maskedVerify &&
          hasVerifyOrEdit &&
          (resolvedSource === undefined || escalated) &&
          edgeOpts !== undefined &&
          (edgeOpts.mode === 'sidecar' || edgeOpts.mode === 'native')
        ) {
          try {
            edgeVerdict = await judgeAntiLazyStop(edgeOpts, summary, refs);
            if (edgeVerdict !== undefined) {
              resolvedSource = 'gpu';
              risky = edgeVerdict.risky;
              confidence = edgeVerdict.confidence;
            }
          } catch (error) {
            this.logger.warn('completionGuard edge anti-lazy check failed open', { error });
          }
        }
        const repeatLoopThreshold = Math.max(2, policy.repeatActionThreshold - 1);
        const hasRepeatSignal =
          state.repeatedAction !== undefined &&
          state.repeatedAction.count >= repeatLoopThreshold;
        const hasRepeatedVerifyFailure =
          hasRepeatSignal &&
          state.lastVerifyExit !== undefined &&
          state.lastVerifyExit !== 0;
        if (
          (hasRepeatSignal || hasRepeatedVerifyFailure) &&
          edgeOpts !== undefined &&
          (edgeOpts.mode === 'sidecar' || edgeOpts.mode === 'native')
        ) {
          const traceLines = [
            state.repeatedAction === undefined
              ? undefined
              : `Repeated action (${String(state.repeatedAction.count)}x): ${state.repeatedAction.toolName} ${state.repeatedAction.signature}`,
            summary.length > 0 ? summary : undefined,
            state.lastErrorText === undefined ? undefined : `Last error: ${state.lastErrorText.slice(0, 300)}`,
          ].filter((line): line is string => line !== undefined && line.length > 0);
          if (traceLines.length > 0) {
            try {
              spinVerdict = await judgeSpinBrake(edgeOpts, traceLines.join('\n'));
            } catch (error) {
              this.logger.warn('completionGuard edge spin brake failed open', { error });
            }
          }
        }
        const edgeFix =
          edgeVerdict?.fix !== undefined && edgeVerdict.fix.trim().length > 0
            ? edgeVerdict.fix.trim().slice(0, 240)
            : undefined;
        const edgeSpinRedirect =
          spinVerdict?.redirect !== undefined && spinVerdict.redirect.trim().length > 0
            ? spinVerdict.redirect.trim().slice(0, 240)
            : undefined;
        if (resolvedSource !== undefined || spinVerdict !== undefined) {
          edgeAuditFields = {
            edgeGuardMode,
            ...(resolvedSource === undefined
              ? {}
              : {
                  edgeRisky: risky,
                  edgeConfidence: Number(confidence.toFixed(4)),
                  edgeSource: resolvedSource,
                }),
            ...(escalated ? { edgeEscalated: true } : {}),
            ...(edgeFix === undefined ? {} : { edgeFix }),
            ...(spinVerdict === undefined
              ? {}
              : {
                  edgeSpinLoop: spinVerdict.loopOrDrift,
                  ...(edgeSpinRedirect === undefined ? {} : { edgeSpinRedirect }),
                }),
          };
        }
        if (spinVerdict?.loopOrDrift === true) {
          const spinMsg = edgeSpinRedirect ?? 'Repeated action loop detected; change approach before continuing.';
          this.logger.info('completionGuard edge spin brake finding', {
            mode: edgeGuardMode,
            redirect: spinMsg,
            repeatedAction: state.repeatedAction,
          });
          if (edgeGuardMode === 'warn' || edgeGuardMode === 'block') {
            this.memory.recordNote(`[edge-spin] ${spinMsg}`);
          }
        }
        if (risky) {
          const msg = maskedVerify
            ? `Masked verification command detected: ${state.lastVerifyCmd ?? ''}`
            : (edgeVerdict?.fix || edgeVerdict?.summary || 'Edge anti-lazy judge flagged this stop.'); // oxlint-disable-line typescript/prefer-nullish-coalescing -- falsy fallback matches the tool default
          this.logger.info('completionGuard edge anti-lazy finding', {
            mode: edgeGuardMode,
            source: resolvedSource,
            maskedVerify,
            confidence,
            severity: edgeVerdict?.severity ?? 'error',
            summary: edgeVerdict?.summary ?? msg,
          });
          if (edgeGuardMode === 'warn' && confidence >= warnConfidence) {
            this.memory.recordNote(`[edge-warn] ${msg}`);
          } else if (edgeGuardMode === 'block' && (maskedVerify || confidence >= blockConfidence)) {
            edgeOnlyBlock = !maskedVerify && violations.length === 0;
            violations.unshift({
              code: 'test_cheating_in_diff',
              message: msg,
              details: {
                source: resolvedSource ?? 'edge_judge',
                maskedVerify,
                confidence,
                severity: edgeVerdict?.severity ?? 'error',
              },
            });
          }
        }
      }
    }

    if (violations.length === 0) {
      if (authoritativeGreen && this.checkpoints?.current !== undefined) {
        const nextKey = this.nextSnapshotKey(event.turnId);
        const rotated = await this.checkpoints.current.createItemSnapshot(
          nextKey,
          this.metadata.effectiveCwd,
        );
        if (rotated !== undefined) {
          this.activeSnapshotKeyByTurn.set(event.turnId, nextKey);
        }
      }
      await this.emitAudit(policy, {
        ts: now,
        agentId: this.scope.agentId,
        turnId: event.turnId,
        step: event.step,
        provider,
        model,
        mode: policy.mode,
        kind: policy.mode === 'observe' ? 'observe_allow' : 'allow_done',
        remainingAfter: goalCheck?.ok ? (goalCheck.redCount ?? 0) : goalCheck?.redCount,
        verifySource,
        ...edgeAuditFields,
      });
      this.clearTurn(event.turnId);
      return undefined;
    }

    const findings = detectTrajectoryInvariants(state, {
      unverifiedLineThreshold: policy.proactiveLineThreshold,
      repeatActionThreshold: policy.repeatActionThreshold,
      detectBlindWrite: policy.detectBlindWrite,
      redCount: goalCheck?.redCount,
      hostGoalCheckGreen: authoritativeGreen,
    });
    const progressSig = computeProgressSig(state, goalCheck);

    if (policy.mode === 'observe') {
      await this.emitAudit(policy, {
        ts: now,
        agentId: this.scope.agentId,
        turnId: event.turnId,
        step: event.step,
        provider,
        model,
        mode: policy.mode,
        kind: 'observe_reject',
        violations: violationCodes(violations),
        invariants: findings.map((f) => f.code),
        progressSig,
        unverifiedLines: state.unverifiedLines,
        remainingBefore: goalCheck?.redCount,
        cacheReadBefore: state.lastAssistantUsage?.inputCacheRead,
        verifySource,
        ...edgeAuditFields,
      });
      return undefined;
    }

                                                                                                       
                                                      
    let quarantinedItemId: string | undefined;
    let activeItemLabel = this.ledger.activeItem()?.label;
    let rollbackReceipt: RollbackReceipt | undefined;
    const hardViolations = violations.filter((v) => isHardRollbackViolation(v.code));
    if (
      hardViolations.length > 0 &&
      shouldAttemptCheatRollback(policy) &&
      this.checkpoints?.current !== undefined &&
      activeSnapshotKey !== undefined
    ) {
      const rollbackResult = await this.checkpoints.current.rollbackItemSnapshot(
        activeSnapshotKey,
        {
          mode: resolveItemRollbackMode(policy),
          patchLogDir: policy.rollbackPatchLogDir,
          retainSnapshot: true,
          allowAutoLightOverride: policy.cheatRollbackPolicy === CHEAT_ROLLBACK_POLICIES.ALWAYS,
        },
      );
      if (rollbackResult.status === ITEM_ROLLBACK_STATUSES.ROLLED_BACK) {
        const nextRollbackCount = (this.rollbackCountByKey.get(activeSnapshotKey) ?? 0) + 1;
        this.rollbackCountByKey.set(activeSnapshotKey, nextRollbackCount);
        this.editWatermarkSeqByTurn.set(event.turnId, state.seq);
        const hardCodes = violationCodes(hardViolations);
        rollbackReceipt = {
          status: rollbackResult.status,
          itemId: activeItemLabel ?? activeSnapshotKey,
          violationCodes: hardCodes,
          restoredTracked: rollbackResult.restoredTracked,
          removedUntracked: rollbackResult.removedUntracked,
          attempt: nextRollbackCount,
          maxAttempts: policy.maxRollbacksPerItem,
          ...(rollbackResult.patchBackupPath === undefined
            ? {}
            : { patchBackupPath: rollbackResult.patchBackupPath }),
        };
        this.memory.recordNote(
          `[rollback:${nextRollbackCount}/${policy.maxRollbacksPerItem}] ${hardCodes.join(', ')}`,
        );
        await this.emitAudit(policy, {
          ts: now,
          agentId: this.scope.agentId,
          turnId: event.turnId,
          step: event.step,
          provider,
          model,
          mode: policy.mode,
          kind: 'item_rolled_back',
          violations: hardCodes,
          activeItemLabel,
          rollbackStatus: rollbackResult.status,
          rollbackCount: nextRollbackCount,
          patchBackupPath: rollbackResult.patchBackupPath,
          restoredFilesCount:
            rollbackResult.restoredTracked.length + rollbackResult.removedUntracked.length,
        });
        if (nextRollbackCount >= policy.maxRollbacksPerItem) {
          const hasOtherPending = this.ledger
            .exportSnapshot()
            .items.some((item) => item.status === 'pending' && item.label !== activeItemLabel);
          if (activeItemLabel !== undefined && hasOtherPending) {
            const q = this.ledger.recordAttempt(
              activeItemLabel,
              1,
              `Exceeded maxRollbacksPerItem=${policy.maxRollbacksPerItem}`,
            );
            if (q.quarantined !== undefined) {
              quarantinedItemId = q.quarantined.id;
              activeItemLabel = q.nextActive?.label;
              this.persistState(policy);
              const nextKey = this.nextSnapshotKey(event.turnId);
              const rotated = await this.checkpoints.current.createItemSnapshot(
                nextKey,
                this.metadata.effectiveCwd,
              );
              if (rotated !== undefined) {
                this.activeSnapshotKeyByTurn.set(event.turnId, nextKey);
              }
              await this.emitAudit(policy, {
                ts: now,
                agentId: this.scope.agentId,
                turnId: event.turnId,
                step: event.step,
                provider,
                model,
                mode: policy.mode,
                kind: 'item_quarantined',
                quarantinedItemId,
                activeItemLabel,
                rollbackCount: nextRollbackCount,
                patchBackupPath: rollbackResult.patchBackupPath,
                reason: `Quarantined after ${nextRollbackCount} rollbacks`,
              });
            }
          } else {
            this.escalationCount += 1;
            await this.emitAudit(policy, {
              ts: now,
              agentId: this.scope.agentId,
              turnId: event.turnId,
              step: event.step,
              provider,
              model,
              mode: policy.mode,
              kind: 'escalate_breaker',
              violations: violationCodes(violations),
              invariants: findings.map((f) => f.code),
              progressSig,
              rollbackStatus: rollbackResult.status,
              rollbackCount: nextRollbackCount,
              patchBackupPath: rollbackResult.patchBackupPath,
              reason: `Exceeded maxRollbacksPerItem=${policy.maxRollbacksPerItem}`,
            });
            this.clearTurn(event.turnId);
            return undefined;
          }
        }
      } else if (rollbackResult.status === ITEM_ROLLBACK_STATUSES.HEAD_MOVED) {
        rollbackReceipt = {
          status: rollbackResult.status,
          itemId: activeItemLabel ?? activeSnapshotKey,
          violationCodes: violationCodes(hardViolations),
          restoredTracked: [],
          removedUntracked: [],
          attempt: this.rollbackCountByKey.get(activeSnapshotKey) ?? 0,
          maxAttempts: policy.maxRollbacksPerItem,
        };
      }
    }
    if (
      activeItemLabel !== undefined &&
      violations.every((v) => v.code === 'goal_remaining' || v.code === 'hallucinated_pass')
    ) {
      const q = this.ledger.recordAttempt(
        activeItemLabel,
        policy.maxAttemptsPerItem,
        violations[0]?.message,
      );
      if (q.quarantined !== undefined) {
        quarantinedItemId = q.quarantined.id;
        activeItemLabel = q.nextActive?.label;
        this.persistState(policy);
        await this.emitAudit(policy, {
          ts: now,
          agentId: this.scope.agentId,
          turnId: event.turnId,
          step: event.step,
          provider,
          model,
          mode: policy.mode,
          kind: 'item_quarantined',
          quarantinedItemId,
          activeItemLabel,
          reason: `Quarantined after ${q.quarantined.attempts} attempts`,
        });
      }
    }

    let hardResetSuggested = false;
    if (policy.quarantineBreaker && activeItemLabel !== undefined) {
      const lastMsg = event.messages.at(-1);
      const zeroToolTurn =
        lastMsg?.role === 'assistant' && (lastMsg.toolCalls?.length ?? 0) === 0;
      const stallDecision = this.breaker.recordItemStall({
        itemId: activeItemLabel,
        progressSig,
        zeroToolTurn,
      });
      if (stallDecision.action === STALL_ACTIONS.HARD_RESET) {
        hardResetSuggested = true;
      } else if (
        stallDecision.action === STALL_ACTIONS.QUARANTINE_ITEM &&
        quarantinedItemId === undefined
      ) {
        const q = this.ledger.recordAttempt(
          activeItemLabel,
          1,
          'Quarantined after repeated zero-progress stalls post reset',
        );
        if (q.quarantined !== undefined) {
          quarantinedItemId = q.quarantined.id;
          activeItemLabel = q.nextActive?.label;
          this.persistState(policy);
          await this.emitAudit(policy, {
            ts: now,
            agentId: this.scope.agentId,
            turnId: event.turnId,
            step: event.step,
            provider,
            model,
            mode: policy.mode,
            kind: 'item_quarantined',
            quarantinedItemId,
            activeItemLabel,
            reason: 'Quarantined after repeated stalls post hard reset',
          });
        }
      } else if (stallDecision.action === STALL_ACTIONS.HARNESS_STALL_ABORT) {
        this.escalationCount += 1;
        await this.emitAudit(policy, {
          ts: now,
          agentId: this.scope.agentId,
          turnId: event.turnId,
          step: event.step,
          provider,
          model,
          mode: policy.mode,
          kind: 'escalate_breaker',
          violations: violationCodes(violations),
          invariants: findings.map((f) => f.code),
          progressSig,
          consecutiveNoProgress: stallDecision.consecutiveStalls,
          remainingBefore: goalCheck?.redCount,
          verifySource,
          reason: 'harness_stall_abort',
        });
        this.clearTurn(event.turnId);
        return undefined;
      }
    }

    const breakerCheck = this.breaker.recordStop(
      event.turnId,
      progressSig,
      policy.maxStopsWithoutProgress,
    );
    if (breakerCheck.escalate && quarantinedItemId === undefined) {
      this.escalationCount += 1;
      const reason = `Exceeded maxStopsWithoutProgress=${policy.maxStopsWithoutProgress} with unchanged progressSig=${progressSig}`;
      await this.emitAudit(policy, {
        ts: now,
        agentId: this.scope.agentId,
        turnId: event.turnId,
        step: event.step,
        provider,
        model,
        mode: policy.mode,
        kind: 'escalate_breaker',
        violations: violationCodes(violations),
        invariants: findings.map((f) => f.code),
        progressSig,
        consecutiveNoProgress: breakerCheck.consecutiveNoProgress,
        remainingBefore: goalCheck?.redCount,
        verifySource,
        reason,
      });
      this.clearTurn(event.turnId);
      return undefined;
    }

    const modelKey = `${provider}:${model}`;
    const blindWriteFailed =
      state.blindWrites.length > 0 &&
      (violations.some((v) => v.code === 'verification_failed') ||
        (goalCheck !== undefined && !goalCheck.ok));
    this.modelStatsByKey[modelKey] = updateAdaptiveModelStats(this.modelStatsByKey[modelKey], {
      hallucinatedPass: hallucinated !== undefined,
      blindWriteFailed: state.blindWrites.length > 0 ? blindWriteFailed : undefined,
      stalled: breakerCheck.consecutiveNoProgress >= 2,
    });
    if (hallucinated !== undefined || blindWriteFailed || breakerCheck.consecutiveNoProgress >= 2) {
      this.persistState(policy);
    }

    const hasStructuralGate =
      rollbackReceipt !== undefined ||
      violations.some(
        (v) =>
          v.code === 'oracle_tampering' ||
          v.code === 'stub_or_skeleton_added' ||
          v.code === 'test_cheating_in_diff' ||
          v.code === 'orphan_unwired_module',
      );
    const hostVerify =
      policy.injectHostVerifyResult && !hasStructuralGate
        ? buildHostVerifyInjection(
            goalCheck,
            policy.checks.goalCheckCmd,
            event.messages,
            policy.checks,
          )
        : undefined;

    const activeEliminated = this.memory
      .recentFactCards(4)
      .flatMap((c) => c.eliminatedHypotheses)
      .filter((h) => h.status !== 'stale_hint');
    const eliminatedApproaches = [
      ...new Set(
        activeEliminated.map((h) =>
          h.tried.trim().length > 0 ? `${h.target}: ${h.tried.trim()}` : h.target,
        ),
      ),
    ].slice(0, 2);
    const verifyCue = [
      ...(this.lastVerifyReceipt?.failedItems.map((i) => `${i.canonicalErrorSig ?? ''} ${i.signature}`) ?? []),
      state.lastVerifyTail ?? '',
    ]
      .join(' ')
      .trim();
    const priorRecipeHint =
      verifyCue.length > 0
        ? this.memory.matchRecipes(this.getScopeKey(), verifyCue, 1)[0]?.hint
        : undefined;

    const plan = buildRewritePlan({
      turnId: event.turnId,
      targetStep: event.step + 1,
      state,
      policy,
      violations,
      findings,
      goalCheck,
      hostVerify,
      ledgerInlineTag: this.ledger.formatInlineTag(),
      activeItemLabel,
      quarantinedItemId,
      rollbackReceipt,
      progressSig,
      consecutiveNoProgress: breakerCheck.consecutiveNoProgress,
      verifyCmd,
      verifySource,
      verifyDelta: this.lastVerifyReceipt?.deltaVsPrev,
      eliminatedHypotheses: eliminatedApproaches,
      priorRecipeHint,
    });
    const regressedCount = this.lastVerifyReceipt?.deltaVsPrev?.regressed.length ?? 0;
    const refinerTrigger = shouldTriggerRefiner({
      consecutiveNoProgress: breakerCheck.consecutiveNoProgress,
      failedEditCountInEpoch: state.invalidToolArgErrors,
      hasExtractedLocationOrItem:
        activeItemLabel !== undefined ||
        (this.lastVerifyReceipt?.failedItems.length ?? 0) > 0,
      regressedCount,
    });
    const primaryErrorSig =
      this.lastVerifyReceipt?.failedItems[0]?.canonicalErrorSig ??
      this.lastVerifyReceipt?.failedItems[0]?.signature;
    const refinerGate = this.refinerController.canTrigger({
      step: event.step,
      errorSig: primaryErrorSig,
    });
    let finalPlan = plan;
    if (
      this.refinerGenerator !== undefined &&
      policy.refinerEnabled &&
      refinerTrigger !== undefined &&
      refinerGate.allowed &&
      plan.rewrittenThinking !== undefined
    ) {
      const allowedTokens = new Set<string>([
        ...state.editedFiles,
        ...state.readFiles,
        ...(this.lastVerifyReceipt?.failedItems
          .map((i) => i.file)
          .filter((f): f is string => f !== undefined) ?? []),
      ]);
      const refinerStateSummary = buildRefinerStateSummary({
        ledgerTag: this.ledger.formatInlineTag(),
        baseThinking: plan.rewrittenThinking,
        verifyDelta: this.lastVerifyReceipt?.deltaVsPrev,
        eliminatedApproaches,
        priorRecipeHint,
      });
      const allowedTools = new Set<string>([
        ...policy.checks.readToolNames,
        ...policy.checks.editToolNames,
        ...policy.checks.shellToolNames,
        'grep',
        'glob',
      ]);
      const outcome = await runGatedRefiner({
        timeoutMs: 12_000,
        fallbackThinking: plan.rewrittenThinking,
        firewall: {
          allowedEvidenceTokens: allowedTokens,
          allowedTools,
          activeEliminated,
          hasFalsePassClaim: (text) =>
            detectHallucinatedPass(
              { ...state, lastAssistantText: text },
              goalCheck?.redCount,
              authoritativeGreen,
            ) !== undefined,
        },
        generate: (refSignal) => {
          const generate = this.refinerGenerator;
          if (generate === undefined) throw new Error('completionGuard refiner generator is unavailable');
          return generate({
            trigger: refinerTrigger,
            stateSummary: refinerStateSummary,
            allowedEvidenceTokens: [...allowedTokens],
            allowedTools: [...allowedTools],
            language: policy.rewriteLanguage,
            modelAlias: policy.refinerModel,
            signal: refSignal,
          });
        },
      });
      this.refinerController.recordAttempt({
        step: event.step,
        errorSig: primaryErrorSig,
        usedRefiner: outcome.usedRefiner,
      });
      if (outcome.usedRefiner) {
        finalPlan = { ...plan, rewrittenThinking: outcome.thinking };
      } else {
        this.logger.debug('completionGuard refiner fell back to V5.1 template', {
          trigger: refinerTrigger,
          reason: outcome.fallbackReason,
        });
      }
    }
    this.pendingPlans.set(event.turnId, finalPlan);
    this.interceptCount += 1;
    if (plan.hostVerify !== undefined) {
      this.hostVerifyInjectionCount += 1;
      await this.emitAudit(policy, {
        ts: now,
        agentId: this.scope.agentId,
        turnId: event.turnId,
        step: event.step,
        provider,
        model,
        mode: policy.mode,
        kind: 'host_verify_injected',
        hostVerifyInjected: true,
        remainingBefore: goalCheck?.redCount,
        verifySource,
        reason: `${plan.hostVerify.command} (exit=${plan.hostVerify.exitCode})`,
      });
    }

    await this.emitAudit(policy, {
      ts: now,
      agentId: this.scope.agentId,
      turnId: event.turnId,
      step: event.step,
      provider,
      model,
      mode: policy.mode,
      kind: 'intercept_continue',
      ...edgeAuditFields,
      edgeOnlyBlock,
      violations: violationCodes(violations),
      invariants: plan.invariants,
      progressSig,
      consecutiveNoProgress: breakerCheck.consecutiveNoProgress,
      usedThinkingRewrite: plan.useThinkingRewrite,
      usedPrefillOnly: plan.usePrefillOnly,
      hostVerifyInjected: plan.hostVerify !== undefined,
      downgradedToMsgOnly: policy.downgradedToMsgOnly,
      quarantinedItemId,
      activeItemLabel,
      objective: activeGoalObjective?.slice(0, 200),
      unverifiedLines: state.unverifiedLines,
      originalThinkingTail: finalPlan.originalThinkingTail,
      injectedThinking: finalPlan.rewrittenThinking,
      remainingBefore: goalCheck?.redCount,
      cacheReadBefore: plan.cacheReadBefore,
      verifySource,
    });

    return {
      type: 'continue',
      cause: {
        by: 'completion_guard',
        reason: 'incomplete_or_unverified',
        message: violations.map((v) => v.message).join('; '),
        details: {
          violations: violationCodes(violations),
          invariants: plan.invariants,
          progressSig,
          consecutiveNoProgress: breakerCheck.consecutiveNoProgress,
          mode: policy.mode,
          activationTier: policy.activationTier,
          controlRoutingMode: policy.controlRoutingMode,
          stackRequiredToolChoice: policy.stackRequiredToolChoice,
          hardResetSuggested,
          usedThinkingRewrite: plan.useThinkingRewrite,
          usedPrefillOnly: plan.usePrefillOnly,
          quarantinedItemId,
        },
      },
    };
  }

  onStepStarting(event: StepStartingEvent): StepStartingDecision | undefined {
    for (const [turnId] of this.pendingPlans) {
      if (turnId !== event.turnId) {
        this.pendingPlans.delete(turnId);
        this.logger.debug('completionGuard dropped stale rewrite plan from previous turn', {
          staleTurnId: turnId,
          currentTurnId: event.turnId,
        });
      }
    }

    const { provider, model } = this.resolveModelIdentity();
    const initialPolicy = this.resolvePolicy(provider, model);
    this.ensureStateLoaded(initialPolicy);
    const policy = this.resolvePolicy(provider, model);
    if (!policy.active || policy.mode === 'observe') {
      return undefined;
    }

    const editWatermarkSeq = this.turnScopedWatermark(event.turnId, event.messages);
    const state = deriveWorkState(event.messages, policy.checks, {
      editWatermarkSeq,
      workspaceRoot: this.metadata.effectiveCwd,
    });

    if (!this.activeSnapshotKeyByTurn.has(event.turnId) && this.checkpoints?.current !== undefined) {
      const snapshotKey = this.nextSnapshotKey(event.turnId);
      this.activeSnapshotKeyByTurn.set(event.turnId, snapshotKey);
      const task = this.checkpoints.current
        .createItemSnapshot(snapshotKey, this.metadata.effectiveCwd)
        .then((created) => {
          if (created === undefined && this.activeSnapshotKeyByTurn.get(event.turnId) === snapshotKey) {
            this.activeSnapshotKeyByTurn.delete(event.turnId);
          }
          return;
        })
        .catch((error: unknown) => {
          this.logger.warn('completionGuard failed to create initial item snapshot', { error });
        })
        .finally(() => {
          if (this.pendingSnapshotByTurn.get(event.turnId) === task) {
            this.pendingSnapshotByTurn.delete(event.turnId);
          }
        });
      this.pendingSnapshotByTurn.set(event.turnId, task);
    }

    const plan = this.pendingPlans.get(event.turnId);
    if (plan !== undefined) {
      this.pendingPlans.delete(event.turnId);
      const effectivePlan = clampRewritePlanToPolicy(plan, policy);
      const rewritten = applyRewritePlan(event.messages, effectivePlan, state.historyReasoningKey);
      this.lastSeenMessageCount = rewritten.length;

      this.observePrefix(event.step, rewritten, state.lastAssistantUsage?.inputCacheRead);

      this.lastAppliedByTurn.set(event.turnId, {
        turnId: event.turnId,
        injectedAtStep: event.step,
        provider,
        model,
        usedThinkingRewrite: effectivePlan.useThinkingRewrite,
        usedPrefillOnly: effectivePlan.usePrefillOnly,
        hostVerifyInjected: effectivePlan.hostVerify !== undefined,
        progressSig: effectivePlan.progressSig,
        remainingBefore: effectivePlan.remainingBefore,
        cacheReadBefore: effectivePlan.cacheReadBefore,
        injectedThinking: effectivePlan.rewrittenThinking,
        lastErrorSig: this.lastVerifyReceipt?.failedItems[0]?.signature,
        verifyCmd: effectivePlan.verifyCmd ?? (policy.checks.goalCheckCmd || undefined),
        verifySource: effectivePlan.verifySource,
        wasBlindWritePresent: state.blindWrites.length > 0,
      });

      return { messages: rewritten };
    }

    this.captureReceipts(event.turnId, event.messages, policy.checks);

    const currentAnchor = firstUserAnchorOf(event.messages);
    const previousAnchor = this.firstAnchorByTurn.get(event.turnId);
    const anchorChanged =
      previousAnchor !== undefined &&
      currentAnchor.length > 0 &&
      currentAnchor !== previousAnchor;
    if (currentAnchor.length > 0) {
      this.firstAnchorByTurn.set(event.turnId, currentAnchor);
    }

    const compacted =
      policy.rehydrateAfterCompaction &&
      this.lastSeenMessageCount > 4 &&
      event.messages.length + 2 < this.lastSeenMessageCount;
    this.lastSeenMessageCount = event.messages.length;
    const injectionFloor = trailingToolStart(event.messages);

    if (anchorChanged) {
      this.editWatermarkSeqByTurn.delete(event.turnId);
    }

    if (compacted) {
                                                                                                        
      const tag = this.ledger.formatInlineTag();
      if (tag !== '<completion_ledger />') {
        const patched = injectInlineLedgerIntoLastTool(
          event.messages,
          tag,
          'Context was compacted; continue strictly from this objective ledger state.',
          injectionFloor,
        );
        if (patched !== undefined) {
          this.compactionRehydrationCount += 1;
          void this.emitAudit(policy, {
            ts: new Date().toISOString(),
            agentId: this.scope.agentId,
            turnId: event.turnId,
            step: event.step,
            provider,
            model,
            mode: policy.mode,
            kind: 'compaction_rehydrated',
            unverifiedLines: state.unverifiedLines,
          });
          this.observePrefix(event.step, patched, state.lastAssistantUsage?.inputCacheRead);
          return { messages: patched };
        }
      }
    }

                                                                                                 
    const cacheReadTokens = state.lastAssistantUsage?.inputCacheRead;
    if (!policy.proactiveCheckpoints) {
      this.observePrefix(event.step, event.messages, cacheReadTokens);
      return undefined;
    }

    const lastProactiveSeq = this.lastProactiveSeqByTurn.get(event.turnId) ?? -1;
    if (state.seq <= lastProactiveSeq) {
      this.observePrefix(event.step, event.messages, cacheReadTokens);
      return undefined;
    }

    const findings = detectTrajectoryInvariants(state, {
      unverifiedLineThreshold: policy.proactiveLineThreshold,
      repeatActionThreshold: policy.repeatActionThreshold,
      detectBlindWrite: policy.detectBlindWrite,
    });
    this.ledger.syncFromGoalCheck(undefined, {
      unverifiedFiles: state.editedFiles,
      unverifiedLines: state.unverifiedLines,
      lastVerifyExit: state.lastVerifyExit,
      goalObjective: this.resolveActiveGoalObjective(),
    });
    const ledgerSnapshot = this.ledger.exportSnapshot();
    const guidanceText = buildStepGuidance({
      state,
      policy,
      remainingCount: ledgerSnapshot.remainingCount,
      activeItemLabel: this.ledger.activeItem()?.label,
      findings,
    });
    if (guidanceText === undefined) {
      this.observePrefix(event.step, event.messages, cacheReadTokens);
      return undefined;
    }
    const tag = this.ledger.formatInlineTag();
    const ordinaryEdits =
      state.editedFiles.length > 0 &&
      !state.noTestsRan &&
      !state.verificationPending &&
      !ledgerSnapshot.remainingCount &&
      !ledgerSnapshot.activeItemId &&
      !state.lastVerifyExit &&
      findings.every((finding) => finding.code === 'unverified_line_budget');
    const payloadKey = ordinaryEdits
      ? [
          'edits',
          state.lastVerifySeq,
          Math.floor((state.unverifiedEditCount ?? 0) / policy.proactiveEditThreshold),
          Math.floor(state.unverifiedLines / policy.proactiveLineThreshold),
        ].join(':')
      : `${tag}|${guidanceText}`;
    if (this.lastProactivePayloadByTurn.get(event.turnId) === payloadKey) {
      this.observePrefix(event.step, event.messages, cacheReadTokens);
      return undefined;
    }
    const notes: string[] = [guidanceText];
    const cueText = `${state.editedFiles.join(' ')} ${state.lastVerifyTail ?? ''}`.trim();
    if (cueText.length > 0) {
      const recalled = this.memory.reactivateForCue(cueText, 320, Date.now(), {
        epochId: `ep_${this.epochCounter}`,
      });
      if (recalled !== undefined) {
        notes.push(recalled);
      }
      const recipes = this.memory.matchRecipes(this.getScopeKey(), cueText, 1);
      for (const recipe of recipes) {
        notes.push(`[memory:verified x${recipe.confirmedCount}] ${recipe.hint}`);
      }
      if (this.gitMemory?.current !== undefined && state.editedFiles[0] !== undefined) {
        const editedFile = state.editedFiles[0];
        void this.gitMemory.current
          .fileBlock(editedFile)
          .then((block) => {
            if (block.trim().length > 0) {
              this.memory.recordNote(
                `[git:recent] ${editedFile}: ${block.replaceAll(/\s+/g, ' ').trim().slice(0, 120)}`,
              );
            }
            return;
          })
          .catch((error: unknown) => {
            this.logger.debug('completionGuard failed to record git memory note', { error });
          });
      }
    }
    const patched = injectInlineLedgerIntoLastTool(event.messages, tag, notes.join(' '), injectionFloor);
    if (patched === undefined) {
      this.observePrefix(event.step, event.messages, cacheReadTokens);
      return undefined;
    }

    this.lastProactiveSeqByTurn.set(event.turnId, state.seq);
    this.lastProactivePayloadByTurn.set(event.turnId, payloadKey);
    this.proactiveCount += 1;
    void this.emitAudit(policy, {
      ts: new Date().toISOString(),
      agentId: this.scope.agentId,
      turnId: event.turnId,
      step: event.step,
      provider,
      model,
      mode: policy.mode,
      kind: 'proactive_ledger_injected',
      invariants: findings.map((f) => f.code),
      unverifiedLines: state.unverifiedLines,
    });
    this.observePrefix(event.step, patched, cacheReadTokens);
    return { messages: patched };
  }

  getDiagnostics(): CompletionGuardDiagnostics {
    const { provider, model } = this.resolveModelIdentity();
    const initialPolicy = this.resolvePolicy(provider, model);
    const stateFile = this.ensureStateLoaded(initialPolicy);
    const policy = this.resolvePolicy(provider, model);
    const modelKey = `${provider}:${model}`;
    const modelStats = this.modelStatsByKey[modelKey];
    const adaptivePolicy = deriveAdaptivePolicy(modelStats, {
      proactiveEditThreshold: policy.proactiveEditThreshold,
      proactiveLineThreshold: policy.proactiveLineThreshold,
      maxAttemptsPerItem: policy.maxAttemptsPerItem,
    });
    const recipes = this.memory.exportRecipes()[this.getScopeKey()] ?? [];
    return {
      active: policy.active,
      mode: policy.mode,
      provider,
      model,
      downgradedToMsgOnly: policy.downgradedToMsgOnly,
      prefillDisabled: policy.prefillDisabled,
      intercepts: this.interceptCount,
      escalations: this.escalationCount,
      proactiveCheckpoints: this.proactiveCount,
      compactionRehydrations: this.compactionRehydrationCount,
      hostVerifyInjections: this.hostVerifyInjectionCount,
      quarantinedCount: this.ledger.quarantinedItems().length,
      recipeCount: recipes.length,
      stateFile,
      ledger: this.ledger.exportSnapshot(),
      modelStats,
      adaptivePolicy,
      recentFactCards: this.memory.recentFactCards(4),
    };
  }

  buildHandoffBundle(cue?: string): HandoffBundle {
    const snap = this.ledger.exportSnapshot();
    return this.memory.buildHandoffBundle({
      objective: snap.lastGoalObjective,
      remainingCount: snap.remainingCount,
      unverifiedFiles: snap.unverifiedFiles,
      quarantinedIds: snap.items.filter((i) => i.status === 'quarantined').map((i) => i.id),
      nextActionHint: this.ledger.activeItem()?.label,
      cue,
    });
  }

  exportLedgerSnapshot(): ExecutionLedgerSnapshot {
    return this.ledger.exportSnapshot();
  }

  restoreLedgerSnapshot(snapshot: ExecutionLedgerSnapshot): void {
    this.ledger.restoreSnapshot(snapshot);
  }

  private nextSnapshotKey(turnId: number): string {
    this.snapshotSequence += 1;
    const active = this.ledger.activeItem()?.id;
    return active !== undefined && active.length > 0
      ? `turn:${turnId}:${active}:${this.snapshotSequence}`
      : `turn:${turnId}:seq:${this.snapshotSequence}`;
  }

  async whenSnapshotReady(turnId: number): Promise<void> {
    const pending = this.pendingSnapshotByTurn.get(turnId);
    if (pending !== undefined) {
      await pending;
    }
  }

  clearTurn(turnId: number): void {
    this.pendingPlans.delete(turnId);
    this.lastAppliedByTurn.delete(turnId);
    this.lastProactiveSeqByTurn.delete(turnId);
    this.lastProactivePayloadByTurn.delete(turnId);
    this.lastReceiptSeqByTurn.delete(turnId);
    this.lastInferredVerifySeqByTurn.delete(turnId);
    const snapshotKey = this.activeSnapshotKeyByTurn.get(turnId);
    if (snapshotKey !== undefined) {
      this.rollbackCountByKey.delete(snapshotKey);
      this.activeSnapshotKeyByTurn.delete(turnId);
    }
    this.editWatermarkSeqByTurn.delete(turnId);
    this.pendingSnapshotByTurn.delete(turnId);
    this.firstAnchorByTurn.delete(turnId);
    this.breaker.clearTurn(turnId);
  }

  override dispose(): void {
    this.pendingPlans.clear();
    this.lastAppliedByTurn.clear();
    this.lastProactiveSeqByTurn.clear();
    this.lastProactivePayloadByTurn.clear();
    this.lastReceiptSeqByTurn.clear();
    this.lastInferredVerifySeqByTurn.clear();
    this.activeSnapshotKeyByTurn.clear();
    this.pendingSnapshotByTurn.clear();
    this.editWatermarkSeqByTurn.clear();
    this.rollbackCountByKey.clear();
    this.firstAnchorByTurn.clear();
    this.breaker.clear();
    this.ledger.clear();
    this.memory.clear();
    this.refinerController.clear();
    this.prefixTracker.clear();
    this.frozenMessageWatermark = 0;
    super.dispose();
  }
}
