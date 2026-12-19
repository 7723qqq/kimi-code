import { type LiveRef, ref } from '#/_base/di/instantiation';
import { Disposable } from '#/_base/di/lifecycle';
import { ILogService } from '#/_base/log/log';
import { IAgentProfileService } from '#/agent/profile/profile';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { IConfigService } from '#/app/config/config';
import { IAgentGoalService } from '#/features/goal/goalService';
import { ISessionMetadata } from '#/session/sessionMetadata/sessionMetadata';
import type {
  StepStartingDecision,
  StepStartingEvent,
  StepStoppingEvent,
  StepStoppingVerdict,
} from '@moonshot-ai/core/loop/contract/hook';

import { appendAuditEvent } from './audit';
import { ProgressBreaker, computeProgressSig } from './breaker';
import { runGoalCheck } from './checks';
import { detectRealBlocker } from './classifier';
import type { CompletionGuardDiagnostics, ICompletionGuardService } from './completionGuard';
import {
  COMPLETION_GUARD_SECTION,
  type CompletionGuardConfig,
  type EffectiveGuardPolicy,
  resolveEffectivePolicy,
} from './completionGuardConfigSection';
import { detectHallucinatedPass, detectTrajectoryInvariants } from './invariants';
import { ExecutionLedger, type ExecutionLedgerSnapshot } from './ledger';
import { evaluateCompletion } from './predicate';
import {
  applyRewritePlan,
  buildHostVerifyInjection,
  buildRewritePlan,
  injectInlineLedgerIntoLastTool,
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
import type { GuardAuditEvent, RewritePlan, Violation, ViolationCode } from './types';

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
}

function violationCodes(violations: readonly { readonly code: ViolationCode }[]): ViolationCode[] {
  return violations.map((v) => v.code);
}

export class CompletionGuardService extends Disposable implements ICompletionGuardService {
  declare readonly _serviceBrand: undefined;

  private readonly breaker = new ProgressBreaker();
  private readonly ledger = new ExecutionLedger();
  private readonly pendingPlans = new Map<number, RewritePlan>();
  private readonly lastAppliedByTurn = new Map<number, AppliedRewriteRecord>();
  private readonly downgradedModels = new Set<string>();
  private readonly prefillDisabledModels = new Set<string>();
  private readonly lastProactiveSeqByTurn = new Map<number, number>();
  private readonly lastProactivePayloadByTurn = new Map<number, string>();

  private lastSeenMessageCount = 0;
  private interceptCount = 0;
  private escalationCount = 0;
  private proactiveCount = 0;
  private compactionRehydrationCount = 0;
  private hostVerifyInjectionCount = 0;
  private loadedStateFile: string | undefined;
  private ledgerByScope: Record<string, ExecutionLedgerSnapshot> = {};

  constructor(
    @IConfigService private readonly config: IConfigService,
    @IAgentProfileService private readonly profile: IAgentProfileService,
    @ISessionMetadata private readonly metadata: ISessionMetadata,
    @IAgentScopeContext private readonly scope: IAgentScopeContext,
    @ILogService private readonly logger: ILogService,
    @ref(IAgentGoalService) private readonly goal?: LiveRef<IAgentGoalService>,
  ) {
    super();
  }

  private resolveModelIdentity(): { readonly provider: string; readonly model: string } {
    try {
      const ctx = this.profile.resolveModelContext();
      return { provider: ctx.model.provider, model: ctx.model.name };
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
    return resolveEffectivePolicy(
      raw,
      provider,
      model,
      this.downgradedModels,
      this.prefillDisabledModels,
    );
  }

  private getScopeKey(): string {
    return makeLedgerScopeKey(this.scope.agentId, this.metadata.effectiveCwd);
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
    if (this.ensureStateLoaded(initialPolicy) !== undefined) {
                                                                      
    }
    const policy = this.resolvePolicy(provider, model);
    if (!policy.active) return undefined;

    const now = new Date().toISOString();
    const state = deriveWorkState(event.messages, policy.checks);
    this.lastSeenMessageCount = Math.max(this.lastSeenMessageCount, state.messageCount);

                                                                                      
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
        });
      }
    }

                                                                       
    if (event.draft.type !== 'done') return undefined;

    if (this.pendingPlans.has(event.turnId)) {
      this.pendingPlans.delete(event.turnId);
    }

    const goalCheck =
      policy.checks.goalCheckCmd.length > 0
        ? await runGoalCheck(
            policy.checks.goalCheckCmd,
            policy.checks.goalRedRegex,
            policy.checks.goalCheckTimeoutMs,
            this.metadata.effectiveCwd,
            signal,
          )
        : undefined;

    const activeGoalObjective = this.resolveActiveGoalObjective();
    this.ledger.syncFromGoalCheck(goalCheck, {
      unverifiedFiles: state.editedFiles,
      unverifiedLines: state.unverifiedLines,
      lastVerifyExit: state.lastVerifyExit,
      goalObjective: activeGoalObjective,
    });
    if (goalCheck !== undefined) {
      this.persistState(policy);
    }

    const blocker = detectRealBlocker(state.lastAssistantText, state.lastErrorText);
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
    const hallucinated = detectHallucinatedPass(state, goalCheck?.redCount);
    const violations: Violation[] =
      evaluation.type === 'reject' ? [...evaluation.violations] : [];
    if (hallucinated !== undefined) {
      violations.unshift({
        code: 'hallucinated_pass',
        message: hallucinated.message,
        details: hallucinated.details,
      });
    }

    if (violations.length === 0) {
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
      });
      this.clearTurn(event.turnId);
      return undefined;
    }

    const findings = detectTrajectoryInvariants(state, {
      unverifiedLineThreshold: policy.proactiveLineThreshold,
      repeatActionThreshold: policy.repeatActionThreshold,
      detectBlindWrite: policy.detectBlindWrite,
      redCount: goalCheck?.redCount,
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
      });
      return undefined;
    }

                                                                                                       
                                                      
    let quarantinedItemId: string | undefined;
    let activeItemLabel = this.ledger.activeItem()?.label;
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
        reason,
      });
      this.clearTurn(event.turnId);
      return undefined;
    }

    const hostVerify = policy.injectHostVerifyResult
      ? buildHostVerifyInjection(
          goalCheck,
          policy.checks.goalCheckCmd,
          event.messages,
          policy.checks,
        )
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
      progressSig,
      consecutiveNoProgress: breakerCheck.consecutiveNoProgress,
    });
    this.pendingPlans.set(event.turnId, plan);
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
      originalThinkingTail: plan.originalThinkingTail,
      injectedThinking: plan.rewrittenThinking,
      remainingBefore: goalCheck?.redCount,
      cacheReadBefore: plan.cacheReadBefore,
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

                                                                    
    const plan = this.pendingPlans.get(event.turnId);
    if (plan !== undefined) {
      this.pendingPlans.delete(event.turnId);
      const state = deriveWorkState(event.messages, policy.checks);
      const rewritten = applyRewritePlan(event.messages, plan, state.historyReasoningKey);
      this.lastSeenMessageCount = rewritten.length;

      this.lastAppliedByTurn.set(event.turnId, {
        turnId: event.turnId,
        injectedAtStep: event.step,
        provider,
        model,
        usedThinkingRewrite: plan.useThinkingRewrite,
        usedPrefillOnly: plan.usePrefillOnly,
        hostVerifyInjected: plan.hostVerify !== undefined,
        progressSig: plan.progressSig,
        remainingBefore: plan.remainingBefore,
        cacheReadBefore: plan.cacheReadBefore,
        injectedThinking: plan.rewrittenThinking,
      });

      return { messages: rewritten };
    }

    const state = deriveWorkState(event.messages, policy.checks);

                                                                                            
    const compacted =
      policy.rehydrateAfterCompaction &&
      this.lastSeenMessageCount > 4 &&
      event.messages.length + 2 < this.lastSeenMessageCount;
    this.lastSeenMessageCount = event.messages.length;

    if (compacted) {
                                                                                                        
      const tag = this.ledger.formatInlineTag();
      if (tag !== '<completion_ledger />') {
        const patched = injectInlineLedgerIntoLastTool(
          event.messages,
          tag,
          'Context was compacted; continue strictly from this objective ledger state.',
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
          return { messages: patched };
        }
      }
    }

                                                                                                 
    if (!policy.proactiveCheckpoints) return undefined;

    const lastProactiveSeq = this.lastProactiveSeqByTurn.get(event.turnId) ?? -1;
    if (state.seq <= lastProactiveSeq) return undefined;

    const findings = detectTrajectoryInvariants(state, {
      unverifiedLineThreshold: policy.proactiveLineThreshold,
      repeatActionThreshold: policy.repeatActionThreshold,
      detectBlindWrite: policy.detectBlindWrite,
    });
    const hitEditThreshold =
      state.lastEditSeq > state.lastVerifySeq &&
      state.editedFiles.length >= policy.proactiveEditThreshold;
    const hitLineThreshold = findings.some((f) => f.code === 'unverified_line_budget');
    const warnFindings = findings.filter(
      (f) =>
        f.code === 'blind_write' ||
        f.code === 'redundant_action_loop' ||
        f.code === 'empty_or_invalid_tool_args',
    );

    if (!hitEditThreshold && !hitLineThreshold && warnFindings.length === 0) {
      return undefined;
    }

    this.ledger.syncFromGoalCheck(undefined, {
      unverifiedFiles: state.editedFiles,
      unverifiedLines: state.unverifiedLines,
      lastVerifyExit: state.lastVerifyExit,
      goalObjective: this.resolveActiveGoalObjective(),
    });
    const notes: string[] = [];
    if (hitEditThreshold || hitLineThreshold) {
      notes.push(
        `Checkpoint: ${state.editedFiles.length} file(s) / ~${state.unverifiedLines} lines unverified; verify before continuing or wrapping up.`,
      );
    }
    for (const f of warnFindings) {
      notes.push(`Guard(${f.code}): ${f.message}`);
    }
    const tag = this.ledger.formatInlineTag();
    const notesText = notes.join(' ');
    const payloadKey = `${tag}|${notesText}`;
    if (this.lastProactivePayloadByTurn.get(event.turnId) === payloadKey) {
      return undefined;
    }
    const patched = injectInlineLedgerIntoLastTool(event.messages, tag, notesText);
    if (patched === undefined) return undefined;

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
    return { messages: patched };
  }

  getDiagnostics(): CompletionGuardDiagnostics {
    const { provider, model } = this.resolveModelIdentity();
    const initialPolicy = this.resolvePolicy(provider, model);
    const stateFile = this.ensureStateLoaded(initialPolicy);
    const policy = this.resolvePolicy(provider, model);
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
      stateFile,
      ledger: this.ledger.exportSnapshot(),
    };
  }

  exportLedgerSnapshot(): ExecutionLedgerSnapshot {
    return this.ledger.exportSnapshot();
  }

  restoreLedgerSnapshot(snapshot: ExecutionLedgerSnapshot): void {
    this.ledger.restoreSnapshot(snapshot);
  }

  clearTurn(turnId: number): void {
    this.pendingPlans.delete(turnId);
    this.lastAppliedByTurn.delete(turnId);
    this.lastProactiveSeqByTurn.delete(turnId);
    this.lastProactivePayloadByTurn.delete(turnId);
    this.breaker.clearTurn(turnId);
  }

  override dispose(): void {
    this.pendingPlans.clear();
    this.lastAppliedByTurn.clear();
    this.lastProactiveSeqByTurn.clear();
    this.lastProactivePayloadByTurn.clear();
    this.breaker.clear();
    this.ledger.clear();
    super.dispose();
  }
}
