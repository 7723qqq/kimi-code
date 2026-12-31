import type {
  ToolExecuteContext,
  ToolPrepareContext,
  ToolPreparation,
  ToolResult,
  ToolReturn,
} from '@moonshot-ai/core/tool/types';
import { t } from '@moonshot-ai/kimi-i18n';

import { IInstantiationService } from '#/_base/di/instantiation';
import { IAgentToolExecutorService } from '#/agent/toolExecutor/toolExecutor';
import type { AgentToolContext, AgentToolFields } from '#/agent/toolExecutor/toolExecutor';
import { toolResultToReturn, type AgentToolPrepared } from '#/agent/toolExecutor/toolPrepared';
import type { AgentToolResultData } from '#/agent/toolExecutor/toolResult';
import { IConfigService } from '#/app/config/config';
import { ISessionContext } from '#/session/sessionContext/sessionContext';
import { toInputJsonSchema } from '#/tool/input-schema';
import { ToolSideEffects } from '#/tool/toolContract';
import { resolveSandboxPolicy } from '#/workspace/sandbox/sandbox';
import type { ToolCall } from '#human/llm/message';

import { runCodeInSubprocess } from './codeExecutor';
import type {
  CodeGraphCallRequest,
  CodeGraphCallResult,
  CodeToolCallRequest,
  CodeToolCallResult,
  IRunCodeTool,
} from './codeGraph';
import { RunCodeInputSchema, type RunCodeInput } from './codeGraph';
import { createCodeGraphRuntime, type CodeGraphRuntime } from './graphRuntime';
import DESCRIPTION from './tools/run_code/run_code.md?raw';

export class RunCodeTool implements IRunCodeTool {
  declare readonly _serviceBrand: undefined;
  readonly name = 'run_code' as const;
  readonly sideEffect = ToolSideEffects.execute;
  readonly description: string;
  readonly parameters: Record<string, unknown>;

  constructor(
    @IConfigService private readonly config: IConfigService,
    @IInstantiationService private readonly instantiation?: IInstantiationService,
    @ISessionContext private readonly sessionContext?: ISessionContext,
  ) {
    this.description = DESCRIPTION;
    this.parameters = toInputJsonSchema(RunCodeInputSchema);
  }

  prepare(context: ToolPrepareContext<RunCodeInput>): ToolPreparation<AgentToolPrepared> {
    void context;
    return {
      type: 'execute',
      prepared: {
        description: 'Running code in an isolated subprocess',
        approvalRule: this.name,
      },
    };
  }

  async execute(
    ctx: ToolExecuteContext<RunCodeInput, AgentToolContext, AgentToolFields, AgentToolPrepared>,
  ): Promise<ToolReturn> {
    const { args, signal, context } = ctx;
    const result = await this.execution(args, {
      signal,
      turnId: context.turnId,
      origin: context.origin,
      trace: context.trace,
    });
    ctx.set({ isError: result.isError });
    return toolResultToReturn(result, this.name);
  }

  private inputSchema(): typeof RunCodeInputSchema {
    return RunCodeInputSchema;
  }

  private async execution(
    args: RunCodeInput,
    ctx: {
      readonly signal: AbortSignal;
      readonly turnId: number;
      readonly origin?: AgentToolContext['origin'];
      readonly trace?: AgentToolContext['trace'];
    },
  ): Promise<AgentToolResultData> {
    const cwd = this.sessionContext?.cwd ?? process.cwd();
    const policy = resolveSandboxPolicy(this.config, cwd);
    if (policy.mode !== 'off') {
      return {
        isError: true,
        output: t('toolsV2.sandbox.codeExecutionBlocked', { mode: policy.mode }),
      };
    }

    const toolExecutor = this.instantiation?.invokeFunction((accessor) =>
      accessor.get(IAgentToolExecutorService),
    );
    const graphRuntime = createCodeGraphRuntime({ cwd });
    const outcome = await runCodeInSubprocess(args.code, {
      timeoutMs: args.timeout_ms,
      signal: ctx.signal,
      onToolCall:
        toolExecutor === undefined
          ? undefined
          : (request) => executeChildToolCall(toolExecutor, request, ctx),
      onGraphCall: (request) => executeGraphCall(graphRuntime, request),
    });

    const parts: string[] = [];
    if (outcome.error !== undefined) {
      parts.push(`error (${outcome.error.kind}): ${outcome.error.message}`);
    } else {
      parts.push(
        outcome.value === undefined
          ? 'value: undefined'
          : `value: ${JSON.stringify(outcome.value)}`,
      );
    }
    if (outcome.logs.length > 0) {
      parts.push(`logs:\n${outcome.logs.join('\n')}`);
    }
    return {
      isError: outcome.error !== undefined,
      output: parts.join('\n'),
    };
  }
}

function executeGraphCall(
  runtime: CodeGraphRuntime,
  request: CodeGraphCallRequest,
): Promise<CodeGraphCallResult> {
  if (request.signal.aborted) {
    return Promise.resolve({ ok: false, error: 'code graph call cancelled' });
  }
  return Promise.resolve()
    .then(() => runtime.call(request.method, request.args))
    .then(
      (output): CodeGraphCallResult => ({ ok: true, output }),
      (error: unknown): CodeGraphCallResult => ({
        ok: false,
        error: error instanceof Error ? error.message : String(error),
      }),
    );
}

async function executeChildToolCall(
  toolExecutor: IAgentToolExecutorService,
  request: CodeToolCallRequest,
  parentCtx: {
    readonly turnId: number;
    readonly origin?: AgentToolContext['origin'];
    readonly trace?: AgentToolContext['trace'];
  },
): Promise<CodeToolCallResult> {
  const childCall: ToolCall = {
    type: 'function',
    id: request.callId,
    name: request.name,
    arguments: encodeChildArguments(request.args),
  };
  let lastResult: ToolResult | undefined;
  for await (const entry of toolExecutor.execute([childCall], {
    signal: request.signal,
    turnId: parentCtx.turnId ?? 0,
    origin: parentCtx.origin,
    trace: parentCtx.trace,
  })) {
    lastResult = entry.result;
  }
  if (lastResult === undefined) {
    return { ok: false, error: `Tool "${request.name}" produced no result` };
  }
  const text = extractToolOutputText(lastResult.content);
  if (lastResult.outcome.type !== 'success') {
    return { ok: false, error: text.length > 0 ? text : `Tool "${request.name}" failed` };
  }
  return { ok: true, output: text };
}

function encodeChildArguments(args: unknown): string {
  if (args === undefined) return '{}';
  if (typeof args === 'string') return args;
  return JSON.stringify(args);
}

function extractToolOutputText(output: ToolResult['content']): string {
  const parts: string[] = [];
  for (const part of output) {
    if (part.type === 'text') {
      parts.push(part.text);
    } else {
      parts.push(JSON.stringify(part));
    }
  }
  return parts.join('\n');
}
