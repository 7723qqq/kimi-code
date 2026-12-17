import { it } from 'bun:test';

import type { FakeModel } from '@moonshot-ai/testkit/model';
import { say } from '@moonshot-ai/testkit/model';
import {
  createFixtureContext,
  modelFixtures,
  type ModelFixtures,
  type ModelFixtureDefinitions,
  type Use,
} from '@moonshot-ai/testkit/bun';

import { createTestAgent, type AgentTestContext, type TestAgentInput } from './agent';

export interface TestkitAgentFixtures extends ModelFixtures {
  agent: AgentTestContext;
}

export interface TestkitAgentFixtureDefinitions extends ModelFixtureDefinitions {
  readonly agent: (context: ModelFixtures, use: Use<AgentTestContext>) => Promise<void>;
}

export function testkitAgentFixtures(
  ...inputs: readonly TestAgentInput[]
): TestkitAgentFixtureDefinitions {
  return {
    ...modelFixtures(),
    agent: async ({ model }, use) => {
      await model.listen();
      const agent = createTestAgent(...inputs, {
        model: { baseUrl: model.baseUrl, apiKey: 'test-key', model: 'testkit-model' },
      });
      agent.configure({
        provider: { type: 'kimi', apiKey: 'test-key', baseUrl: model.baseUrl, model: 'testkit-model' },
      });
      try {
        await use(agent);
        await expectResumeKeepsThePromptCache(agent, model);
      } finally {
        await agent.dispose();
      }
    },
  };
}

export function testkitAgentTest(
  definitions: TestkitAgentFixtureDefinitions,
  timeoutMs = 10_000,
): (name: string, fn: (fixtures: TestkitAgentFixtures) => void | Promise<void>) => void {
  return (name, fn) => {
    it(
      name,
      async () => {
        const handle = createFixtureContext(name);
        try {
          await definitions.model(handle.context, async (model) => {
            await definitions.agent({ model }, async (agent) => {
              await fn({ model, agent });
            });
          });
        } catch (error) {
          await handle.runFailureHooks(error);
          throw error;
        }
      },
      timeoutMs,
    );
  };
}

async function expectResumeKeepsThePromptCache(
  agent: AgentTestContext,
  model: FakeModel,
): Promise<void> {
  if (agent.resumeCheckSkipReason !== undefined) return;
  if (model.requests('main').length === 0) return;
  const resumed = await agent.resumeFromWire();
  try {
    model.script(say('Resumed.'));
    await resumed.rpc.prompt({ input: [{ type: 'text', text: 'Continue after the resume.' }] });
    await resumed.untilTurnEnd();
  } finally {
    await resumed.dispose();
  }
  model.verify();
}
