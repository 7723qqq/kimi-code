import { mkdir, mkdtemp, readdir, readFile, realpath, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';

import { agent as subagent, batch, edit, held, say, write, type ScriptedStep } from '@moonshot-ai/testkit/model';
import { dirname, join, normalize } from 'pathe';
import { afterEach, beforeEach, expect, it } from 'bun:test';

import type { LoopRecordedEvent } from '#/agent/contextMemory/loopEventFold';
import { IAgentEnvironmentService } from '#/agent/environmentBinding/agentEnvironment';
import { IAgentLoopService } from '#/agent/loop/loop';
import { IAgentFileHistoryService, type FileHistoryChange } from '#/features/fileHistory/fileHistory';
import { HostFsError } from '#/os/interface/hostFsErrors';
import type { HookBlockDecision } from '#/features/externalHooks/internal/types';

import { createMapFs, stubPlanEnvironment } from '../../features/plan/stubs';
import { waitForAssertion } from '../../helpers/waitFor';
import {
  agentService,
  externalHookServices,
  homeDirServices,
  hostEnvironmentServices,
  openTestAgent,
  permissionModeServices,
  realHostServices,
  useTestkitModel,
  type TestAgentContext,
  type TestAgentInput,
} from '../../harness';

const model = useTestkitModel();

let root: string;
let session: TestAgentContext;

beforeEach(async () => {
  root = normalize(await realpath(await mkdtemp(join(tmpdir(), 'file-history-'))));
});

afterEach(async () => {
  await session.dispose();
  await rm(root, { recursive: true, force: true });
});

async function open(...inputs: TestAgentInput[]): Promise<void> {
  const home = join(root, 'home');
  session = await openTestAgent(
    homeDirServices(home),
    process.platform === 'win32' ? await realHostServices() : hostEnvironmentServices(home),
    permissionModeServices('yolo'),
    ...inputs,
    { model: model() },
  );
}

const inRoot = (name: string) => join(root, name);
const put = (name: string, content: string | Uint8Array) => writeFile(inRoot(name), content);

async function send(...steps: ScriptedStep[]): Promise<void> {
  model().script(...steps);
  await session.rpc.prompt({ input: [{ type: 'text', text: 'Next.' }] });
}

async function turn(...steps: ScriptedStep[]): Promise<void> {
  const ended = session.untilTurnEnd();
  await send(...steps, say('Done.'));
  await ended;
}

const history = () => session.get(IAgentFileHistoryService);
const contents = async (turnId: number, name: string) => {
  const [before, after] = await Promise.all([
    history().contentAt(turnId, inRoot(name)),
    history().contentAt(turnId, inRoot(name), 'end'),
  ]);
  return [before?.content, after?.content];
};
const modified = (name: string, additions: number, deletions: number): FileHistoryChange => ({ path: inRoot(name), status: 'modified', additions, deletions });
const added = (name: string, additions: number): FileHistoryChange => ({ path: inRoot(name), status: 'added', additions, deletions: 0 });

async function backups(): Promise<string[]> {
  const entries = await readdir(join(root, 'home', 'sessions'), { recursive: true, withFileTypes: true });
  return entries.filter((entry) => entry.isFile() && normalize(entry.parentPath).endsWith('/file-history')).map((entry) => join(entry.parentPath, entry.name));
}

const deleted = (name: string, deletions: number): FileHistoryChange => ({ path: inRoot(name), status: 'deleted', additions: 0, deletions });
const recorded = (...turnIds: number[]) => Promise.all(turnIds.map((turnId) => history().turnRecorded(turnId)));
const replace = (name: string, before: string, after: string) => edit({ path: inRoot(name), old_string: before, new_string: after });
const create = (name: string, content: string) => write({ path: inRoot(name), content });

async function turnThenOutside(change: () => Promise<unknown>, ...steps: ScriptedStep[]): Promise<void> {
  const ended = session.untilTurnEnd();
  await send(...steps, held('changed outside the tools', say('Done.')));
  await model().hold('changed outside the tools').reached();
  await change();
  model().hold('changed outside the tools').release();
  await ended;
}

const testBody1 = async () => {
  let block = false;
  await open(externalHookServices({
    trigger: (event) => Promise.resolve(block && event === 'UserPromptSubmit' ? [{ action: 'block', reason: 'Not now.' }] : []),
    triggerBlock: (): Promise<HookBlockDecision | undefined> => Promise.resolve(undefined),
    fireAndForgetTrigger: () => Promise.resolve([]),
  }));
  await put('notes.txt', 'alpha\nbeta\n');
  await put('same.txt', 'stable\n');
  await put('gone.txt', 'one\ntwo\n');

  await turnThenOutside(
    async () => {
      expect(await history().changes(0)).toEqual([added('fresh.txt', 3), modified('notes.txt', 1, 1)]);
      expect(await recorded(0)).toEqual([true]);
      await rm(inRoot('gone.txt'));
    },
    batch(
      replace('notes.txt', 'beta', 'gamma\nmore'),
      replace('same.txt', 'stable', 'moved'),
      replace('gone.txt', 'missing text', 'anything'),
      create('fresh.txt', 'one\ntwo\nthree\n'),
    ),
    batch(replace('notes.txt', 'gamma\nmore', 'delta'), replace('same.txt', 'moved', 'stable')),
  );
  const first = [added('fresh.txt', 3), deleted('gone.txt', 2), modified('notes.txt', 1, 1)];
  expect(await history().changes(0)).toEqual(first);
  expect(await contents(0, 'notes.txt')).toEqual(['alpha\nbeta\n', 'alpha\ndelta\n']);
  expect(await contents(0, 'same.txt')).toEqual(['stable\n', 'stable\n']);
  expect(await contents(0, 'fresh.txt')).toEqual([undefined, 'one\ntwo\nthree\n']);
  expect(await contents(0, 'gone.txt')).toEqual(['one\ntwo\n', undefined]);

  await put('notes.txt', 'alpha\ndelta\nby the user\n');
  await turn();
  block = true;
  await send();
  await session.get(IAgentLoopService).settled();
  session.newEvents();
  block = false;
  expect(await history().changes(1)).toEqual([]);
  expect(await history().changes(2)).toEqual([]);
  expect(await contents(0, 'notes.txt')).toEqual(['alpha\nbeta\n', 'alpha\ndelta\n']);
  expect(await contents(1, 'notes.txt')).toEqual([undefined, undefined]);

  model().lane('subagent').script(create('collected.txt', 'one\n'), say('Collected.'));
  await turn(subagent({ description: 'Collect', prompt: 'Collect the notes.' }), replace('notes.txt', 'by the user', 'by the model'));
  const last = [added('collected.txt', 1), modified('notes.txt', 1, 1)];
  expect(await history().changes(3)).toEqual(last);
  expect(await recorded(0, 1, 2, 3, 99)).toEqual([true, false, false, true, false]);

  const leftover = join(dirname((await backups())[0]!), 'leftover@v1');
  await writeFile(leftover, 'from a crash');
  const live = session;
  session = await live.resumeFromWire();
  await live.dispose();
  expect(await history().changes(0)).toEqual(first);
  expect(await history().changes(3)).toEqual(last);
  expect(await contents(3, 'notes.txt')).toEqual(['alpha\ndelta\nby the user\n', 'alpha\ndelta\nby the model\n']);
  await turn(replace('notes.txt', 'alpha', 'first'));
  expect(await history().changes(4)).toEqual([modified('notes.txt', 1, 1)]);
  expect(await recorded(0, 3, 4)).toEqual([true, true, true]);
  expect(await backups()).not.toContain(leftover);
};
it('each turn reports what it changed in the files, compared with how it found them', testBody1);

it('the last five turns that changed files stay available, and older copies leave the disk', async () => {
  await open();
  await put('old.txt', 'v1\n');
  await put('shared.txt', 'base\n');
  await turn(batch(replace('old.txt', 'v1', 'v2'), replace('shared.txt', 'base', 'edited')));
  await turn();
  await turn(replace('shared.txt', 'edited', 'edited again'));
  for (const name of ['a', 'b', 'c']) await turn(create(`${name}.txt`, `${name}\n`));
  expect(await recorded(0, 2, 3, 4, 5)).toEqual([true, true, true, true, true]);
  expect(await contents(0, 'old.txt')).toEqual(['v1\n', 'v2\n']);
  const kept = await backups();

  await turn(create('d.txt', 'd\n'));
  expect(await recorded(0, 2, 3, 4, 5, 6)).toEqual([false, true, true, true, true, true]);
  expect(await history().changes(0)).toEqual([]);
  expect(await contents(0, 'old.txt')).toEqual([undefined, undefined]);
  expect(await contents(2, 'shared.txt')).toEqual(['edited\n', 'edited again\n']);
  const left = await backups();
  expect(kept.filter((path) => !left.includes(path))).toHaveLength(3);

  await turn(replace('old.txt', 'v2', 'v3'));
  expect(await history().changes(7)).toEqual([modified('old.txt', 1, 1)]);
  expect(await contents(7, 'old.txt')).toEqual(['v2\n', 'v3\n']);
  expect(await contents(2, 'shared.txt')).toEqual([undefined, undefined]);
  for (const path of await backups()) expect(await readFile(path, 'utf8')).not.toContain('edited');
});

it('a turn whose saved copies are gone is no longer offered', async () => {
  await open();
  await put('notes.txt', 'alpha\n');
  await put('gone.txt', 'one\n');
  await turn(replace('notes.txt', 'alpha', 'beta'));
  await turnThenOutside(() => rm(inRoot('gone.txt')), replace('gone.txt', 'missing text', 'anything'));
  expect(await history().changes(1)).toEqual([deleted('gone.txt', 1)]);
  expect(await recorded(0, 1)).toEqual([true, true]);

  for (const path of await backups()) await rm(path);
  expect(await recorded(0, 1)).toEqual([false, false]);
  expect(await history().changes(0)).toEqual([{ ...modified('notes.txt', 0, 0), binary: true }]);
});

it('files that cannot be compared line by line are still reported as changed', async () => {
  await open();
  const lines = (prefix: string) => Array.from({ length: 2500 }, (_, index) => `${prefix}-${index}`).join('\n');
  await put('rewritten.txt', lines('a'));
  const huge = 4 * 1024 * 1024 + 1;
  await put('huge.txt', 'x'.repeat(huge));
  await put('grown.log', 'x'.repeat(huge));
  await put('image.bin', new Uint8Array([0xff, 0xfe, 0x00, 0x01]));
  await turnThenOutside(
    () => put('grown.log', 'x'.repeat(huge + 1)),
    batch(create('rewritten.txt', lines('b')), create('huge.txt', 'small\n'), create('image.bin', 'text\n'), replace('grown.log', 'missing text', 'anything')),
  );

  expect(await history().changes(0)).toEqual([
    { ...modified('grown.log', 0, 0), oversize: true },
    { ...modified('huge.txt', 0, 0), oversize: true },
    { ...modified('image.bin', 0, 0), binary: true },
    { ...modified('rewritten.txt', 0, 0), oversize: true },
  ]);
  expect(await history().contentAt(0, inRoot('huge.txt'))).toBeUndefined();
  expect(await history().contentAt(0, inRoot('image.bin'))).toMatchObject({ binary: true });
});

it('files in the working directory go by their relative path, others by their full path', async () => {
  await mkdir(inRoot('work'));
  await open({ cwd: inRoot('work') });
  await turn(batch(create('work/notes.txt', 'one\n'), create('outside.txt', 'one\n')));

  expect(await history().changes(0)).toEqual([added('outside.txt', 1), { ...added('work/notes.txt', 1), path: 'notes.txt' }]);
  expect(await history().contentAt(0, 'notes.txt', 'end')).toMatchObject({ content: 'one\n' });
  expect(await contents(0, 'work/notes.txt')).toEqual([undefined, 'one\n']);
});

it('a working directory keeps the saved copies of its latest 30 sessions', async () => {
  await mkdir(inRoot('work'));
  await open({ cwd: inRoot('work') });
  await turn(create('work/notes.txt', 'one\n'));
  const lists = join(root, 'home', 'file-history');
  const list = await waitForAssertion(async () => {
    const names = await readdir(lists);
    expect(names).toEqual([expect.stringContaining('wd_work_')]);
    return join(lists, names[0]!);
  });
  expect(JSON.parse(await readFile(list, 'utf8'))).toMatchObject({ sessions: [{ id: 'test-session' }] });

  const copiesOf = (id: string) => join(root, 'home', 'sessions', 'test-workspace', id, 'agents', 'main', 'file-history');
  for (const id of ['older-0', 'older-1']) {
    await mkdir(copiesOf(id), { recursive: true });
    await writeFile(join(copiesOf(id), 'copy@v1'), 'one\n');
  }
  await writeFile(list, JSON.stringify({ sessions: Array.from({ length: 30 }, (_, index) => ({ id: `older-${index}`, touchedAt: index })) }));
  await turn(create('work/notes.txt', 'two\n'));
  await waitForAssertion(async () =>{  expect(await backups()).not.toContain(join(copiesOf('older-0'), 'copy@v1')); });
  expect(await backups()).toContain(join(copiesOf('older-1'), 'copy@v1'));
  expect(await recorded(0, 1)).toEqual([true, true]);
});

const testBody2 = async () => {
  const files = new Map([['/remote/gone.txt', 'one\ntwo\n'], ['/remote/locked.txt', 'one\n']]);
  let locked = false;
  const stat = (path: string) => {
    if (locked && path === '/remote/locked.txt') return Promise.reject(new HostFsError('os.fs.permission_denied', 'stat failed: permission denied'));
    const content = files.get(path);
    if (content !== undefined) return Promise.resolve({ isFile: true, isDirectory: false, size: Buffer.byteLength(content) });
    return Promise.reject(new HostFsError('os.fs.not_found', 'stat failed: path does not exist', { details: { path, op: 'stat', domainCode: 'os.fs.not_found' } }));
  };
  await open(agentService(IAgentEnvironmentService, stubPlanEnvironment({ fs: createMapFs(files, { stat }), tempDir: '/remote/tmp' })));
  await turnThenOutside(
    () => {
      files.delete('/remote/gone.txt');
      locked = true;
      return Promise.resolve();
    },
    batch(
      write({ path: '/remote/new.txt', content: 'one\n' }),
      edit({ path: '/remote/gone.txt', old_string: 'missing text', new_string: 'anything' }),
      edit({ path: '/remote/locked.txt', old_string: 'one', new_string: 'two' }),
    ),
  );

  expect(await history().changes(0)).toEqual([
    { path: '/remote/gone.txt', status: 'deleted', additions: 0, deletions: 2 },
    { path: '/remote/locked.txt', status: 'modified', additions: 0, deletions: 0, unreadable: true },
    { path: '/remote/new.txt', status: 'added', additions: 1, deletions: 0 },
  ]);
};
it('changes made on another machine are reported too', testBody2);

const testBody3 = async () => {
  const agent = await openTestAgent();
  try {
    const instruction = 'Keep the report local. Do not upload it.';
    const input = (text: string) => [{ type: 'text', text }];
    const loop = (event: LoopRecordedEvent) => ({ type: 'context.append_loop_event', agentId: 'main', event });
    const prompt = (text: string) => ({
      type: 'context.append_message', agentId: 'main', message: { role: 'user', content: input(text) },
    });

    await agent.restore([
      { type: 'metadata', protocol_version: '1.5', min_protocol_version: '1.5', created_at: 0 },
      { type: 'turn.prompt', agentId: 'main', turnId: 0, input: input('Prepare a report.') },
      prompt('Prepare a report.'),
      loop({ type: 'step.begin', uuid: 'ask', turnId: '0', step: 1 }),
      loop({ type: 'tool.call', stepUuid: 'ask', toolCallId: 'question', name: 'AskUserQuestion', args: {} }),
      prompt(instruction),
      { type: 'turn.prompt', agentId: 'main', turnId: 1, input: input(instruction) },
      {
        type: 'context.apply_compaction', agentId: 'main', compactedCount: 3, protectedTailStart: 3,
        summary: 'The user needs a report.', keptUserMessageCount: 1, tokensBefore: 120000, tokensAfter: 500,
      },
      loop({ type: 'step.begin', uuid: 'ack', turnId: '1', step: 1 }),
      loop({ type: 'content.part', stepUuid: 'ack', part: { type: 'text', text: 'Understood.' } }),
      loop({ type: 'step.end', uuid: 'ack', turnId: '1', step: 1, finishReason: 'stop' }),
      { type: 'turn.ended', agentId: 'main', turnId: 1, reason: 'completed' },
    ]);

    agent.mockNextResponse({ type: 'text', text: 'Ready.' });
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'Continue.' }] });
    expect(await agent.untilTurnEnd()).toContainEqual(
      expect.objectContaining({ event: 'turn.ended', args: expect.objectContaining({ reason: 'completed' }) }),
    );
    const request = agent.llmCalls[0];
    expect(request).toBeDefined();
    const history = request!.history;
    const texts = (message: (typeof history)[number]) =>
      message.content.flatMap((part) => (part.type === 'text' ? [part.text] : []));
    expect(history.filter((message) => message.role === 'assistant').flatMap(texts)).toContain('Understood.');
    const userTexts = history.filter((message) => message.role === 'user').flatMap(texts);
    expect(userTexts).toContain('Continue.');
    expect(userTexts.filter((text) => text === instruction)).toEqual([instruction]);
  } finally {
    await agent.close();
  }
};
it('reopening after compaction keeps the instruction accepted after an interrupted tool', testBody3);
