import type { IAgentToolExecutorService } from '#/agent/toolExecutor/toolExecutor';
import type { LLMRequestTrace } from '#/llm-adapter/contract/request-trace';
import type { ToolCall } from '@moonshot-ai/core/llm/message';
import { isToolDetachAck } from '@moonshot-ai/core/tool/tool-executor';
import type { ToolResult } from '#test/harness/legacyTypes';

export interface LegacyExecutionResult {
  readonly toolCallId: string;
  readonly toolName: string;
  readonly result: ToolResult;
  readonly durationMs: number;
}

export interface LegacyExecuteOptions {
  readonly turnId: number;
  readonly signal?: AbortSignal;
  readonly trace?: LLMRequestTrace;
  readonly detach?: (toolCallId: string, text: string) => void;
}

export async function executeLegacyTool(
  executor: IAgentToolExecutorService,
  calls: readonly ToolCall[],
  options: LegacyExecuteOptions,
): Promise<LegacyExecutionResult[]> {
  return Promise.all(calls.map(async (call) => {
    const handler = executor.executor.execute(call, {
      origin: 'loop',
      turnId: options.turnId,
      trace: options.trace,
    });
    const onAbort = (): void => {
      void handler.stop(options.signal?.reason);
    };
    if (options.signal?.aborted === true) onAbort();
    options.signal?.addEventListener('abort', onAbort, { once: true });
    try {
      const response = await handler;
      if (isToolDetachAck(response)) {
        const text = response.content.map((part) => part.type === 'text' ? part.text : '').join('\n');
        options.detach?.(call.id, text);
      }
      const final = await handler.wait();
      const snapshot = handler.snapshot();
      const output = final.content.every((part) => part.type === 'text')
        ? final.content.map((part) => part.type === 'text' ? part.text : '').join('')
        : final.content;
      const prepared = snapshot.prepared as {
        readonly description?: string;
        readonly display?: unknown;
        readonly approvalRule?: string;
      } | undefined;
      const result: ToolResult = {
        output,
        ...(final.outcome.type === 'success' ? {} : { isError: true }),
        ...(final.stopTurn === true ? { stopTurn: true } : {}),
        ...(final.stopTurnReason === undefined ? {} : { stopTurnReason: final.stopTurnReason }),
        ...(prepared?.description === undefined ? {} : { description: prepared.description }),
        ...(prepared?.display === undefined ? {} : { display: prepared.display as ToolResult['display'] }),
        ...(prepared?.approvalRule === undefined ? {} : { approvalRule: prepared.approvalRule }),
      };
      return {
        toolCallId: call.id,
        toolName: call.name,
        result,
        durationMs: snapshot.timing.total.elapsedMs ?? 0,
      };
    } finally {
      options.signal?.removeEventListener('abort', onAbort);
      executor.release(handler.taskId);
    }
  }));
}

export {
  type ExecutedAgentToolResult,
  type ExecuteAgentToolOptions,
  executeAgentTool,
} from './executeAgent';
