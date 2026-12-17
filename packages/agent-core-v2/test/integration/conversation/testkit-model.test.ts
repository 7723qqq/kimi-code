import { PassThrough, Readable } from 'node:stream';
import { afterEach, expect, test } from 'bun:test';

import { deferred } from '@moonshot-ai/testkit/fixtures';

import type { IHostProcess } from '#/os/interface/hostProcess';
import { IAgentUserToolService } from '#/agent/userTool/userTool';

import {
  createCommandRunner,
  execEnvServices,
  openTestAgent,
  permissionModeServices,
  type TestAgentContext,
} from '../../harness';

interface ModelMessage {
  readonly role: string;
  readonly text: string;
}

interface ModelTool {
  readonly name: string;
  readonly parameters?: Record<string, unknown>;
}

interface ModelRequest {
  readonly state: string;
  readonly view: {
    readonly messages: readonly ModelMessage[];
    readonly tools: readonly ModelTool[];
  };
  texts(role: string): readonly string[];
}

interface FakeModel {
  readonly baseUrl: string;
  script(...steps: readonly unknown[]): unknown;
  lane(name: string): { script(...steps: readonly unknown[]): unknown };
  hold(name: string): {
    reached(options?: { readonly timeoutMs?: number }): Promise<void>;
    release(): void;
  };
  requests(lane?: string): readonly ModelRequest[];
  verify(): void;
  close(): Promise<void>;
}

interface TestkitModelModule {
  startFakeModel(): Promise<FakeModel>;
  call(name: string, args: Readonly<Record<string, unknown>>, options?: { readonly id?: string }): unknown;
  reply(...steps: readonly unknown[]): unknown;
  say(text: string | readonly string[]): unknown;
  held(name: string, step: unknown, beforeUnit?: number): unknown;
}

const testkit = (await import('@moonshot-ai/testkit/model' as string)) as TestkitModelModule;
const { call, held, reply, say, startFakeModel } = testkit;

const agents: TestAgentContext[] = [];
const models: FakeModel[] = [];

afterEach(async () => {
  for (const agent of agents.splice(0)) await agent.dispose();
  for (const model of models.splice(0)) await model.close();
});

async function testkitAgent(): Promise<{ agent: TestAgentContext; model: FakeModel }> {
  const model = await startFakeModel();
  models.push(model);
  const agent = await openTestAgent({
    model: { baseUrl: model.baseUrl, apiKey: 'test-key', model: 'testkit-model' },
  });
  agents.push(agent);
  return { agent, model };
}

const completed = expect.objectContaining({
  event: 'turn.ended',
  args: expect.objectContaining({ reason: 'completed' }),
});

test('drives the engine from the shared testkit script and reads the request the provider sent', async () => {
  const { agent, model } = await testkitAgent();
  model.script(say('Hello from the agent.'), say('I remember.'));
  for (const question of ['Hello', 'Do you remember?']) {
    await agent.rpc.prompt({ input: [{ type: 'text', text: question }] });
    expect(await agent.untilTurnEnd()).toContainEqual(completed);
  }
  const requests = model.requests('main');
  expect(requests).toHaveLength(2);
  expect(requests[1]!.view.messages.map(({ role, text }) => ({ role, text }))).toEqual([
    { role: 'user', text: 'Hello' },
    { role: 'assistant', text: 'Hello from the agent.' },
    { role: 'user', text: 'Do you remember?' },
  ]);
  model.verify();
});

test('holds the provider stream at a named point until the test releases it', async () => {
  const { agent, model } = await testkitAgent();
  model.script(held('after-first-chunk', say(['Hel', 'lo']), 1), say('Still here.'));
  await agent.rpc.prompt({ input: [{ type: 'text', text: 'Hi' }] });
  await model.hold('after-first-chunk').reached();
  expect(model.requests('main')[0]!.state).toBe('held');
  model.hold('after-first-chunk').release();
  expect(await agent.untilTurnEnd()).toContainEqual(completed);
  await agent.rpc.prompt({ input: [{ type: 'text', text: 'Again' }] });
  expect(await agent.untilTurnEnd()).toContainEqual(completed);
  expect(model.requests('main')[1]!.texts('assistant')).toEqual(['Hello']);
  model.verify();
});

test('sends an object parameter schema for empty and untyped user tools', async () => {
  const { agent, model } = await testkitAgent();
  agent.get(IAgentUserToolService).register({
    name: 'EmptyUserTool',
    description: 'Tool with an empty parameter schema',
    parameters: {},
  });
  agent.get(IAgentUserToolService).register({
    name: 'UnionUserTool',
    description: 'Tool with a top-level union parameter schema',
    parameters: {
      anyOf: [
        { type: 'object', properties: { host: { type: 'string' } }, required: ['host'] },
        { type: 'object', properties: { container: { type: 'string' } }, required: ['container'] },
      ],
    },
  });
  model.script(say('done'));

  await agent.rpc.prompt({ input: [{ type: 'text', text: 'hi' }] });
  expect(await agent.untilTurnEnd()).toContainEqual(completed);

  const sent = model.requests('main')[0]!.view.tools;
  expect(sent.find((tool) => tool.name === 'EmptyUserTool')?.parameters).toEqual({
    type: 'object',
    properties: {},
  });
  expect(sent.find((tool) => tool.name === 'UnionUserTool')?.parameters).toMatchObject({
    type: 'object',
  });
  model.verify();
});

test('refuses the built-in mock API on an agent driven by the testkit model', async () => {
  const { agent } = await testkitAgent();
  const refused = /belongs to the built-in harness model, but this agent uses the testkit model/;
  expect(() => agent.mockNextResponse({ type: 'text', text: 'ignored' })).toThrow(refused);
  expect(() => agent.llmCalls).toThrow(refused);
  expect(() => agent.lastLlmInput()).toThrow(refused);
  expect(() => agent.llmInputs()).toThrow(refused);
});

test('fails an engine test that leaves a scripted reply unused', async () => {
  const { model } = await testkitAgent();
  model.script(say('never requested'));
  expect(() => model.verify()).toThrow(/lane "main" has 1 unused step\(s\)/);
});

test('fails an engine test that leaves a reached hold unreleased', async () => {
  const { agent, model } = await testkitAgent();
  model.script(held('forgotten', say('late')));
  await agent.rpc.prompt({ input: [{ type: 'text', text: 'go' }] });
  await model.hold('forgotten').reached();
  expect(() => model.verify()).toThrow(/hold "forgotten" was reached by request #0 but never released, failed, or cut/);
});


async function withStoppedTurnAfterBackgroundCompletion(
  run: (context: {
    readonly agent: TestAgentContext;
    readonly model: FakeModel;
  }) => Promise<void>,
): Promise<void> {
  const bgStarted = deferred();
  const bgExit = deferred<number>();
  const stdout = new PassThrough();
  let exitCode: number | null = null;
  const heldProcess: IHostProcess = {
    _serviceBrand: undefined,
    pid: 101,
    get exitCode() {
      return exitCode;
    },
    stdin: new PassThrough(),
    stdout,
    stderr: Readable.from(['']),
    wait: () => bgExit.promise,
    kill: () => {
      if (exitCode !== null) return Promise.resolve();
      exitCode = 137;
      bgExit.resolve(137);
      return Promise.resolve();
    },
    dispose: () => {},
  };
  const immediate = createCommandRunner('ok');
  const model = await startFakeModel();
  const agent = await openTestAgent(
    { model: { baseUrl: model.baseUrl, apiKey: 'test-key', model: 'testkit-model' } },
    permissionModeServices('yolo'),
    execEnvServices({
      processRunner: {
        _serviceBrand: undefined,
        spawn: (command, args, options) => {
          if (args?.some((arg) => arg.includes('hold-background-task')) !== true) {
            return immediate.spawn(command, args, options);
          }
          bgStarted.resolve();
          return Promise.resolve(heldProcess);
        },
      },
    }),
  );
  try {
    model.script(
      reply(call('Bash', { command: 'hold-background-task', description: 'Hold background task', run_in_background: true }, { id: 'call_bg' })),
      say('Background task started.'),
    );
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'Start a background task.' }] });
    expect(await agent.untilTurnEnd()).toContainEqual(completed);
    await bgStarted.promise;

    model.script(held('second-turn', say(['Working on it']), 1));
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'Second turn to cancel.' }] });
    await model.hold('second-turn').reached();

    const terminated = agent.once('task.terminated');
    stdout.end('background output');
    exitCode = 0;
    bgExit.resolve(0);
    await terminated;

    const cancelledTurn = agent.untilTurnEnd();
    const cancelledEvent = agent.once('turn.ended');
    await agent.rpc.cancel({});
    model.hold('second-turn').release();
    expect(await cancelledTurn).toContainEqual(
      expect.objectContaining({
        event: 'turn.ended',
        args: expect.objectContaining({ reason: 'cancelled', interruptReason: 'user_cancelled' }),
      }),
    );
    await cancelledEvent;
    await run({ agent, model });
    model.verify();
  } finally {
    await agent.dispose();
    await model.close();
  }
}

test('allows undo after stopping a turn whose background task just finished', async () => {
  await withStoppedTurnAfterBackgroundCompletion(async ({ agent, model }) => {
    model.script(say('Background task acknowledged.'));
    const noticeTurn = agent.untilTurnEnd();
    expect(await agent.rpc.undoHistory({ count: 1 })).toBe(1);
    expect(await noticeTurn).toContainEqual(completed);

    const noticeTexts = model.requests('main').at(-1)!.texts('user').join(' ');
    expect(noticeTexts).toContain('Start a background task.');
    expect(noticeTexts).not.toContain('Second turn to cancel.');
    expect(noticeTexts).toContain('task.completed');
  });
});

test('allows manual compaction after stopping a turn whose background task just finished and delivers the notice on the next prompt', async () => {
  await withStoppedTurnAfterBackgroundCompletion(async ({ agent, model }) => {
    const requestsBeforeCompact = model.requests('main').length;
    model.script(say('Summary with the background start.'));
    const compacted = agent.once('compaction.completed');
    await agent.rpc.beginCompaction({});
    await compacted;
    expect(model.requests('main')).toHaveLength(requestsBeforeCompact + 1);

    model.script(say('Acknowledged the background result.'));
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'What happened?' }] });
    await agent.untilTurnEnd();
    expect(await agent.untilTurnEnd()).toContainEqual(completed);

    const userTexts = model.requests('main').at(-1)!.texts('user').join(' ');
    expect(userTexts).toContain('What happened?');
    expect(userTexts).toContain('task.completed');
  });
});
