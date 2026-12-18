import { once } from 'node:events';
import { existsSync } from 'node:fs';
import { readdir, readFile } from 'node:fs/promises';
import { join } from 'node:path';

import { describe, expect } from 'bun:test';
import { poll } from '@moonshot-ai/testkit/bun';
import { deferred, solidPng, type TestHome } from '@moonshot-ai/testkit/fixtures';
import { agent, bash, call, held, httpError, say, streamError, think, withUsage } from '@moonshot-ai/testkit/model';

import { scenarioTest } from './support/scenario';

const test = scenarioTest();
const manualDefaultTest = scenarioTest({ config: { defaultPermissionMode: 'manual' } });
const visionTest = scenarioTest({
  provider: 'openai',
  config: {
    models: {
      testkit: {
        provider: 'testkit',
        model: 'testkit-model',
        maxContextSize: 262_144,
        capabilities: ['thinking', 'image_in'],
      },
    },
  },
});

function isMainTurnEnd(frame: Record<string, unknown>, sessionId: string): boolean {
  return frame['type'] === 'turn.ended' && frame['session_id'] === sessionId;
}

function turnContinuation(frame: Record<string, unknown>): unknown {
  return (frame['turn'] as { readonly continuation?: unknown } | undefined)?.continuation;
}

function turnEndHasContinuation(frame: Record<string, unknown>, sessionId: string, continuation: string): boolean {
  return isMainTurnEnd(frame, sessionId) && turnContinuation(frame) === continuation;
}

describe('conversation over KAP', () => {
  test('streams a reply live and persists the same turns', async ({ kap, model }) => {
    model.script(think('pondering', say(['Hel', 'lo'])));
    const socket = await kap.connect();
    const session = await kap.createSession();
    await socket.subscribe(session.id);

    await kap.prompt(session.id, 'hi');
    await kap.waitIdle(session.id);
    const turnEnd = await socket.waitFor((frame) => frame.type === 'turn.ended' && frame['session_id'] === session.id);

    const persisted = await kap.turns(session.id);
    expect(socket.turns(session.id)).toEqual(persisted);
    expect(persisted).toHaveLength(1);
    expect(persisted[0]).toMatchObject({ status: 'ended', outcome: 'completed', continuation: 'none' });
    expect(turnContinuation(turnEnd)).toBe('none');
    expect(persisted[0]?.items.map((item) => [item.type, item['text']])).toEqual([
      ['user_message', 'hi'],
      ['reasoning', 'pondering'],
      ['assistant_message', 'Hello'],
    ]);
    expect(model.request(0)).toMatchObject({ lane: 'main', firstUserText: 'hi', metadata: { agentRole: 'main', stepReason: 'turn_start' } });
  });

  test('runs a tool call and sends its result back to the model', async ({ kap, model }) => {
    model.script(bash('echo testkit-ok'), say('done'));
    const session = await kap.createSession();

    await kap.prompt(session.id, 'run it');
    await kap.waitIdle(session.id);

    const followUp = model.request(1);
    expect(followUp.metadata).toMatchObject({ stepReason: 'tool_results' });
    expect(followUp.view.messages.find((message) => message.role === 'tool')).toMatchObject({
      callId: model.callId(0, 0),
      text: expect.stringContaining('testkit-ok'),
    });
    const [turn] = await kap.turns(session.id);
    expect(turn?.items.find((item) => item.type === 'tool_call')).toMatchObject({
      item_id: model.callId(0, 0),
      name: 'Bash',
      outcome: 'completed',
      output: expect.stringContaining('testkit-ok'),
    });
  });

  test('returns invalid tool arguments as a failed tool result and continues with cache prefix intact', async ({ kap, model }) => {
    model.script(
      withUsage({ input: 2, output: 1 }, call('Bash', {}, { rawArguments: '{"command":', text: 'I will call Bash' })),
      withUsage({ input: 4, output: 3 }, bash('echo testkit-ok')),
      withUsage({ input: 6, output: 2 }, say('done')),
    );
    const session = await kap.createSession();

    await kap.prompt(session.id, 'run it');
    await kap.waitIdle(session.id);

    expect(model.requests('main')).toHaveLength(3);
    expect(model.request(1).view.system).not.toContain('not executed');
    const secondRequestMessages = JSON.stringify(model.request(1).view.messages);
    expect(secondRequestMessages).toContain('Invalid args for tool');
    expect(secondRequestMessages).toContain('Received arguments:');
    const [turn] = await kap.turns(session.id);
    expect(turn).toMatchObject({ status: 'ended', outcome: 'completed' });
    const toolCalls = turn?.items.filter((item) => item.type === 'tool_call') ?? [];
    expect(toolCalls).toHaveLength(2);
    expect(toolCalls[0]?.['error']).toContain('Received arguments:\n{"command":');
    expect(toolCalls[0]).toMatchObject({
      name: 'Bash',
      outcome: 'failed',
      error: expect.stringContaining('Invalid args for tool "Bash"'),
    });
    expect(toolCalls[1]).toMatchObject({ name: 'Bash', outcome: 'completed', output: 'testkit-ok\n' });
    const assistantText = turn?.items
      .filter((item) => item.type === 'assistant_message')
      .map((item) => item['text'])
      .join('') ?? '';
    expect(assistantText).toContain('I will call Bash');
    expect(assistantText).toContain('done');
    const steps = (turn?.['steps'] ?? []) as readonly { usage?: Record<string, unknown> }[];
    const usages = steps.flatMap((step) => step.usage === undefined ? [] : [step.usage]);
    expect(usages).toMatchObject([
      { input_other: 2, output: 1 },
      { input_other: 4, output: 3 },
      { input_other: 6, output: 2 },
    ]);
  });

  test('waits for approval in manual mode, shows it on the tool item and the session, and runs the tool once approved', async ({ kap, model }) => {
    model.script(bash('printf approved-run'), say('done'));
    const session = await kap.createSession();

    await kap.prompt(session.id, 'run it', { permissionMode: 'manual' });
    const interaction = await kap.waitForInteraction(session.id);
    expect(interaction).toMatchObject({ kind: 'approval', tool_call_id: model.callId(0, 0), request: { tool_name: 'Bash' } });
    expect(model.requests()).toHaveLength(1);

    await kap.answer(session.id, interaction.interaction_id, { kind: 'approval', decision: 'approved' });
    await kap.waitIdle(session.id);
    expect(model.request(1).view.messages.at(-1)).toMatchObject({
      role: 'tool',
      text: expect.stringContaining('approved-run'),
    });
  });

  test('tells the model when the user rejects a tool call', async ({ kap, model }) => {
    model.script(bash('printf never'), say('understood'));
    const session = await kap.createSession();

    await kap.prompt(session.id, 'run it', { permissionMode: 'manual' });
    const answered: string[] = [];
    await kap.waitIdle(session.id, {
      onInteraction: async (interaction) => {
        answered.push(interaction.kind);
        await kap.answer(session.id, interaction.interaction_id, { kind: 'approval', decision: 'rejected', feedback: 'not now' });
      },
    });

    expect(answered).toEqual(['approval']);
    const result = model.request(1).view.messages.at(-1);
    expect(result?.role).toBe('tool');
    expect(result?.text).not.toContain('never');
    expect(result?.text).toContain('not now');
  });

  test('queues a prompt sent while the model is still replying', async ({ kap, model }) => {
    model.script(held('first-reply', say('first answer')), say('second answer'));
    const socket = await kap.connect();
    const session = await kap.createSession();
    await socket.subscribe(session.id);

    await kap.prompt(session.id, 'one');
    await model.hold('first-reply').reached();
    const queued = await kap.prompt(session.id, 'two');
    expect(queued.status).toBe('queued');
    model.hold('first-reply').release();
    await kap.waitIdle(session.id);
    await socket.waitFor((frame) => turnEndHasContinuation(frame, session.id, 'none'));

    expect(model.request(1)).toMatchObject({ firstUserText: 'one', userTextsSinceReply: ['two'] });
    const turns = await kap.turns(session.id);
    expect(turns.map((turn) => turn['continuation'])).toEqual(['turn', 'none']);
    expect(
      socket.conversation(session.id)
        .filter((frame) => isMainTurnEnd(frame, session.id))
        .map((frame) => turnContinuation(frame)),
    ).toEqual(['turn', 'none']);
    expect(turns.map((turn) => turn.items.filter((item) => item.type === 'assistant_message').map((item) => item['text']))).toEqual([
      ['first answer'],
      ['second answer'],
    ]);
  });

  test('cancels a turn while the model request is in flight', async ({ kap, model }) => {
    model.script(held('slow', say('never sent')));
    const session = await kap.createSession();

    await kap.prompt(session.id, 'wait for it');
    await model.hold('slow').reached();
    await expect(kap.cancel(session.id)).resolves.toEqual({ cancelled: true });
    const idle = await kap.waitIdle(session.id);

    expect(idle.last_turn_outcome).toBe('interrupted');
    await poll(() => expect(model.request(0).state).toBe('aborted'));
  });

  test('cancels a request while its script is preparing a reply and starts the next turn', async ({ kap, model }) => {
    const entered = deferred<AbortSignal>();
    model.script(async (_request, { signal }) => {
      entered.resolve(signal);
      await once(signal, 'abort');
      return say('late reply');
    }, say('next answer'));
    const session = await kap.createSession();
    await kap.prompt(session.id, 'wait');
    const signal = await entered.promise;
    expect(signal).toBeInstanceOf(AbortSignal);
    const aborted = once(signal, 'abort');
    await expect(kap.cancel(session.id)).resolves.toEqual({ cancelled: true });
    await aborted;
    expect((await kap.waitIdle(session.id)).last_turn_outcome).toBe('interrupted');
    await poll(() => expect(model.request(0).state).toBe('aborted'));
    expect(model.request(0).step).toBeNull();

    await kap.prompt(session.id, 'continue');
    await kap.waitIdle(session.id);
    const [interrupted, next] = await kap.turns(session.id);
    expect(interrupted?.items.filter((item) => item.type === 'assistant_message')).toEqual([]);
    expect(next?.items.at(-1)).toMatchObject({ type: 'assistant_message', text: 'next answer' });
  });

  test('steering after a visible chunk aborts the active model stream', async ({ kap, model }) => {
    const entered = deferred<AbortSignal>();
    model.script((_request, { signal }) => {
      entered.resolve(signal);
      return held('after-text', say(['partial answer', 'discarded text']), 1);
    }, say('answer after steering'));
    const session = await kap.createSession();
    const socket = await kap.connect();
    await socket.subscribe(session.id);
    await kap.prompt(session.id, 'initial prompt');
    await model.hold('after-text').reached();
    const firstItem = await socket.waitFor((frame) => frame.type === 'item.started');
    expect(firstItem['item']).toMatchObject({ type: 'assistant_message', text: 'partial answer' });
    const aborted = once(await entered.promise, 'abort');
    await kap.steer(session.id, 'change direction');
    await aborted;
    await kap.waitIdle(session.id);

    expect(model.requests('main').map((request) => request.state)).toEqual(['aborted', 'finished']);
    const turns = await kap.turns(session.id);
    const answers = turns.flatMap((turn) => turn.items.filter((item) => item.type === 'assistant_message').map((item) => item['text']));
    expect(answers).toContain('answer after steering');
    expect(answers.join('')).not.toContain('discarded text');
  });

  test('retries a retryable model error and shows the retry on the turn', async ({ kap, model }) => {
    model.script(httpError(503, { message: 'testkit overload' }), say('recovered'));
    const socket = await kap.connect();
    const session = await kap.createSession();
    await socket.subscribe(session.id);

    const turnStart = socket.mark();
    await kap.prompt(session.id, 'hello');
    await kap.waitIdle(session.id);
    await socket.waitFor((frame) => isMainTurnEnd(frame, session.id), { after: turnStart });

    expect(model.requests('main')).toHaveLength(2);
    const retries = socket.frames.filter((frame) => frame.type === 'turn.updated' && frame['retry'] !== undefined);
    expect(retries.length).toBeGreaterThan(0);
    const [turn] = await kap.turns(session.id);
    expect(turn).toMatchObject({ outcome: 'completed' });
    expect(turn).not.toHaveProperty('retry');
    expect(turn?.items.at(-1)).toMatchObject({ type: 'assistant_message', text: 'recovered' });
  });

  test('fails the turn on a model error that cannot be retried', async ({ kap, model }) => {
    model.script(httpError(400, { message: 'testkit rejects this request' }));
    const session = await kap.createSession();

    await kap.prompt(session.id, 'hello');
    const idle = await kap.waitIdle(session.id);

    expect(idle.last_turn_outcome).toBe('failed');
    expect(model.requests()).toHaveLength(1);
    const [turn] = await kap.turns(session.id);
    expect(turn).toMatchObject({ outcome: 'failed' });
    expect(JSON.stringify(turn?.['error'])).toContain('testkit rejects this request');
  });

  test('keeps the conversation across a server restart', async ({ kap, model }) => {
    model.script(say('first answer'), say('second answer'));
    const session = await kap.createSession();
    await kap.prompt(session.id, 'one');
    await kap.waitIdle(session.id);

    await kap.restart();
    expect(await kap.turns(session.id)).toHaveLength(1);
    await kap.prompt(session.id, 'two');
    await kap.waitIdle(session.id);

    const history = model.request(1).view.messages.filter((message) => !message.text.startsWith('<system-reminder>'));
    expect(history.map((message) => [message.role, message.text])).toEqual([
      ['user', 'one'],
      ['assistant', 'first answer'],
      ['user', 'two'],
    ]);
    expect(await kap.turns(session.id)).toHaveLength(2);
  });

  test('orders agent settings with profile_revision', async ({ kap, model }) => {
    model.script(say('noted'));
    const session = await kap.createSession();
    const socket = await kap.connect();
    await socket.subscribe(session.id);
    const initial = await socket.waitFor((frame) => isMainAgentFrame(frame, session.id));
    const initialRevision = initial['profile_revision'];
    expect(initial['permission_mode']).toBe('yolo');
    expect(initialRevision).toEqual(expect.any(Number));

    await kap.rest.post(`/api/v1/sessions/${session.id}/profile`, {
      agent_config: { permission_mode: 'manual' },
    });
    const pushed = await socket.waitFor((frame) =>
      isMainAgentStateFrame(frame, session.id, { permission_mode: 'manual' }),
    );
    expect(pushed['profile_revision']).toBeGreaterThan(initialRevision as number);

    await kap.prompt(session.id, 'one');
    const running = await socket.waitFor((frame) =>
      isMainAgentStateFrame(frame, session.id, { status: 'running' }),
    );
    expect(running['profile_revision']).toBe(pushed['profile_revision']);
    await kap.waitIdle(session.id);

    const secondSocket = await kap.connect();
    await secondSocket.subscribe(session.id);
    const snapshot = await secondSocket.waitFor((frame) => isMainAgentFrame(frame, session.id));
    expect(snapshot['profile_revision']).toBe(pushed['profile_revision']);
    await secondSocket.close();
  });

  test('routes subagent requests to their own lane', async ({ kap, model }) => {
    model.script(agent({ prompt: 'inspect the workspace', description: 'scout' }), say('summary done'));
    model.lane('subagent').script(say('subagent findings'));
    const session = await kap.createSession();

    await kap.prompt(session.id, 'delegate it');
    await kap.waitIdle(session.id);

    const [subagentRequest] = model.requests('subagent');
    expect(subagentRequest?.metadata).toMatchObject({ agentRole: 'subagent' });
    expect(subagentRequest?.userTextsSinceReply.join('\n')).toContain('inspect the workspace');
    const toolResult = model.requests('main')[1]?.view.messages.find((message) => message.role === 'tool');
    expect(toolResult?.text).toContain('subagent findings');
  });

  manualDefaultTest('starts a side agent in the permission mode the main agent is using rather than the configured default', async ({ kap }) => {
    const session = await kap.createSession();
    await kap.rest.post(`/api/v1/sessions/${session.id}/profile`, { agent_config: { permission_mode: 'yolo' } });
    const side = await kap.rest.post<{ readonly agent_id: string }>(`/api/v1/sessions/${session.id}:btw`, {});
    const socket = await kap.connect();
    await socket.subscribe(session.id, { agentIds: [side.agent_id] });

    const frame = await socket.waitFor(
      (candidate) => candidate.type === 'agent' && candidate['session_id'] === session.id && candidate['agent_id'] === side.agent_id,
    );
    expect(frame['permission_mode']).toBe('yolo');
  });

  visionTest('labels pasted and steered images with their session paths without persisting the labels in KAP user messages', async ({ kap, model }) => {
    const png1 = solidPng(1, 1, [0x22, 0x66, 0xcc, 0xff]);
    const png2 = solidPng(1, 1, [0xcc, 0x55, 0x22, 0xff]);
    const entered = deferred<AbortSignal>();
    let firstPath = '';
    let secondPath = '';

    model.script(
      (request, { signal }) => {
        firstPath = labelPathOf(request.texts('user').join('\n'), 'paste-1.png') ?? firstPath;
        entered.resolve(signal);
        return held('before-steer-image', say(['inspecting', 'discarded']), 1);
      },
      (request) => {
        const text = request.texts('user').join('\n');
        firstPath = labelPathOf(text, 'paste-1.png') ?? firstPath;
        secondPath = labelPathOf(text, 'steer-2.png') ?? secondPath;
        return say('copied both images');
      },
    );

    const socket = await kap.connect();
    const session = await kap.createSession();
    await socket.subscribe(session.id);

    const uploaded1 = await uploadImageFile(kap.origin, kap.token, png1, 'paste-1.png');
    await kap.prompt(session.id, [
      { type: 'text', text: 'copy pasted image' },
      {
        type: 'image',
        source: { kind: 'session_media', file_id: uploaded1.id },
        name: 'paste-1.png',
      },
    ]);
    await model.hold('before-steer-image').reached();
    await socket.waitFor(
      (frame) => frame.type === 'item.started' && itemTypeOf(frame) === 'assistant_message',
    );
    expect(firstPath).not.toBe('');
    expect(model.request(0).rawBody).toContain('image_url');

    const aborted = once(await entered.promise, 'abort');
    const uploaded2 = await uploadImageFile(kap.origin, kap.token, png2, 'steer-2.png');
    await kap.steer(session.id, [
      { type: 'text', text: 'also copy steered image' },
      {
        type: 'image',
        source: { kind: 'session_media', file_id: uploaded2.id },
        name: 'steer-2.png',
      },
    ]);
    await aborted;
    await kap.waitIdle(session.id);

    expect(secondPath).not.toBe('');
    expect(model.request(1).rawBody.match(/"type"\s*:\s*"image_url"/g)).toHaveLength(2);
    expect((await readFile(firstPath)).equals(png1)).toBe(true);
    expect((await readFile(secondPath)).equals(png2)).toBe(true);

    const turns = await kap.turns(session.id);
    const userItems = turns.flatMap((turn) => turn.items.filter((item) => item.type === 'user_message'));
    expect(JSON.stringify(userItems)).not.toContain(firstPath);
    expect(JSON.stringify(userItems)).not.toContain(secondPath);
    const wsUserItems = socket.frames.filter((frame) => itemTypeOf(frame) === 'user_message');
    expect(JSON.stringify(wsUserItems)).not.toContain(firstPath);
    expect(JSON.stringify(wsUserItems)).not.toContain(secondPath);
  });
  test('keeps live step ids unified with wire step.begin across 429, 503 and 400 recovery retries without synthetic error closures', async ({ kap, model }) => {
    model.script(
      streamError(say('partial-429'), { status: 429, message: 'temporary upstream busy', retryAfterMs: 1 }),
      say('recovered from 429'),
      httpError(503, { message: 'temporary upstream unavailable', retryAfterMs: 1 }),
      say('recovered from 503'),
      bash(printLine('before-structure-error'), { id: 'call_before_structure' }),
      httpError(400, { message: 'text content blocks must be non-empty' }),
      say('recovered from 400 structure'),
    );
    const socket = await kap.connect();
    const session = await kap.createSession();
    await socket.subscribe(session.id);

    const runRetryTurn = async (text: string) => {
      const mark = socket.mark();
      await kap.prompt(session.id, text);
      expect((await kap.waitIdle(session.id)).last_turn_outcome).toBe('completed');
      const frames = socket.frames.slice(mark);
      const failedStepUpdates = countFailedStepUpdates(frames);
      const removed = frames.findIndex((frame) => frame.type === 'item.removed');
      const retry = frames.findIndex(isRetryUpdate);
      const restarted = findRestartedAssistantIndex(frames, removed);
      return { failedStepUpdates, removed, retry, restarted };
    };

    const turn429 = await runRetryTurn('trigger 429');
    expect(turn429.failedStepUpdates).toBe(0);
    expect(turn429.removed).toBeGreaterThanOrEqual(0);
    expect(turn429.retry).toBeGreaterThan(turn429.removed);
    expect(turn429.restarted).toBeGreaterThan(turn429.retry);

    const turn503 = await runRetryTurn('trigger 503');
    expect(turn503.failedStepUpdates).toBe(0);
    expect(turn503.removed).toBe(-1);
    expect(turn503.retry).toBeGreaterThanOrEqual(0);
    expect(turn503.restarted).toBeGreaterThan(turn503.retry);

    const turn400 = await runRetryTurn('trigger 400 structure');
    expect(turn400.failedStepUpdates).toBe(0);
    expect(turn400.retry).toBe(-1);
    expect(model.requests('main')).toHaveLength(7);

    const wire = await readMainWireRecords(kap.home, session.id);
    const loopEvents = wire
      .filter((record) => record['type'] === 'context.append_loop_event')
      .map((record) => record['event'] as Record<string, unknown>);
    const begins = loopEvents.filter((event) => event['type'] === 'step.begin');
    const ends = loopEvents.filter((event) => event['type'] === 'step.end');
    expect(begins).toHaveLength(4);
    expect(ends).toHaveLength(4);
    expect(ends.filter((event) => event['finishReason'] === 'error')).toEqual([]);

    const wireStepIds = new Set(begins.map((event) => String(event['uuid'])));
    const liveStepIds = liveAssistantStepIds(socket.frames, session.id);
    expect(liveStepIds.length).toBeGreaterThanOrEqual(3);
    for (const stepId of liveStepIds) expect(wireStepIds.has(stepId)).toBe(true);
  });

  test('retries a mid-stream failure after a partial tool call without executing it or leaking it into wire', async ({ kap, model }) => {
    model.script(
      streamError(call('Write', { path: 'never-written.txt', content: 'never' }, { id: 'call_partial_never_ran' }), {
        status: 400,
        message: 'mid-stream failure',
      }),
      say('recovered after stream failure'),
    );
    const session = await kap.createSession();

    await kap.prompt(session.id, 'start a write that breaks mid-stream');
    expect((await kap.waitIdle(session.id)).last_turn_outcome).toBe('completed');

    expect(model.requests('main')).toHaveLength(2);
    expect(model.request(1).view.messages).toEqual(model.request(0).view.messages);
    expect(existsSync(join(kap.home.workspace, 'never-written.txt'))).toBe(false);

    const wire = await readMainWireRecords(kap.home, session.id);
    const loopEvents = wire
      .filter((record) => record['type'] === 'context.append_loop_event')
      .map((record) => record['event'] as Record<string, unknown>);
    expect(loopEvents.filter((event) => event['type'] === 'step.begin')).toHaveLength(1);
    expect(loopEvents.filter((event) => event['type'] === 'step.end')).toHaveLength(1);
    expect(loopEvents.filter(isErrorStepEnd)).toEqual([]);
    expect(loopEvents.filter((event) => event['type'] === 'tool.call')).toEqual([]);
    expect(JSON.stringify(wire)).not.toContain('call_partial_never_ran');
  });

  test('persists turn.ended before deferred token counting records and prompt.completed', async ({ kap, model }) => {
    model.script(withUsage({ input: 64, output: 12 }, say('counted answer')));
    const session = await kap.createSession();
    await kap.prompt(session.id, 'count this turn');
    await kap.waitIdle(session.id);

    const wire = await readMainWireRecords(kap.home, session.id);
    const types = wire.map((record) => String(record['type']));
    const turnEnded = types.indexOf('turn.ended');
    const tokenRecorded = types.indexOf('token_counting.turn_recorded');
    const promptCompleted = types.indexOf('prompt.completed');
    expect(turnEnded).toBeGreaterThanOrEqual(0);
    expect(tokenRecorded).toBeGreaterThan(turnEnded);
    expect(promptCompleted).toBeGreaterThan(tokenRecorded);
    expect(types.slice(turnEnded, promptCompleted + 1)).toEqual(['turn.ended', 'token_counting.turn_recorded', 'prompt.completed']);
  });

  test('replays identical turns after compaction, undo, fork and a server restart', async ({ kap, model }) => {
    model.script(
      withUsage({ input: 80, output: 12 }, say('first answer')),
      withUsage({ input: 90, output: 12 }, say('second answer')),
      withUsage({ input: 100, output: 12 }, say('replacement second answer')),
      withUsage({ input: 60, output: 8 }, say('forked answer')),
    );
    model.lane('compaction').script(withUsage({ input: 120, output: 30 }, say('summary of first answer')));
    const session = await kap.createSession();

    await kap.prompt(session.id, 'first question');
    await kap.waitIdle(session.id);
    await kap.compact(session.id);
    await kap.waitIdle(session.id);
    await kap.prompt(session.id, 'second question');
    await kap.waitIdle(session.id);

    const secondTurn = findSecondAgentTurn(await kap.turns(session.id));
    await kap.undo(session.id, secondTurn.turn_id);
    await kap.prompt(session.id, 'replacement second question');
    await kap.waitIdle(session.id);

    const forked = await kap.fork(session.id, { turn_index: 0, title: 'fork at first turn' });
    await kap.prompt(forked.id, 'forked follow up');
    await kap.waitIdle(forked.id);

    const beforeRestart = await kap.turns(session.id);
    const forkedBeforeRestart = await kap.turns(forked.id);
    await kap.restart();

    expect(await kap.turns(session.id)).toEqual(beforeRestart);
    expect(await kap.turns(forked.id)).toEqual(forkedBeforeRestart);
  });
});

function isMainAgentFrame(frame: Record<string, unknown>, sessionId: string): boolean {
  return (
    frame['type'] === 'agent' &&
    frame['session_id'] === sessionId &&
    frame['agent_id'] === 'main'
  );
}

function isMainAgentStateFrame(
  frame: Record<string, unknown>,
  sessionId: string,
  fields: Readonly<Record<string, unknown>>,
): boolean {
  return (
    isMainAgentFrame(frame, sessionId) &&
    Object.entries(fields).every(([key, value]) => frame[key] === value)
  );
}

function labelPathOf(text: string, name: string): string | undefined {
  return new RegExp(`<image name="${name}" path="([^"]+)">`).exec(text)?.[1];
}

function itemTypeOf(frame: Record<string, unknown>): string | undefined {
  const item = frame['item'];
  if (typeof item !== 'object' || item === null) return undefined;
  const type = (item as { readonly type?: unknown }).type;
  return typeof type === 'string' ? type : undefined;
}

async function uploadImageFile(
  origin: string,
  token: string,
  bytes: Buffer,
  name: string,
): Promise<{ readonly id: string }> {
  const form = new FormData();
  form.append('file', new Blob([new Uint8Array(bytes)], { type: 'image/png' }), name);
  const res = await fetch(`${origin}/api/v1/files`, {
    method: 'POST',
    headers: { authorization: `Bearer ${token}` },
    body: form,
  });
  const body = (await res.json()) as {
    readonly code: number;
    readonly data: { readonly id: string };
  };
  expect(body.code).toBe(0);
  return body.data;
}

function itemOf(frame: Record<string, unknown>): { readonly type?: unknown; readonly item_id?: unknown } | undefined {
  const item = frame['item'];
  return typeof item === 'object' && item !== null ? (item as { readonly type?: unknown; readonly item_id?: unknown }) : undefined;
}

function printLine(line: string): string {
  return `printf '%s\\n' '${line.trimEnd()}'`;
}

async function readMainWireRecords(home: TestHome, sessionId: string): Promise<readonly Record<string, unknown>[]> {
  const sessions = join(home.dataDir, 'sessions');
  for (const workspace of await readdir(sessions)) {
    const wire = join(sessions, workspace, sessionId, 'agents', 'main', 'wire.jsonl');
    if (!existsSync(wire)) continue;
    const text = (await readFile(wire, 'utf8')).trim();
    return text === '' ? [] : text.split('\n').map((line) => JSON.parse(line) as Record<string, unknown>);
  }
  return [];
}


function isRetryUpdate(frame: Record<string, unknown>): boolean {
  return frame['type'] === 'turn.updated' && frame['retry'] !== undefined;
}

function countFailedStepUpdates(frames: readonly Record<string, unknown>[]): number {
  return frames.filter((frame) => {
    const step = frame['step'] as { readonly outcome?: string; readonly status?: string } | undefined;
    return frame['type'] === 'turn.updated' && (step?.outcome === 'failed' || step?.status === 'failed');
  }).length;
}

function findRestartedAssistantIndex(frames: readonly Record<string, unknown>[], removed: number): number {
  return frames.findIndex(
    (frame, index) => index > removed && frame['type'] === 'item.started' && itemOf(frame)?.type === 'assistant_message',
  );
}

function liveAssistantStepIds(frames: readonly Record<string, unknown>[], sessionId: string): string[] {
  return frames
    .filter((frame) => {
      const type = itemOf(frame)?.type;
      return frame['type'] === 'item.started' && frame['session_id'] === sessionId && (type === 'assistant_message' || type === 'reasoning');
    })
    .map((frame) => String(itemOf(frame)?.item_id).split(':')[0] ?? '');
}

function isErrorStepEnd(event: Record<string, unknown>): boolean {
  return event['type'] === 'step.end' && event['finishReason'] === 'error';
}

function findSecondAgentTurn<T extends { readonly turn_id: string; readonly [key: string]: unknown }>(
  turns: readonly T[],
): T {
  const found = turns.find((turn) => turn['kind'] === 'agent' && turn['turn_number'] === 1);
  if (found === undefined) throw new Error('second agent turn not found');
  return found;
}
