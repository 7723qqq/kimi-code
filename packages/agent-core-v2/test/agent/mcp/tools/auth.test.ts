import { describe, expect, it } from 'bun:test';

import { MCP_OAUTH_AUTHORIZATION_URL_TOOL_UPDATE } from '#/features/mcp/agent/tools/auth';
import { createMcpAuthTool } from '#/features/mcp/agent/tools/auth';
import {
  AlreadyAuthorizedError,
  type BeginAuthorizationResult,
  type McpOAuthService,
} from '#/mcpCore/oauth/service';
import type { ToolUpdate } from '#test/harness/legacyTypes';


import { executeTool } from '../../../mcpCore/stubs';

function fakeOAuthService(
  begin: (
    serverName: string,
    serverUrl: string | URL,
  ) => Promise<BeginAuthorizationResult> | BeginAuthorizationResult,
): McpOAuthService {
  return {
    beginAuthorization: async (serverName: string, serverUrl: string | URL) =>
      begin(serverName, serverUrl),
  } as unknown as McpOAuthService;
}

function runTool(opts: {
  oauthService: McpOAuthService;
  reconnect: (signal?: AbortSignal) => Promise<void>;
  signal?: AbortSignal;
}) {
  const tool = createMcpAuthTool({
    serverName: 'notion',
    serverUrl: 'https://example.com/mcp',
    oauthService: opts.oauthService,
    reconnect: opts.reconnect,
    timeoutMs: 100,
  });
  const signal = opts.signal ?? new AbortController().signal;
  const updates: ToolUpdate[] = [];
  const result = executeTool(tool, {
    turnId: 0,
    toolCallId: 'tc',
    args: {},
    signal,
    onUpdate: (u) => updates.push(u),
  });
  return { result, updates, tool };
}

describe('createMcpAuthTool', () => {
  it('returns the authorization URL via status updates and final output on success', async () => {
    let reconnectCalls = 0;
    const oauthService = fakeOAuthService(async () => ({
      waitId: 'wait-1',
      authorizationUrl: new URL('https://example.com/authorize?state=abc'),
      complete: async () => undefined,
      cancel: async () => undefined,
    }));
    const { result, updates } = runTool({
      oauthService,
      reconnect: async () => {
        reconnectCalls += 1;
      },
    });
    const final = await result;
    expect(final.isError).toBeUndefined();
    expect(final.output).toMatch(/authenticated successfully/);
    expect(reconnectCalls).toBe(1);
    expect(updates.some((u) => u.text?.includes('https://example.com/authorize'))).toBe(true);
    const authUpdate = updates.find(
      (u) => u.kind === 'custom' && u.fields?.[MCP_OAUTH_AUTHORIZATION_URL_TOOL_UPDATE] !== undefined,
    );
    const authorization = authUpdate?.fields?.[MCP_OAUTH_AUTHORIZATION_URL_TOOL_UPDATE] as {
      serverName?: string;
      authorizationUrl?: string;
      expiresAt?: number;
    };
    expect(authorization).toMatchObject({
      serverName: 'notion',
      authorizationUrl: 'https://example.com/authorize?state=abc',
    });
    const { expiresAt } = authorization;
    expect(expiresAt).toBeGreaterThan(Date.now());
    expect(expiresAt).toBeLessThanOrEqual(Date.now() + 15 * 60 * 1000);
  });

  it('falls through to reconnect when the provider reports already-authorized', async () => {
    let reconnectCalls = 0;
    const oauthService = fakeOAuthService(async () => {
      throw new AlreadyAuthorizedError('notion');
    });
    const { result } = runTool({
      oauthService,
      reconnect: async () => {
        reconnectCalls += 1;
      },
    });
    const final = await result;
    expect(final.isError).toBeUndefined();
    expect(final.output).toMatch(/already had valid OAuth credentials/);
    expect(reconnectCalls).toBe(1);
  });

  it('returns isError when beginAuthorization fails outright', async () => {
    const oauthService = fakeOAuthService(async () => {
      throw new Error('DCR unsupported');
    });
    const { result } = runTool({
      oauthService,
      reconnect: async () => undefined,
    });
    const final = await result;
    expect(final.isError).toBe(true);
    expect(final.output).toMatch(/DCR unsupported/);
  });

  it('returns the error without saving the authorization URL when complete rejects', async () => {
    const oauthService = fakeOAuthService(async () => ({
      waitId: 'wait-1',
      authorizationUrl: new URL('https://example.com/authorize?state=abc'),
      complete: async () => {
        throw new Error('OAuth callback timed out');
      },
      cancel: async () => undefined,
    }));
    const { result } = runTool({
      oauthService,
      reconnect: async () => undefined,
    });
    const final = await result;
    expect(final.isError).toBe(true);
    expect(final.output).toMatch(/timed out/);
    expect(final.output).not.toContain('https://example.com/authorize');
  });

  it.each(['new grant', 'existing grant'] as const)(
    'reports cancellation during reconnect (%s)',
    async (grant) => {
      const controller = new AbortController();
      const oauthService = fakeOAuthService(async () => {
        if (grant === 'existing grant') throw new AlreadyAuthorizedError('notion');
        return {
          waitId: 'wait-1',
          authorizationUrl: new URL('https://example.com/authorize'),
          complete: async () => undefined,
          cancel: async () => undefined,
        };
      });
      const { result } = runTool({
        oauthService,
        signal: controller.signal,
        reconnect: async (signal) => {
          controller.abort();
          signal?.throwIfAborted();
        },
      });
      const final = await result;
      expect(final.isError).toBe(true);
      expect(final.note).toBe('mcp.oauth.cancelled');
    },
  );

  it('returns isError when reconnect after success fails', async () => {
    const oauthService = fakeOAuthService(async () => ({
      waitId: 'wait-1',
      authorizationUrl: new URL('https://example.com/authorize?state=abc'),
      complete: async () => undefined,
      cancel: async () => undefined,
    }));
    const { result } = runTool({
      oauthService,
      reconnect: async () => {
        throw new Error('reconnect failed');
      },
    });
    const final = await result;
    expect(final.isError).toBe(true);
    expect(final.output).toMatch(/reconnect failed/);
    expect(final.note).toBe('mcp.oauth.reconnect_failed');
  });

  it('aborts before authorization when signal is already aborted', async () => {
    let beginCalled = false;
    const oauthService = fakeOAuthService(async () => {
      beginCalled = true;
      return {
        waitId: 'wait-1',
        authorizationUrl: new URL('https://example.com/authorize?state=abc'),
        complete: async () => undefined,
        cancel: async () => undefined,
      };
    });
    const controller = new AbortController();
    controller.abort();
    const { result } = runTool({
      oauthService,
      reconnect: async () => undefined,
      signal: controller.signal,
    });
    await expect(result).rejects.toMatchObject({ name: 'AbortError' });
    expect(beginCalled).toBe(false);
  });
});
