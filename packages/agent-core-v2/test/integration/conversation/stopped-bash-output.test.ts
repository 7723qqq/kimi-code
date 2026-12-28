import { mkdir, writeFile } from 'node:fs/promises';
import { dirname } from 'node:path';
import { PassThrough, Readable } from 'node:stream';

import { describe, expect, jest, test } from 'bun:test';

import { deferred } from '@moonshot-ai/testkit/fixtures';
import { bash, say } from '@moonshot-ai/testkit/model';

import { ToolResultEvent, ToolUpdated } from '#/agent/toolExecutor/toolExecutorEvents';
import { ISessionEventBus } from '#/app/event/eventBus';
import type { IHostProcessService } from '#/os/interface/hostProcess';

import { execEnvServices, openTestAgent, permissionModeServices, useTestkitModel } from '../../harness';

const getModel = useTestkitModel();
const STOP_GRACE_MS = 5_000;

async function stopCommand(
  text: string,
  transport: 'file' | 'pipe' = 'pipe',
  exitOnStop = false,
): Promise<string> {
  const ready = deferred();
  const stopped = deferred();
  const exit = deferred<number>();
  const processRunner: IHostProcessService = {
    _serviceBrand: undefined,
    async spawn(_command, _args, options) {
      const outputFile = transport === 'file' ? options?.outputFile : undefined;
      if (transport === 'file') {
        if (!outputFile) throw new Error('Expected a direct output file');
        await mkdir(dirname(outputFile), { recursive: true });
        await writeFile(outputFile, text);
      }
      return {
        _serviceBrand: undefined,
        stdin: new PassThrough(),
        stdout: Readable.from(outputFile ? [] : [text]),
        stderr: Readable.from([]),
        outputFile,
        pid: 42,
        exitCode: null,
        wait: () => {
          if (!text) ready.resolve();
          return exit.promise;
        },
        kill: async () => {
          stopped.resolve();
          if (exitOnStop) exit.resolve(143);
        },
        dispose: () => {},
      };
    },
  };
  const model = getModel();
  const results: unknown[] = [];
  const agent = await openTestAgent(
    { model },
    permissionModeServices('yolo'),
    execEnvServices({ processRunner }),
  );
  try {
    const bus = agent.get(ISessionEventBus);
    const subscription = bus.subscribe(ToolUpdated, (event) => {
      if (event.output?.text.endsWith('ready\n')) ready.resolve();
    });
    const completed = bus.subscribe(ToolResultEvent, (event) => results.push(event.output));
    try {
      model.script(bash('run-tests'), say('Done.'));
      await agent.rpc.prompt({ input: [{ type: 'text', text: 'Run the tests.' }] });
      await ready.promise;
      jest.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
      const ended = agent.untilTurnEnd();
      const cancel = agent.rpc.cancel({});
      await stopped.promise;
      if (!exitOnStop) jest.advanceTimersByTime(STOP_GRACE_MS);
      jest.useRealTimers();
      await cancel;
      expect(await ended).toContainEqual(
        expect.objectContaining({
          event: 'turn.ended',
          args: expect.objectContaining({ reason: 'cancelled' }),
        }),
      );
      exit.resolve(143);
      model.script(say('Checked.'));
      await agent.rpc.prompt({ input: [{ type: 'text', text: 'What did the command print?' }] });
      await agent.untilTurnEnd();
      expect(model.requests('main')).toHaveLength(2);
      expect(results).toHaveLength(1);
      expect(typeof results[0]).toBe('string');
      expect(model.requests('main')[1]!.texts('tool')).toEqual([
        expect.stringContaining(String(results[0])),
      ]);
    } finally {
      completed.dispose();
      subscription.dispose();
      jest.useRealTimers();
      exit.resolve(143);
    }
  } finally {
    await agent.dispose();
  }
  return String(results[0]);
}

describe('stopped bash output', () => {
  for (const transport of ['file', 'pipe'] as const) {
    test(`keeps ${transport} output for the user and the next prompt when a stopped command exits late`, async () => {
      const result = await stopCommand('first line\nready\n', transport);
      expect(result).toContain('first line\nready\n');
      expect(result).toContain('manually interrupted');
    }, 30_000);
  }

  test('uses the command result when it finishes stopping in time', async () => {
    const result = await stopCommand('ready\n', 'pipe', true);
    expect(result).toBe('ready\nInterrupted by user');
  }, 30_000);

  test('a silent command that exits late still reports the interruption', async () => {
    expect(await stopCommand('')).toContain('manually interrupted');
  }, 30_000);
});