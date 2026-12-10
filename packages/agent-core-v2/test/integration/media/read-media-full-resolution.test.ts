import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterEach, beforeEach, expect, test } from 'bun:test';

import { Jimp } from 'jimp';

import {
  InMemoryWireRecordPersistence,
  createTestAgent,
  homeDirServices,
  permissionModeServices,
  type TestAgentContext,
} from '../../harness';

interface FakeModelRequest {
  readonly rawBody: string;
  texts(role: string): readonly string[];
}

interface FakeModel {
  readonly baseUrl: string;
  script(...steps: readonly unknown[]): unknown;
  requests(lane?: string): readonly FakeModelRequest[];
  verify(): void;
  close(): Promise<void>;
}

interface TestkitModelModule {
  startFakeModel(): Promise<FakeModel>;
  call(name: string, args: Readonly<Record<string, unknown>>): unknown;
  say(text: string): unknown;
}

const testkit = (await import('@moonshot-ai/testkit/model' as string)) as TestkitModelModule;
const { call, say, startFakeModel } = testkit;

const completed = expect.objectContaining({
  event: 'turn.ended',
  args: expect.objectContaining({ reason: 'completed' }),
});

const capabilities = {
  image_in: true,
  video_in: true,
  audio_in: true,
  tool_use: true,
  thinking: false,
  max_context_tokens: 1_000_000,
};

const TESTKIT_PROVIDER = {
  type: 'openai',
  apiKey: 'test-key',
  model: 'testkit-model',
} as const;

async function noisePng(edge: number): Promise<Buffer> {
  const image = new Jimp({ width: edge, height: edge, color: 0x000000ff });
  let state = 0x2545f491;
  for (let offset = 0; offset < image.bitmap.data.length; offset += 4) {
    for (let channel = 0; channel < 3; channel += 1) {
      state = Math.trunc(Math.imul(state, 1664525) + 1013904223);
      image.bitmap.data[offset + channel] = state >>> 24;
    }
  }
  return Buffer.from(await image.getBuffer('image/png'));
}

let homeDir: string;
const agents: TestAgentContext[] = [];
const models: FakeModel[] = [];

beforeEach(() => {
  homeDir = mkdtempSync(join(tmpdir(), 'read-media-full-resolution-'));
});

afterEach(async () => {
  for (const agent of agents.splice(0)) await agent.dispose();
  for (const model of models.splice(0)) await model.close();
  rmSync(homeDir, { recursive: true, force: true });
});

test('gives the model an image above the read byte budget at native resolution when it asks for full resolution', async () => {
  const model = await startFakeModel();
  models.push(model);
  const agent = createTestAgent(homeDirServices(homeDir), permissionModeServices('yolo'), {
    model: { baseUrl: model.baseUrl, apiKey: TESTKIT_PROVIDER.apiKey, model: TESTKIT_PROVIDER.model },
    persistence: new InMemoryWireRecordPersistence(),
  });
  agents.push(agent);
  agent.configure({
    provider: { ...TESTKIT_PROVIDER, baseUrl: model.baseUrl },
    modelCapabilities: capabilities,
  });

  const png = await noisePng(512);
  expect(png.length).toBeGreaterThan(256 * 1024);
  const pngPath = join(homeDir, 'screenshot.png');
  writeFileSync(pngPath, png);

  model.script(call('Read', { path: pngPath, full_resolution: true }), say('image read'));
  await agent.rpc.prompt({ input: [{ type: 'text', text: 'read the screenshot at full resolution' }] });
  expect(await agent.untilTurnEnd()).toContainEqual(completed);

  const afterRead = model.requests('main')[1]!;
  expect(afterRead.rawBody).toContain(`data:image/png;base64,${png.toString('base64')}`);
  model.verify();
});
