import { retryBackoffDelay, sleepForRetry } from '#/_base/utils/retry';
import {
  APIEmptyResponseError,
  isRetryableGenerateError,
} from '#/llm-adapter/contract/errors';
import { createUserMessage, type Message } from '#/app/llmProtocol/message';
import type { ToolDescription as CoreToolDescription } from '@moonshot-ai/core/llm/message';
import type { LLMRequestTrace } from '#/llm-adapter/contract/request-trace';
import type { FullLoopLlmRequester } from '@moonshot-ai/core/loop/index';
import type { LlmRequestModel } from '@moonshot-ai/core/llm/request';
import { historyFromContextPreservingToolNotes } from '#/agent/loop/history';
import { runOperationRequest } from '#/agent/loop/operationRequest';
import { unwrapErrorCause } from '#/errors';


import type { ContextMessage } from '#/agent/contextMemory/types';
import type { TokenUsage } from '@moonshot-ai/core/llm/usage';
import { isSessionTurnLimitError } from '@moonshot-ai/core/llm/policy/retry';
import { ResponsesCompactionUnavailableError } from '@moonshot-ai/core/llm/builtin/protocol/openai-responses/compact';
import { compactionRequestUsedTokens } from './compactionBudget';
import { localCompactionSummary } from './localCompaction';
import { countModelTurns } from './turnBudget';
import {
  collectSummary,
  CompactionTruncatedError,
  planCompactionCut,
  shrinkCompactionHistoryAfterOverflow,
  snipLargeToolResults,
  type CompactionAttemptResult,
  type HistoryTokenProfile,
} from './compactionUtils';

export const COMPLETION_BUDGET_ESTIMATE_MARGIN_RATIO = 0.02;
export const COMPACTION_SNIP_CONTEXT_TRIGGER_RATIO = 0.78;
export const MAX_COMPACTION_OVERFLOW_SHRINK_ATTEMPTS = 3;

export interface CompactionSnipDecisionInput {
  readonly effectiveMaxTokens: number;
  readonly usedContextTokens: number | undefined;
  readonly compactionMaxOutputSize: number | undefined;
  readonly overflowShrinkCount: number;
}

export function shouldSnipCompactionHistory(input: CompactionSnipDecisionInput): boolean {
  if (input.effectiveMaxTokens <= 0) return true;
  if (input.overflowShrinkCount > 0) return true;
  if (input.usedContextTokens === undefined) return false;
  if (
    input.compactionMaxOutputSize !== undefined &&
    input.effectiveMaxTokens - input.usedContextTokens < input.compactionMaxOutputSize
  ) {
    return true;
  }
  return (
    input.usedContextTokens >=
    Math.floor(input.effectiveMaxTokens * COMPACTION_SNIP_CONTEXT_TRIGGER_RATIO)
  );
}

export interface CompactionGenerationState {
  retryCount: number;
}

export interface CompactionGenerationDeps {
  readonly state: CompactionGenerationState;
  readonly history: readonly ContextMessage[];
  readonly instruction: string;
  readonly signal: AbortSignal;
  readonly maxAttempts: number;
  readonly compactionMaxOutputSize: number | undefined;
  readonly originTurnId: number | undefined;
  readonly tokenProfile: HistoryTokenProfile;
  readonly tools?: readonly CoreToolDescription[];
  readonly getEffectiveMaxContextTokens: () => number;
  readonly getThinkingLevel: () => string;
  readonly llmRequester: FullLoopLlmRequester;
  readonly resolveMaxOutputTokens: (maxOutputSize?: number) => LlmRequestModel['maxOutputTokens'];
  readonly shouldRecoverFromContextOverflow: (error: unknown, estimatedTokens: number) => boolean;
  readonly observeContextOverflow: (estimatedTokens: number) => void;
  readonly setTrace: (trace: LLMRequestTrace) => void;
}

export interface CompactionGenerationOutcome {
  readonly attempt: CompactionAttemptResult;
  readonly droppedCount: number;
  readonly localHandoff?: boolean;
}

export interface CompactionRecoveryOptions {
  readonly local?: boolean;
  readonly native?: boolean;
  readonly exhausted?: boolean;
  readonly turnBudgetReached?: boolean;
  readonly source?: 'manual' | 'auto';
  readonly hint?: string;
  readonly onTurnLimit?: () => void;
  readonly onEdgeFailure?: (reason: string) => void;
}

export async function generateCompactionSummary(
  deps: CompactionGenerationDeps,
  options: CompactionRecoveryOptions = {},
): Promise<CompactionGenerationOutcome> {
  if (!options.local) {
    try {
      const requester = options.native
        ? deps.llmRequester.with({
            protocol: { options: { compactBeforeSummary: options.exhausted ? 'required' : 'preferred' } },
          })
        : deps.llmRequester;
      return await requestSummary({ ...deps, llmRequester: requester }, options);
    } catch (error) {
      deps.signal.throwIfAborted();
      if (countModelTurns(deps.history) === 0) throw error;
      if (isSessionTurnLimitError(error)) options.onTurnLimit?.();
      else if (!options.native || !(error instanceof ResponsesCompactionUnavailableError)) throw error;
    }
  }
  const summary = await localCompactionSummary(
    deps.history,
    deps.signal,
    options.hint,
    options.onEdgeFailure,
  );
  return { attempt: { summary, usage: null }, droppedCount: 0, localHandoff: true };
}

async function requestSummary(
  deps: CompactionGenerationDeps,
  { source, native, turnBudgetReached }: CompactionRecoveryOptions,
): Promise<CompactionGenerationOutcome> {
  const {
    state,
    history,
    instruction,
    signal,
    maxAttempts,
    compactionMaxOutputSize,
    originTurnId,
    tokenProfile,
    tools,
    getEffectiveMaxContextTokens,
    getThinkingLevel,
    llmRequester,
    resolveMaxOutputTokens,
    shouldRecoverFromContextOverflow,
    observeContextOverflow,
    setTrace,
  } = deps;
  let attempt: CompactionAttemptResult | undefined;
  const preparedHistory = history;
  const cut = planCompactionCut(preparedHistory, turnBudgetReached);
  const anchor = cut.anchorIndex >= 0 ? preparedHistory[cut.anchorIndex]! : undefined;
  const toolStubs = cut.toolStubs;
  let historyForModel: readonly ContextMessage[] = cut.summaryPrefix;
  const anchorUsage: TokenUsage | undefined =
    (anchor)?.usage ??
    (anchor?.attributes?.['usage'] as TokenUsage | undefined);
  const instructionTokens = tokenProfile.estimateMessage(createUserMessage(instruction));
  const extendedToolResultTokens = toolStubs.reduce(
    (sum, stub) => sum + tokenProfile.estimateMessage(stub),
    0,
  );
  let droppedCount = 0;
  let overflowShrinkCount = 0;
  let requestAttempts = 0;
  let cacheProbePending = true;
  while (true) {
    const messagesToCompact = historyForModel;
    const activeToolStubs =
      anchor !== undefined && messagesToCompact.at(-1) === anchor ? toolStubs : [];
    const effectiveMaxTokens = getEffectiveMaxContextTokens();
    const instructionMessage = createUserMessage(instruction);
    const rawMessages: Message[] = [
      ...messagesToCompact,
      ...activeToolStubs,
      instructionMessage,
    ];
    const rawEstimatedTokens = tokenProfile.estimateRequest(rawMessages);
    const rawUsedContextTokens = compactionRequestUsedTokens({
      anchorUsage,
      extendedToolResultTokens,
      instructionTokens,
      estimatedRequestTokens: rawEstimatedTokens,
      maxTokens: effectiveMaxTokens,
      droppedCount,
    });
    const shouldSnip =
      !(anchor !== undefined && anchorUsage === undefined) &&
      overflowShrinkCount > 0 &&
      shouldSnipCompactionHistory({
        effectiveMaxTokens,
        usedContextTokens: rawUsedContextTokens,
        compactionMaxOutputSize,
        overflowShrinkCount,
      });
    const compactedBody = shouldSnip ? snipLargeToolResults(messagesToCompact) : messagesToCompact;
    const messages: Message[] =
      compactedBody === messagesToCompact
        ? rawMessages
        : [...compactedBody, ...activeToolStubs, instructionMessage];
    const estimatedCompactionRequestTokens =
      messages === rawMessages ? rawEstimatedTokens : tokenProfile.estimateRequest(messages);
    const usedContextTokens = compactionRequestUsedTokens({
      anchorUsage,
      extendedToolResultTokens,
      instructionTokens,
      estimatedRequestTokens: estimatedCompactionRequestTokens,
      maxTokens: effectiveMaxTokens,
      droppedCount,
    });
    const outputSqueezedByWindow =
      effectiveMaxTokens > 0 &&
      usedContextTokens !== undefined &&
      compactionMaxOutputSize !== undefined &&
      effectiveMaxTokens - usedContextTokens < compactionMaxOutputSize;
    requestAttempts += 1;

    try {
      const runRequest = async () => {
        const outcome = await runOperationRequest(
          llmRequester,
          {
            messages: historyFromContextPreservingToolNotes(messages),
            profile: tools === undefined
              ? undefined
              : { tools },
            maxOutputTokens: resolveMaxOutputTokens(compactionMaxOutputSize),
            usedContextTokens,
            ...(native ? { retry: { maxAttemptsPerStep: 1, infiniteRetry: false } } : {}),
            attributes: {
              kind: 'compaction',
              ...(originTurnId === undefined ? {} : { turnId: originTurnId }),
              logFields: { droppedCount, compactionSource: source },
              ...(cacheProbePending ? { promptCacheProbe: 'compaction' as const } : {}),
            },
          },
          { signal, onRequestId: (requestId) =>{  setTrace({ requestId }); } },
        );
        return {
          message: outcome.message,
          usage: outcome.usage,
          traceId: outcome.requestId,
          providerFinishReason: outcome.finish?.finishReason ?? undefined,
        };
      };
      const result = await runRequest();
      cacheProbePending = false;
      attempt = collectSummary(result, getThinkingLevel());
      break;
    } catch (error) {
      if (isSessionTurnLimitError(error)) throw error;
      const isContextOverflow = shouldRecoverFromContextOverflow(
        error,
        estimatedCompactionRequestTokens,
      );
      const truncatedForLackOfRoom =
        error instanceof CompactionTruncatedError && outputSqueezedByWindow;
      if (isContextOverflow || truncatedForLackOfRoom) {
        if (isContextOverflow) observeContextOverflow(estimatedCompactionRequestTokens);
        overflowShrinkCount += 1;
        if (
          overflowShrinkCount > MAX_COMPACTION_OVERFLOW_SHRINK_ATTEMPTS ||
          requestAttempts >= maxAttempts ||
          messagesToCompact.length <= 1
        ) {
          throw error;
        }
        const before = messagesToCompact.length;
        historyForModel = shrinkCompactionHistoryAfterOverflow(
          messagesToCompact,
          overflowShrinkCount,
          tokenProfile.estimateMessage,
        );
        if (historyForModel.length === 0) throw error;
        droppedCount += before - historyForModel.length;
        state.retryCount = 0;
        continue;
      }
      const unwrappedError = unwrapErrorCause(error);
      if (!isRetryableGenerateError(unwrappedError)) {
        throw error;
      }
      if (requestAttempts >= maxAttempts) {
        throw error;
      }
      await sleepForRetry(retryBackoffDelay(state.retryCount), signal);
      state.retryCount += 1;
    }
  }
  if (attempt === undefined) {
    throw new APIEmptyResponseError(
      'The compaction response did not contain a usable summary.',
    );
  }
  return { attempt, droppedCount };
}
