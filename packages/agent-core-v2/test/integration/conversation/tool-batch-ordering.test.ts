import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterEach, expect, test } from 'bun:test';

import { IHostEnvironment } from '#/os/interface/hostEnvironment';
import { HostEnvironmentService } from '#/os/backends/host/hostEnvironmentService';

import { appService, homeDirServices, openTestAgent, permissionModeServices, type TestAgentContext } from '../../harness';

interface FakeUpload {
  readonly id: string;
  readonly filename: string;
  readonly fileContentType: string;
  readonly state: string;
}

interface ModelRequest {
  texts(role: string): readonly string[];
  readonly rawBody: string;
  readonly body: unknown;
}

interface FakeModel {
  readonly baseUrl: string;
  script(...steps: readonly unknown[]): unknown;
  requests(lane?: string): readonly ModelRequest[];
  verify(): void;
  close(): Promise<void>;
}

interface TestkitModelModule {
  startFakeModel(): Promise<FakeModel>;
  call(name: string, args: Readonly<Record<string, unknown>>, options?: Readonly<Record<string, unknown>>): unknown;
  reply(...steps: readonly unknown[]): unknown;
  say(text: string): unknown;
}

const testkit = (await import('@moonshot-ai/testkit/model' as string)) as TestkitModelModule;
const { call, reply, say, startFakeModel } = testkit;

const completed = expect.objectContaining({
  event: 'turn.ended',
  args: expect.objectContaining({ reason: 'completed' }),
});

const capabilities = {
  image_in: false,
  video_in: false,
  audio_in: false,
  thinking: false,
  tool_use: true,
  max_context_tokens: 1_000_000,
};

const agents: TestAgentContext[] = [];
const models: FakeModel[] = [];
const dirs: string[] = [];

afterEach(async () => {
  for (const agent of agents.splice(0)) await agent.dispose();
  for (const model of models.splice(0)) await model.close();
  for (const dir of dirs.splice(0)) rmSync(dir, { recursive: true, force: true });
});

function toolOutput(agentRequests: readonly ModelRequest[], index: number, toolCallId: string): string {
  const body = agentRequests[index]!.body as {
    readonly messages: ReadonlyArray<{
      readonly role: string;
      readonly tool_call_id?: string;
      readonly content?: string | ReadonlyArray<{ readonly type: string; readonly text?: string }>;
    }>;
  };
  const content = body.messages.find((message) => message.role === 'tool' && message.tool_call_id === toolCallId)?.content;
  if (typeof content === 'string') return content;
  return content?.map((part) => part.text ?? '').join('\n') ?? '';
}

async function openAgent(workDir: string, homeDir: string, model: FakeModel): Promise<TestAgentContext> {
  const realEnvironment = process.platform === 'win32' ? new HostEnvironmentService() : undefined;
  if (realEnvironment !== undefined) await realEnvironment.ready;
  const agent = await openTestAgent(
    homeDirServices(homeDir),
    ...(realEnvironment === undefined ? [] : [appService(IHostEnvironment, realEnvironment)]),
    permissionModeServices('yolo'),
    {
      cwd: workDir,
      model: { baseUrl: model.baseUrl, apiKey: 'test-key', model: 'testkit-model' },
    },
  );
  agents.push(agent);
  agent.configure({
    provider: { type: 'openai', apiKey: 'test-key', model: 'testkit-model', baseUrl: model.baseUrl },
    modelCapabilities: capabilities,
  });
  return agent;
}

test('runs a same-message Write before a foreground Bash that executes the new file', async () => {
  const root = mkdtempSync(join(tmpdir(), 'tool-batch-ordering-'));
  dirs.push(root);
  const workDir = join(root, 'work');
  const homeDir = join(root, 'home');
  mkdirSync(workDir, { recursive: true });
  mkdirSync(homeDir, { recursive: true });
  const model = await startFakeModel();
  models.push(model);
  const agent = await openAgent(workDir, homeDir, model);
  model.script(
    reply(
      call('Write', { path: 'hello.sh', content: '#!/bin/sh\necho batch-order-ok\n' }, { id: 'call_write' }),
      call('Bash', { command: 'sh hello.sh' }, { id: 'call_bash' }),
    ),
    say('done'),
  );

  await agent.rpc.prompt({ input: [{ type: 'text', text: 'Create hello.sh and run it.' }] });
  expect(await agent.untilTurnEnd()).toContainEqual(completed);

  const requests = model.requests('main');
  expect(requests).toHaveLength(2);
  expect(toolOutput(requests, 1, 'call_bash')).toContain('batch-order-ok');
  model.verify();
});

test('applies same-message Edits to one file in output order before a Bash read', async () => {
  const root = mkdtempSync(join(tmpdir(), 'tool-batch-ordering-'));
  dirs.push(root);
  const workDir = join(root, 'work');
  const homeDir = join(root, 'home');
  mkdirSync(workDir, { recursive: true });
  mkdirSync(homeDir, { recursive: true });
  writeFileSync(join(workDir, 'config.txt'), 'value=0\n');
  const model = await startFakeModel();
  models.push(model);
  const agent = await openAgent(workDir, homeDir, model);
  model.script(
    reply(
      call('Edit', { path: 'config.txt', old_string: 'value=0', new_string: 'value=1' }, { id: 'call_edit_1' }),
      call('Edit', { path: 'config.txt', old_string: 'value=1', new_string: 'value=2' }, { id: 'call_edit_2' }),
      call('Bash', { command: 'cat config.txt' }, { id: 'call_bash' }),
    ),
    say('done'),
  );

  await agent.rpc.prompt({ input: [{ type: 'text', text: 'Update config.txt twice and print it.' }] });
  expect(await agent.untilTurnEnd()).toContainEqual(completed);

  const requests = model.requests('main');
  expect(requests).toHaveLength(2);
  expect(toolOutput(requests, 1, 'call_edit_1')).toContain('Replaced 1 occurrence');
  expect(toolOutput(requests, 1, 'call_edit_2')).toContain('Replaced 1 occurrence');
  expect(toolOutput(requests, 1, 'call_bash')).toContain('value=2');
  model.verify();
});

