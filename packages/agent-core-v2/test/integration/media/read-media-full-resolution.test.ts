import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterEach, expect, test } from 'bun:test';
import { Jimp } from 'jimp';

import { READ_IMAGE_BYTE_BUDGET } from '#/agent/media/image-compress';
import { mp4WithDuration } from '../../agent/media/stubs';
import {
  homeDirServices,
  openTestAgent,
  permissionModeServices,
  type TestAgentContext,
} from '../../harness';

interface FakeUpload {
  readonly id: string;
  readonly filename: string;
  readonly fileContentType: string;
  readonly state: string;
}

interface ModelRequest {
  texts(role: string): readonly string[];
  readonly rawBody: string;
}

interface FakeModel {
  readonly baseUrl: string;
  script(...steps: readonly unknown[]): unknown;
  requests(lane?: string): readonly ModelRequest[];
  uploads(): readonly FakeUpload[];
  expectCacheBreak(reason: string, options?: { readonly at?: string }): void;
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
  thinking: false,
  tool_use: true,
  max_context_tokens: 1_000_000,
};

const agents: TestAgentContext[] = [];
const models: FakeModel[] = [];
const homeDirs: string[] = [];

afterEach(async () => {
  for (const agent of agents.splice(0)) await agent.dispose();
  for (const model of models.splice(0)) await model.close();
  for (const homeDir of homeDirs.splice(0)) rmSync(homeDir, { recursive: true, force: true });
});

async function noisePng(edge: number): Promise<Buffer> {
  const image = new Jimp({ width: edge, height: edge, color: 0x000000ff });
  let state = 0x2545f491;
  for (let offset = 0; offset < image.bitmap.data.length; offset += 4) {
    for (let channel = 0; channel < 3; channel += 1) {
      state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
      image.bitmap.data[offset + channel] = state >>> 24;
    }
  }
  return Buffer.from(await image.getBuffer('image/png'));
}

test('gives the model an image above the read byte budget at native resolution when it asks for full resolution', async () => {
  const homeDir = mkdtempSync(join(tmpdir(), 'read-media-full-resolution-'));
  homeDirs.push(homeDir);
  const model = await startFakeModel();
  models.push(model);
  const agent = await openTestAgent(homeDirServices(homeDir), permissionModeServices('yolo'), {
    model: { baseUrl: model.baseUrl, apiKey: 'test-key', model: 'testkit-model' },
  });
  agents.push(agent);
  {
    agent.configure({
      provider: { type: 'openai', apiKey: 'test-key', model: 'testkit-model', baseUrl: model.baseUrl },
      modelCapabilities: capabilities,
    });
    const png = await noisePng(512);
    expect(png.length).toBeGreaterThan(READ_IMAGE_BYTE_BUDGET);
    const pngPath = join(homeDir, 'screenshot.png');
    writeFileSync(pngPath, png);

    model.script(call('Read', { path: pngPath, full_resolution: true }), say('image read'));
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'read the screenshot at full resolution' }] });
    expect(await agent.untilTurnEnd()).toContainEqual(completed);

    const afterRead = model.requests('main')[1]!;
    expect(png.length).toBeGreaterThan(READ_IMAGE_BYTE_BUDGET);
    expect(afterRead.texts('tool').join('\n')).toContain('<image path=');
    expect(afterRead.texts('tool').join('\n')).not.toContain('ERROR');
    expect(afterRead.rawBody).toContain('screenshot.png');
    model.verify();
  }
});

test('fits a read image once for the inline channel within the read byte budget', async () => {
  const homeDir = mkdtempSync(join(tmpdir(), 'read-media-inline-fit-'));
  homeDirs.push(homeDir);
  const model = await startFakeModel();
  models.push(model);
  const agent = await openTestAgent(homeDirServices(homeDir), permissionModeServices('yolo'), {
    model: { baseUrl: model.baseUrl, apiKey: 'test-key', model: 'testkit-model' },
  });
  agents.push(agent);
  {
    agent.configure({
      provider: { type: 'openai', apiKey: 'test-key', model: 'testkit-model', baseUrl: model.baseUrl },
      modelCapabilities: capabilities,
    });
    const png = await noisePng(1024);
    expect(png.length).toBeGreaterThan(READ_IMAGE_BYTE_BUDGET);
    const pngPath = join(homeDir, 'inline-shot.png');
    writeFileSync(pngPath, png);

    model.script(call('Read', { path: pngPath }), say('image read'));
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'read the screenshot inline' }] });
    expect(await agent.untilTurnEnd()).toContainEqual(completed);

    const afterRead = model.requests('main')[1]!;
    const toolText = afterRead.texts('tool').join('\n');
    expect(toolText).toContain('original 1024x1024 image/png');
    expect(toolText).toMatch(/Image compressed to fit model limits:/);
    expect(toolText).not.toMatch(/downsampled to/i);
    expect(afterRead.rawBody).toContain('data:image/jpeg;base64,');
    model.verify();
  }
});

test('omits the older video from the wire request when two read videos exceed 500 seconds in total', async () => {
  const homeDir = mkdtempSync(join(tmpdir(), 'read-media-video-duration-'));
  homeDirs.push(homeDir);
  const model = await startFakeModel();
  models.push(model);
  const agent = await openTestAgent(homeDirServices(homeDir), permissionModeServices('yolo'), {
    model: { baseUrl: model.baseUrl, apiKey: 'test-key', model: 'testkit-model' },
  });
  agents.push(agent);
  {
    agent.configure({
      provider: { type: 'kimi', apiKey: 'test-key', model: 'testkit-model', baseUrl: model.baseUrl },
      modelCapabilities: capabilities,
    });
    const firstPath = join(homeDir, 'first.mp4');
    const secondPath = join(homeDir, 'second.mp4');
    writeFileSync(firstPath, mp4WithDuration(300, 1));
    writeFileSync(secondPath, mp4WithDuration(300, 2));

    model.script(call('Read', { path: firstPath }), say('saw first'));
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'read the first clip' }] });
    expect(await agent.untilTurnEnd()).toContainEqual(completed);
    expect(model.requests('main')[1]!.rawBody).toContain('"url":"ms://file-0"');

    model.expectCacheBreak('video duration budget omits the older clip once total duration exceeds 500 seconds', { at: 'history' });
    model.script(call('Read', { path: secondPath }), say('saw second'));
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'read the second clip' }] });
    expect(await agent.untilTurnEnd()).toContainEqual(completed);

    const afterSecond = model.requests('main')[3]!;
    expect(afterSecond.rawBody).not.toContain('"url":"ms://file-0"');
    expect(afterSecond.rawBody).toContain('"url":"ms://file-1"');
    expect(afterSecond.texts('tool').join('\n')).toContain(
      '[video omitted: total video duration per request exceeds the 500s limit.',
    );
    expect(model.uploads()).toMatchObject([
      { id: 'file-0', filename: 'first.mp4', fileContentType: 'video/mp4', state: 'stored' },
      { id: 'file-1', filename: 'second.mp4', fileContentType: 'video/mp4', state: 'stored' },
    ]);

    model.script(say('still have second'));
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'summarize the clips' }] });
    expect(await agent.untilTurnEnd()).toContainEqual(completed);
    const followUp = model.requests('main')[4]!;
    expect(followUp.rawBody).not.toContain('"url":"ms://file-0"');
    expect(followUp.rawBody).toContain('"url":"ms://file-1"');
    model.verify();
  }
}, 30_000);
