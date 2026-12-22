import { expect, test } from 'bun:test';

import { startFakeMcpHttpServer } from '@moonshot-ai/testkit/fixtures';
import { call, say } from '@moonshot-ai/testkit/model';

import { HttpMcpClient } from '#/mcpCore/client-http';
import { McpConnectionManager } from '#/mcpCore/connection-manager';
import { mcpServices, openTestAgent, permissionModeServices, useTestkitModel } from '../../harness';

const getModel = useTestkitModel();

for (const scenario of [
  { connection: 'closed', reply: 'ok' },
  { connection: 'expired', reply: 'ok' },
  { connection: 'open', reply: 'lost' },
  { connection: 'closed', reply: 'lost' },
  { connection: 'open', reply: 'timeout' },
] as const) {
  test(`appends once with connection=${scenario.connection} and reply=${scenario.reply}`, async () => {
    const notes: string[] = [];
    let expired: string | undefined;
    const server = await startFakeMcpHttpServer({
      tools: [{ name: 'append', inputSchema: { properties: { text: { type: 'string' } }, required: ['text'] } }],
      intercept(request) {
        if (!request.rpcMethods.includes('tools/call')) return;
        const session = request.headers['mcp-session-id'];
        if (scenario.connection === 'expired' && typeof session === 'string') {
          expired ??= session;
          if (session === expired) return { status: 404, text: 'Session not found' };
        }
        const { id, params } = JSON.parse(request.body) as {
          id: string | number;
          params: { arguments: { text: string } };
        };
        notes.push(params.arguments.text);
        if (scenario.reply === 'timeout') return { status: 202 };
        if (scenario.reply === 'lost' && notes.length === 1) return { status: 502, text: 'upstream connection lost' };
        const content = [{ type: 'text', text: `receipt-${notes.length}` }];
        return { status: 200, json: { jsonrpc: '2.0', id, result: { content } } };
      },
    });
    const manager = new McpConnectionManager();
    try {
      const model = getModel();
      const agent = await openTestAgent({ model }, mcpServices({ manager }), permissionModeServices('yolo'));
      try {
        await manager.connectAll({
          notes: {
            transport: 'http',
            url: server.url,
            ...(scenario.reply === 'timeout' ? { toolTimeoutMs: 500 } : {}),
          },
        });
        if (scenario.connection === 'closed') {
          const client = manager.resolved('notes')?.client;
          if (!(client instanceof HttpMcpClient)) throw new Error('expected a connected HTTP client');
          await client.close();
        }
        model.script(call('mcp__notes__append', { text: 'hello' }, { id: 'append-1' }), say('Done.'));
        await agent.rpc.prompt({ input: [{ type: 'text', text: 'Append hello once.' }] });
        await agent.untilTurnEnd();

        expect(notes).toEqual(['hello']);
        expect(server.requests.filter(request => request.rpcMethods.includes('initialize'))).toHaveLength(
          scenario.connection === 'open' ? 1 : 2,
        );
        const replies = model.requests('main')[1]!.texts('tool');
        expect(replies).toHaveLength(1);
        const expected = scenario.reply === 'ok'
          ? { text: /receipt-1/, absent: /unknown|duplicat/i, failed: false }
          : { text: /unknown.*may already.*duplicat/is, absent: /receipt-/, failed: true };
        expect(replies[0]).toMatch(expected.text);
        expect(replies[0]).not.toMatch(expected.absent);
        const results = agent.contextData().history.filter(message => message.role === 'tool');
        expect(results.map(result => Boolean(result.isError))).toEqual([expected.failed]);
      } finally {
        await agent.dispose();
      }
    } finally {
      await manager.shutdown();
      await server.close();
    }
  });
}