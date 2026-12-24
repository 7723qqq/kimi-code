import { isAbortError } from '#/_base/utils/abort';
import {
  mcpResultToExecutableOutput,
  mcpResultToToolResultData,
  type McpOutputOptions,
} from '#/features/mcp/agent/output';
import type { ITelemetryService } from '#/app/telemetry/telemetry';
import { Error2, ErrorCodes, toErrorMessage } from '#/errors';
import {
  isMcpConnectionClosedError,
  isMcpTransportFailure,
  McpToolOutcomeUnknownError,
  probeMcpLiveness,
} from '#/mcpCore/client-shared';
import { qualifyMcpToolName } from '#/mcpCore/tool-naming';
import type { MCPClient, MCPToolResult } from '#/mcpCore/types';
import type { AgentCoreTool } from '#/agent/toolExecutor/toolExecutor';
import type { AgentToolPrepared } from '#/agent/toolExecutor/toolPrepared';
import type { ExecutableTool, ExecutableToolContext } from '#/tool/toolContract';
import { withCoreExecution } from './core-adapter';
import type { ToolDescription as KosongTool } from '#human/llm/message';

interface McpToolOptions {
  readonly serverName?: string;
  readonly attachmentStore?: McpOutputOptions['attachmentStore'];
  readonly originals?: () => McpOutputOptions['originals'];
  readonly telemetry?: ITelemetryService;
  readonly providerType?: () => string | undefined;
  readonly maxImageEdgePx?: () => number;
  readonly reconnect?: (signal?: AbortSignal) => Promise<MCPClient | undefined>;
  readonly isRemoved?: () => boolean;
  readonly onUnauthorized?: (error: unknown, client: MCPClient) => Promise<boolean>;
}

export function mcpToolRemovedMessage(qualifiedName: string): string {
  return (
    `MCP server for tool "${qualifiedName}" has been removed ` +
    '(plugin uninstalled or config deleted). Do not call this tool again.'
  );
}

export function createMcpTool(
  qualifiedName: string,
  tool: KosongTool,
  client: MCPClient,
  options: McpToolOptions = {},
): ExecutableTool & AgentCoreTool<unknown, AgentToolPrepared> {
  const callTool = (activeClient: MCPClient, args: unknown, signal: AbortSignal) =>
    activeClient.callTool(tool.name, (args ?? {}) as Record<string, unknown>, signal);
  const legacy: ExecutableTool = {
    name: qualifiedName,
    description: tool.description,
    parameters: tool.parameters,
    resolveExecution: (args) => ({
      approvalRule: qualifiedName,
      execute: async (context) => {
        if (options.isRemoved?.() === true) {
          return {
            output: mcpToolRemovedMessage(qualifiedName),
            isError: true,
          };
        }
        let result;
        try {
          result = await callWithReconnect(client, args, context, options, callTool, qualifiedName);
        } catch (error) {
          if (!(error instanceof McpToolOutcomeUnknownError)) throw error;
          context.signal.throwIfAborted();
          if (options.reconnect && isMcpConnectionClosedError(error.cause)) {
            await options.reconnect(context.signal).catch(() => undefined);
            context.signal.throwIfAborted();
          }
          return {
            output:
              'No result was received for this MCP call. The outcome is unknown. ' +
              'The tool may already have run. Retrying could duplicate its effects.',
            isError: true,
          };
        }
        if (options.attachmentStore !== undefined) {
          return (await mcpResultToToolResultData(result, qualifiedName, {
            signal: context.signal,
            attachmentStore: options.attachmentStore,
            telemetry: options.telemetry,
            providerType: options.providerType?.(),
          })) as import('#/tool/toolContract').ExecutableToolResult;
        }
        return mcpResultToExecutableOutput(result, qualifiedName, {
          signal: context.signal,
          attachmentStore: options.attachmentStore,
          originals: options.originals?.(),
          telemetry: options.telemetry,
          providerType: options.providerType?.(),
          maxImageEdgePx: options.maxImageEdgePx?.(),
        });
      },
    }),
  };
  return withCoreExecution(legacy);
}

async function throwIfUnauthorized(
  options: McpToolOptions,
  qualifiedName: string,
  error: unknown,
  client: MCPClient,
): Promise<void> {
  const cause = error instanceof McpToolOutcomeUnknownError ? error.cause : error;
  if ((await options.onUnauthorized?.(cause, client)) !== true) return;
  const serverName = options.serverName ?? qualifiedName;
  throw new Error2(
    ErrorCodes.MCP_OAUTH_FAILED,
    `MCP server "${serverName}" rejected the call with 401 Unauthorized and is now ` +
      `marked needs-auth. Call the ${qualifyMcpToolName(serverName, 'authenticate')} ` +
      `tool to complete the OAuth login, then retry the original call.`,
    { cause: error },
  );
}

async function callWithReconnect(
  client: MCPClient,
  args: unknown,
  context: Pick<ExecutableToolContext, 'signal' | 'onUpdate'>,
  options: McpToolOptions,
  callTool: (client: MCPClient, args: unknown, signal: AbortSignal) => Promise<MCPToolResult>,
  qualifiedName: string,
): Promise<MCPToolResult> {
  const reconnect = options.reconnect;
  const isUnrecoverable = (e: unknown): boolean =>
    context.signal.aborted || isAbortError(e) || !isMcpTransportFailure(e);
  let failure: unknown;
  try {
    return await callTool(client, args, context.signal);
  } catch (error) {
    await throwIfUnauthorized(options, qualifiedName, error, client);
    if (reconnect === undefined || isUnrecoverable(error)) throw error;
    failure = error;
  }

  if (!isMcpConnectionClosedError(failure)) {
    const alive = await probeMcpLiveness(client, context.signal);
    context.signal.throwIfAborted();
    if (alive) {
      try {
        return await callTool(client, args, context.signal);
      } catch (retryError) {
        await throwIfUnauthorized(options, qualifiedName, retryError, client);
        if (isUnrecoverable(retryError)) {
          throw retryError;
        }
        failure = retryError;
      }
    }
  }

  context.onUpdate?.({ kind: 'status', text: 'MCP connection lost — reconnecting…' });
  let freshClient: MCPClient | undefined;
  try {
    freshClient = await reconnect(context.signal);
  } catch (reconnectError) {
    if (context.signal.aborted || isAbortError(reconnectError)) {
      throw reconnectError;
    }
    throw new Error2(
      ErrorCodes.MCP_STARTUP_FAILED,
      `${toErrorMessage(failure)} (reconnecting the MCP server also failed: ${toErrorMessage(reconnectError)})`,
      { cause: reconnectError },
    );
  }
  if (freshClient === undefined) {
    throw failure;
  }
  try {
    return await callTool(freshClient, args, context.signal);
  } catch (finalError) {
    await throwIfUnauthorized(options, qualifiedName, finalError, freshClient);
    throw finalError;
  }
}
