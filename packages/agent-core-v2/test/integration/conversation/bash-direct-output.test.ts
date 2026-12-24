import { afterEach, describe, expect, test } from 'bun:test';
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { call, say } from '@moonshot-ai/testkit/model';

import { IAgentTaskOutputService } from '#/features/task/agent/taskOutput';
import { ToolResultEvent, ToolUpdated } from '#/agent/toolExecutor/toolExecutorEvents';
import { ISessionEventBus } from '#/app/event/eventBus';

import {
  openTestAgent,
  permissionModeServices,
  realHostServices,
  useTestkitModel,
} from '../../harness';

const getModel = useTestkitModel();
const workDirs: string[] = [];

afterEach(() => {
  while (workDirs.length > 0) {
    const dir = workDirs.pop();
    if (dir !== undefined) rmSync(dir, { recursive: true, force: true });
  }
});

async function createDirectAgent() {
  const workDir = mkdtempSync(join(tmpdir(), 'bash-direct-output-'));
  workDirs.push(workDir);
  const model = getModel();
  const agent = await openTestAgent(
    { cwd: workDir, model },
    permissionModeServices('yolo'),
    await realHostServices(),
  );
  agent.configure({
    modelCapabilities: {
      image_in: false,
      video_in: false,
      tool_use: true,
      thinking: false,
      maxContextSize: 1_000_000,
    },
  });
  return { agent, model, workDir };
}

async function waitForCondition(condition: () => boolean, timeoutMs = 10_000): Promise<void> {
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    if (condition()) return;
    if (Date.now() > deadline) throw new Error('Timed out waiting for condition');
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
}

function singleQuoted(value: string): string {
  return `'${value.replaceAll("'", "'\\''")}'`;
}

describe('Bash direct output file integration', () => {
  test('streams foreground Bash output with contiguous offsets while the child writes output.log directly', async () => {
    const { agent, model, workDir } = await createDirectAgent();
    try {
      const probeFile = join(workDir, 'fds.json');
      const script =
        'const fs=require("node:fs");' +
        'process.stdout.write("alpha\\n");' +
        'process.stderr.write("beta\\n");' +
        'process.stdout.write("世界😀\\n");' +
        'fs.writeFileSync(process.argv[1], JSON.stringify({ out: fs.fstatSync(1).isFile(), err: fs.fstatSync(2).isFile() }))';
      const deltas: { readonly offset: number; readonly text: string }[] = [];
      let taskId: string | undefined;
      const subscription = agent.get(ISessionEventBus).subscribe(ToolUpdated, (event) => {
        if (event.toolCallId !== 'call_fg') return;
        taskId = event.taskId;
        if (event.output !== undefined) deltas.push(event.output);
      });
      try {
        model.script(
          call(
            'Bash',
            { command: `node -e ${singleQuoted(script)} ${singleQuoted(probeFile)}` },
            { id: 'call_fg' },
          ),
          say('done'),
        );

        await agent.rpc.prompt({ input: [{ type: 'text', text: 'Run the probe.' }] });
        await agent.untilTurnEnd();
        await waitForCondition(() => deltas.length > 0 && existsSync(probeFile));

        expect(JSON.parse(readFileSync(probeFile, 'utf8'))).toEqual({ out: true, err: true });
        const expected = 'alpha\nbeta\n世界😀\n';
        expect(model.requests('main')[1]!.texts('tool').join('\n')).toContain(expected);
        expect(deltas.length).toBeGreaterThan(0);
        let nextOffset = 0;
        for (const delta of deltas) {
          expect(delta.offset).toBe(nextOffset);
          nextOffset += Buffer.byteLength(delta.text);
        }
        expect(deltas.map((delta) => delta.text).join('')).toBe(expected);
        expect(taskId).toBeDefined();
        const logPath = agent.get(IAgentTaskOutputService).taskOutputPhysicalPath(taskId!);
        expect(readFileSync(logPath, 'utf8')).toBe(expected);
      } finally {
        subscription.dispose();
      }
    } finally {
      await agent.dispose();
    }
  }, 30_000);

  test('keeps a background command alive past 16 MiB of output and reads its log from disk', async () => {
    const { agent, model, workDir } = await createDirectAgent();
    try {
      const probeFile = join(workDir, 'bg.json');
      const script =
        'const fs=require("node:fs");' +
        'const chunk="x".repeat(1024*1024)+"\\n";' +
        'for(let i=0;i<17;i++) process.stdout.write(chunk);' +
        'process.stdout.write("TAIL_MARKER\\n");' +
        'fs.writeFileSync(process.argv[1], JSON.stringify({ out: fs.fstatSync(1).isFile(), fifo: fs.fstatSync(1).isFIFO() }))';
      let taskId: string | undefined;
      const subscription = agent.get(ISessionEventBus).subscribe(ToolUpdated, (event) => {
        if (event.toolCallId === 'call_bg') taskId = event.taskId;
      });
      try {
        model.script(
          call(
            'Bash',
            {
              command: `node -e ${singleQuoted(script)} ${singleQuoted(probeFile)}`,
              description: 'Write 17 MiB to stdout',
              run_in_background: true,
            },
            { id: 'call_bg' },
          ),
          say('started'),
        );

        await agent.rpc.prompt({ input: [{ type: 'text', text: 'Start the large output task.' }] });
        await agent.untilTurnEnd();

        model.script(say('acknowledged'));
        await waitForCondition(() => existsSync(probeFile), 20_000);
        await agent.untilTurnEnd();

        await waitForCondition(() => {
          if (taskId === undefined) return false;
          const logPath = agent.get(IAgentTaskOutputService).taskOutputPhysicalPath(taskId);
          return (
            existsSync(logPath) &&
            statSync(logPath).size === 17 * (1024 * 1024 + 1) + 'TAIL_MARKER\n'.length
          );
        }, 20_000);

        expect(JSON.parse(readFileSync(probeFile, 'utf8'))).toEqual({ out: true, fifo: false });
        expect(taskId).toBeDefined();
        const outputs = agent.get(IAgentTaskOutputService);
        const logPath = outputs.taskOutputPhysicalPath(taskId!);
        const expectedBytes = 17 * (1024 * 1024 + 1) + 'TAIL_MARKER\n'.length;
        expect(statSync(logPath).size).toBe(expectedBytes);

        let snapshot = await outputs.readTaskOutputSnapshot(taskId!, 64);
        for (let i = 0; i < 40 && snapshot?.preview.endsWith('TAIL_MARKER\n') !== true; i++) {
          await new Promise((resolve) => setTimeout(resolve, 100));
          snapshot = await outputs.readTaskOutputSnapshot(taskId!, 64);
        }
        expect(snapshot?.outputSizeBytes).toBe(expectedBytes);
        expect(snapshot?.truncated).toBe(true);
        expect(snapshot?.preview.endsWith('TAIL_MARKER\n')).toBe(true);

        await waitForCondition(
          () => model.requests('main').at(-1)!.texts('user').join('\n').includes('task.completed'),
          15_000,
        );
      } finally {
        subscription.dispose();
      }
    } finally {
      await agent.dispose();
    }
  }, 40_000);

  test('moves a timed-out foreground command to the background without pipe errors', async () => {
    const { agent, model, workDir } = await createDirectAgent();
    try {
      const probeFile = join(workDir, 'detach.json');
      const script =
        'const fs=require("node:fs");' +
        'fs.writeFileSync(process.argv[1], JSON.stringify({ out: fs.fstatSync(1).isFile(), err: fs.fstatSync(2).isFile() }));' +
        'console.log("before-detach");' +
        'setTimeout(() => { console.log("finished-after-detach"); }, 1200)';
      let taskId: string | undefined;
      const results: { readonly toolCallId: string; readonly output?: unknown }[] = [];
      const bus = agent.get(ISessionEventBus);
      const subscription = bus.subscribe(ToolUpdated, (event) => {
        if (event.toolCallId === 'call_detach') taskId = event.taskId;
      });
      const resultSub = bus.subscribe(ToolResultEvent, (event) => {
        if (event.toolCallId === 'call_detach') results.push(event);
      });
      try {
        model.script(
          call(
            'Bash',
            {
              command: `node -e ${singleQuoted(script)} ${singleQuoted(probeFile)}`,
              timeout: 1,
            },
            { id: 'call_detach' },
          ),
          say('detached'),
        );

        await agent.rpc.prompt({
          input: [{ type: 'text', text: 'Run a command that moves to background.' }],
        });
        await agent.untilTurnEnd();

        model.script(say('acknowledged'));
        await agent.untilTurnEnd();
        await waitForCondition(() => existsSync(probeFile), 10_000);
        await waitForCondition(() => {
          if (taskId === undefined) return false;
          const logPath = agent.get(IAgentTaskOutputService).taskOutputPhysicalPath(taskId);
          return (
            existsSync(logPath) && readFileSync(logPath, 'utf8').includes('finished-after-detach')
          );
        }, 15_000);

        expect(JSON.parse(readFileSync(probeFile, 'utf8'))).toEqual({ out: true, err: true });
        expect(taskId).toBeDefined();
        const logPath = agent.get(IAgentTaskOutputService).taskOutputPhysicalPath(taskId!);
        expect(readFileSync(logPath, 'utf8')).toBe('before-detach\nfinished-after-detach\n');
        const terminalResult = results.find((event) => event.toolCallId === 'call_detach');
        const terminalOutput = JSON.stringify(terminalResult?.output);
        expect(terminalOutput).toContain(`task_id: ${taskId!}`);
        expect(terminalOutput).toContain('before-detach');
        const tail = await agent.get(IAgentTaskOutputService).readTaskOutputTail(taskId!, 4096);
        expect(tail).toBeDefined();
        expect(Buffer.from(tail!.data).toString('utf8')).toContain('finished-after-detach');
      } finally {
        resultSub.dispose();
        subscription.dispose();
      }
    } finally {
      await agent.dispose();
    }
  }, 30_000);
});
