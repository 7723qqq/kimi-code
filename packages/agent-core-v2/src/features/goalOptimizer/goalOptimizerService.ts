import { ScopeActivation, registerScopedService } from '#/_base/di/scope';
import { ILogService } from '#/_base/log/log';
import { createDeadlineAbortSignal } from '#/_base/utils/abort';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { denyToolExecution, IAgentToolApprovalService } from '#/agent/toolApproval/toolApproval';
import { IAgentToolExecutorService } from '#/agent/toolExecutor/toolExecutor';
import { rejectToolCall } from '#/agent/toolExecutor/toolResult';
import { IConfigService } from '#/app/config/config';
import { IFlagService } from '#/app/flag/flag';
import { LifecycleScope } from '#/app/scopes';
import { Error2, ErrorCodes } from '#/errors';
import { PROMPT_OPTIMIZER_SECTION } from '#/features/promptOptimizer/configSection';
import { ISessionSubagentService } from '#/features/subagent/session/subagent';
import { IAgentLifecycleService, MAIN_AGENT_ID } from '#/session/agentLifecycle/agentLifecycle';

import {
  GOAL_OPTIMIZER_AGENT_HELPER,
  GOAL_OPTIMIZER_CRITERION_CLOSE,
  GOAL_OPTIMIZER_CRITERION_OPEN,
  GOAL_OPTIMIZER_FLAG_ID,
  GOAL_OPTIMIZER_MAX_CONTEXT_LENGTH,
  GOAL_OPTIMIZER_MAX_CONTEXT_TURNS,
  GOAL_OPTIMIZER_MAX_INPUT_LENGTH,
  GOAL_OPTIMIZER_OBJECTIVE_CLOSE,
  GOAL_OPTIMIZER_OBJECTIVE_OPEN,
  GOAL_OPTIMIZER_PROFILE_NAME,
  GOAL_OPTIMIZER_REPAIR_INSTRUCTION,
  GOAL_OPTIMIZER_RESULT_INSTRUCTION,
  GOAL_OPTIMIZER_TIMEOUT_MS,
  GOAL_OPTIMIZER_TOOL_DISABLED_MESSAGE,
  GOAL_OPTIMIZER_TOOLS,
  GOAL_OPTIMIZER_TRUNCATION_MARKER,
  type GoalOptimizerContext,
  type GoalOptimizerInput,
  type GoalOptimizerResult,
  ISessionGoalOptimizerService,
} from './goalOptimizer';
import { parseGoalOptimizerOutput } from './goalOptimizerSchema';

const OPTIMIZER_LABELS: Readonly<Record<string, string>> = { goalOptimizer: 'goal-optimizer' };

export class SessionGoalOptimizerService implements ISessionGoalOptimizerService {
  declare readonly _serviceBrand: undefined;

  private readonly inFlight = new Set<string>();

  constructor(
    @IAgentLifecycleService private readonly agentLifecycle: IAgentLifecycleService,
    @ISessionSubagentService private readonly subagents: ISessionSubagentService,
    @IFlagService private readonly flags: IFlagService,
    @IConfigService private readonly config: IConfigService,
    @ILogService private readonly log: ILogService,
  ) {}

  async optimize(
    input: GoalOptimizerInput,
    context: GoalOptimizerContext,
    signal?: AbortSignal,
  ): Promise<GoalOptimizerResult> {
    if (!this.flags.enabled(GOAL_OPTIMIZER_FLAG_ID)) {
      throw new Error2(
        ErrorCodes.GOAL_OPTIMIZER_DISABLED,
        'The goal optimizer is disabled. Turn on the prompt_optimizer experimental flag to use it.',
      );
    }
    const configured = this.config.get<{ timeoutMs?: number; effort?: string } | undefined>(
      PROMPT_OPTIMIZER_SECTION,
    );
    const timeoutMs = context.timeoutMs ?? configured?.timeoutMs ?? GOAL_OPTIMIZER_TIMEOUT_MS;
    const thinking = context.thinking ?? configured?.effort;
    const objective = input.objective.trim();
    if (objective.length === 0) {
      throw new Error2(
        ErrorCodes.GOAL_OPTIMIZER_EMPTY_OBJECTIVE,
        'There is no goal to improve.',
      );
    }
    if (objective.length > GOAL_OPTIMIZER_MAX_INPUT_LENGTH) {
      throw new Error2(
        ErrorCodes.GOAL_OPTIMIZER_INPUT_TOO_LONG,
        `The goal is ${String(objective.length)} characters, over the ${String(GOAL_OPTIMIZER_MAX_INPUT_LENGTH)} limit. Shorten it and try again.`,
        { details: { length: objective.length, limit: GOAL_OPTIMIZER_MAX_INPUT_LENGTH } },
      );
    }
    const key = context.sessionKey;
    if (key !== undefined) {
      if (this.inFlight.has(key)) {
        throw new Error2(
          ErrorCodes.GOAL_OPTIMIZER_BUSY,
          'A goal improvement is already running for this session.',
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
      childContext = await this.agentLifecycle.fork(
        main.accessor.get(IAgentScopeContext).agentContext,
        {
          labels: OPTIMIZER_LABELS,
          binding: {
            profile: GOAL_OPTIMIZER_PROFILE_NAME,
            thinking,
          },
          inheritedHistory: {
            maxUserTurns: GOAL_OPTIMIZER_MAX_CONTEXT_TURNS,
            maxChars: GOAL_OPTIMIZER_MAX_CONTEXT_LENGTH,
          },
        },
      );
      const child = this.agentLifecycle.handleOf(childContext.agentId);
      if (child === undefined) {
        throw new Error2(ErrorCodes.AGENT_NOT_FOUND, 'Optimizer agent could not be created');
      }
      const reason =
        child.accessor
          .get(IAgentToolApprovalService)
          ?.formatDenyMessage(GOAL_OPTIMIZER_TOOL_DISABLED_MESSAGE) ??
        GOAL_OPTIMIZER_TOOL_DISABLED_MESSAGE;
      const allowedTools: ReadonlySet<string> = new Set(GOAL_OPTIMIZER_TOOLS);
      const childTools = child.accessor.get(IAgentToolExecutorService);
      if (childTools !== undefined) {
        childTools.registerHook({
          starting: (toolContext) =>
            allowedTools.has(toolContext.call.name)
              ? undefined
              : rejectToolCall(toolContext, denyToolExecution(reason)),
        });
      }

      const agentContext = childContext;
      const runOnce = async (prompt: string): Promise<string> => {
        const run = await this.subagents.run(
          agentContext,
          { kind: 'prompt', prompt, helper: GOAL_OPTIMIZER_AGENT_HELPER },
          { signal: deadline.signal },
        );
        const completion = await run.completion;
        return completion.summary.trim();
      };

      const prompt = buildOptimizerInput(objective, input, context.cwd);
      let result = parseGoalOptimizerOutput(await runOnce(prompt));
      result ??= parseGoalOptimizerOutput(
        await runOnce(`${prompt}\n\n${GOAL_OPTIMIZER_REPAIR_INSTRUCTION}`),
      );
      if (result === undefined) {
        throw new Error2(
          ErrorCodes.GOAL_OPTIMIZER_INVALID_OUTPUT,
          'The goal optimizer did not return a usable answer.',
        );
      }
      return result;
    } catch (error) {
      if (deadline.timedOut()) {
        throw new Error2(
          ErrorCodes.GOAL_OPTIMIZER_TIMEOUT,
          `The goal improvement did not finish within ${String(timeoutMs)}ms.`,
          {
            details: { timeoutMs },
            cause: error,
          },
        );
      }
      throw error;
    } finally {
      deadline.clear();
      unlink?.();
      if (key !== undefined) this.inFlight.delete(key);
      if (childContext !== undefined) {
        await this.agentLifecycle.remove(childContext).catch((error: unknown) => {
          this.log.warn('goalOptimizer: failed to remove the throwaway agent', {
            agentId: childContext?.agentId,
            error,
          });
        });
      }
    }
  }
}

function buildOptimizerInput(
  objective: string,
  input: GoalOptimizerInput,
  cwd: string,
): string {
  const sections = [`Working directory: ${cwd}`];
  const criterion = input.completionCriterion?.trim();
  if (criterion !== undefined && criterion.length > 0) {
    sections.push(
      `${GOAL_OPTIMIZER_CRITERION_OPEN}\n${fenceSafe(criterion, GOAL_OPTIMIZER_CRITERION_OPEN, GOAL_OPTIMIZER_CRITERION_CLOSE)}\n${GOAL_OPTIMIZER_CRITERION_CLOSE}`,
    );
  }
  const answers = input.answers ?? [];
  if (answers.length > 0) {
    const block = answers
      .map((answer) => `- ${answer.questionId}: ${answer.answers.join(', ') || '(no answer)'}`)
      .join('\n');
    sections.push(`Answers to your previous questions:\n${clamp(block, GOAL_OPTIMIZER_MAX_CONTEXT_LENGTH)}`);
  }
  sections.push(
    `${GOAL_OPTIMIZER_OBJECTIVE_OPEN}\n${fenceSafe(objective, GOAL_OPTIMIZER_OBJECTIVE_OPEN, GOAL_OPTIMIZER_OBJECTIVE_CLOSE)}\n${GOAL_OPTIMIZER_OBJECTIVE_CLOSE}`,
  );
  if (answers.length > 0) sections.push(GOAL_OPTIMIZER_RESULT_INSTRUCTION);
  return sections.join('\n\n');
}

function fenceSafe(text: string, open: string, close: string): string {
  return text.replaceAll(close, close.replace('<', '&lt;')).replaceAll(open, open.replace('<', '&lt;'));
}

function clamp(text: string, max: number): string {
  return text.length <= max ? text : `${text.slice(0, max)}${GOAL_OPTIMIZER_TRUNCATION_MARKER}`;
}

function linkSignals(
  external: AbortSignal | undefined,
  controller: AbortController,
): (() => void) | undefined {
  if (external === undefined) return undefined;
  if (external.aborted) {
    controller.abort(external.reason);
    return undefined;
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
  ISessionGoalOptimizerService,
  SessionGoalOptimizerService,
  ScopeActivation.OnScopeCreated,
  'goalOptimizer',
);
