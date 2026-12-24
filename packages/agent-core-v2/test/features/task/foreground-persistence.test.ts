import { afterEach, beforeEach, describe, expect, it, mock } from 'bun:test';
import { existsSync, mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { Readable } from 'node:stream';
import type { Writable } from 'node:stream';

import { join } from 'pathe';

import { IAgentLoopService } from '#/agent/loop/loop';
import { type AgentTaskInfo, IAgentTaskService } from '#/features/task/agent/task';
import { TERMINAL_STATUSES } from '#/features/task/agent/types';
import { ProcessTask } from '#/agent/tools/os/bash/process-task';
import type { IHostProcess } from '#/os/interface/hostProcess';
import { waitForAssertion } from '#test/helpers/waitFor';

import {
  taskServices,
  openTestAgent,
  homeDirServices,
  type TestAgentContext,
} from '../../harness';
import { TASK_TEST_AGENT_SCOPE, createAgentTaskPersistence } from './stubs';

const MAX_OUTPUT_BYTES = 1024 * 1024;

const tick = (): Promise<void> => new Promise((resolve) => setTimeout(resolve, 5));

function immediateProcess(exitCode: number, stdoutText = ''): IHostProcess {
  return {
    _serviceBrand: undefined,
    stdin: { write: mock(), end: mock() } as unknown as Writable,
    stdout: Readable.from(stdoutText ? [stdoutText] : []),
    stderr: Readable.from([]),
    pid: 60000 + exitCode,
    exitCode,
    wait: mock().mockResolvedValue(exitCode) as IHostProcess['wait'],
    kill: mock().mockResolvedValue(undefined) as IHostProcess['kill'],
    dispose: mock().mockResolvedValue(undefined) as IHostProcess['dispose'],
  };
}

function controllableProcess(): {
  proc: IHostProcess;
  pushStdout: (text: string) => void;
  finish: (exitCode: number) => void;
} {
  const stdout = new Readable({ read() {} });
  let resolveWait!: (code: number) => void;
  const waitPromise = new Promise<number>((resolve) => {
    resolveWait = resolve;
  });
  const proc: IHostProcess = {
    _serviceBrand: undefined,
    stdin: { write: mock(), end: mock() } as unknown as Writable,
    stdout,
    stderr: Readable.from([]),
    pid: 61000,
    exitCode: null,
    wait: mock(() => waitPromise) as IHostProcess['wait'],
    kill: mock().mockResolvedValue(undefined) as IHostProcess['kill'],
    dispose: mock().mockResolvedValue(undefined) as IHostProcess['dispose'],
  };
  return {
    proc,
    pushStdout: (text) => stdout.push(text),
    finish: (exitCode) => {
      (proc as { exitCode: number | null }).exitCode = exitCode;
      stdout.push(null);
      resolveWait(exitCode);
    },
  };
}

function registerForeground(
  background: IAgentTaskService,
  proc: IHostProcess,
  command: string,
  description: string,
): string {
  return background.registerTask(new ProcessTask(proc, command, description), {
    detached: false,
  });
}

async function drainPendingNotifications(
  ctx: TestAgentContext,
  background: IAgentTaskService,
): Promise<void> {
  const expectsNotification = background
    .list(false)
    .some(
      (task) =>
        TERMINAL_STATUSES.has(task.status) &&
        task.detached !== false &&
        task.terminalNotificationSuppressed !== true,
    );
  if (!expectsNotification) return;
  ctx.mockNextResponse({ type: 'text', text: 'notification drain ack' });
  await waitForAssertion(() => {
    const delivered = ctx.allEvents.filter((e) => e.event === 'task.notified').length;
    expect(delivered).toBeGreaterThanOrEqual(1);
  });
  await waitForAssertion(() => {
    const loop = ctx.get(IAgentLoopService);
    expect(loop.snapshot().state).toBe('idle');
    expect(loop.snapshot().hasPendingRequests).toBe(false);
  });
}

describe('AgentTaskService — foreground persistence', () => {
  let sessionDir: string;
  let persistence: ReturnType<typeof createAgentTaskPersistence>;
  let ctx: TestAgentContext;
  let background: IAgentTaskService;

  beforeEach(async () => {
    sessionDir = mkdtempSync(join(tmpdir(), 'bpm-fg-'));
    persistence = createAgentTaskPersistence(sessionDir);
    ctx = await openTestAgent(homeDirServices(sessionDir), taskServices());
    background = ctx.get(IAgentTaskService);
  });

  afterEach(async () => {
    try {
      await drainPendingNotifications(ctx, background);
      await ctx.expectResumeMatches();
    } finally {
      await ctx.dispose();
      rmSync(sessionDir, { recursive: true, force: true });
    }
  });

  const taskJsonPath = (taskId: string): string =>
    join(sessionDir, TASK_TEST_AGENT_SCOPE, 'tasks', `${taskId}.json`);

  it('writes nothing to disk for a foreground task that does not spill or detach', async () => {
    const changes: AgentTaskInfo[] = [];
    background.onDidChangeTask((info) => changes.push(info));
    const taskId = registerForeground(background, immediateProcess(0, 'hello\n'), 'echo', 'demo');

    await background.wait(taskId);
    await waitForAssertion(() => {
      expect(changes.at(-1)).toMatchObject({ taskId, status: 'completed', detached: false });
    });

    expect(existsSync(taskJsonPath(taskId))).toBe(false);
    expect(existsSync(persistence.taskOutputFile(taskId))).toBe(false);

    const snapshot = await background.getOutputSnapshot(taskId, 1_000);
    expect(snapshot.fullOutputAvailable).toBe(false);
    expect(snapshot.preview).toContain('hello');
  });

  it('flushes complete pre-detach output to disk when a foreground task detaches', async () => {
    const { proc, pushStdout, finish } = controllableProcess();
    const taskId = registerForeground(background, proc, 'stream', 'demo');

    pushStdout('before-detach\n');
    await tick();
    expect(existsSync(persistence.taskOutputFile(taskId))).toBe(false);

    expect(background.detach(taskId)?.detached).toBe(true);

    pushStdout('after-detach\n');
    await tick();
    finish(0);
    await background.wait(taskId);

    expect(await background.readOutput(taskId)).toBe('before-detach\nafter-detach\n');
    expect(existsSync(taskJsonPath(taskId))).toBe(true);
  });

  it('spills to disk and keeps the log when foreground output exceeds the buffer', async () => {
    const big = 'a'.repeat(MAX_OUTPUT_BYTES + 1024);
    const taskId = registerForeground(background, immediateProcess(0, big), 'flood', 'demo');

    await background.wait(taskId);

    const snapshot = await background.getOutputSnapshot(taskId, 1_000);

    expect(existsSync(persistence.taskOutputFile(taskId))).toBe(true);
    expect(existsSync(taskJsonPath(taskId))).toBe(true);
    expect(snapshot.fullOutputAvailable).toBe(true);
    expect(snapshot.outputSizeBytes).toBe(big.length);
  });
});
