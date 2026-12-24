import { expect } from 'bun:test';
import { agent as subagent, say } from '@moonshot-ai/testkit/model';

import { IModelSystemPromptService } from '#/app/modelSystemPrompt/modelSystemPrompt';

import { MOCK_PROVIDER, appService } from '../../harness';
import { testkitAgentFixtures, testkitAgentTest } from '../../harness/testkit';

const CLOUD_INSTRUCTIONS = 'You are tuned for this model in the cloud.';

const testWithAgent = testkitAgentTest(
  testkitAgentFixtures(
    appService(IModelSystemPromptService, {
      _serviceBrand: undefined,
      resolveForModel: async () => ({ systemPrompt: CLOUD_INSTRUCTIONS, configVersion: 1 }),
    }),
  ),
  20_000,
);

const completed = expect.objectContaining({
  event: 'turn.ended',
  args: expect.objectContaining({ reason: 'completed' }),
});

testWithAgent(
  'sends the cloud built-in instructions ahead of the local runtime context for the main agent and keeps subagents local',
  async ({ agent, model }) => {
    await agent.rpc.setModel({ model: MOCK_PROVIDER.model });
    model.script(
      subagent({
        prompt: 'Inspect the workspace.',
        description: 'scout',
        subagent_type: 'explore',
      }),
      say('Done.'),
    );
    model.lane('subagent').script(say('Nothing unusual.'));

    await agent.rpc.prompt({ input: [{ type: 'text', text: 'Inspect the workspace.' }] });
    expect(await agent.untilTurnEnd()).toContainEqual(completed);

    const mainSystem = model.requests('main')[0]!.view.system;
    expect(mainSystem.startsWith(`${CLOUD_INSTRUCTIONS}\n\n# Environment\n`)).toBe(true);
    expect(mainSystem).toContain('The directory listing of current working directory is:');
    expect(mainSystem).not.toContain('# Tool use');

    const exploreSystem = model.requests('subagent')[0]!.view.system;
    expect(exploreSystem).not.toContain(CLOUD_INSTRUCTIONS);
    expect(exploreSystem).toContain('# Tool use');
  },
);
