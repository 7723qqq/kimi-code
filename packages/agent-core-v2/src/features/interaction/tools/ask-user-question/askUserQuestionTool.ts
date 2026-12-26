import { randomUUID } from 'node:crypto';

import type { ToolExecuteContext, ToolPrepareContext, ToolPreparation, ToolReturn } from '@moonshot-ai/core/tool/types';
import type { AgentToolContext, AgentToolFields } from '#/agent/toolExecutor/toolExecutor';
import { toolResultToReturn, type AgentToolPrepared } from '#/agent/toolExecutor/toolPrepared';
import { CoreErrors } from '#/_base/errors/codes';
import { Error2 } from '#/_base/errors/errors';
import { isAbortError } from '#/_base/utils/abort';
import type {
  QuestionAnswers,
  QuestionAnswerMethod,
  QuestionRequest,
  QuestionResponse,
  QuestionResult,
} from '#/features/interaction/question';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { IAgentTaskService } from '#/features/task/agent/task';
import { IBootstrapService } from '#/app/bootstrap/bootstrap';
import type { QuestionAnsweredEvent, QuestionDismissedEvent } from '#/app/telemetry/events';
import { ITelemetryService } from '#/app/telemetry/telemetry';
import { interactions } from '#/human/interaction/facade';
import {
  INTERACTION_TAG_AGENT_ID,
  INTERACTION_TAG_SESSION_ID,
  INTERACTION_TAG_TOOL_CALL_ID,
  INTERACTION_TAG_TURN_ID,
  isInteractionCancellation,
  type InteractionCancellation,
  type InteractionTags,
} from '#/human/interaction/interaction';
import { ISessionContext } from '#/session/sessionContext/sessionContext';
import { toInputJsonSchema } from '#/tool/input-schema';
import { RepoMutations, ToolSideEffects,  } from '#/tool/toolContract';

import {
  AskUserQuestionInputSchema,
  type IAskUserQuestionTool,
  questionUniquenessError,
  type AskUserQuestionInput,
} from './ask-user-question';
import DESCRIPTION from './ask-user.md?raw';
import { QuestionBackgroundTask } from './question-background-task';
import type { AgentToolResultData } from '#/agent/toolExecutor/toolResult';

const QUESTION_DISMISSED_MESSAGE = 'User dismissed the question without answering.';

const QUESTION_UNSUPPORTED_FAILURE_MESSAGE =
  'The connected client does not support interactive questions. Do NOT call this tool again. Ask the user directly in your text response instead.';

const QUESTION_NON_INTERACTIVE_MESSAGE = 'Nobody can answer questions in a non-interactive run.';

const BACKGROUND_DESCRIPTION =
  '- Set background=true when you can keep working without the answer. This starts a background question task and returns a task_id immediately. The answer arrives automatically in a later turn — you do not need to poll, sleep, or check on it. Continue with other work; never fabricate or predict the answer.';

const PARAMETERS = toInputJsonSchema(AskUserQuestionInputSchema);

export class AskUserQuestionTool implements IAskUserQuestionTool {
  declare readonly _serviceBrand: undefined;
  readonly name = 'AskUserQuestion' as const;
  readonly sideEffect = ToolSideEffects.read;
  readonly repoMutation = RepoMutations.none;

  constructor(
    @ISessionContext private readonly session: ISessionContext,
    @ITelemetryService private readonly telemetry: ITelemetryService,
    @IAgentTaskService private readonly tasks: IAgentTaskService,
    @IAgentScopeContext private readonly scopeContext: IAgentScopeContext,
    @IBootstrapService private readonly bootstrap: IBootstrapService,
  ) {}

  get description(): string {
    return `${DESCRIPTION}${BACKGROUND_DESCRIPTION}`;
  }

  get parameters(): Record<string, unknown> {
    return PARAMETERS;
  }

  prepare({ args }: ToolPrepareContext<AskUserQuestionInput>): ToolPreparation<AgentToolPrepared> {
    const isBackground = args.background === true;
    return {
      type: 'execute',
      prepared: {
        description: isBackground
          ? `Starting background question: ${questionDescription(args.questions)}`
          : 'Asking user questions',
        approvalRule: this.name,
      },
    };
  }

  async execute(
    ctx: ToolExecuteContext<AskUserQuestionInput, AgentToolContext, AgentToolFields, AgentToolPrepared>,
  ): Promise<ToolReturn> {
    const result = await this.execution(ctx.args, {
      toolCallId: ctx.call.id,
      signal: ctx.signal,
      turnId: ctx.context.turnId,
      trace: ctx.context.trace,
    });
    ctx.set({ isError: result.isError });
    return toolResultToReturn(result, this.name);
  }

  private async execution(
    args: AskUserQuestionInput,
    { toolCallId, signal, turnId, trace }: {
      readonly toolCallId: string;
      readonly signal: AbortSignal;
      readonly turnId: number;
      readonly trace?: AgentToolContext['trace'];
    },
  ): Promise<AgentToolResultData> {
    if (this.bootstrap.args.nonInteractive === true) {
      return { isError: true, output: QUESTION_NON_INTERACTIVE_MESSAGE };
    }

    const uniquenessError = questionUniquenessError(args.questions);
    if (uniquenessError !== null) {
      return { isError: true, output: uniquenessError };
    }

    if (args.background === true) {
      return this.executeInBackground(args, { toolCallId, turnId, signal, trace });
    }

    return this.executeQuestion(args, { toolCallId, turnId, signal, trace });
  }

  private executeInBackground(
    args: AskUserQuestionInput,
    {
      toolCallId,
      signal,
      turnId,
      trace,
    }: {
      readonly toolCallId: string;
      readonly signal: AbortSignal;
      readonly turnId: number;
      readonly trace?: AgentToolContext['trace'];
    },
  ): AgentToolResultData {
    if (signal.aborted) {
      signal.throwIfAborted();
    }

    const description = questionDescription(args.questions);
    let taskId: string;
    try {
      taskId = this.tasks.registerTask(
        new QuestionBackgroundTask(
          (taskSignal) =>
            this.executeQuestion(args, { toolCallId, turnId, signal: taskSignal, trace }),
          description,
          { questionCount: args.questions.length, toolCallId },
        ),
        { detached: true },
      );
    } catch (error) {
      return {
        isError: true,
        output: error instanceof Error ? error.message : String(error),
      };
    }

    const status = this.tasks.getTask(taskId)?.status ?? 'running';
    return {
      isError: false,
      output:
        `task_id: ${taskId}\n` +
        `status: ${status}\n` +
        'next_step: Continue your work; the answer arrives automatically in a later message. Use TaskStop only to cancel the question.',
    };
  }

  private async executeQuestion(
    args: AskUserQuestionInput,
    {
      toolCallId,
      signal,
      turnId,
      trace,
    }: {
      readonly toolCallId: string;
      readonly signal: AbortSignal;
      readonly turnId: number;
      readonly trace?: AgentToolContext['trace'];
    },
  ): Promise<AgentToolResultData> {
    try {
      const result = await this.requestQuestion(args, { toolCallId, turnId, signal });

      const normalized = normalizeQuestionResult(result);
      if (normalized === null || Object.keys(normalized.answers).length === 0) {
        const properties: QuestionDismissedEvent = {
          trace_id: trace?.requestId,
        };
        this.telemetry.track2('question_dismissed', properties);
        return dismissedQuestionResult();
      }

      const properties: QuestionAnsweredEvent = {
        answered: Object.keys(normalized.answers).length,
        trace_id: trace?.requestId,
      };
      if (normalized.method !== undefined) properties.method = normalized.method;
      this.telemetry.track2('question_answered', properties);
      return {
        isError: false,
        output: JSON.stringify({ answers: normalized.answers }),
      };
    } catch (error) {
      if (isAbortError(error) || signal.aborted) throw error;

      if (error instanceof Error2 && error.code === CoreErrors.codes.NOT_IMPLEMENTED) {
        return {
          isError: true,
          output: QUESTION_UNSUPPORTED_FAILURE_MESSAGE,
        };
      }

      return dismissedQuestionResult();
    }
  }

  private requestQuestion(
    args: AskUserQuestionInput,
    { toolCallId, signal, turnId }: {
      readonly toolCallId: string;
      readonly signal: AbortSignal;
      readonly turnId: number;
    },
  ): Promise<QuestionResult> {
    const id = `question_${randomUUID()}`;
    const tags: InteractionTags = {
      [INTERACTION_TAG_AGENT_ID]: this.scopeContext.agentId,
      [INTERACTION_TAG_SESSION_ID]: this.session.sessionId,
      [INTERACTION_TAG_TOOL_CALL_ID]: toolCallId,
    };
    if (args.background !== true) tags[INTERACTION_TAG_TURN_ID] = turnId;
    const pending = interactions
      .request<QuestionRequest, unknown>({
        id,
        kind: 'question',
        payload: {
          turnId,
          toolCallId,
          questions: args.questions.map((q) => ({
            question: q.question,
            header: q.header,
            options: q.options.map((o) => ({
              label: o.label,
              description: o.description,
            })),
            multiSelect: q.multi_select,
          })),
        },
        tags,
      })
      .then((response) => {
        if (!isInteractionCancellation(response)) return response as QuestionResult;
        if (response.reason === 'unsupported') {
          throw new Error2(
            CoreErrors.codes.NOT_IMPLEMENTED,
            'The connected client does not support interactive questions.',
          );
        }
        return null;
      });
    const stopped: InteractionCancellation = { cancelled: true, reason: 'turn_ended' };
    if (signal.aborted) {
      interactions.respond(id, stopped);
    } else {
      const onAbort = (): void => {
        interactions.respond(id, stopped);
      };
      signal.addEventListener('abort', onAbort, { once: true });
      void pending
        .catch(() => undefined)
        .finally(() => {
          signal.removeEventListener('abort', onAbort);
        });
    }
    return pending;
  }
}

function questionDescription(questions: AskUserQuestionInput['questions']): string {
  const first = questions[0]?.question.trim();
  const label = first === undefined || first.length === 0 ? 'Ask user question' : first;
  if (questions.length <= 1) return label;
  return `${label} (+${String(questions.length - 1)} more)`;
}

function dismissedQuestionResult(): AgentToolResultData {
  return {
    isError: false,
    output: JSON.stringify({
      answers: {},
      note: QUESTION_DISMISSED_MESSAGE,
    }),
  };
}

function normalizeQuestionResult(
  result: QuestionResult,
): {
  readonly answers: QuestionAnswers;
  readonly method?: QuestionAnswerMethod | undefined;
} | null {
  if (result === null) return null;
  if (isQuestionResponse(result)) {
    return {
      answers: result.answers,
      method: result.method,
    };
  }
  return { answers: result };
}

function isQuestionResponse(result: Exclude<QuestionResult, null>): result is QuestionResponse {
  if (typeof result !== 'object' || result === null) return false;
  if (!Object.hasOwn(result, 'answers')) return false;
  const answers = (result as { readonly answers?: unknown }).answers;
  return typeof answers === 'object' && answers !== null && !Array.isArray(answers);
}
