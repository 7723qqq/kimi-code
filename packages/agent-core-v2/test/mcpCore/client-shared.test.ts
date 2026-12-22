import { expect, test } from 'bun:test';

import { HttpMcpClient } from '#/mcpCore/client-http';
import { probeMcpLiveness } from '#/mcpCore/client-shared';
import { McpConnectionManager } from '#/mcpCore/connection-manager';
import { startEchoHttpMcpServer } from './stubs';

function malformedReply(method: string, result: unknown) {
  return startEchoHttpMcpServer({
    intercept(request) {
      if (!request.rpcMethods.includes(method)) return;
      const { id } = JSON.parse(request.body) as { id: string | number };
      return { status: 200, json: { jsonrpc: '2.0', id, result } };
    },
  });
}

test('a malformed tool list fails discovery without scheduling a reconnect', async () => {
  const server = await malformedReply('tools/list', { tools: [{ name: 'echo', inputSchema: null }] });
  const manager = new McpConnectionManager({ reconnectRetryEnabled: true });
  try {
    await manager.connectAll({ notes: { transport: 'http', url: server.url } });

    expect(manager.get('notes')).toMatchObject({ status: 'failed', nextRetryAt: undefined });
  } finally {
    await manager.shutdown();
    await server.close();
  }
});

test('a malformed ping reply still shows that the server is reachable', async () => {
  const server = await malformedReply('ping', { unexpected: true });
  const client = new HttpMcpClient({ transport: 'http', url: server.url });
  try {
    await client.connect();

    await expect(client.ping()).rejects.toThrow();
    await expect(probeMcpLiveness(client, new AbortController().signal)).resolves.toBe(true);
  } finally {
    await client.close();
    await server.close();
  }
});