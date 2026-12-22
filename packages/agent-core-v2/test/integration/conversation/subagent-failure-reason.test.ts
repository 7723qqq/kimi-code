import { afterEach, expect, test } from 'bun:test';

import { agent as subagent, httpError, networkError, say, type ScriptedStep } from '@moonshot-ai/testkit/model';
import { LOOP_CONTROL_SECTION } from '#/agent/loop/configSection';
import { IConfigService } from '#/app/config/config';

import { openTestAgent, type TestAgentContext } from '../../harness';

const agents: TestAgentContext[] = [];
const models = new Set<Awaited<ReturnType<typeof import('@moonshot-ai/testkit/model').startFakeModel>>>();

afterEach(async () => {
  for (const agent of agents.splice(0)) await agent.dispose();
  for (const model of models) await model.close();
  models.clear();
});

async function providerAgent() {
  const { startFakeModel } = await import('@moonshot-ai/testkit/model');
  const model = await startFakeModel();
  models.add(model);
  const agent = await openTestAgent({
    model: { baseUrl: model.baseUrl, apiKey: 'test-key', model: 'testkit-model' },
    initialConfig: {
      providers: { 'test-provider': { type: 'openai', apiKey: 'test-key', baseUrl: model.baseUrl } },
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

async function ask(agent: TestAgentContext, text: string): Promise<void> {
  await agent.rpc.prompt({ input: [{ type: 'text', text }] });
  await agent.untilTurnEnd();
}

function clientReasons(agent: TestAgentContext): readonly unknown[] {
  return agent.allEvents
    .filter(({ type, event }) => type !== '[wire]' && event === 'subagent.failed')
    .map(({ args }) => (args as { readonly error?: unknown }).error);
}

const REJECTIONS = [
  { status: 400, message: 'Invalid request: unsupported parameter.' },
  { status: 401, message: 'Invalid Authentication' },
  { status: 403, message: 'You have reached your weekly usage limit.' },
  { status: 404, message: 'Not found the model kimi-typo or Permission denied' },
] as const;

for (const { status, message } of REJECTIONS) {
  test(`a subagent rejected with ${status} tells the parent model and the client why`, async () => {
    const { agent, model } = await providerAgent();
    const rejection = httpError(status, { message });
    model.script(
      subagent({ description: 'Review files', prompt: 'Review a.ts.' }),
      rejection,
      ...(status === 403 ? [httpError(status, { message })] : []),
      say('Reported.'),
    );

    await ask(agent, 'Have a subagent review a.ts.');

    const result = model.requests('main').at(-1)!.texts('tool').at(-1)!;
    expect(result).toContain(`Reason: ${message}\n`);
    expect(result).toContain('stop_reason: provider_error');
    expect(clientReasons(agent)).toEqual([message]);
    model.verify();
  });
}

const EXHAUSTED: readonly { readonly failure: string; readonly step: () => ScriptedStep; readonly reason: string }[] = [
  { failure: 'a 429', step: () => httpError(429, { message: 'Too many requests, slow down.' }), reason: 'Too many requests, slow down.' },
  { failure: 'a 503', step: () => httpError(503, { message: 'Service unavailable.' }), reason: 'Service unavailable.' },
  { failure: 'a dropped connection', step: () => networkError(), reason: 'fetch failed' },
];

for (const { failure, step, reason } of EXHAUSTED) {
  test(`a subagent that runs out of retries on ${failure} tells the parent model and the client why`, async () => {
    const { agent, model } = await providerAgent();
    model.script(
      subagent({ description: 'Review files', prompt: 'Review a.ts.' }),
      step(),
      step(),
      say('Reported.'),
    );
    await agent.get(IConfigService).set(LOOP_CONTROL_SECTION, { maxAttemptsPerStep: 2 });

    await ask(agent, 'Have a subagent review a.ts.');

    expect(model.requests('main').at(-1)!.texts('tool').at(-1)).toContain(`Reason: ${reason}\n`);
    expect(clientReasons(agent)).toEqual([reason]);
    model.verify();
  });
}

test('a 403 whose message mentions a rate limit stays a provider error and is not queued again', async () => {
  const message = 'Your plan has no rate limit for this model.';
  const { agent, model } = await providerAgent();
  model.script(
    subagent({ description: 'Review files', prompt: 'Review a.ts.' }),
    httpError(403, { message }),
    httpError(403, { message }),
    say('Reported.'),
  );

  await ask(agent, 'Have a subagent review a.ts.');

  expect(model.requests('main').at(-1)!.texts('tool').at(-1)).toContain(`Reason: ${message}\n`);
  expect(clientReasons(agent)).toEqual([message]);
  model.verify();
});