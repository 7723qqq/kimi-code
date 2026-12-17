import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import * as fsPromises from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterEach, beforeEach, describe, expect, it, spyOn } from 'bun:test';

import { TowerStore } from '#/features/tower/protocol/store';

let root: string;
let statePath: string;

function winError(code: string): NodeJS.ErrnoException {
  return Object.assign(new Error(`${code}: operation not permitted, rename`), { code });
}

beforeEach(async () => {
  root = await mkdtemp(join(tmpdir(), 'tower-state-save-'));
  statePath = join(root, '.tower', 'comms', 'state.json');
  await mkdir(join(root, '.tower', 'comms'), { recursive: true });
  await writeFile(
    statePath,
    `${JSON.stringify(
      {
        version: 1,
        base: 'main',
        mode: 'branch',
        createdAt: '2026-01-01T00:00:00.000Z',
        roster: { agents: [] },
        missions: [],
      },
      null,
      2,
    )}\n`,
  );
});

afterEach(async () => {
  await rm(root, { recursive: true, force: true });
});

describe('TowerStore state replacement', () => {
  it('retries a blocked state file replace on Windows instead of failing the update', async () => {
    const descriptor = Object.getOwnPropertyDescriptor(process, 'platform')!;
    Object.defineProperty(process, 'platform', { value: 'win32', configurable: true });
    const originalRename = fsPromises.rename;
    const rename = spyOn(fsPromises, 'rename')
      .mockRejectedValueOnce(winError('EPERM'))
      .mockRejectedValueOnce(winError('EPERM'))
      .mockImplementation((from, to) => originalRename(from, to));
    try {
      const store = new TowerStore(root);
      await store.registerAgent({
        name: 'worker-a',
        agentId: 'agent-a',
        kind: 'worker',
        spawnedAt: '2026-01-01T00:00:00.000Z',
      });
      expect(rename).toHaveBeenCalledTimes(3);
    } finally {
      rename.mockRestore();
      Object.defineProperty(process, 'platform', descriptor);
    }

    const saved = JSON.parse(await readFile(statePath, 'utf8')) as {
      roster: { agents: { name: string }[] };
    };
    expect(saved.roster.agents.map((agent) => agent.name)).toEqual(['worker-a']);
  });
});
