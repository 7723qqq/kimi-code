import { afterEach, expect, spyOn, test } from 'bun:test';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { ISessionIndexMirror } from '#/app/sessionIndex/sessionIndex';

import { homeDirServices, openTestAgent, type TestAgentContext } from './agent';

const agents: TestAgentContext[] = [];
const homes: string[] = [];

afterEach(async () => {
  for (const agent of agents.splice(0)) await agent.dispose();
  for (const home of homes.splice(0)) rmSync(home, { recursive: true, force: true });
});

test('closes only after the session index mirror has finished its last writes into the home', async () => {
  const home = mkdtempSync(join(tmpdir(), 'kimi-harness-close-'));
  homes.push(home);
  const ctx = await openTestAgent(homeDirServices(home));
  agents.push(ctx);
  const mirror = ctx.get(ISessionIndexMirror);
  const originalDrain = mirror.drain.bind(mirror);
  let release!: () => void;
  const gate = new Promise<void>((resolve) => {
    release = resolve;
  });
  let waiting = false;
  let lastWritesDone = false;
  const spy = spyOn(mirror, 'drain').mockImplementation(async () => {
    if (!waiting) {
      waiting = true;
      await gate;
    }
    await originalDrain();
    lastWritesDone = true;
  });
  let closed = false;
  const closing = ctx.dispose().then(() => {
    closed = true;
  });
  await new Promise((resolve) => setTimeout(resolve, 10));
  expect(waiting).toBe(true);
  expect(closed).toBe(false);
  expect(lastWritesDone).toBe(false);
  release();
  await closing;
  expect(closed).toBe(true);
  expect(lastWritesDone).toBe(true);
  spy.mockRestore();
});
