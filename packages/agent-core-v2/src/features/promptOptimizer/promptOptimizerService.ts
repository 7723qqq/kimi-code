import { type LiveRef, ref } from '#/_base/di/instantiation';
import { ScopeActivation, registerScopedService } from '#/_base/di/scope';
import { ILogService } from '#/_base/log/log';
import { createDeadlineAbortSignal } from '#/_base/utils/abort';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { IAgentToolActivationService } from '#/agent/toolActivation/toolActivation';
import { denyToolExecution, IAgentToolApprovalService } from '#/agent/toolApproval/toolApproval';
import { IAgentToolExecutorService } from '#/agent/toolExecutor/toolExecutor';
import { rejectToolCall } from '#/agent/toolExecutor/toolResult';
import { IBootstrapService } from '#/app/bootstrap/bootstrap';
import { IConfigService } from '#/app/config/config';
import { IFlagService } from '#/app/flag/flag';
import { LifecycleScope } from '#/app/scopes';
import { ErrorCodes, Error2 } from '#/errors';
import {
  createHttpEmbeddingsClient,
  resolveEmbeddingsOptions,
} from '#/features/associativeMemory/embeddings';
import { IAssociativeMemoryService } from '#/features/associativeMemory/service';
import { createHttpEdgeCoProcessorClient } from '#/features/edgeCoProcessor/client';
import { resolveEdgeCoProcessorOptions } from '#/features/edgeCoProcessor/config';
import { getInProcessEdgeNativeRuntime } from '#/features/edgeCoProcessor/nativeRuntime';
import { IAgentLifecycleService, MAIN_AGENT_ID } from '#/session/agentLifecycle/agentLifecycle';
import { ISessionSubagentService } from '#/features/subagent/session/subagent';

import { PROMPT_OPTIMIZER_SECTION } from './configSection';
import {
  ISessionPromptOptimizerService,
  PROMPT_OPTIMIZER_AGENT_HELPER,
  PROMPT_OPTIMIZER_COMPRESS_INSTRUCTION,
  PROMPT_OPTIMIZER_DRAFT_CLOSE,
  PROMPT_OPTIMIZER_DRAFT_OPEN,
  PROMPT_OPTIMIZER_FLAG_ID,
  PROMPT_OPTIMIZER_GROUNDING_INSTRUCTION,
  PROMPT_OPTIMIZER_GROUNDING_THRESHOLD,
  PROMPT_OPTIMIZER_MAX_CONTEXT_LENGTH,
  PROMPT_OPTIMIZER_MAX_CONTEXT_TURNS,
  PROMPT_OPTIMIZER_MAX_CONTEXT_TURN_CHARS,
  PROMPT_OPTIMIZER_MAX_INPUT_LENGTH,
  PROMPT_OPTIMIZER_MAX_OUTPUT_LENGTH,
  PROMPT_OPTIMIZER_MEMORY_CANDIDATE_LIMIT,
  PROMPT_OPTIMIZER_MEMORY_HINT_LIMIT,
  PROMPT_OPTIMIZER_MEMORY_MIN_SCORE,
  PROMPT_OPTIMIZER_PROFILE_NAME,
  PROMPT_OPTIMIZER_SYSTEM_PROMPT,
  PROMPT_OPTIMIZER_TIMEOUT_MS,
  PROMPT_OPTIMIZER_TOOLS,
  PROMPT_OPTIMIZER_TRUNCATION_MARKER,
  PROMPT_OPTIMIZER_TOOL_DISABLED_MESSAGE,
  type PromptOptimizerContext,
} from './promptOptimizer';
import { runSparkToolLoop } from './sparkToolLoop';

const OPTIMIZER_LABELS: Readonly<Record<string, string>> = { promptOptimizer: 'prompt-optimizer' };

export class SessionPromptOptimizerService implements ISessionPromptOptimizerService {
  declare readonly _serviceBrand: undefined;

  private readonly inFlight = new Set<string>();

  constructor(
    @IAgentLifecycleService private readonly agentLifecycle: IAgentLifecycleService,
    @ISessionSubagentService private readonly subagents: ISessionSubagentService,
    @IFlagService private readonly flags: IFlagService,
    @IConfigService private readonly config: IConfigService,
    @ILogService private readonly log: ILogService,
    @ref(IAssociativeMemoryService)
    private readonly associativeMemory?: LiveRef<IAssociativeMemoryService>,
    @ref(IBootstrapService) private readonly bootstrap?: LiveRef<IBootstrapService>,
  ) {}

  async optimize(
    text: string,
    context: PromptOptimizerContext,
    signal?: AbortSignal,
  ): Promise<string> {
    if (!this.flags.enabled(PROMPT_OPTIMIZER_FLAG_ID)) {
      throw new Error2(
        ErrorCodes.PROMPT_OPTIMIZER_DISABLED,
        'The prompt optimizer is disabled. Turn on the prompt_optimizer experimental flag to use it.',
      );
    }
    const configured = this.config.get<{ timeoutMs?: number; effort?: string } | undefined>(
      PROMPT_OPTIMIZER_SECTION,
    );
    const timeoutMs = context.timeoutMs ?? configured?.timeoutMs ?? PROMPT_OPTIMIZER_TIMEOUT_MS;
    const thinking = context.thinking ?? configured?.effort;
    const draft = text.trim();
    if (draft.length === 0) {
      throw new Error2(ErrorCodes.PROMPT_OPTIMIZER_EMPTY_DRAFT, 'There is no prompt to rewrite.');
    }
    if (draft.length > PROMPT_OPTIMIZER_MAX_INPUT_LENGTH) {
      throw new Error2(
        ErrorCodes.PROMPT_OPTIMIZER_INPUT_TOO_LONG,
        `The draft is ${String(draft.length)} characters, over the ${String(PROMPT_OPTIMIZER_MAX_INPUT_LENGTH)} limit. Shorten it and try again.`,
        { details: { length: draft.length, limit: PROMPT_OPTIMIZER_MAX_INPUT_LENGTH } },
      );
    }
    const key = context.sessionKey;
    if (key !== undefined) {
      if (this.inFlight.has(key)) {
        throw new Error2(
          ErrorCodes.PROMPT_OPTIMIZER_BUSY,
          'A prompt rewrite is already running for this session.',
        );
      }
      this.inFlight.add(key);
    }

    const controller = new AbortController();
    const unlink = linkSignals(signal, controller);
    const deadline = createDeadlineAbortSignal(controller.signal, timeoutMs);
    let childContext: Awaited<ReturnType<IAgentLifecycleService['fork']>> | undefined;
    try {
      const main = this.agentLifecycle.handleOf(MAIN_AGENT_ID);
      if (main === undefined) {
        throw new Error2(ErrorCodes.AGENT_NOT_FOUND, 'Main agent was not found');
      }
      const explicitTurns = normalizedTurns(context.recentTurns);
      childContext = await this.agentLifecycle.fork(
        main.accessor.get(IAgentScopeContext).agentContext,
        {
          labels: OPTIMIZER_LABELS,
          binding: {
            profile: PROMPT_OPTIMIZER_PROFILE_NAME,
            thinking,
          },
          inheritedHistory:
            explicitTurns === undefined
              ? {
                  maxUserTurns: inheritedTurnLimit(context),
                  maxChars: PROMPT_OPTIMIZER_MAX_CONTEXT_LENGTH,
                }
              : { maxUserTurns: 0 },
        },
      );
      const child = this.agentLifecycle.handleOf(childContext.agentId);
      if (child === undefined) {
        throw new Error2(ErrorCodes.AGENT_NOT_FOUND, 'Optimizer agent could not be created');
      }
      const reason =
        child.accessor
          .get(IAgentToolApprovalService)
          ?.formatDenyMessage(PROMPT_OPTIMIZER_TOOL_DISABLED_MESSAGE) ??
        PROMPT_OPTIMIZER_TOOL_DISABLED_MESSAGE;
      const allowedTools: ReadonlySet<string> = new Set(PROMPT_OPTIMIZER_TOOLS);
      const childTools = child.accessor.get(IAgentToolExecutorService);
      if (childTools !== undefined) {
        childTools.registerHook({
          starting: (context) =>
            allowedTools.has(context.call.name)
              ? undefined
              : rejectToolCall(context, denyToolExecution(reason)),
        });
      }

      const agentContext = childContext;
      const runOnce = async (prompt: string): Promise<string> => {
        const run = await this.subagents.run(
          agentContext,
          { kind: 'prompt', prompt, helper: PROMPT_OPTIMIZER_AGENT_HELPER },
          { signal: deadline.signal },
        );
        const completion = await run.completion;
        return completion.summary.trim();
      };

      const memoryHints = await this.rankMemoryHints(
        draft,
        main.accessor.get(IAssociativeMemoryService),
      );
      const prompt = buildOptimizerInput(draft, context, explicitTurns, memoryHints);
      const localRewrite = await this.tryLocalSparkRewrite(
        child,
        allowedTools,
        prompt,
        deadline.signal,
      );
      if (localRewrite !== undefined) {
        const ungrounded = await this.checkUngroundedRewrite(
          draft,
          explicitTurns,
          memoryHints,
          localRewrite.text,
          localRewrite.toolEvidence,
        );
        if (!ungrounded) {
          return localRewrite.text;
        }
        const retried = await runOnce(`${prompt}\n\n${PROMPT_OPTIMIZER_GROUNDING_INSTRUCTION}`);
        if (retried.length > 0 && retried.length <= PROMPT_OPTIMIZER_MAX_OUTPUT_LENGTH) {
          return retried;
        }
        return localRewrite.text;
      }
      let rewritten = await runOnce(prompt);
      if (rewritten.length === 0) {
        throw new Error2(ErrorCodes.PROMPT_OPTIMIZER_NO_OUTPUT, 'The optimizer returned no text.');
      }
      if (rewritten.length > PROMPT_OPTIMIZER_MAX_OUTPUT_LENGTH) {
        rewritten = await runOnce(`${prompt}\n\n${PROMPT_OPTIMIZER_COMPRESS_INSTRUCTION}`);
        if (rewritten.length === 0) {
          throw new Error2(
            ErrorCodes.PROMPT_OPTIMIZER_NO_OUTPUT,
            'The optimizer returned no text.',
          );
        }
        if (rewritten.length > PROMPT_OPTIMIZER_MAX_OUTPUT_LENGTH) {
          throw new Error2(
            ErrorCodes.PROMPT_OPTIMIZER_OUTPUT_TOO_LONG,
            `The rewrite is ${String(rewritten.length)} characters, over the ${String(PROMPT_OPTIMIZER_MAX_OUTPUT_LENGTH)} limit, after one retry. Shorten the draft.`,
            { details: { length: rewritten.length, limit: PROMPT_OPTIMIZER_MAX_OUTPUT_LENGTH } },
          );
        }
      }
      const ungrounded = await this.checkUngroundedRewrite(
        draft,
        explicitTurns,
        memoryHints,
        rewritten,
      );
      if (ungrounded) {
        const retried = await runOnce(`${prompt}\n\n${PROMPT_OPTIMIZER_GROUNDING_INSTRUCTION}`);
        if (retried.length > 0 && retried.length <= PROMPT_OPTIMIZER_MAX_OUTPUT_LENGTH) {
          rewritten = retried;
        }
      }
      return rewritten;
    } catch (error) {
      if (deadline.timedOut()) {
        throw new Error2(
          ErrorCodes.PROMPT_OPTIMIZER_TIMEOUT,
          `The rewrite did not finish within ${String(timeoutMs)}ms.`,
          {
            details: { timeoutMs },
            cause: error,
          },
        );
      }
      throw error;
    } finally {
      deadline.clear();
      unlink();
      if (key !== undefined) this.inFlight.delete(key);
      if (childContext !== undefined) {
        await this.agentLifecycle.remove(childContext).catch((error: unknown) => {
          this.log.warn('promptOptimizer: failed to remove the throwaway agent', {
            agentId: childContext?.agentId,
            error,
          });
        });
      }
    }
  }

  private async tryLocalSparkRewrite(
    child: NonNullable<ReturnType<IAgentLifecycleService['handleOf']>>,
    allowedTools: ReadonlySet<string>,
    prompt: string,
    signal: AbortSignal,
  ): Promise<{ readonly text: string; readonly toolEvidence: readonly string[] } | undefined> {
    const runtime = getInProcessEdgeNativeRuntime();
    if (
      runtime === undefined ||
      runtime.ensureSparkModelStarted === undefined ||
      runtime.sparkGenerate === undefined
    ) {
      return undefined;
    }
    try {
      const ready = await runtime.ensureSparkModelStarted();
      if (!ready) return undefined;
      const activation = child.accessor.get(IAgentToolActivationService);
      if (activation !== undefined) {
        await activation.activate();
      }
      const tools = (activation?.activeToolDescriptions() ?? []).filter((tool) =>
        allowedTools.has(tool.name),
      );
      const executor = child.accessor.get(IAgentToolExecutorService);
      const toolEvidence: string[] = [];
      let evidenceChars = 0;
      const candidate = await runSparkToolLoop({
        runtime,
        systemPrompt: PROMPT_OPTIMIZER_SYSTEM_PROMPT,
        userInput: prompt,
        tools,
        allowedTools,
        executeTools:
          executor === undefined
            ? undefined
            : (calls, options) => executor.execute(calls, options),
        onToolEvidence: (entry) => {
          if (evidenceChars >= 2400) return;
          const remaining = 2400 - evidenceChars;
          const clipped = entry.length <= remaining ? entry : entry.slice(0, remaining);
          toolEvidence.push(clipped);
          evidenceChars += clipped.length;
        },
        signal,
      });
      if (candidate === undefined || candidate.length > PROMPT_OPTIMIZER_MAX_OUTPUT_LENGTH) {
        return undefined;
      }
      return { text: candidate, toolEvidence };
    } catch (error) {
      if (signal.aborted) {
        throw error;
      }
      this.log.warn('promptOptimizer: local spark rewrite failed, falling back to main model', {
        error,
      });
      return undefined;
    }
  }

  private async rankMemoryHints(
    draft: string,
    agentMemory?: IAssociativeMemoryService,
  ): Promise<readonly string[]> {
    const memory = agentMemory ?? this.associativeMemory?.current;
    if (memory === undefined) return [];
    const runtime = getInProcessEdgeNativeRuntime();
    const boot = this.bootstrap?.current;
    const httpEmbOpts =
      runtime === undefined && boot !== undefined ? resolveEmbeddingsOptions(boot) : undefined;
    const httpEmbClient =
      httpEmbOpts !== undefined ? createHttpEmbeddingsClient(httpEmbOpts) : undefined;
    const rerankFn =
      runtime !== undefined
        ? (query: string, docs: readonly string[]) => runtime.rerank(query, docs)
        : httpEmbClient !== undefined && typeof httpEmbClient.rerank === 'function'
          ? (query: string, docs: readonly string[]) => httpEmbClient.rerank!(query, docs)
          : undefined;
    if (rerankFn === undefined) return [];
    try {
      const listed = await memory.list({
        kind: 'atom',
        limit: PROMPT_OPTIMIZER_MEMORY_CANDIDATE_LIMIT,
      });
      const texts = [...new Set(listed.atoms.map((atom) => atom.text.trim()).filter((t) => t.length > 0))];
      if (texts.length === 0) return [];
      const scores = await rerankFn(draft, texts);
      return texts
        .map((text, index) => ({ text: clamp(text, 240), score: scores[index] ?? 0 }))
        .filter((entry) => entry.score >= PROMPT_OPTIMIZER_MEMORY_MIN_SCORE)
        .toSorted((a, b) => b.score - a.score)
        .slice(0, PROMPT_OPTIMIZER_MEMORY_HINT_LIMIT)
        .map((entry) => entry.text);
    } catch (error) {
      this.log.warn('promptOptimizer: NPU memory anchor failed open', { error });
      return [];
    }
  }

  private async checkUngroundedRewrite(
    draft: string,
    turns: readonly string[] | undefined,
    memoryHints: readonly string[],
    rewrite: string,
    toolEvidence: readonly string[] = [],
  ): Promise<boolean> {
    const ctxParts: string[] = [];
    if (turns !== undefined && turns.length > 0) {
      ctxParts.push(turns.map((turn) => `- ${turn}`).join('\n'));
    }
    if (memoryHints.length > 0) {
      ctxParts.push(memoryHints.map((hint) => `- ${hint}`).join('\n'));
    }
    if (toolEvidence.length > 0) {
      ctxParts.push(`Verified workspace tool outputs:\n${toolEvidence.join('\n')}`);
    }
    const contextText = ctxParts.length > 0 ? ctxParts.join('\n') : 'No extra context.';
    const state = `Document:\nUser draft: ${draft}\n\nKnown context:\n${contextText}\n\nClaim:\nRewritten prompt: ${rewrite}`;
    const question = 'Does this claim contradict or introduce unrequested scope beyond the user draft and known context?';
    try {
      const boot = this.bootstrap?.current;
      const edgeOpts = boot === undefined ? undefined : resolveEdgeCoProcessorOptions(boot);
      let hallucinationProb: number | undefined;
      if (edgeOpts !== undefined) {
        const client = createHttpEdgeCoProcessorClient(edgeOpts);
        const [answer] = await client.decide('micro-review', state, [
          { kind: 'noul', id: 'optimizer_grounding', prompt: question },
        ]);
        hallucinationProb = answer?.probs[1];
      } else {
        const runtime = getInProcessEdgeNativeRuntime();
        if (runtime === undefined) return false;
        await runtime.ensureGpuStarted();
        const result = await runtime.gpuDecideNoul(state, question, { debias: true });
        hallucinationProb = result.probs[1];
      }
      return (hallucinationProb ?? 0) >= PROMPT_OPTIMIZER_GROUNDING_THRESHOLD;
    } catch (error) {
      this.log.warn('promptOptimizer: native grounding check failed open', { error });
      return false;
    }
  }
}

function inheritedTurnLimit(context: PromptOptimizerContext): number {
  const requested = context.recentTurns?.length;
  if (requested === undefined) return PROMPT_OPTIMIZER_MAX_CONTEXT_TURNS;
  return Math.max(0, Math.min(requested, PROMPT_OPTIMIZER_MAX_CONTEXT_TURNS));
}

function normalizedTurns(turns: readonly string[] | undefined): readonly string[] | undefined {
  if (turns === undefined) return undefined;
  const kept = turns
    .map((turn) => turn.trim())
    .filter((turn) => turn.length > 0)
    .slice(-PROMPT_OPTIMIZER_MAX_CONTEXT_TURNS)
    .map((turn) => clamp(turn, PROMPT_OPTIMIZER_MAX_CONTEXT_TURN_CHARS));
  return kept.length === 0 ? undefined : kept;
}

function buildOptimizerInput(
  draft: string,
  context: PromptOptimizerContext,
  turns: readonly string[] | undefined,
  memoryHints: readonly string[] = [],
): string {
  const sections = [`Working directory: ${context.cwd}`];
  if (turns !== undefined) {
    const block = turns.map((turn) => `- ${turn}`).join('\n');
    sections.push(
      `Recent user turns, oldest first:\n${clamp(block, PROMPT_OPTIMIZER_MAX_CONTEXT_LENGTH)}`,
    );
  }
  if (memoryHints.length > 0) {
    const hints = memoryHints.map((hint) => `- ${hint}`).join('\n');
    sections.push(`Relevant workspace notes (verify before naming):\n${hints}`);
  }
  sections.push(
    `${PROMPT_OPTIMIZER_DRAFT_OPEN}\n${fenceSafe(draft)}\n${PROMPT_OPTIMIZER_DRAFT_CLOSE}`,
  );
  return sections.join('\n\n');
}

function fenceSafe(draft: string): string {
  return draft
    .replaceAll(PROMPT_OPTIMIZER_DRAFT_CLOSE, '&lt;/draft&gt;')
    .replaceAll(PROMPT_OPTIMIZER_DRAFT_OPEN, '&lt;draft&gt;');
}

function clamp(text: string, max: number): string {
  return text.length <= max ? text : `${text.slice(0, max)}${PROMPT_OPTIMIZER_TRUNCATION_MARKER}`;
}

function linkSignals(external: AbortSignal | undefined, controller: AbortController): () => void {
  if (external === undefined) return () => {};
  if (external.aborted) {
    controller.abort(external.reason);
    return () => {};
  }
  const onAbort = (): void => {
    controller.abort(external.reason);
  };
  external.addEventListener('abort', onAbort, { once: true });
  return () => {
    external.removeEventListener('abort', onAbort);
  };
}

registerScopedService(
  LifecycleScope.Session,
  ISessionPromptOptimizerService,
  SessionPromptOptimizerService,
  ScopeActivation.OnScopeCreated,
  'promptOptimizer',
);
