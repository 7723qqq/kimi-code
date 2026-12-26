import { PassThrough, Readable } from 'node:stream';

import { describe, expect, jest, test } from 'bun:test';

import { abortedToolOutput, userCancellationReason } from '#/_base/utils/abort';
import { escapeXml } from '#/_base/utils/xml-escape';
import type { RunShellCommandResult } from '#/agent/shellCommand/shellCommand';
import { ToolResultEvent, ToolUpdated } from '#/agent/toolExecutor/toolExecutorEvents';
import { ISessionEventBus } from '#/app/event/eventBus';
import type { IHostProcessService } from '#/os/interface/hostProcess';
import { DEFAULT_TOOL_RESULT_MAX_RETAINED_CHARS } from '#/tool/toolContract';


import { deferred } from '@moonshot-ai/testkit/fixtures';
import { bash, say } from '@moonshot-ai/testkit/model';

import { execEnvServices, openTestAgent, permissionModeServices, useTestkitModel } from '../../harness';

const getModel = useTestkitModel();
const STOP_GRACE_MS = 5_000;

async function runStopped(
  entry: 'shell' | 'turn' | 'task' | 'shutdown',
  output: string,
  timely = false,
) {
  const seen = deferred<string>();
  const stopping = deferred();
  const exit = deferred<number>();
  const processRunner: IHostProcessService = {
    _serviceBrand: undefined,
    async spawn() {
      return {
        _serviceBrand: undefined,
        stdin: new PassThrough(),
        stdout: Readable.from([output]),
        stderr: Readable.from([]),
        pid: 42,
        exitCode: null,
        wait: () => exit.promise,
        kill: async () => {
          stopping.resolve();
          if (timely) exit.resolve(143);
        },
        dispose: () => {},
      };
    },
  };
  const model = getModel();
  const results: unknown[] = [];
  let shellResult: RunShellCommandResult | undefined;
  let text = '';
  const agent = await openTestAgent(
    { model },
    permissionModeServices('yolo'),
    execEnvServices({ processRunner }),
  );
  try {
    const bus = agent.get(ISessionEventBus);
    const completed = bus.subscribe(ToolResultEvent, (event) => results.push(event.output));
    const subscription = bus.subscribe(ToolUpdated, (event) => {
      if (event.output?.text.endsWith('ready\n')) seen.resolve(event.toolCallId);
    });
    try {
      const manual = entry === 'shell';
      if (!manual) model.script(bash('run-tests'));
      if (entry === 'task' || entry === 'shutdown') model.script(say('Done.'));
      const commandId = 'check-output';
      const shell = manual
        ? agent.rpc.runShellCommand({ command: 'run-tests', commandId })
        : undefined;
      if (!manual) await agent.rpc.prompt({ input: [{ type: 'text', text: 'Run tests.' }] });
      await seen.promise;
      const task =
        entry === 'task' || entry === 'shutdown'
          ? (await agent.rpc.getTasks({ activeOnly: true })).find(
              (item) => item.kind === 'process',
            )
          : undefined;
      if ((entry === 'task' || entry === 'shutdown') && task === undefined) {
        throw new Error('Expected a running foreground Bash task');
      }
      jest.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
      const end = manual ? shell : agent.untilTurnEnd();
      const stop = () => {
        if (manual) return agent.rpc.cancelShellCommand({ commandId });
        if (entry === 'task') return agent.rpc.stopTask({ taskId: task!.taskId });
        if (entry === 'shutdown') {
          return agent.rpc.stopTask({ taskId: task!.taskId, reason: 'Session closed' });
        }
        return agent.rpc.cancel({});
      };
      const cancel = stop();
      await stopping.promise;
      if (!timely) jest.advanceTimersByTime(STOP_GRACE_MS);
      jest.useRealTimers();
      await cancel;
      await end;
      exit.resolve(143);
      model.script(say('Checked.'));
      await agent.rpc.prompt({ input: [{ type: 'text', text: 'What did the command print?' }] });
      await agent.untilTurnEnd();
      const request = model.requests('main').at(-1)!;
      text = request.texts(manual ? 'user' : 'tool').join('\n');
      shellResult = await shell;
    } finally {
      completed.dispose();
      subscription.dispose();
      jest.useRealTimers();
      exit.resolve(143);
    }
  } finally {
    await agent.dispose();
  }
  return { text, results, shellResult };
}

describe('stopped command boundaries', () => {
  for (const exit of ['timely', 'delayed'] as const) {
    test(`an interrupted shell sends stdout once with a ${exit} exit`, async () => {
      const { text, results, shellResult } = await runStopped(
        'shell',
        'ready\n',
        exit === 'timely',
      );
      expect(results).toEqual([expect.stringContaining('ready\n')]);
      expect(shellResult?.isError).toBe(true);
      expect(shellResult?.stdout).toBe('ready\n');
      expect(shellResult?.stderr).toBe(
        exit === 'timely'
          ? 'Interrupted by user'
          : abortedToolOutput('Bash', userCancellationReason()),
      );
      expect(text.split('ready\n')).toHaveLength(2);
    }, 30_000);
  }

  test('an interrupted build keeps its stop notice when the output fills the retention limit', async () => {
    const line = 'x'.repeat(999) + '\n';
    const tail = 'ready\n';
    const size = DEFAULT_TOOL_RESULT_MAX_RETAINED_CHARS;
    const output = line.repeat(Math.ceil(size / line.length)).slice(0, size - tail.length) + tail;
    const { text, results } = await runStopped('turn', output);
    expect(results).toEqual([
      expect.stringContaining(abortedToolOutput('Bash', userCancellationReason())),
    ]);
    expect(text).toContain('ready');
    expect(text.split(abortedToolOutput('Bash', userCancellationReason()))).toHaveLength(2);
  }, 30_000);

  test('stopping a foreground task by id keeps its output and the original stop reason', async () => {
    const { text, results } = await runStopped('task', 'ready\n');
    expect(results).toEqual([expect.stringContaining('ready\n')]);
    expect(text.split('ready\n')).toHaveLength(2);
    expect(text).toContain(userCancellationReason().message);
  }, 30_000);

  test('an unrelated shutdown reason does not opt into user interruption handling', async () => {
    const { text } = await runStopped('shutdown', 'ready\n');
    expect(text).toContain('Session closed');
    expect(text).not.toContain('ready');
  }, 30_000);

  for (const exit of ['timely', 'delayed'] as const) {
    test(`an interrupted shell keeps the full ${exit} stream out of history`, async () => {
      const output = 'build step\n'.repeat(6000) + 'ready\n';
      const { text, shellResult } = await runStopped('shell', output, exit === 'timely');
      expect(shellResult?.stdout).toBe(output);
      expect(text.length).toBeLessThan(50_000);
      expect(text).toContain('output_path: ');
      const reason = escapeXml(shellResult!.stderr);
      expect(text).toContain(`<bash-stderr>${reason}</bash-stderr>`);
      expect(text.split(reason)).toHaveLength(2);
    }, 30_000);
  }

  test('a stopped task keeps the current notice after a long log that quotes a previous stop', async () => {
    const reason = userCancellationReason().message;
    const previous = `Previous status: ${reason}\n${reason}\n`;
    const tail = '\nready\n';
    const output = previous.padEnd(50_001 - tail.length, 'x') + tail;
    const { results, text } = await runStopped('task', output);
    expect(results).toHaveLength(1);
    for (const message of [String(results[0]), text]) {
      expect(message).toContain(previous);
      expect(message).toContain('ready\n');
      expect(message.slice(message.indexOf('ready\n'))).toContain(`\n${reason}`);
      expect(message.split(reason)).toHaveLength(4);
    }
  }, 30_000);
});