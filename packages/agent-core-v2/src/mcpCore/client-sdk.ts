import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import { StreamableHTTPError } from '@modelcontextprotocol/sdk/client/streamableHttp.js';
import { ErrorCode, McpError } from '@modelcontextprotocol/sdk/types.js';

import { isAbortError } from '#/_base/utils/abort';
import { isMcpTransportFailure, McpToolOutcomeUnknownError } from './client-shared';

const REQUEST_TIMEOUT_CODE: number = ErrorCode.RequestTimeout;

export class McpSdkClient extends Client {
  override async callTool(
    ...[params, resultSchema, options]: Parameters<Client['callTool']>
  ): ReturnType<Client['callTool']> {
    const transport = this.transport;
    const sessionId = transport?.sessionId;
    try {
      return await super.callTool(params, resultSchema, options);
    } catch (error) {
      if (!transport || options?.signal?.aborted || isAbortError(error)) throw error;
      if (sessionId && error instanceof StreamableHTTPError && error.code === 404) {
        throw new McpError(ErrorCode.ConnectionClosed, 'MCP session expired');
      }
      const timedOut = error instanceof McpError && error.code === REQUEST_TIMEOUT_CODE;
      if (error instanceof Error && (isMcpTransportFailure(error) || timedOut)) {
        throw new McpToolOutcomeUnknownError(error);
      }
      throw error;
    }
  }
}