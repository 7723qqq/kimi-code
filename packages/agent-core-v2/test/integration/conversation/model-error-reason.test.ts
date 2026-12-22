import { afterEach, expect, test } from 'bun:test';

import { startFakeModel, rawResponse, say, agent as subagent, type RawResponseOptions } from '@moonshot-ai/testkit/model';
import { LOOP_CONTROL_SECTION } from '#/agent/loop/configSection';
import { IConfigService } from '#/app/config/config';

import { openTestAgent, type TestAgentContext } from '../../harness';

const GATEWAY_PAGE: RawResponseOptions = {
  status: 502,
  headers: { 'content-type': 'text/html' },
  chunks: [
    '<html>\r\n<head><title>502 Bad Gateway</title></head>\r\n<body>\r\n',
    '<center><h1>502 Bad Gateway</h1></center>\r\n<hr><center>nginx</center>\r\n</body>\r\n</html>\r\n',
  ],
};

type ProviderType = 'kimi' | 'openai' | 'openai_responses' | 'anthropic' | 'google-genai';

const agents: TestAgentContext[] = [];
const models = new Set<Awaited<ReturnType<typeof startFakeModel>>>();

afterEach(async () => {
  for (const agent of agents.splice(0)) await agent.dispose();
  for (const model of models) await model.close();
  models.clear();
});

async function providerAgent(type: ProviderType) {
  const model = await startFakeModel();
  models.add(model);
  const agent = await openTestAgent({
    model: { baseUrl: model.baseUrl, apiKey: 'test-key', model: 'testkit-model' },
    initialConfig: {
      providers: { 'test-provider': { type, apiKey: 'test-key', baseUrl: model.baseUrl } },
      models: {
        'testkit-model': {
          provider: 'test-provider',
          model: 'testkit-model',
          maxContextSize: 1_000_000,
        },
      },
      defaultProvider: 'test-provider',
      defaultModel: 'testkit-model',
    },
  });
  agents.push(agent);
  return { agent, model };
}

async function ask(agent: TestAgentContext): Promise<readonly unknown[]> {
  await agent.get(IConfigService).set(LOOP_CONTROL_SECTION, { maxAttemptsPerStep: 1 });
  await agent.rpc.prompt({ input: [{ type: 'text', text: 'Hello' }] });
  return agent.untilTurnEnd();
}

function failedTurn(message: string, statusCode: number): unknown {
  const error = expect.objectContaining({ message, details: expect.objectContaining({ statusCode }) });
  return expect.objectContaining({ event: 'turn.ended', args: expect.objectContaining({ reason: 'failed', error }) });
}

for (const provider of [
  { type: 'kimi' as const, baseUrl: 'https://api.example.test/v1' },
  { type: 'openai' as const, baseUrl: 'https://api.example.test/v1' },
  { type: 'openai_responses' as const, baseUrl: 'https://api.example.test/v1' },
  { type: 'anthropic' as const, baseUrl: 'https://api.example.test' },
  { type: 'google-genai' as const, baseUrl: 'https://api.example.test' },
]) {
  test(`a ${provider.type} request answered by a gateway HTML page fails with the page title`, async () => {
    const { agent, model } = await providerAgent(provider.type);
    model.script(rawResponse(GATEWAY_PAGE));

    expect(await ask(agent)).toContainEqual(failedTurn('502 Bad Gateway', 502));
    model.verify();
  });
}

for (const entry of [
  { body: 'an HTML page without a title', status: 502, type: 'text/html', text: '<html>bad gateway</html>', message: 'HTTP 502 Bad Gateway' },
  { body: 'JSON without a message', status: 404, type: 'application/json', text: '{"detail":"Not Found"}', message: 'HTTP 404 Not Found' },
]) {
  test(`a request answered by ${entry.body} fails with the HTTP status`, async () => {
    const { agent, model } = await providerAgent('openai');
    model.script(rawResponse({ status: entry.status, headers: { 'content-type': entry.type }, chunks: [entry.text] }));

    expect(await ask(agent)).toContainEqual(failedTurn(entry.message, entry.status));
    model.verify();
  });
}

test('a subagent answered by a gateway HTML page tells the parent model why it failed', async () => {
  const { agent, model } = await providerAgent('openai');
  model.script(subagent({ description: 'Review files', prompt: 'Review a.ts.' }), rawResponse(GATEWAY_PAGE), say('Reported.'));

  await ask(agent);

  expect(model.requests('main').at(-1)!.texts('tool').at(-1)).toContain('Reason: 502 Bad Gateway\n');
  model.verify();
});