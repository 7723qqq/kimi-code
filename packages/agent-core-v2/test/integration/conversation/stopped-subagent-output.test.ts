import { PassThrough, Readable } from 'node:stream';

import { describe, expect, jest } from 'bun:test';

import { deferred } from '@moonshot-ai/testkit/fixtures';
import { agent as subagent, bash, reply, say, taskOutput } from '@moonshot-ai/testkit/model';

import { execEnvServices, MOCK_PROVIDER, permissionModeServices, type TestAgentContext } from '../../harness';
import { testkitAgentFixtures, testkitAgentTest, type TestkitAgentFixtures } from '../../harness/testkit';

const finding = 'The parser revisits line 37.';
const STOP_GRACE_MS = 2_000;

let started = deferred();
let stopping = deferred();
let exit = deferred<number>();

const testWithAgent = testkitAgentTest(
  testkitAgentFixtures(
    permissionModeServices('yolo'),
    execEnvServices({
      processRunner: {
        spawn: async () => ({
          _serviceBrand: undefined,
          pid: 37,
          exitCode: null,
          stdin: new PassThrough(),
          stdout: Readable.from([]),
          stderr: Readable.from([]),
          wait: () => {
            started.resolve();
            return exit.promise;
          },
          kill: async () => {
            stopping.resolve();
          },
          dispose: () => {},
        }),
      },
    }),
  ),
  20_000,
);

async function stopInvestigation(
  agent: TestAgentContext,
  model: TestkitAgentFixtures['model'],
  background: boolean,
) {
  started = deferred();
  stopping = deferred();
  exit = deferred<number>();
  let parent = '';
  let persisted = '';
  try {
    await agent.rpc.setModel({ model: MOCK_PROVIDER.model });
    model.script(subagent({
      description: 'Trace the parser',
      prompt: 'Investigate the parser and run the tests.',
      run_in_background: background,
    }));
    if (background) model.script(say('Investigating.'), say('Stopped.'));
    model.lane('subagent').script(reply(say(finding), bash('run-tests')));
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'Investigate the parser.' }] });
    await started.promise;
    if (background) await agent.untilTurnEnd();
    const task = (await agent.rpc.getTasks({ activeOnly: true })).find(item => item.kind === 'agent');
    if (!task) throw new Error('Expected a running subagent');
    const ended = agent.untilTurnEnd();
    jest.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] } as never);
    const cancel = background ? agent.rpc.stopTask({ taskId: task.taskId }) : agent.rpc.cancel({});
    await stopping.promise;
    jest.advanceTimersByTime(background ? 5_000 : STOP_GRACE_MS);
    jest.useRealTimers();
    await cancel;
    await ended;
    exit.resolve(143);
    if (background) model.script(taskOutput(task.taskId));
    model.script(say('Checked.'));
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'What did the investigation find?' }] });
    await agent.untilTurnEnd();
    const request = model.requests('main').at(-1)!;
    parent = request.texts('tool').at(-1)!;
    if (background) {
      const resumed = await agent.resumeFromWire();
      try {
        persisted = await resumed.rpc.getTaskOutput({ taskId: task.taskId });
      } finally {
        await resumed.dispose();
      }
    }
  } finally {
    jest.useRealTimers();
    exit.resolve(143);
  }
  return { parent, persisted };
}

describe('stopped subagent output', () => {
  testWithAgent('a stopped subagent hands its unfinished finding and ID to the parent even while its command is exiting', async ({ agent, model }) => {
    const { parent } = await stopInvestigation(agent, model, false);
    expect(parent).toContain('agent_id: ');
    expect(parent).toContain('stop_reason: cancelled');
    expect(parent).toContain('[partial output]');
    expect(parent.split(finding)).toHaveLength(2);
  });

  testWithAgent('a stopped background subagent keeps its finding in TaskOutput and after reopening the session', async ({ agent, model }) => {
    const { parent, persisted } = await stopInvestigation(agent, model, true);
    expect(parent).toContain('[partial output]');
    expect(parent.split(finding)).toHaveLength(2);
    expect(persisted).toContain('[partial output]');
    expect(persisted.split(finding)).toHaveLength(2);
  });
});