import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import { startFakeMcpHttpServer, type FakeMcpHttpServerOptions } from '@moonshot-ai/testkit/fixtures';
import { afterEach, describe, expect, it, spyOn } from 'bun:test';

import { HttpMcpClient } from '#/mcpCore/client-http';
import type { McpServerConfig } from '#/mcpCore/config-schema';
import { McpConnectionManager } from '#/mcpCore/connection-manager';
import { waitForAssertion } from '../helpers/waitFor';

const tools = [{ name: 'search' }, { name: 'read' }, { name: 'write' }];
const cleanups: Array<() => Promise<void> | void> = [];

afterEach(async () => {
  for (const cleanup of cleanups.splice(0).reverse()) await cleanup();
});

async function serve(options: Partial<FakeMcpHttpServerOptions> = {}) {
  const server = await startFakeMcpHttpServer({ tools, toolsPerPage: 1, ...options });
  cleanups.push(() => server.close());
  return server;
}

async function connect(config: McpServerConfig) {
  const manager = new McpConnectionManager();
  cleanups.push(() => manager.shutdown());
  await manager.connectAll({ docs: config });
  return { manager, names: () => manager.resolved('docs')?.tools.map((tool) => tool.name) };
}

function answerLists(answer: (cursor: string | undefined) => { result: unknown } | { error: unknown } | undefined): FakeMcpHttpServerOptions['intercept'] {
  return (request) => {
    if (!request.rpcMethods.includes('tools/list')) return undefined;
    const { id, params } = JSON.parse(request.body) as { id: number; params?: { cursor?: string } };
    const reply = answer(params?.cursor);
    return reply === undefined ? undefined : { status: 200, json: { jsonrpc: '2.0', id, ...reply } };
  };
}

describe('MCP tool list pages', () => {
  for (const [transport, served] of [
    ['http', 'streamable-http'],
    ['sse', 'sse'],
  ] as const) {
    it(`offers the tools from every page over ${transport}`, async () => {
      const { url } = await serve({ transport: served });
      const { manager, names } = await connect({ transport, url });

      expect(manager.get('docs')).toMatchObject({ status: 'connected', toolCount: 3 });
      expect(names()).toEqual(['search', 'read', 'write']);
    });
  }

  it('reads every page again when the server announces a new tool', async () => {
    const server = await serve();
    const { names } = await connect({ transport: 'http', url: server.url });
    server.addTool({ name: 'delete' });
    await waitForAssertion(() => expect(names()).toEqual(['search', 'read', 'write', 'delete']));
  });

  it('reports a failure instead of offering part of the tools when a later page fails', async () => {
    const server = await serve({
      intercept: answerLists((cursor) => (cursor === undefined ? undefined : { error: { code: -32603, message: 'catalog unavailable' } })),
    });
    const { manager, names } = await connect({ transport: 'http', url: server.url });

    expect(manager.get('docs')).toMatchObject({ status: 'failed', error: expect.stringContaining('catalog unavailable') });
    expect(names()).toBeUndefined();
  });

  for (const [_server, nextCursor, lists] of [
    ['answers every cursor with the first page', 'next', 2],
    ['ends the list with an empty cursor', '', 1],
  ] as const) {
    it(`offers each tool once when the server ${_server}`, async () => {
      const page = tools.map((tool) => ({ ...tool, inputSchema: { type: 'object' } }));
      const server = await serve({ intercept: answerLists(() => ({ result: { tools: page, nextCursor } })) });
      const { manager, names } = await connect({ transport: 'http', url: server.url });

      expect(manager.get('docs')?.status).toBe('connected');
      expect(names()).toEqual(['search', 'read', 'write']);
      expect(server.requests.filter((request) => request.rpcMethods.includes('tools/list'))).toHaveLength(lists);
    });
  }

  it('gives each later page only what is left of the startup timeout', async () => {
    const list = spyOn(Client.prototype, 'listTools');
    const originalNow = Date.now;
    let now = 0;
    Date.now = () => now;
    try {
      for (const nextCursor of ['second', 'third', undefined]) {
        list.mockImplementationOnce(async () => {
          now += 12_000;
          return { tools: [], nextCursor } as never;
        });
      }
      const client = new HttpMcpClient({ transport: 'http', url: 'https://example.test/mcp' }, { startupTimeoutMs: 30_000 });
      await client.listTools();

      expect(list.mock.calls.map(([page, options]) => [page?.cursor, options?.timeout])).toEqual([
        [undefined, 30_000],
        ['second', 18_000],
        ['third', 6_000],
      ]);
    } finally {
      Date.now = originalNow;
      list.mockRestore();
    }
  });
});