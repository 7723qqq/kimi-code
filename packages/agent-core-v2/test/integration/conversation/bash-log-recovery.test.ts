import { mkdtempSync, rmSync } from 'node:fs';
import { readFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { PassThrough, Readable } from 'node:stream';

import { afterEach, describe, expect, jest, test } from 'bun:test';
import { join } from 'pathe';

import { deferred } from '@moonshot-ai/testkit/fixtures';
import { bash, read, say } from '@moonshot-ai/testkit/model';

import { IAgentTaskService } from '#/features/task/agent/task';
import { ToolUpdated } from '#/agent/toolExecutor/toolExecutorEvents';
import { ISessionEventBus } from '#/app/event/eventBus';
import {
  DEFAULT_TOOL_RESULT_MAX_CHARS,
  DEFAULT_TOOL_RESULT_MAX_RETAINED_CHARS,
} from '#/tool/toolContract';

import {
  execEnvServices,
  homeDirServices,
  openTestAgent,
  permissionModeServices,
  realHostServices,
  type TestAgentContext,
} from '../../harness';
import { useTestkitModel } from '../../harness';
import { waitForAssertion } from '../../helpers/waitFor';

const getModel = useTestkitModel();
const STOP_GRACE_MS = 5_000;
const STOPPED_STATUSES = new Set(['stopped', 'abandoned']);

let cleanupDirs: string[] = [];
let cleanupAgents: TestAgentContext[] = [];

afterEach(async () => {
  jest.useRealTimers();
  for (const agent of cleanupAgents.splice(0)) {
    await agent.dispose();
  }
  for (const dir of cleanupDirs.splice(0)) {
    rmSync(dir, { recursive: true, force: true });
  }
});

async function runBuild(
  status: 'success' | 'failure' | 'stopped' | 'abandoned',
  log: string,
  mode: 'foreground' | 'background' | 'unwritable' = 'foreground',
): Promise<TestAgentContext> {
  const background = mode === 'background';
  const stopped = STOPPED_STATUSES.has(status);
  const ready = deferred<string>();
  const stopping = deferred();
  const exit = deferred<number>();
  const home = mkdtempSync(join(tmpdir(), 'bash-log-recovery-'));
  cleanupDirs.push(home);
  const model = getModel();
  const agent = await openTestAgent(
    { model, cwd: home },
    homeDirServices(home),
    permissionModeServices('yolo'),
    await realHostServices(),
    execEnvServices({
      processRunner: {
        spawn: async (_command, _args, _options) => {
          const stdout = Readable.from([log]);
          if (mode === 'unwritable') stdout.once('end', () => ready.resolve(''));
          return {
            _serviceBrand: undefined,
            stdin: new PassThrough(),
            stdout,
            stderr: Readable.from([]),
            pid: 42,
            exitCode: null,
            wait: () => exit.promise,
            kill: async () => {
              stopping.resolve();
              if (status === 'stopped') exit.resolve(143);
            },
            dispose: () => {},
          };
        },
      },
    }),
  );
  cleanupAgents.push(agent);
  const subscription = agent.get(ISessionEventBus).subscribe(ToolUpdated, (event) => {
    if (event.output?.text.endsWith('diagnostic at the end\n')) ready.resolve(event.taskId);
  });
  try {
    model.script(bash({ command: 'build', description: 'Build the project', run_in_background: background }));
    if (background) model.script(say('Started.'), say('Stopped.'));
    if (!stopped) model.script(say('Checked.'));
    const tasks = agent.get(IAgentTaskService);
    if (mode === 'unwritable') {
      const persistence = (tasks as unknown as {
        persistence: { open(taskId: string): unknown };
      }).persistence;
      const originalOpen = persistence.open.bind(persistence);
      persistence.open = (taskId: string) => {
        if (taskId.startsWith('bash-')) throw new Error('task output disk unavailable');
        return originalOpen(taskId);
      };
    }
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'Build the project.' }] });
    if (background) {
      await waitForAssertion(async () => {
        const running = tasks.list(true).find((item) => item.kind === 'process');
        expect(running).toBeDefined();
        const snapshot = await tasks.getOutputSnapshot(running!.taskId, 10_000);
        expect(snapshot.preview).toContain('diagnostic at the end');
      });
      await agent.untilTurnEnd();
    } else {
      await ready.promise;
    }
    const ended = agent.untilTurnEnd();
    if (stopped) {
      jest.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
      const task = background
        ? tasks.list(true).find((item) => item.kind === 'process')
        : undefined;
      if (background && task === undefined) throw new Error('Expected a running background task');
      const cancel = background
        ? agent.rpc.stopTask({ taskId: task!.taskId })
        : agent.rpc.cancel({});
      await stopping.promise;
      if (status === 'abandoned') jest.advanceTimersByTime(STOP_GRACE_MS);
      await cancel;
      jest.useRealTimers();
    } else {
      exit.resolve(status === 'success' ? 0 : 7);
    }
    await ended;
    exit.resolve(143);
    return agent;
  } catch (error) {
    jest.useRealTimers();
    exit.resolve(143);
    await agent.dispose();
    cleanupAgents = cleanupAgents.filter((item) => item !== agent);
    throw error;
  } finally {
    subscription.dispose();
  }
}

describe('bash log recovery', () => {
  for (const status of ['success', 'failure', 'stopped', 'abandoned'] as const) {
    test(
      `a long foreground log remains readable from the model history after ${status}`,
      async () => {
        const model = getModel();
        const limit =
          status === 'abandoned'
            ? DEFAULT_TOOL_RESULT_MAX_RETAINED_CHARS
            : DEFAULT_TOOL_RESULT_MAX_CHARS;
        const line = 'build step'.padEnd(999, '.') + '\n';
        const log = line.repeat(Math.ceil(limit / line.length)) + 'diagnostic at the end\n';
        const agent = await runBuild(status, log);
        const resumed = await agent.resumeFromWire();
        cleanupAgents.push(resumed);
        model.script(say('Found the log.'));
        await resumed.rpc.prompt({ input: [{ type: 'text', text: 'Find the saved log.' }] });
        await resumed.untilTurnEnd();
        const result = model.requests('main').at(-1)!.texts('tool').at(-1)!;
        expect(result.length).toBeLessThan(DEFAULT_TOOL_RESULT_MAX_CHARS);
        expect(result).toContain('Use Read');
        expect(result).not.toContain('Use TaskOutput');
        const path = /^output_path: (.+)$/m.exec(result)?.[1];
        expect(path).toMatch(/[/\\]tasks[/\\]bash-[^/\\]+[/\\]output\.log$/);
        expect(await readFile(path!, 'utf8')).toBe(log);
        model.script(read({ path: path!, line_offset: -2, n_lines: 2 }), say('Verified.'));
        await resumed.rpc.prompt({ input: [{ type: 'text', text: 'Read the saved log.' }] });
        await resumed.untilTurnEnd();
        expect(model.requests('main').at(-1)!.texts('tool').at(-1)).toContain(
          'diagnostic at the end',
        );
      },
      30_000,
    );
  }

  for (const status of ['stopped', 'abandoned'] as const) {
    test(
      `a background completion distinguishes a final log from a snapshot after ${status}`,
      async () => {
        const model = getModel();
        await runBuild(status, 'diagnostic at the end\n', 'background');
        const notice = model.requests('main').at(-1)!.texts('user').join('\n');
        expect(notice).toContain('diagnostic at the end');
        expect(notice.includes('Complete task output:')).toBe(status === 'stopped');
        expect(notice.includes('may still')).toBe(status === 'abandoned');
        expect(notice.includes('<output-file')).toBe(status === 'abandoned');
      },
      30_000,
    );
  }

  test(
    'a failed task log write falls back to a readable copy instead of publishing a broken path',
    async () => {
      const model = getModel();
      const log = 'build step\n'.repeat(6000) + 'diagnostic at the end\n';
      const agent = await runBuild('abandoned', log, 'unwritable');
      model.script(say('Checked.'));
      await agent.rpc.prompt({ input: [{ type: 'text', text: 'Check that log.' }] });
      await agent.untilTurnEnd();
      const result = model.requests('main').at(-1)!.texts('tool').at(-1)!;
      const path = /^output_path: (.+)$/m.exec(result)?.[1];
      expect(path).toMatch(/[/\\]tool-results[/\\]/);
      expect(await readFile(path!, 'utf8')).toBe(log);
    },
    30_000,
  );
});