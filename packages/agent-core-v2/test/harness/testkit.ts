import { it } from 'bun:test';

import {
  createFixtureContext,
  modelFixtures,
  type ModelFixtures,
  type ModelFixtureDefinitions,
  type Use,
} from '@moonshot-ai/testkit/bun';

import { openTestAgent, type AgentTestContext, type TestAgentInput } from './agent';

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
      const agent = await openTestAgent(...inputs, { model });
      try {
        await use(agent);
      } finally {
        await agent.dispose();
      }
    },
  };
}

export function testkitAgentTest(
  definitions: TestkitAgentFixtureDefinitions,
  timeoutMs = 30_000,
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
