import { afterEach, expect, spyOn, test } from 'bun:test';

import { AjvJsonSchemaValidator } from '@modelcontextprotocol/sdk/validation/ajv-provider.js';

import { HttpMcpClient } from '#/mcpCore/client-http';
import { startEchoHttpMcpServer } from './stubs';

const ROWS_SCHEMA = {
  type: 'object',
  properties: { total: { type: 'integer' } },
  required: ['total'],
};

const cleanups: Array<() => Promise<void> | void> = [];

afterEach(async () => {
  const errors: unknown[] = [];
  for (const cleanup of cleanups.splice(0).reverse()) {
    try {
      await cleanup();
    } catch (error) {
      errors.push(error);
    }
  }
  if (errors.length > 0) throw new AggregateError(errors, 'MCP output schema test cleanup failed');
});

async function clientOf(outputSchema: unknown, result: unknown): Promise<HttpMcpClient> {
  const server = await startEchoHttpMcpServer({
    intercept(request) {
      const lists = request.rpcMethods.includes('tools/list');
      if (!lists && !request.rpcMethods.includes('tools/call')) return;
      const { id } = JSON.parse(request.body) as { id: string | number };
      const tools = [{ name: 'count', inputSchema: { type: 'object' }, outputSchema }];
      return { status: 200, json: { jsonrpc: '2.0', id, result: lists ? { tools } : result } };
    },
  });
  cleanups.push(() => server.close());
  const client = new HttpMcpClient({ transport: 'http', url: server.url });
  cleanups.push(() => client.close());
  await client.connect();
  return client;
}

test('a structured result that matches the output schema of its tool is returned', async () => {
  const compile = spyOn(AjvJsonSchemaValidator.prototype, 'getValidator');
  cleanups.push(() => {
    compile.mockRestore();
  });
  const client = await clientOf(ROWS_SCHEMA, { content: [], structuredContent: { total: 2 } });
  await client.listTools();
  expect(compile).not.toHaveBeenCalled();

  expect(await client.callTool('count', {})).toMatchObject({ structuredContent: { total: 2 } });
  expect(compile).toHaveBeenCalledTimes(1);
  expect(await client.callTool('count', {})).toMatchObject({ structuredContent: { total: 2 } });
  expect(compile).toHaveBeenCalledTimes(1);
});

test('a structured result that does not match the output schema of its tool is rejected', async () => {
  const client = await clientOf(ROWS_SCHEMA, { content: [], structuredContent: { total: 'two' } });
  await client.listTools();

  const error = await client.callTool('count', {}).catch((error: unknown) => error);
  expect(error).toMatchObject({
    message: expect.stringMatching(/does not match the tool's output schema/),
  });
});

test('a result without structured content is rejected for a tool that has an output schema', async () => {
  const client = await clientOf(ROWS_SCHEMA, { content: [{ type: 'text', text: '2' }] });
  await client.listTools();

  const error = await client.callTool('count', {}).catch((error: unknown) => error);
  expect(error).toMatchObject({ message: expect.stringMatching(/did not return structured content/) });
});

test('a tool whose output schema cannot be compiled is still listed and still returns its result', async () => {
  const client = await clientOf(
    { type: 'object', properties: { total: { $ref: '#/definitions/missing' } } },
    { content: [{ type: 'text', text: '2' }], structuredContent: { total: 2 } },
  );

  expect(await client.listTools()).toMatchObject([{ name: 'count' }]);
  expect(await client.callTool('count', {})).toMatchObject({ structuredContent: { total: 2 } });
});
