import type { ToolExecuteContext, ToolReturn } from '@moonshot-ai/core/tool/types';
import { applyToolUpdate, contentToolReturn, failedContentToolReturn, type AgentToolPrepared, type AgentToolUpdate } from '#/agent/toolExecutor/toolPrepared';
import type { AgentCoreTool, AgentToolFields } from '#/agent/toolExecutor/toolExecutor';
import type { ExecutableTool, ExecutableToolContext, ExecutableToolResult } from '#/tool/toolContract';

function toToolReturn(
  result: ExecutableToolResult,
  ctx: ToolExecuteContext<unknown, any, AgentToolFields, AgentToolPrepared>,
  fallbackReason: string,
): ToolReturn {
  const fields: Record<string, unknown> = {};
  if (result.note !== undefined) fields['note'] = result.note;
  if (result.truncated !== undefined) fields['truncated'] = result.truncated;
  if (result.spill !== undefined) fields['spill'] = result.spill;
  if (result.spillExempt !== undefined) fields['spillExempt'] = result.spillExempt;
  if (result.delivery !== undefined) fields['delivery'] = result.delivery;
  if (Object.keys(fields).length > 0) ctx.set(fields);
  return result.isError === true
    ? failedContentToolReturn(result.output, result.note ?? fallbackReason)
    : contentToolReturn(result.output);
}

export function withCoreExecution(legacy: ExecutableTool): ExecutableTool & AgentCoreTool<unknown, AgentToolPrepared> {
  const core: AgentCoreTool<unknown, AgentToolPrepared> = {
    name: legacy.name,
    description: legacy.description,
    parameters: legacy.parameters,
    prepare: () => ({ type: 'execute', prepared: { approvalRule: legacy.name } }),
    execute: async (ctx: ToolExecuteContext<unknown, any, AgentToolFields, AgentToolPrepared>) => {
      const resolved = await Promise.resolve(legacy.resolveExecution(ctx.args));
      if (resolved.isError === true) return toToolReturn(resolved, ctx, `Tool "${legacy.name}" failed.`);
      const legacyCtx: ExecutableToolContext = {
        turnId: ctx.context.turnId,
        toolCallId: ctx.call.id,
        trace: ctx.context.trace,
        metadata: ctx.context.metadata,
        signal: ctx.signal,
        steerSignal: ctx.context.steerSignal,
        origin: ctx.context.origin,
        onUpdate: (update) => applyToolUpdate(ctx, update as AgentToolUpdate),
        set: (fields) => ctx.set(fields as Partial<AgentToolFields>),
        write: (text) => ctx.write(text),
      };
      const result = await resolved.execute(legacyCtx);
      return toToolReturn(result, ctx, `Tool "${legacy.name}" returned an error.`);
    },
  };
  return Object.assign(legacy, core) as ExecutableTool & AgentCoreTool<unknown, AgentToolPrepared>;
}
