import {
  MEDIA_DEGRADE_KEEP_RECENT,
  MEDIA_RECOVERY_ID,
  captureMediaKeys,
  countMediaParts,
  degradeOlderMediaParts,
  stripMediaParts,
  type MediaReplacement,
} from '@moonshot-ai/core/llm/builtin/policy/media-degrade';
import {
  isMediaPart,
  mediaKeyOf,
  mediaOmissionOf,
  omitMediaPart,
} from '@moonshot-ai/core/llm/message';
import type { LlmResolver, LlmResolveControl } from '@moonshot-ai/core/llm/policy/resolver';
import type { LlmRequest } from '@moonshot-ai/core/llm/request';

import { estimateLlmRequestBytes } from '#/agent/contextProjector/requestSize';
import { resolveRequestByteBudget } from '#/agent/llmRequester/configSection';
import type { ILogService } from '#/_base/log/log';
import type { IConfigService } from '#/app/config/config';

export const REQUEST_BUDGET_RESOLVER_ID = 'agent-request-budget';

export interface RequestBudgetResolverDeps {
  readonly config: IConfigService;
  readonly logger: ILogService;
}

interface BudgetEvictionState {
  readonly omittedKeys: Set<string>;
  strippedAll: boolean;
}

const markBudgetOmitted: MediaReplacement = (part) => omitMediaPart(part, 'budget');

function applyStickyOmissions(
  messages: LlmRequest['content']['messages'],
  state: BudgetEvictionState,
): LlmRequest['content']['messages'] {
  if (state.omittedKeys.size === 0) return messages;
  return stripMediaParts(messages, state.omittedKeys, markBudgetOmitted);
}

function recordOmittedKeys(
  messages: LlmRequest['content']['messages'],
  state: BudgetEvictionState,
): void {
  const keys = captureMediaKeys(messages);
  for (const key of keys) {
    if (key.length > 0) state.omittedKeys.add(key);
  }
}

function recordNewlyOmittedKeys(
  before: LlmRequest['content']['messages'],
  after: LlmRequest['content']['messages'],
  state: BudgetEvictionState,
): void {
  for (let i = 0; i < after.length; i += 1) {
    const prevMessage = before[i];
    const nextMessage = after[i];
    if (prevMessage === undefined || nextMessage === undefined || prevMessage === nextMessage) continue;
    for (let j = 0; j < nextMessage.content.length; j += 1) {
      const prevPart = prevMessage.content[j];
      const nextPart = nextMessage.content[j];
      if (
        prevPart === undefined ||
        nextPart === undefined ||
        !isMediaPart(prevPart) ||
        mediaOmissionOf(prevPart) !== undefined ||
        !isMediaPart(nextPart) ||
        mediaOmissionOf(nextPart) !== 'budget'
      ) {
        continue;
      }
      const key = mediaKeyOf(prevPart);
      if (key.length > 0) state.omittedKeys.add(key);
    }
  }
}

function applyRequestBudget(
  request: LlmRequest,
  control: LlmResolveControl,
  config: IConfigService,
  logger: ILogService,
  state: BudgetEvictionState,
): LlmRequest {
  if (control.appliedRecoveries.some((recovery) => recovery.strategy === MEDIA_RECOVERY_ID)) {
    return request;
  }
  const budgetBytes = resolveRequestByteBudget(config);
  const original = request.content.messages;
  const sticky = state.strippedAll
    ? stripMediaParts(original, captureMediaKeys(original), markBudgetOmitted)
    : applyStickyOmissions(original, state);
  const estimatedBytes = estimateLlmRequestBytes(sticky);
  if (estimatedBytes <= budgetBytes) {
    return sticky === original ? request : { ...request, content: { ...request.content, messages: sticky } };
  }

  const degraded = degradeOlderMediaParts(sticky, MEDIA_DEGRADE_KEEP_RECENT, markBudgetOmitted);
  const degradedBytes = estimateLlmRequestBytes(degraded);
  const degradedFits = degradedBytes <= budgetBytes;
  const evicted = degradedFits
    ? degraded
    : stripMediaParts(sticky, captureMediaKeys(sticky), markBudgetOmitted);
  if (evicted !== sticky) {
    recordNewlyOmittedKeys(sticky, evicted, state);
    if (!degradedFits) {
      state.strippedAll = true;
      recordOmittedKeys(sticky, state);
    }
  }
  if (evicted === original) {
    logger.warn('estimated request size exceeds the budget; no media left to evict', {
      model: request.model.spec.name,
      budgetBytes,
      estimatedBytes,
    });
    return request;
  }
  logger.warn('estimated request size exceeds the budget; evicting older media before send', {
    model: request.model.spec.name,
    budgetBytes,
    estimatedBytesBefore: estimatedBytes,
    estimatedBytesAfter: estimateLlmRequestBytes(evicted),
    evictedMediaCount: countMediaParts(original) - countMediaParts(evicted),
    projection: degradedFits ? 'media-degraded' : 'media-stripped',
  });
  return { ...request, content: { ...request.content, messages: evicted } };
}

export function createRequestBudgetResolver({
  config,
  logger,
}: RequestBudgetResolverDeps): LlmResolver {
  const state: BudgetEvictionState = { omittedKeys: new Set(), strippedAll: false };
  return {
    id: REQUEST_BUDGET_RESOLVER_ID,
    resolve: (request, control) =>
      Promise.resolve(applyRequestBudget(request, control, config, logger, state)),
  };
}
