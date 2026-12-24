import { afterEach, describe, expect, test } from 'bun:test';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { IHostEnvironment } from '#/os/interface/hostEnvironment';
import { HostEnvironmentService } from '#/os/backends/node-local/hostEnvironmentService';

import {
  appServices,
  openTestAgent,
  permissionModeServices,
  type TestAgentContext,
} from '../../harness';

interface FakeModel {
  readonly baseUrl: string;
  script(...steps: readonly unknown[]): unknown;
  requests(lane?: string): ReadonlyArray<{ readonly body: unknown }>;
  verify(): void;
  close(): Promise<void>;
}

interface TestkitModelModule {
  startFakeModel(): Promise<FakeModel>;
  call(name: string, args: Readonly<Record<string, unknown>>, options?: { readonly id?: string }): unknown;
  reply(...steps: readonly unknown[]): unknown;
  say(text: string | readonly string[]): unknown;
}

const testkit = (await import('@moonshot-ai/testkit/model' as string)) as TestkitModelModule;
const { call, reply, say, startFakeModel } = testkit;

const agents: TestAgentContext[] = [];
const models: FakeModel[] = [];
const workDirs: string[] = [];

afterEach(async () => {
  for (const agent of agents.splice(0)) await agent.dispose();
  for (const model of models.splice(0)) await model.close();
  for (const workDir of workDirs.splice(0)) rmSync(workDir, { recursive: true, force: true });
});

async function orderingAgent(): Promise<{
  readonly agent: TestAgentContext;
  readonly model: FakeModel;
  readonly workDir: string;
}> {
  const workDir = mkdtempSync(join(tmpdir(), 'tool-batch-ordering-'));
  workDirs.push(workDir);
  const model = await startFakeModel();
  models.push(model);
  const hostEnv = new HostEnvironmentService();
  await hostEnv.ready;
  const agent = await openTestAgent(
    {
      cwd: workDir,
      model: { baseUrl: model.baseUrl, apiKey: 'test-key', model: 'testkit-model' },
    },
    appServices((reg) => {
      reg.defineInstance(IHostEnvironment, hostEnv);
    }),
    permissionModeServices('yolo'),
  );
  agents.push(agent);
  return { agent, model, workDir };
}

const completed = expect.objectContaining({
  event: 'turn.ended',
  args: expect.objectContaining({ reason: 'completed' }),
});

function toolOutput(
  agentRequests: ReadonlyArray<{ readonly body: unknown }>,
  index: number,
  toolCallId: string,
): string {
  const body = agentRequests[index]!.body as {
    readonly messages: ReadonlyArray<{
      readonly role: string;
      readonly tool_call_id?: string;
      readonly content?: string | ReadonlyArray<{ readonly type: string; readonly text?: string }>;
    }>;
  };
  const content = body.messages.find(
    (message) => message.role === 'tool' && message.tool_call_id === toolCallId,
  )?.content;
  if (typeof content === 'string') return content;
  return content?.map((part) => part.text ?? '').join('\n') ?? '';
}

describe('tool-batch-ordering', () => {
  test('runs a same-message Write before a foreground Bash that executes the new file', async () => {
    const { agent, model } = await orderingAgent();
    model.script(
      reply(
        call(
          'Write',
          { path: 'hello.sh', content: '#!/bin/sh\necho batch-order-ok\n' },
          { id: 'call_write' },
        ),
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
    const { agent, model, workDir } = await orderingAgent();
    writeFileSync(join(workDir, 'config.txt'), 'value=0\n');
    model.script(
      reply(
        call(
          'Edit',
          { path: 'config.txt', old_string: 'value=0', new_string: 'value=1' },
          { id: 'call_edit_1' },
        ),
        call(
          'Edit',
          { path: 'config.txt', old_string: 'value=1', new_string: 'value=2' },
          { id: 'call_edit_2' },
        ),
        call('Bash', { command: 'cat config.txt' }, { id: 'call_bash' }),
      ),
      say('done'),
    );

    await agent.rpc.prompt({
      input: [{ type: 'text', text: 'Update config.txt twice and print it.' }],
    });
    expect(await agent.untilTurnEnd()).toContainEqual(completed);

    const requests = model.requests('main');
    expect(requests).toHaveLength(2);
    expect(toolOutput(requests, 1, 'call_edit_1')).toContain('Replaced 1 occurrence');
    expect(toolOutput(requests, 1, 'call_edit_2')).toContain('Replaced 1 occurrence');
    expect(toolOutput(requests, 1, 'call_bash')).toContain('value=2');
    model.verify();
  });
});
