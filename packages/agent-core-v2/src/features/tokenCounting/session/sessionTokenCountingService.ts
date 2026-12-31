import { Disposable } from '#/_base/di/lifecycle';
import type { AgentContext } from '#/agent/agentContext/agentContext';
import type { AgentSpaceImpl } from '#/agent/agentContext/agentSpace';
import type { ContextMessage } from '#/agent/contextMemory/types';
import { IAgentLoopService } from '#/agent/loop/loop';
import { IConfigService } from '#/app/config/config';
import { IAgentLifecycleService } from '#/session/agentLifecycle/agentLifecycle';
import {
  estimateMessagesTokens,
  estimateMessageTokens,
  estimateTextTokens,
  estimateToolsTokens,
  BASE_REQUEST_SCAFFOLD_TOKENS,
  SYSTEM_MESSAGE_ENVELOPE_TOKENS,
} from '@moonshot-ai/core/llm/context-usage';
import type { Message, ToolDescription as Tool } from '@moonshot-ai/core/llm/message';
import { grandTotal, usageSourceOf, type TokenUsage } from '@moonshot-ai/core/llm/usage';

import {
  TOKEN_COUNTING_SECTION,
  type TokenCountingConfig,
} from '#/features/tokenCounting/agent/configSection';
import type {
  ContextSize,
  TokenCountingRequest,
  TokenCountingStrategy,
} from '#/features/tokenCounting/agent/tokenCounting';
import type {
  ISessionTokenCountingService} from './sessionTokenCounting';
import {
  type TokenCountingRebaseInput,
} from './sessionTokenCounting';

export class SessionTokenCountingService extends Disposable implements ISessionTokenCountingService {
  declare readonly _serviceBrand: undefined;

  private readonly rebases = new WeakMap<AgentContext, TokenCountingRebaseInput>();

  constructor(
    @IConfigService private readonly config: IConfigService,
    @IAgentLifecycleService private readonly agentLifecycle: IAgentLifecycleService,
  ) {
    super();
  }

  get strategy(): TokenCountingStrategy {
    return (
      this.config.get<TokenCountingConfig>(TOKEN_COUNTING_SECTION)?.strategy ??
      'measured+estimated'
    );
  }

  get(agent: AgentContext, start?: number, end?: number): ContextSize {
    const history = this.historyOf(agent);
    const from = normalizeSliceIndex(start ?? 0, history.length);
    const to = normalizeSliceIndex(end ?? history.length, history.length);
    if (to <= from) return { size: 0, measured: 0, estimated: 0 };
    const rebased = this.rebasedSize(agent, history);
    if (rebased !== undefined && from === 0 && to === history.length) {
      return { size: rebased.tokens, measured: rebased.tokens, estimated: 0 };
    }
    const anchorIndex = findLatestUsageIndex(history, history.length);
    const boundary = anchorIndex >= 0 ? anchorIndex + 1 : 0;
    const measuredEnd = Math.min(to, boundary);
    const estimatedStart = Math.max(from, boundary);
    const measured =
      from === 0 && measuredEnd === boundary
        ? (anchorIndex >= 0 ? messageUsageTotal(history[anchorIndex]!) : 0)
        : estimateMessagesTokens(history.slice(from, measuredEnd));
    const estimated = estimateMessagesTokens(history.slice(estimatedStart, to));
    return { size: measured + estimated, measured, estimated };
  }

  latestMeasured(agent: AgentContext): number {
    const history = this.historyOf(agent);
    const rebased = this.rebasedSize(agent, history);
    if (rebased !== undefined) return rebased.tokens;
    for (let i = history.length - 1; i >= 0; i--) {
      const usage = assistantUsageOf(history[i]!);
      if (usage !== undefined && usageSourceOf(usage) !== 'estimated') {
        const total = messageUsageTotal(history[i]!);
        if (total > 0) return total;
      }
    }
    return 0;
  }

  statusSize(agent: AgentContext): number {
    const history = this.historyOf(agent);
    if (history.length === 0) return 0;
    const strategy = this.strategy;
    if (strategy === 'estimated') return estimateMessagesTokens(history);
    let historyTokens: number;
    if (strategy === 'measured') {
      const measured = this.latestMeasured(agent);
      if (measured > 0 || !history.some((message) => (message as ContextMessage).origin?.kind === 'compaction_summary')) {
        return measured;
      }
      historyTokens = estimateMessagesTokens(history);
    } else {
      const projected = this.get(agent);
      if (projected.measured > 0) return projected.size;
      historyTokens = projected.estimated;
    }
    const loop = this.agentLifecycle.handleOf(agent.agentId)?.accessor.get(IAgentLoopService);
    if (loop === undefined) return historyTokens;
    const preview = loop.previewRequestContent();
    return historyTokens + this.requestSize({
      systemPrompt: preview.systemPrompt,
      tools: preview.tools.filter((tool) => tool.deferred !== true),
      messages: [],
    });
  }

  recordTruncation(_agent: AgentContext, _cutIndex: number): void {}

  rebase(agent: AgentContext, input: TokenCountingRebaseInput): void {
    this.rebases.set(agent, input);
  }

  private rebasedSize(
    agent: AgentContext,
    history: readonly Message[],
  ): TokenCountingRebaseInput | undefined {
    const input = this.rebases.get(agent);
    return input !== undefined && input.measured && input.length === history.length
      ? input
      : undefined;
  }

  requestSize(request: TokenCountingRequest): number {
    return (
      BASE_REQUEST_SCAFFOLD_TOKENS +
      (request.systemPrompt.length > 0
        ? SYSTEM_MESSAGE_ENVELOPE_TOKENS + estimateTextTokens(request.systemPrompt)
        : 0) +
      estimateToolsTokens(request.tools) +
      estimateMessagesTokens(request.messages)
    );
  }

  estimateText(text: string): number {
    return estimateTextTokens(text);
  }

  estimateMessage(message: Message): number {
    return estimateMessageTokens(message);
  }

  estimateMessages(messages: readonly Message[]): number {
    return estimateMessagesTokens(messages);
  }

  estimateTools(tools: readonly Tool[]): number {
    return estimateToolsTokens(tools);
  }

  private historyOf(agent: AgentContext): readonly Message[] {
    const loop = this.agentLifecycle.handleOf(agent.agentId)?.accessor.get(IAgentLoopService);
    if (loop !== undefined) return loop.history() as never;
    return (agent.space as AgentSpaceImpl).readHistory?.() ?? [];
  }
}

function findLatestUsageIndex(history: readonly Message[], end: number): number {
  const limit = Math.min(end, history.length);
  for (let i = limit - 1; i >= 0; i--) {
    if (messageUsageTotal(history[i]!) > 0) return i;
  }
  return -1;
}

function assistantUsageOf(message: Message): TokenUsage | undefined {
  if (message.role !== 'assistant') return undefined;
  return (message as ContextMessage).usage ?? message.attributes?.usage;
}

function messageUsageTotal(message: Message): number {
  const usage = assistantUsageOf(message);
  if (usage === undefined) return 0;
  const total = grandTotal(usage);
  return Number.isFinite(total) && total > 0 ? total : 0;
}

function normalizeSliceIndex(index: number, length: number): number {
  if (index < 0) return Math.max(length + index, 0);
  return Math.min(index, length);
}
