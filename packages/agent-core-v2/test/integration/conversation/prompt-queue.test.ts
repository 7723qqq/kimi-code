import { Readable } from 'node:stream';

import type { ContentPart } from '@moonshot-ai/core/llm/message';
import { deferred } from '@moonshot-ai/testkit/fixtures';
import { bash, held, reply, say } from '@moonshot-ai/testkit/model';
import { afterEach, expect, it } from 'bun:test';

import type { PromptOrigin } from '#/agent/contextMemory/types';
import { CoreLoopEvent } from '#/agent/loop/coreLoopEvent';
import { subscribeLegacyTurnEvents } from '#/agent/loop/legacyTurnEventProjector';
import { IAgentLoopService } from '#/agent/loop/loop';
import { PromptSteered } from '#/agent/prompt/promptEvents';
import { IAgentToolExecutorService } from '#/agent/toolExecutor/toolExecutor';
import { IEventBus } from '#/app/event/eventBus';
import { IFileService } from '#/app/file/fileService';
import type { HookBlockDecision } from '#/features/externalHooks/internal/types';

import {
  createCommandRunner,
  execEnvServices,
  externalHookServices,
  openTestAgent,
  permissionModeServices,
  useTestkitModel,
  type TestAgentContext,
  type TestAgentInput,
} from '../../harness';
import { waitForAssertion } from '../../helpers/waitFor';

const WAIT = { timeout: 5000, interval: 10 };
const model = useTestkitModel();
let session: TestAgentContext;

afterEach(() => session.dispose());

async function open(...inputs: TestAgentInput[]): Promise<void> {
  session = await openTestAgent(permissionModeServices('yolo'), ...inputs, { model: model() });
  await session.restorePersisted();
}

function heldCommand() {
  const started = deferred();
  const finish = deferred();
  const runner = createCommandRunner('the command ran');
  const services = execEnvServices({
    processRunner: {
      ...runner,
      spawn: async (...args: Parameters<typeof runner.spawn>) => {
        started.resolve();
        await finish.promise;
        return runner.spawn(...args);
      },
    },
  });
  return { services, started: started.promise, finish: finish.resolve };
}

function backgroundCommands() {
  const codes = new Map<string, ReturnType<typeof deferred<number>>>();
  const runner = createCommandRunner('');
  const codeOf = (args: string) => {
    const name = /run-(\w+)/.exec(args)?.[1] ?? '';
    return codes.get(name) ?? codes.set(name, deferred<number>()).get(name)!;
  };
  const services = execEnvServices({
    processRunner: {
      ...runner,
      spawn: async (...args: Parameters<typeof runner.spawn>) => {
        const code = codeOf(JSON.stringify(args));
        let ended: number | null = null;
        void code.promise.then((value) => { ended = value; });
        return {
          ...await runner.spawn(...args),
          get exitCode() { return ended; },
          wait: () => code.promise,
          kill: async () => { code.resolve(143); },
        };
      },
    },
  });
  return { services, finish: (name: string, code = 0) => { codeOf(`run-${name}`).resolve(code); } };
}

const inBackground = (name: string, timeout?: number) =>
  bash({ command: `run-${name}`, description: name, run_in_background: true, timeout });
const heardOf = () =>
  model().requests('main').at(-1)!.texts('user').flatMap((message) =>
    [...message.matchAll(/^(\w+) (completed|failed|killed|timed out)/gm)].map(([, name, status]) => `${name} ${status}`));

const loop = () => session.get(IAgentLoopService);
const user = (extra: Partial<Extract<PromptOrigin, { kind: 'user' }>> = {}): PromptOrigin => ({ kind: 'user', ...extra });
const text = (value: string): ContentPart => ({ type: 'text', text: value });

function submit(promptId: string, { content = [text(promptId)], origin = user() }: { readonly content?: ContentPart[]; readonly origin?: PromptOrigin } = {}) {
  return loop().submit({ role: 'user', content, attributes: { promptId, origin } });
}

const waiting = () => loop().snapshot().queue.map(({ attributes }) => attributes?.promptId);
const asked = () => model().requests('main').map(({ view }) => view.messages.slice(view.messages.findLastIndex(({ role }) => role !== 'user') + 1).map((message) => message.text));

interface Told {
  readonly promptId?: string;
  readonly promptIds?: readonly string[];
}

function told(kind: string): readonly (Told & Record<string, unknown>)[] {
  return session.allEvents.filter(({ type, event }) => type !== '[wire]' && event === `prompt.${kind}`).map(({ args }) => args as Told & Record<string, unknown>);
}

const review: ContentPart = { type: 'text', text: '<skill>review</skill>', meta: { source: 'skill activation', activationId: 'act-review' } };
const withSkill = user({ skillActivations: [{ activationId: 'act-review', skillName: 'review' }] });

it('messages sent while the model is working are answered one by one, in the order they were sent', async () => {
  const command = heldCommand();
  await open(command.services);
  model().script(bash('sleep'), say('One.'), say('Two.'), say('Three.'), say('Four.'));
  submit('first');
  await command.started;
  expect(told('submitted')).toMatchObject([{ promptId: 'first', userMessageId: 'first', status: 'running', content: [text('first')], origin: { kind: 'user' } }]);
  expect(told('queued')).toEqual([]);

  submit('second', { origin: user({ clientMetadata: [{ draft: 2 }] }) });
  submit('dropped');
  submit('third', { content: [review, text('third')], origin: withSkill });
  const notice = { kind: 'task', taskId: 'task-1', status: 'completed', notificationId: 'task:task-1:completed' } as const;
  submit('fourth', { origin: notice });
  expect(waiting()).toEqual(['second', 'dropped', 'third', 'fourth']);
  expect(loop().snapshot()).toMatchObject({
    activePromptId: 'first',
    queue: [{ attributes: { promptId: 'second', userMessageId: 'second', origin: { kind: 'user' }, createdAt: expect.stringMatching(/^\d{4}-/) } }, {}, {}, {}],
  });
  expect(told('submitted').slice(1)).toMatchObject([
    { promptId: 'second', status: 'queued', clientMetadata: [{ draft: 2 }] },
    { promptId: 'dropped', status: 'queued' },
    { promptId: 'third', status: 'queued', content: [text('third')] },
    { promptId: 'fourth', status: 'queued', origin: notice },
  ]);
  expect(told('queued')).toMatchObject([
    { promptId: 'second', queueLength: 1, clientMetadata: [{ draft: 2 }] },
    { promptId: 'dropped', queueLength: 2 },
    { promptId: 'third', queueLength: 3, content: [text('third')] },
    { promptId: 'fourth', queueLength: 4 },
  ]);

  expect(loop().cancel({ promptId: 'dropped' })).toBe(true);
  expect(waiting()).toEqual(['second', 'third', 'fourth']);
  expect(told('aborted')).toMatchObject([{ promptId: 'dropped' }]);
  expect(told('started')).toMatchObject([{ promptId: 'first' }]);

  command.finish();
  await loop().settled();
  expect(asked()).toEqual([['first'], [], ['second'], ['<skill>review</skill>third'], ['fourth']]);
  expect(told('started').map(({ promptId }) => promptId)).toEqual(['first', 'second', 'third', 'fourth']);
  expect(told('completed').map(({ promptId, reason }) => [promptId, reason])).toEqual([
    ['first', 'completed'], ['second', 'completed'], ['third', 'completed'], ['fourth', 'completed'],
  ]);
});

const testBody1 = async () => {
  const command = heldCommand();
  await open(command.services);
  model().script(bash('sleep'), say('All three.'), say('And the last.'));
  submit('active');
  await command.started;
  const attachments = [{ name: 'a.txt', mediaType: 'text/plain', size: 1, path: '/data/a.txt' }];
  submit('one', { content: [text('same words')], origin: user({ clientMetadata: [{ draft: 1 }] }) });
  submit('two', { content: [review, text('same words')], origin: { ...withSkill, attachments } as PromptOrigin });
  submit('last');

  await loop().steer(['two', 'one']);
  const direct = await session.rpc.steer({ input: [text('directly')] });
  expect(direct).toMatchObject({ prompt_id: expect.any(String), state: 'running', steered: true });
  expect(waiting()).toEqual(['last']);
  expect(told('steered')).toMatchObject([
    { activePromptId: 'active', promptIds: ['one', 'two'], content: [text('same words'), text('same words')] },
    { activePromptId: 'active', promptIds: [direct.prompt_id], messageId: direct.prompt_id, content: [text('directly')] },
  ]);
  expect(told('steered')[0]?.['messageId']).toEqual(expect.any(String));
  expect(told('started')).toMatchObject([{ promptId: 'active' }, { promptId: 'one' }, { promptId: 'two' }]);

  command.finish();
  await loop().settled();
  expect(asked()).toEqual([['active'], ['<skill>review</skill>same wordssame words', 'directly'], ['last']]);
  const order = ['active', 'one', 'two', direct.prompt_id, 'last'];
  expect(told('started').map(({ promptId }) => promptId)).toEqual(order);
  expect(told('completed').map(({ promptId }) => promptId)).toEqual(order);
  const wire = await session.persistedWireRecords();
  expect(wire.filter(({ type }) => type === 'turn.steer').map((record) => ({
    promptIds: record['promptIds'],
    messageId: record['messageId'],
    input: record['input'],
  }))).toEqual([
    { promptIds: ['one', 'two'], messageId: expect.any(String), input: [review, text('same words'), text('same words')] },
    { promptIds: [direct.prompt_id], messageId: direct.prompt_id, input: [text('directly')] },
  ]);
  expect(wire.filter(({ type }) => type === 'turn.prompt').map((record) => [record['promptId'], record['input']])).toEqual([
    ['active', [text('active')]],
    ['last', [text('last')]],
  ]);

  const live = session;
  session = await live.resumeFromWire();
  await live.dispose();
  const { history } = await session.rpc.getContext({});
  expect(history.filter(({ role, origin }) => role === 'user' && origin?.kind === 'user')).toMatchObject([
    { id: 'active', origin: { kind: 'user' } },
    {
      id: expect.any(String),
      origin: {
        kind: 'user',
        inTurn: true,
        clientMetadata: [{ draft: 1 }, { display_text: 'same words' }],
        skillActivations: [{ activationId: 'act-review', skillName: 'review' }],
        attachments,
      },
      content: [review, text('same words'), text('same words')],
    },
    { id: direct.prompt_id, origin: { kind: 'user', inTurn: true }, content: [text('directly')] },
    { id: 'last', origin: { kind: 'user' }, content: [text('last')] },
  ]);
};
it('messages sent into the running turn reach the model next, ahead of the waiting ones', testBody1);

it('a message that is no longer waiting cannot be sent into the running turn, and the others keep waiting', async () => {
  const command = heldCommand();
  await open(command.services);
  model().script(bash('sleep'), say('One.'), say('A.'), say('B.'));
  submit('active');
  await command.started;
  submit('a');
  submit('b');

  await expect(loop().steer(['a', 'missing'])).rejects.toMatchObject({ code: 'prompt.not_found' });
  expect(waiting()).toEqual(['a', 'b']);
  submit('withdrawn');
  const steering = loop().steer(['withdrawn', 'b']);
  expect(loop().cancel({ promptId: 'withdrawn' })).toBe(true);
  await expect(steering).rejects.toMatchObject({ code: 'prompt.not_found' });
  expect(waiting()).toEqual(['a', 'b']);
  expect(told('steered')).toEqual([]);
  command.finish();
  await loop().settled();
  expect(asked()).toEqual([['active'], [], ['a'], ['b']]);
});

const testBody2 = async () => {
  await open();
  const answering = deferred();
  const calling = deferred();
  const interrupted: unknown[] = [];
  subscribeLegacyTurnEvents(session.get(IEventBus), {
    agentId: 'main',
    onEvent: (event) => {
      if (event.type === 'assistant.delta') answering.resolve();
      if (event.type === 'tool.call.delta') calling.resolve();
      if (event.type === 'turn.step.interrupted') interrupted.push(event.reason);
    },
  });
  model().script(held('answer', reply(say('So far'), say(' and the rest')), 1), held('call', bash('git status'), 1), say('Done.'));
  submit('active');
  await answering.promise;
  await session.rpc.steer({ input: [text('change of plan')] });
  await calling.promise;
  expect(asked()[1]).toEqual(['change of plan']);
  expect(model().request(1).texts('assistant')).toEqual(['So far']);

  const { id } = loop().sendNow({ role: 'user', content: [text('and one more')], attributes: {} });
  expect(told('steered').at(-1)).toMatchObject({ promptIds: [id] });
  model().hold('call').release();
  await loop().settled();
  expect(model().requests('main').map(({ state }) => state)).toEqual(['aborted', 'finished', 'finished']);
  expect(asked()[2]).toEqual(['and one more']);
  expect(told('completed').at(-1)).toMatchObject({ promptId: id, reason: 'completed' });
};
it('a message sent into the running turn cuts the answer short, but not a tool call', testBody2);

it('stopping the turn keeps the messages the model has not seen yet', async () => {
  const command = heldCommand();
  await open(command.services);
  model().script(bash('sleep'), held('both', say('Both.')), say('Later.'));
  submit('active');
  await command.started;
  submit('one');
  submit('two');
  await loop().steer(['one', 'two']);
  expect(loop().cancel()).toBe(true);
  command.finish();
  await model().hold('both').reached();
  expect(asked()[1]?.at(-1)).toBe('onetwo');
  expect(asked()[1]?.[0]).toContain('interrupted by the user');
  expect(told('aborted').map(({ promptId }) => promptId)).toEqual(['active', 'one', 'two']);

  submit('later');
  expect(loop().cancel()).toBe(true);
  await loop().settled();
  expect(asked()[2]?.at(-1)).toBe('later');
  expect(told('aborted').at(-1)?.promptId).toMatch(/^msg_/);
  expect(told('completed').at(-1)).toMatchObject({ promptId: 'later', reason: 'completed' });
});

const testBody3 = async () => {
  const checking = deferred();
  const checked = deferred();
  const checks = [
    () => Promise.resolve([{ action: 'block' as const, reason: 'Not now.' }]),
    () => Promise.resolve([{ action: 'block' as const, reason: 'Not now.' }]),
    async () => {
      checking.resolve();
      await checked.promise;
      return [{ action: 'allow' as const, message: 'from the hook' }];
    },
  ];
  await open(externalHookServices({
    trigger: (event) => Promise.resolve((event === 'UserPromptSubmit' ? checks.shift()?.() : undefined) ?? []),
    triggerBlock: (): Promise<HookBlockDecision | undefined> => Promise.resolve(undefined),
    fireAndForgetTrigger: () => Promise.resolve([]),
  }));
  submit('refused', { content: [text('<system>Image compressed to fit model limits: 800x600</system>look at this')] });
  await loop().settled();
  const direct = await session.rpc.steer({ input: [text('refused too')] });
  expect(direct).toMatchObject({ prompt_id: expect.any(String), steered: false });
  await loop().settled();
  expect(told('completed').map(({ promptId, reason }) => [promptId, reason])).toEqual([['refused', 'blocked'], [direct.prompt_id, 'blocked']]);

  model().script(say('Done.'));
  submit('checked', { content: [review, text('checked')], origin: withSkill });
  await checking.promise;
  expect(waiting()).toEqual(['checked']);
  expect(loop().snapshot().activePromptId).toBeUndefined();
  checked.resolve();
  await loop().settled();
  expect(waiting()).toEqual([]);
  expect(asked()).toHaveLength(1);
  expect(asked()[0]!.join('')).toMatch(/from the hook[^]*<skill>review<\/skill>checked$/);
  expect(told('started').map(({ promptId }) => promptId)).toEqual(['checked']);
};
it('a message the prompt hook refuses never reaches the model', testBody3);

it('images are checked against what the model accepts, also in messages sent into the running turn', async () => {
  const command = heldCommand();
  await open(command.services);
  session.configure({ modelCapabilities: { image_in: true, video_in: false, tool_use: true, thinking: false, maxContextSize: 1_000_000 } });
  const png = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==', 'base64');
  const file = await session.get(IFileService).save(Readable.from([png]), 'pic.png', { mimeType: 'image/png' });
  const image = (url: string): ContentPart => ({ type: 'image_url', imageUrl: { url } });
  const data = (type: string, bytes: Buffer) => image(`data:${type};base64,${bytes.toString('base64')}`);
  const heic = Buffer.from([0, 0, 0, 0x18, 0x66, 0x74, 0x79, 0x70, 0x68, 0x65, 0x69, 0x63]);
  model().script(bash('sleep'), say('Seen.'));
  submit('active', { content: [data('image/heic', heic), data('image/x-icon', Buffer.from([1, 2, 3]))] });
  await command.started;
  submit('steered', { content: [data('image/x-icon', Buffer.from([4, 5, 6])), image(`kimi-file://${file.id}`)] });
  await loop().steer(['steered']);
  command.finish();
  await loop().settled();
  const omitted = { type: 'text', text: expect.stringContaining('[Image omitted: unsupported image format image/x-icon.') };
  const sent = { type: 'image', url: expect.stringMatching(/^ms:/) };
  expect(model().requests('main').at(-1)!.view.messages.filter(({ role }) => role === 'user').map(({ parts }) => parts)).toMatchObject([
    [sent, omitted],
    [omitted, { type: 'text', text: '<image name="pic.png">' }, sent, { type: 'text', text: '</image>' }],
  ]);
  expect(model().uploads()).toHaveLength(2);
});

it('[L0:core.first-turn] finishes a first turn and carries the exchange into the next model request', async () => {
  const agent = await openTestAgent();
  try {
    agent.mockNextResponse({ type: 'text', text: 'Hello from the agent.' });
    agent.mockNextResponse({ type: 'text', text: 'I remember.' });

    for (const question of ['Hello', 'Do you remember?']) {
      await agent.rpc.prompt({ input: [{ type: 'text', text: question }] });
      expect(await agent.untilTurnEnd()).toContainEqual(expect.objectContaining({
        event: 'turn.ended',
        args: expect.objectContaining({ reason: 'completed' }),
      }));
    }
    expect(agent.llmCalls).toHaveLength(2);
    expect(agent.llmCalls[1]?.history).toMatchObject([
      { role: 'user', content: [{ type: 'text', text: 'Hello' }] },
      { role: 'assistant', content: [{ type: 'text', text: 'Hello from the agent.' }] },
      { role: 'user', content: [{ type: 'text', text: 'Do you remember?' }] },
    ]);
  } finally {
    await agent.dispose();
  }
});

for (const kind of ['user steer', 'background notify'] as const) {
  it(`${kind} during a tool call passes core prompt.notified through and uses the shared steer channel`, async () => {
    const command = heldCommand();
    await open(command.services);
    const bus = session.get(IEventBus);
    const coreEvents: Array<{ type: string; promptId?: string }> = [];
    const steered: PromptSteered[] = [];
    const subscription = bus.subscribe(CoreLoopEvent, ({ event }) => {
      if (event.type === 'prompt.notified') coreEvents.push({ type: event.type, promptId: event.message.attributes?.promptId });
      else if (event.type === 'prompt.steered') coreEvents.push({ type: event.type, promptId: event.promptIds[0] });
    });
    bus.subscribe(PromptSteered, (event) => steered.push(event));
    let steerSignal: AbortSignal | undefined;
    session.get(IAgentToolExecutorService).registerHook({
      starting: (context) => {
        if (context.call.name === 'Bash') steerSignal = context.context.steerSignal;
      },
    });
    model().script(bash('sleep'), say('Done.'));
    submit('active');
    await command.started;
    expect(loop().snapshot().turn).toMatchObject({ step: 1, phase: 'tool_call' });
    expect(steerSignal?.aborted).toBe(false);

    const messageText = kind === 'user steer' ? 'Change of plan.' : 'The build completed.';
    const content = [text(messageText)];
    const origin: PromptOrigin = kind === 'user steer'
      ? user()
      : { kind: 'task', taskId: 'task-1', status: 'completed', notificationId: 'task:task-1:completed' };
    const input = { role: 'user' as const, content, attributes: { promptId: 'incoming', origin } };
    const { id } = kind === 'user steer' ? loop().sendNow(input) : loop().notify(input);

    expect(id).toBe('incoming');
    expect(coreEvents).toEqual([{ type: 'prompt.notified', promptId: id }]);
    expect(steered).toMatchObject([{ activePromptId: 'active', promptIds: [id], messageId: id, content }]);
    expect(steerSignal?.aborted).toBe(true);
    expect(loop().promptSnapshot(id)?.state).toBe('steered');

    command.finish();
    await loop().settled();
    expect(asked()).toEqual([['active'], [messageText]]);
    expect(loop().promptSnapshot(id)?.state).toBe('completed');
    expect((await session.persistedWireRecords()).filter(({ type }) => type === 'prompt.steered')).toMatchObject([
      { activePromptId: 'active', promptIds: [id], messageId: id, content },
    ]);
    subscription.dispose();
  });
}

it('a background command finishing during a running turn passes core prompt.notified through and records prompt.steered', async () => {
  const commands = backgroundCommands();
  await open(commands.services);
  model().script(inBackground('build'), say('Started.'));
  submit('start');
  await loop().settled();
  const [task] = await session.rpc.getTasks({ activeOnly: true });
  const noticeId = `task:${task!.taskId}:completed`;

  const coreEvents: Array<{ type: string; promptId?: string }> = [];
  const subscription = session.get(IEventBus).subscribe(CoreLoopEvent, ({ event }) => {
    if (event.type === 'prompt.notified') coreEvents.push({ type: event.type, promptId: event.message.attributes?.promptId });
    else if (event.type === 'prompt.steered') coreEvents.push({ type: event.type, promptId: event.promptIds[0] });
  });
  model().script(held('answer', say('Working.')), say('The build is done.'));
  submit('active');
  await model().hold('answer').reached();
  expect(loop().snapshot().turn?.step).toBe(1);

  commands.finish('build', 0);
  await waitForAssertion(() => expect(loop().promptSnapshot(noticeId)?.state).toBe('steered'), WAIT);
  expect(coreEvents).toEqual([{ type: 'prompt.notified', promptId: noticeId }]);
  expect(told('steered').filter(({ promptIds }) => promptIds?.includes(noticeId))).toMatchObject([
    { activePromptId: 'active', promptIds: [noticeId], messageId: noticeId },
  ]);

  model().hold('answer').release();
  await loop().settled();
  expect(heardOf()).toEqual(['build completed']);
  expect(loop().promptSnapshot(noticeId)?.state).toBe('completed');
  expect((await session.persistedWireRecords()).filter(({ type }) => type === 'prompt.steered')).toMatchObject([
    { activePromptId: 'active', promptIds: [noticeId], messageId: noticeId },
  ]);
  subscription.dispose();
});
