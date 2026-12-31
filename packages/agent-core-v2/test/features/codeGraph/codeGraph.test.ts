import { describe, expect, it, mock } from 'bun:test';
import { randomUUID } from 'node:crypto';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

import type { IInstantiationService } from '#/_base/di/instantiation';
import { IAgentToolExecutorService } from '#/agent/toolExecutor/toolExecutor';
import type { IConfigService } from '#/app/config/config';
import {
  classifyCodeExit,
  type CodeRunOptions,
  runCodeInSubprocess,
} from '#/features/codeGraph/codeExecutor';
import {
  clearCodeGraphCache,
  CODE_GRAPH_RELATIVE_PATH,
  createCodeGraphRuntime,
} from '#/features/codeGraph/graphRuntime';
import {
  createWindowsGuard,
  MEMORY_CAP_BYTES,
  type Win32Kernel32,
} from '#/features/codeGraph/memoryGuard';
import { RunCodeTool } from '#/features/codeGraph/runCodeTool';
import { CODE_GRAPH_SKILL } from '#/features/codeGraph/skill/codeGraphSkill';
import { visibleBuiltinSkills } from '#/features/skill/catalog/builtin/builtin';
import type { RunnableToolExecution, ToolExecution } from '#test/harness/legacyTypes';
import { resolveExecutionForTest } from '#test/tools/fixtures/execute-tool';

const packageRoot = resolve(import.meta.dirname, '../../..');

interface FakeKernel32 extends Win32Kernel32 {
  readonly calls: string[];
  readonly queryBuffers: ArrayBuffer[];
  readonly setBuffers: ArrayBuffer[];
  readonly assignPid: number | undefined;
}

function makeFakeKernel32(peakJobMemoryBytes: number): FakeKernel32 {
  const calls: string[] = [];
  const queryBuffers: ArrayBuffer[] = [];
  const setBuffers: ArrayBuffer[] = [];
  let assignPid: number | undefined;
  const job = {};
  const processHandle = {};
  const api = {
    calls,
    queryBuffers,
    setBuffers,
    get assignPid() {
      return assignPid;
    },
    CreateJobObjectW: () => {
      calls.push('CreateJobObjectW');
      return job;
    },
    SetInformationJobObject: (
      _job: unknown,
      infoClass: number,
      info: ArrayBuffer,
      size: number,
    ) => {
      calls.push(`SetInformationJobObject:${String(infoClass)}:${String(size)}`);
      setBuffers.push(info);
      return true;
    },
    AssignProcessToJobObject: (_job: unknown, _process: unknown) => {
      calls.push('AssignProcessToJobObject');
      assignPid = 4321;
      return true;
    },
    QueryInformationJobObject: (
      _job: unknown,
      infoClass: number,
      info: ArrayBuffer,
      size: number,
      _retLen: unknown,
    ) => {
      calls.push(`QueryInformationJobObject:${String(infoClass)}:${String(size)}`);
      queryBuffers.push(info);
      new DataView(info).setBigUint64(128, 123n, true);
      new DataView(info).setBigUint64(136, BigInt(peakJobMemoryBytes), true);
      return true;
    },
    OpenProcess: () => {
      calls.push('OpenProcess');
      return processHandle;
    },
    CloseHandle: () => {
      calls.push('CloseHandle');
      return true;
    },
  };
  return api as unknown as FakeKernel32;
}

describe('Windows memory guard route', () => {
  it('assigns the process and reads PeakJobMemoryUsed through the extended-limit route', () => {
    const k32 = makeFakeKernel32(MEMORY_CAP_BYTES);
    const guard = createWindowsGuard(4321, MEMORY_CAP_BYTES, k32);

    expect(k32.calls).toEqual([
      'CreateJobObjectW',
      'SetInformationJobObject:9:144',
      'OpenProcess',
      'AssignProcessToJobObject',
    ]);
    const limits = new DataView(k32.setBuffers[0]!);
    expect(limits.getUint32(16, true)).toBe(0x100 | 0x200 | 0x2000);
    expect(limits.getBigUint64(112, true)).toBe(BigInt(MEMORY_CAP_BYTES));
    expect(limits.getBigUint64(120, true)).toBe(BigInt(MEMORY_CAP_BYTES));

    expect(guard.exceeded()).toBe(true);
    expect(k32.calls[4]).toBe('QueryInformationJobObject:9:144');
    const query = new DataView(k32.queryBuffers[0]!);
    expect(query.getBigUint64(136, true)).toBe(BigInt(MEMORY_CAP_BYTES));

    guard.dispose();
    expect(k32.calls.slice(-2)).toEqual(['CloseHandle', 'CloseHandle']);
  });

  it('does not classify a worker exit as memory-limit when the job peak stays below the cap', () => {
    const k32 = makeFakeKernel32(MEMORY_CAP_BYTES - 1);
    const guard = createWindowsGuard(4321, MEMORY_CAP_BYTES, k32);

    expect(guard.exceeded()).toBe(false);
    expect(
      classifyCodeExit({
        memoryLimitExceeded: guard.exceeded(),
        outputLimitHit: false,
        exitCode: 3,
        stderr: 'oh no: Bun has run out of memory.',
      }).kind,
    ).toBe('worker-exit');
  });

  it('keeps the last known peak when a query fails after the cap was reached', () => {
    const k32 = makeFakeKernel32(MEMORY_CAP_BYTES);
    const query = mock(() => true);
    k32.QueryInformationJobObject = (
      _job: unknown,
      infoClass: number,
      info: ArrayBuffer,
      size: number,
      _retLen: unknown,
    ) => {
      k32.calls.push(`QueryInformationJobObject:${String(infoClass)}:${String(size)}`);
      k32.queryBuffers.push(info);
      if (!query()) return false;
      new DataView(info).setBigUint64(136, BigInt(MEMORY_CAP_BYTES), true);
      return true;
    };
    const guard = createWindowsGuard(4321, MEMORY_CAP_BYTES, k32);

    expect(guard.exceeded()).toBe(true);
    query.mockImplementation(() => false);
    expect(guard.exceeded()).toBe(true);
  });
});

describe('code exit classification route', () => {
  const route = {
    memoryLimitExceeded: false,
    outputLimitHit: false,
    exitCode: 3,
    stderr: 'oh no: Bun has run out of memory.',
  };

  it('takes output-limit before memory-limit before worker-exit', () => {
    expect(classifyCodeExit({ ...route, outputLimitHit: true }).kind).toBe('output-limit');
    expect(classifyCodeExit({ ...route, memoryLimitExceeded: true }).kind).toBe('memory-limit');
    expect(classifyCodeExit(route).kind).toBe('worker-exit');
  });

  it('never uses a peak-near-cap heuristic to reach memory-limit', () => {
    expect(classifyCodeExit({ ...route, memoryLimitExceeded: false }).kind).toBe('worker-exit');
    expect(
      classifyCodeExit({ ...route, memoryLimitExceeded: true, outputLimitHit: true }).kind,
    ).toBe('output-limit');
  });

  it('keeps stderr on the worker-exit route and off the memory-limit route', () => {
    expect(classifyCodeExit(route).message).toContain('oh no: Bun has run out of memory.');
    expect(classifyCodeExit({ ...route, memoryLimitExceeded: true }).message).not.toContain(
      'oh no',
    );
  });
});

describe('runCodeShimMain', () => {
  it('runs the shim and reports a completion frame', async () => {
    const shimPath = resolve(packageRoot, 'src/features/codeGraph/codeShimSource.ts');
    const proc = Bun.spawn({
      cmd: [
        process.execPath,
        '-e',
        `import { runCodeShimMain } from ${JSON.stringify(shimPath)}; runCodeShimMain();`,
      ],
      cwd: packageRoot,
      stdin: 'pipe',
      stdout: 'pipe',
      stderr: 'pipe',
      windowsHide: true,
    });
    const stdin = proc.stdin;
    stdin.write(
      '{"code":"return 42","maxOutputChars":100000,"timeoutMs":30000,"toolBridge":false}\n',
    );
    stdin.end();

    const stdout = await new Response(proc.stdout).text();
    await proc.exited;
    expect(stdout.trim()).toBe('{"type":"done","value":42}');
  });
});

describe('runCodeInSubprocess', () => {
  it('runs a program and returns its JSON completion value', async () => {
    const outcome = await runCodeInSubprocess('return 1 + 2;');
    expect(outcome.error).toBeUndefined();
    expect(outcome.value).toBe(3);
    expect(outcome.logs).toEqual([]);
  });

  it('captures console output in emission order', async () => {
    const outcome = await runCodeInSubprocess(`
      console.log('first');
      console.info('second');
      console.warn({ a: 1 });
      return 'done';
    `);
    expect(outcome.error).toBeUndefined();
    expect(outcome.value).toBe('done');
    expect(outcome.logs).toHaveLength(3);
    expect(outcome.logs[0]).toBe('first');
    expect(outcome.logs[1]).toBe('second');
    expect(outcome.logs[2]).toContain('a: 1');
  });

  it('supports top-level await', async () => {
    const outcome = await runCodeInSubprocess(`
      await new Promise((resolve) => setTimeout(resolve, 20));
      return { waited: true };
    `);
    expect(outcome.error).toBeUndefined();
    expect(outcome.value).toEqual({ waited: true });
  });

  it('reports a thrown exception with its stack', async () => {
    const outcome = await runCodeInSubprocess("throw new Error('boom');");
    expect(outcome.error?.kind).toBe('exception');
    expect(outcome.error?.message).toContain('boom');
  });

  it('rejects non-JSON completion values', async () => {
    const outcome = await runCodeInSubprocess('return () => 1;');
    expect(outcome.error?.kind).toBe('invalid-output');
  });

  it('treats a bare return as value: undefined without error', async () => {
    const outcome = await runCodeInSubprocess('const x = 1; return;');
    expect(outcome.error).toBeUndefined();
    expect(outcome.value).toBeUndefined();
  });

  it('processes the final completion frame before classifying a clean worker exit', async () => {
    for (let i = 0; i < 10; i++) {
      const outcome = await runCodeInSubprocess(`return ${i};`);
      expect(outcome.error).toBeUndefined();
      expect(outcome.value).toBe(i);
    }
  });

  it('terminates a runaway program after the timeout', async () => {
    const outcome = await runCodeInSubprocess('await new Promise(() => {});', {
      timeoutMs: 1_000,
      timers: {
        _serviceBrand: undefined,
        setClampedTimeout: (callback) => globalThis.setTimeout(callback, 0),
        setTimeout: (callback) => globalThis.setTimeout(callback, 0),
        clearTimeout: (handle) => {
          globalThis.clearTimeout(handle as ReturnType<typeof globalThis.setTimeout>);
        },
      },
    });
    expect(outcome.error?.kind).toBe('timeout');
    expect(outcome.error?.message).toContain('1000ms');
  });

  it('settles as cancelled when the caller aborts', async () => {
    const controller = new AbortController();
    const run = runCodeInSubprocess('await new Promise(() => {});', {
      signal: controller.signal,
    });
    setTimeout(() => controller.abort(), 50);
    const outcome = await run;
    expect(outcome.error?.kind).toBe('cancelled');
  });

  it('reports a program that calls process.exit() as worker-exit instead of hanging', async () => {
    const outcome = await runCodeInSubprocess("console.log('bye'); process.exit(0);", {
      timeoutMs: 5_000,
    });
    expect(outcome.error?.kind).toBe('worker-exit');
    expect(outcome.error?.message).toContain('exit');
    expect(outcome.logs).toContain('bye');
  });

  it('reports a program that kills itself mid-run as worker-exit instead of hanging', async () => {
    const outcome = await runCodeInSubprocess(
      "console.log('before-crash'); process.kill(process.pid, 'SIGKILL');",
      { timeoutMs: 5_000 },
    );
    expect(outcome.error?.kind).toBe('worker-exit');
    expect(outcome.logs).toContain('before-crash');
  });

  it('fails with output-limit when logs exhaust the shared budget', async () => {
    const outcome = await runCodeInSubprocess(
      `
      for (let i = 0; i < 1000; i++) console.log('line-' + i);
      return 'ok';
    `,
      { maxOutputChars: 2000 },
    );
    expect(outcome.error?.kind).toBe('output-limit');
    expect(outcome.logs.join('\n').length).toBeLessThanOrEqual(2000);
  });

  it('terminates a runaway allocation with memory-limit before the timeout', async () => {
    const started = Date.now();
    const outcome = await runCodeInSubprocess(
      'const a = []; while (true) a.push(new ArrayBuffer(2 ** 40));',
      { timeoutMs: 60_000 },
    );
    expect(Date.now() - started).toBeLessThan(30_000);
    expect(outcome.error?.kind).toBe('memory-limit');
  });

  it('keeps the host usable after a subprocess dies from memory pressure', async () => {
    const crashed = await runCodeInSubprocess(
      'const a = []; while (true) a.push(new ArrayBuffer(2 ** 40));',
      { timeoutMs: 60_000 },
    );
    expect(crashed.error).toBeDefined();
    const after = await runCodeInSubprocess('return 1 + 2;');
    expect(after.error).toBeUndefined();
    expect(after.value).toBe(3);
  });

  it.skipIf(process.platform === 'win32')(
    'kills a grandchild process that would otherwise outlive the run',
    async () => {
      const marker = join(tmpdir(), `kimi-code-grandchild-${randomUUID()}.txt`);
      const outcome = await runCodeInSubprocess(
        `
        const { spawn } = require('node:child_process');
        spawn(
          process.execPath,
          ['-e', 'const fs = require("node:fs"); let n = 0; setInterval(() => { fs.writeFileSync(${JSON.stringify(marker)}, String(n++)); }, 20);'],
          { stdio: 'ignore' },
        );
        await new Promise((resolve) => setTimeout(resolve, 200));
        return 'spawned';
        `,
        { timeoutMs: 10_000 },
      );
      expect(outcome.error).toBeUndefined();

      await new Promise((resolve) => setTimeout(resolve, 300));
      const first = readFileSync(marker, 'utf8');
      await new Promise((resolve) => setTimeout(resolve, 300));
      expect(readFileSync(marker, 'utf8')).toBe(first);
    },
    30_000,
  );
});

describe('RunCodeTool', () => {
  const configStub = {
    _serviceBrand: undefined,
    get: () => undefined,
  } as unknown as IConfigService;

  it('exposes the run_code tool contract and renders results', async () => {
    const tool = new RunCodeTool(configStub);
    expect(tool.name).toBe('run_code');
    expect((tool.parameters['properties'] as Record<string, unknown>)['code']).toBeDefined();

    const execution = resolveExecutionForTest(tool, {
      code: "console.log('hi'); return { n: 42 };",
      timeout_ms: 30_000,
    });
    if (!('execute' in execution)) throw new Error('expected a runnable execution');
    expect(execution.description).toContain('subprocess');
    const result = await execution.execute({
      toolCallId: 't1',
      signal: new AbortController().signal,
    } as Parameters<typeof execution.execute>[0]);
    expect(result.isError).toBe(false);
    expect(result.output).toContain('value: {"n":42}');
    expect(result.output).toContain('logs:');
    expect(result.output).toContain('hi');
  });

  it('marks a failing program as an error result', async () => {
    const tool = new RunCodeTool(configStub);
    const execution = resolveExecutionForTest(tool, {
      code: "throw new Error('nope');",
      timeout_ms: 30_000,
    });
    if (!('execute' in execution)) throw new Error('expected a runnable execution');
    const result = await execution.execute({
      toolCallId: 't2',
      signal: new AbortController().signal,
    } as Parameters<typeof execution.execute>[0]);
    expect(result.isError).toBe(true);
    expect(result.output).toContain('error (exception)');
    expect(result.output).toContain('nope');
  });

  it('routes child tools.* calls through IAgentToolExecutorService', async () => {
    const dispatched: Array<{ name: string; arguments: string; turnId: number }> = [];
    const fakeExecutor = {
      async *execute(
        calls: readonly { id: string; name: string; arguments: string }[],
        options: { turnId: number },
      ) {
        await Promise.resolve();
        for (const call of calls) {
          dispatched.push({
            name: call.name,
            arguments: call.arguments,
            turnId: options.turnId,
          });
          const parsed = JSON.parse(call.arguments) as { path: string };
          yield {
            toolCallId: call.id,
            toolName: call.name,
            result: {
              toolCallId: call.id,
              content: [{ type: 'text' as const, text: `contents:${parsed.path}` }],
              outcome: { type: 'success' as const },
              output: `contents:${parsed.path}`,
              isError: false,
            },
            durationMs: 1,
          };
        }
      },
    } as unknown as IAgentToolExecutorService;
    const fakeInstantiation = makeInstantiationWithExecutor(fakeExecutor);

    const tool = new RunCodeTool(configStub, fakeInstantiation);
    const execution = asRunnableExecution(
      resolveExecutionForTest(tool, {
        code: `
          const [a, b] = await Promise.all([
            tools.read_file({ path: 'a.txt' }),
            tools.read_file({ path: 'b.txt' }),
          ]);
          return { combined: a + '|' + b };
        `,
        timeout_ms: 30_000,
      }),
    );
    const result = await execution.execute({
      toolCallId: 't3',
      turnId: 7,
      signal: new AbortController().signal,
    } as Parameters<typeof execution.execute>[0]);

    expect(result.isError).toBe(false);
    expect(result.output).toContain('value: {"combined":"contents:a.txt|contents:b.txt"}');
    expect(dispatched).toEqual([
      { name: 'read_file', arguments: '{"path":"a.txt"}', turnId: 7 },
      { name: 'read_file', arguments: '{"path":"b.txt"}', turnId: 7 },
    ]);
  });
});

describe('runCodeInSubprocess programmatic tools bridge', () => {
  it('supports sequential and parallel tools.* calls and catches tool errors', async () => {
    const seen: string[] = [];
    const outcome = await runCodeInSubprocess(
      `
      const first = await tools.lookup({ key: 'k1' });
      const [second, third] = await Promise.all([
        tools.lookup({ key: 'k2' }),
        tools.lookup({ key: 'k3' }),
      ]);
      let caught = '';
      try {
        await tools.failing({ reason: 'bad-input' });
      } catch (err) {
        caught = err.toolName + ':' + err.message;
      }
      return { results: [first, second, third], caught, hasThen: typeof tools.then };
      `,
      {
        onToolCall: ({ name, args }) => dispatchMockTool(seen, name, args),
      },
    );

    expect(outcome.error).toBeUndefined();
    expect(outcome.value).toEqual({
      results: ['val:k1', 'val:k2', 'val:k3'],
      caught: 'failing:bad-input',
      hasThen: 'undefined',
    });
    expect(seen).toEqual(['lookup', 'lookup', 'lookup', 'failing']);
  });

  it('rejects recursive run_code calls, standalone mode calls, and budget overflows', async () => {
    const standalone = await runCodeInSubprocess(`
      try {
        await tools.lookup({});
        return 'unexpected';
      } catch (err) {
        return err.message;
      }
    `);
    expect(standalone.error).toBeUndefined();
    expect(standalone.value).toContain('not enabled');

    const guarded = await runCodeInSubprocess(
      `
      const events = [];
      try {
        await tools.run_code({ code: 'return 1' });
      } catch (err) {
        events.push(err.message);
      }
      events.push(await tools.step({ n: 1 }));
      events.push(await tools.step({ n: 2 }));
      try {
        await tools.step({ n: 3 });
      } catch (err) {
        events.push(err.message);
      }
      return events;
      `,
      {
        maxToolCalls: 2,
        onToolCall: ({ args }) =>
          Promise.resolve({
            ok: true,
            output: `ok:${String((args as { n: number }).n)}`,
          }),
      },
    );
    expect(guarded.error).toBeUndefined();
    expect(guarded.value).toEqual([
      'recursive run_code calls are not allowed',
      'ok:1',
      'ok:2',
      'program exceeded maximum of 2 tool calls',
    ]);
  });
});

const SAMPLE_CODE_GRAPH = {
  directed: true,
  graph: { schema_version: 3, graphify_version: '0.9.120' },
  built_at_commit: 'abc123',
  nodes: [
    { id: 'src_a', label: 'a.ts', source_file: 'src/a.ts', community: 1, community_name: 'core' },
    {
      id: 'src_a_alpha',
      label: 'alpha()',
      source_file: 'src/a.ts',
      source_location: 'L2',
      community: 1,
      community_name: 'core',
      metadata: { type_path: 'alpha' },
    },
    { id: 'src_a_box', label: 'Box', source_file: 'src/a.ts', source_location: 'L3' },
    {
      id: 'src_b',
      label: 'b.ts',
      source_file: 'src/b.ts',
      community: 2,
      community_name: 'helpers',
    },
    {
      id: 'src_b_helper',
      label: 'helper()',
      source_file: 'src/b.ts',
      source_location: 'L1',
      community: 2,
      community_name: 'helpers',
    },
    { id: 'src_c', label: 'c.ts', source_file: 'src/c.ts' },
    { id: 'dup_one', label: 'dup()', source_file: 'src/one.ts' },
    { id: 'dup_two', label: 'dup()', source_file: 'src/two.ts' },
  ],
  links: [
    { source: 'src_a', target: 'src_b', relation: 'imports_from', confidence: 'EXTRACTED' },
    { source: 'src_a', target: 'src_a_alpha', relation: 'contains', confidence: 'EXTRACTED' },
    { source: 'src_a', target: 'src_a_box', relation: 'contains', confidence: 'EXTRACTED' },
    { source: 'src_a_alpha', target: 'src_b_helper', relation: 'calls', confidence: 'EXTRACTED' },
    { source: 'src_b', target: 'src_b_helper', relation: 'contains', confidence: 'EXTRACTED' },
    { source: 'src_b_helper', target: 'src_c', relation: 'calls', confidence: 'INFERRED' },
  ],
};

function writeCodeGraphFixture(
  root: string,
  graph: Record<string, unknown> = SAMPLE_CODE_GRAPH,
): string {
  const dir = join(root, 'graphify-out');
  mkdirSync(dir, { recursive: true });
  const path = join(dir, 'graph.json');
  writeFileSync(path, JSON.stringify(graph), 'utf8');
  return path;
}

async function withTempDirAsync<T>(run: (dir: string) => Promise<T>): Promise<T> {
  const dir = mkdtempSync(join(tmpdir(), 'kimi-code-graph-'));
  try {
    return await run(dir);
  } finally {
    clearCodeGraphCache();
    rmSync(dir, { recursive: true, force: true });
  }
}

function makeRunCodeTool(cwd: string): RunCodeTool {
  const configStub = {
    _serviceBrand: undefined,
    get: () => undefined,
  } as unknown as IConfigService;
  const sessionContext = { cwd } as unknown as NonNullable<
    ConstructorParameters<typeof RunCodeTool>[2]
  >;
  return new RunCodeTool(configStub, undefined, sessionContext);
}

async function executeRunCodeTool(tool: RunCodeTool, code: string, toolCallId: string) {
  const execution = resolveExecutionForTest(tool, { code, timeout_ms: 30_000 });
  if (!('execute' in execution)) throw new Error('expected a runnable execution');
  return await execution.execute({
    toolCallId,
    signal: new AbortController().signal,
  } as Parameters<typeof execution.execute>[0]);
}

describe('code graph runtime', () => {
  it('serves info, search, node, neighbors, path, affected, query, god_nodes, and communities', async () => {
    await withTempDirAsync(async (dir) => {
      writeCodeGraphFixture(dir);
      const runtime = createCodeGraphRuntime({ cwd: dir });

      expect(await runtime.call('info')).toMatchObject({
        path: CODE_GRAPH_RELATIVE_PATH,
        nodes: 8,
        links: 6,
        directed: true,
        communities: 2,
        schema_version: 3,
        graphify_version: '0.9.120',
        built_at_commit: 'abc123',
      });

      const search = (await runtime.call('search', { text: 'helper' })) as {
        matches: Array<{ id: string }>;
      };
      expect(search.matches[0]?.id).toBe('src_b_helper');

      const node = (await runtime.call('node', 'alpha')) as {
        node: { id: string; degree: number };
        outgoing: Array<{ source: string; target: string; relation: string; confidence?: string }>;
        incoming: Array<{ source: string; relation: string }>;
      };
      expect(node.node.id).toBe('src_a_alpha');
      expect(node.node.degree).toBe(2);
      expect(node.node).not.toHaveProperty('metadata');
      expect(node.outgoing).toEqual([
        {
          source: 'src_a_alpha',
          target: 'src_b_helper',
          relation: 'calls',
          confidence: 'EXTRACTED',
        },
      ]);
      expect(node.incoming[0]).toMatchObject({ source: 'src_a', relation: 'contains' });

      const fileNode = (await runtime.call('node', { node: 'src/a.ts' })) as {
        node: { id: string };
      };
      expect(fileNode.node.id).toBe('src_a');

      const neighbors = (await runtime.call('neighbors', { node: 'alpha', depth: 1 })) as {
        nodes: Array<{ id: string; distance: number }>;
        links: Array<{ source: string; target: string }>;
      };
      expect(neighbors.nodes.map((entry) => entry.id)).toEqual([
        'src_a_alpha',
        'src_b_helper',
        'src_a',
      ]);
      expect(neighbors.nodes.map((entry) => entry.distance)).toEqual([0, 1, 1]);
      expect(neighbors.links).toHaveLength(2);
      expect(neighbors.links.map((link) => `${link.source}->${link.target}`)).toEqual([
        'src_a_alpha->src_b_helper',
        'src_a->src_a_alpha',
      ]);

      const directedPath = (await runtime.call('path', { from: 'alpha', to: 'src_c' })) as {
        found: boolean;
        distance: number | null;
        nodes: Array<{ id: string }>;
      };
      expect(directedPath.found).toBe(true);
      expect(directedPath.distance).toBe(2);
      expect(directedPath.nodes.map((entry) => entry.id)).toEqual([
        'src_a_alpha',
        'src_b_helper',
        'src_c',
      ]);
      expect(
        ((await runtime.call('path', { from: 'src_c', to: 'alpha' })) as { found: boolean }).found,
      ).toBe(false);
      expect(
        (
          (await runtime.call('path', {
            from: 'src_c',
            to: 'alpha',
            directed: false,
          })) as { found: boolean }
        ).found,
      ).toBe(true);

      const affected = (await runtime.call('affected', { node: 'src_b_helper', depth: 2 })) as {
        count: number;
        nodes: Array<{ id: string; distance: number }>;
      };
      expect(affected.count).toBe(3);
      expect(affected.nodes.map((entry) => entry.id)).toEqual([
        'src_b_helper',
        'src_a_alpha',
        'src_b',
        'src_a',
      ]);
      const callsOnly = (await runtime.call('affected', {
        node: 'src_b_helper',
        depth: 1,
        relation: 'calls',
      })) as { nodes: Array<{ id: string }> };
      expect(callsOnly.nodes.map((entry) => entry.id)).toEqual(['src_b_helper', 'src_a_alpha']);

      const query = (await runtime.call('query', { question: 'helper function' })) as {
        seeds: Array<{ id: string }>;
        nodes: Array<{ id: string }>;
      };
      expect(query.seeds[0]?.id).toBe('src_b_helper');
      expect(query.nodes.some((entry) => entry.id === 'src_a')).toBe(true);

      const gods = (await runtime.call('god_nodes', { top: 5 })) as {
        nodes: Array<{ id: string; degree: number }>;
      };
      expect(gods.nodes.map((entry) => entry.id)).toEqual([
        'src_b_helper',
        'src_a_alpha',
        'src_a_box',
      ]);
      expect(gods.nodes[0]?.degree).toBe(3);
      const allGods = (await runtime.call('god_nodes', { top: 5, includeFiles: true })) as {
        nodes: Array<{ id: string }>;
      };
      expect(allGods.nodes.some((entry) => entry.id === 'src_a')).toBe(true);

      const communities = (await runtime.call('communities', {})) as {
        total: number;
        communities: Array<{ id: string; name: string; size: number }>;
      };
      expect(communities.total).toBe(2);
      expect(communities.communities).toEqual([
        { id: '1', name: 'core', size: 2 },
        { id: '2', name: 'helpers', size: 2 },
      ]);
    });
  });

  it('reports ambiguity, missing nodes, unknown methods, and missing graph files', async () => {
    await withTempDirAsync(async (dir) => {
      writeCodeGraphFixture(dir);
      const runtime = createCodeGraphRuntime({ cwd: dir });
      await expect(runtime.call('node', 'dup()')).rejects.toThrow(/ambiguous node/);
      await expect(runtime.call('node', 'missing')).rejects.toThrow(/node not found/);
      await expect(runtime.call('nope', {})).rejects.toThrow(/unknown graph method/);
      await expect(runtime.call('search', {})).rejects.toThrow(/requires \{ text/);

      const emptyDir = join(dir, 'empty');
      mkdirSync(emptyDir);
      const missing = createCodeGraphRuntime({ cwd: emptyDir });
      await expect(missing.call('nope', {})).rejects.toThrow(/unknown graph method/);
      const failure: unknown = await missing.call('info').then(
        () => undefined,
        (error: unknown) => error,
      );
      expect(failure).toBeInstanceOf(Error);
      const message = (failure as Error).message;
      expect(message).toContain('code graph not found at graphify-out/graph.json');
      expect(message).toContain('/code-graph');
      expect(message).not.toContain('/graphify');
      const customPath = createCodeGraphRuntime({ cwd: emptyDir, graphPath: 'custom/graph.json' });
      await expect(customPath.call('info')).rejects.toThrow(
        /code graph not found at custom\/graph\.json/,
      );
    });
  });

  it('supports undirected raw graphify output with edges and no metadata', async () => {
    await withTempDirAsync(async (dir) => {
      writeCodeGraphFixture(dir, {
        multigraph: true,
        hyperedges: [],
        nodes: [
          { id: 'pkg_a', label: 'pkg/a.ts', source_file: 'pkg/a.ts', source_location: 'L1' },
          {
            id: 'pkg_a_alpha',
            label: 'alpha()',
            source_file: 'pkg/a.ts',
            source_location: 'L2',
            metadata: { type_path: 'alpha' },
            _origin: 'ast',
          },
          { id: 'pkg_b', label: 'pkg/b.ts', source_file: 'pkg/b.ts', source_location: 'L1' },
          {
            id: 'pkg_b_beta',
            label: 'beta()',
            source_file: 'pkg/b.ts',
            source_location: 'L2',
            _origin: 'ast',
          },
          {
            id: 'ref_ext',
            label: 'ref_ext',
            file_type: 'concept',
            type: 'external',
            external: true,
          },
        ],
        links: [],
        edges: [
          { source: 'pkg_a', target: 'pkg_a_alpha', relation: 'contains', confidence: 'EXTRACTED' },
          {
            source: 'pkg_a_alpha',
            target: 'pkg_b_beta',
            relation: 'calls',
            confidence: 'EXTRACTED',
          },
          { source: 'pkg_b', target: 'pkg_b_beta', relation: 'contains', confidence: 'EXTRACTED' },
          {
            source: 'pkg_b_beta',
            target: 'ref_ext',
            relation: 'references',
            confidence: 'EXTRACTED',
          },
        ],
      });
      const runtime = createCodeGraphRuntime({ cwd: dir });
      const info = (await runtime.call('info')) as {
        nodes: number;
        links: number;
        directed: boolean;
        communities: number;
        schema_version?: unknown;
      };
      expect(info).toMatchObject({ nodes: 5, links: 4, directed: false, communities: 0 });
      expect(info.schema_version).toBeUndefined();

      const reversePath = (await runtime.call('path', {
        from: 'ref_ext',
        to: 'pkg_a',
      })) as { found: boolean; distance: number | null; nodes: Array<{ id: string }> };
      expect(reversePath.found).toBe(true);
      expect(reversePath.distance).toBe(3);
      expect(reversePath.nodes.map((entry) => entry.id)).toEqual([
        'ref_ext',
        'pkg_b_beta',
        'pkg_a_alpha',
        'pkg_a',
      ]);

      const affected = (await runtime.call('affected', { node: 'pkg_b_beta', depth: 1 })) as {
        count: number;
        nodes: Array<{ id: string }>;
      };
      expect(affected.count).toBe(3);
      expect(affected.nodes.map((entry) => entry.id)).toEqual([
        'pkg_b_beta',
        'pkg_a_alpha',
        'pkg_b',
        'ref_ext',
      ]);
      const callsOnly = (await runtime.call('affected', {
        node: 'pkg_b_beta',
        depth: 1,
        relation: 'calls',
      })) as { nodes: Array<{ id: string }> };
      expect(callsOnly.nodes.map((entry) => entry.id)).toEqual(['pkg_b_beta', 'pkg_a_alpha']);

      const node = (await runtime.call('node', './pkg/a.ts')) as {
        node: { id: string; [key: string]: unknown };
      };
      expect(node.node.id).toBe('pkg_a');
      const alpha = (await runtime.call('node', 'alpha')) as {
        node: { id: string; [key: string]: unknown };
      };
      expect(alpha.node.id).toBe('pkg_a_alpha');
      expect(alpha.node).not.toHaveProperty('metadata');
      expect(alpha.node).not.toHaveProperty('_origin');

      const gods = (await runtime.call('god_nodes', { top: 5 })) as {
        nodes: Array<{ id: string; degree: number }>;
      };
      expect(gods.nodes.map((entry) => entry.id)).toEqual(['pkg_b_beta', 'pkg_a_alpha']);
      expect(gods.nodes[0]?.degree).toBe(3);
    });
  });

  it('rejects malformed graph files with explicit errors', async () => {
    await withTempDirAsync(async (dir) => {
      const graphPath = writeCodeGraphFixture(dir);
      const runtime = createCodeGraphRuntime({ cwd: dir });
      writeFileSync(graphPath, '{not json', 'utf8');
      await expect(runtime.call('info')).rejects.toThrow(/failed to parse code graph/);
      writeFileSync(graphPath, JSON.stringify({ nodes: 'nope' }), 'utf8');
      await expect(runtime.call('info')).rejects.toThrow(
        /expected a JSON object with a nodes array/,
      );
    });
  });

  it('caps query seeds and nodes by limit', async () => {
    await withTempDirAsync(async (dir) => {
      writeCodeGraphFixture(dir);
      const runtime = createCodeGraphRuntime({ cwd: dir });
      const result = (await runtime.call('query', {
        question: 'helper alpha',
        limit: 1,
      })) as { seeds: unknown[]; nodes: unknown[] };
      expect(result.seeds).toHaveLength(1);
      expect(result.nodes).toHaveLength(1);
    });
  });

  it('filters file hubs and external reference nodes from god_nodes', async () => {
    await withTempDirAsync(async (dir) => {
      const externalRoot = join(dir, 'external');
      writeCodeGraphFixture(externalRoot, {
        nodes: [
          {
            id: 'ref_ext',
            label: 'ref_ext',
            file_type: 'concept',
            type: 'external',
            external: true,
          },
          { id: 'src_x', label: 'sub/dir/x.ts', source_file: 'src/sub/dir/x.ts' },
          { id: 'src_x_fn', label: 'fn()', source_file: 'src/sub/dir/x.ts' },
        ],
        links: [
          { source: 'src_x_fn', target: 'ref_ext', relation: 'references' },
          { source: 'src_x', target: 'src_x_fn', relation: 'contains' },
          { source: 'ref_ext', target: 'src_x_fn', relation: 'calls' },
        ],
      });
      const runtime = createCodeGraphRuntime({ cwd: externalRoot });
      const defaults = (await runtime.call('god_nodes', { top: 5 })) as {
        nodes: Array<{ id: string }>;
      };
      expect(defaults.nodes.map((entry) => entry.id)).toEqual(['src_x_fn']);
      const withExternal = (await runtime.call('god_nodes', {
        top: 5,
        includeExternal: true,
        includeFiles: true,
      })) as { nodes: Array<{ id: string }> };
      expect(withExternal.nodes.map((entry) => entry.id)).toEqual(['src_x_fn', 'ref_ext', 'src_x']);
    });
  });

  it('caches parsed graphs per path, honors display paths, and reloads on change', async () => {
    await withTempDirAsync(async (dir) => {
      clearCodeGraphCache();
      writeCodeGraphFixture(dir);
      const first = (await createCodeGraphRuntime({ cwd: dir }).call('info')) as {
        nodes: number;
        cache_entries: number;
      };
      expect(first).toMatchObject({ nodes: 8, cache_entries: 1 });

      const aliased = createCodeGraphRuntime({
        cwd: dir,
        graphPath: './graphify-out/graph.json',
      });
      const aliasedInfo = (await aliased.call('info')) as { path: string; cache_entries: number };
      expect(aliasedInfo.path).toBe('./graphify-out/graph.json');
      expect(aliasedInfo.cache_entries).toBe(1);

      writeCodeGraphFixture(dir, {
        ...SAMPLE_CODE_GRAPH,
        nodes: [
          ...SAMPLE_CODE_GRAPH.nodes,
          { id: 'extra', label: 'extra()', source_file: 'src/extra.ts' },
        ],
      });
      const second = (await createCodeGraphRuntime({ cwd: dir }).call('info')) as {
        nodes: number;
      };
      expect(second.nodes).toBe(9);
    });
  });

  it('bounds the parsed graph cache', async () => {
    await withTempDirAsync(async (dir) => {
      clearCodeGraphCache();
      const entries: number[] = [];
      for (const name of ['one', 'two', 'three']) {
        const root = join(dir, name);
        writeCodeGraphFixture(root);
        const info = (await createCodeGraphRuntime({ cwd: root }).call('info')) as {
          cache_entries: number;
        };
        entries.push(info.cache_entries);
      }
      expect(entries).toEqual([1, 2, 2]);
    });
  });

  it('serves concurrent calls through one worker and recovers after a cache clear', async () => {
    await withTempDirAsync(async (dir) => {
      writeCodeGraphFixture(dir);
      const runtime = createCodeGraphRuntime({ cwd: dir });
      const [info, search, path] = await Promise.all([
        runtime.call('info'),
        runtime.call('search', { text: 'helper', limit: 2 }),
        runtime.call('path', { from: 'alpha', to: 'src_c' }),
      ]);
      expect(info).toMatchObject({ nodes: 8, cache_entries: 1 });
      expect((search as { matches: Array<{ id: string }> }).matches[0]?.id).toBe('src_b_helper');
      expect((path as { found: boolean; distance: number }).found).toBe(true);
      expect((path as { distance: number }).distance).toBe(2);

      clearCodeGraphCache();
      const cleared = (await runtime.call('info')) as { cache_entries: number };
      expect(cleared.cache_entries).toBe(1);
    });
  });
});

describe('run_code graphify bridge', () => {
  it('supports parallel graphify.* calls, errors, and standalone rejection', async () => {
    const seen: string[] = [];
    const outcome = await runCodeInSubprocess(
      `
      const [search, info] = await Promise.all([
        graphify.search({ text: 'alpha' }),
        graphify.info(),
      ]);
      let caught = '';
      try {
        await graphify.node({ node: 'missing' });
      } catch (err) {
        caught = err.method + ':' + err.message;
      }
      return { search, info, caught };
      `,
      {
        onGraphCall: ({ method }) => {
          seen.push(method);
          const responses: Record<string, { ok: boolean; error?: string; output?: unknown }> = {
            search: { ok: true, output: { method: 'search', args: { text: 'alpha' } } },
            info: { ok: true, output: { method: 'info', args: {} } },
            node: { ok: false, error: 'node not found' },
          };
          return Promise.resolve(
            responses[method] as { ok: boolean; error?: string; output?: unknown },
          );
        },
      },
    );
    expect(outcome.error).toBeUndefined();
    expect(outcome.value).toEqual({
      search: { method: 'search', args: { text: 'alpha' } },
      info: { method: 'info', args: {} },
      caught: 'node:node not found',
    });
    expect(seen).toEqual(['search', 'info', 'node']);

    const standalone = await runCodeInSubprocess(`
      try {
        await graphify.info();
        return 'unexpected';
      } catch (err) {
        return err.message;
      }
    `);
    expect(standalone.error).toBeUndefined();
    expect(standalone.value).toContain('not enabled');

    const limited = await runCodeInSubprocess(
      `
      const events = [];
      events.push(await graphify.step({ n: 1 }));
      events.push(await graphify.step({ n: 2 }));
      try {
        await graphify.step({ n: 3 });
      } catch (err) {
        events.push(err.message);
      }
      return events;
      `,
      {
        maxGraphCalls: 2,
        onGraphCall: ({ args }) => Promise.resolve({ ok: true, output: args }),
      },
    );
    expect(limited.error).toBeUndefined();
    expect(limited.value).toEqual([
      { n: 1 },
      { n: 2 },
      'program exceeded maximum of 2 code graph calls',
    ]);
  });

  it('exposes the cached workspace graph through RunCodeTool', async () => {
    await withTempDirAsync(async (dir) => {
      writeCodeGraphFixture(dir);
      const tool = makeRunCodeTool(dir);
      const result = await executeRunCodeTool(
        tool,
        `
        const [info, search, neighbors, path] = await Promise.all([
          graphify.info(),
          graphify.search({ text: 'helper', limit: 2 }),
          graphify.neighbors({ node: 'alpha', depth: 1 }),
          graphify.path({ from: 'alpha', to: 'src_c' }),
        ]);
        return {
          nodes: info.nodes,
          first: search.matches[0].id,
          neighborIds: neighbors.nodes.map((node) => node.id),
          pathFound: path.found,
          distance: path.distance,
        };
        `,
        'graph-e2e',
      );
      expect(result.isError).toBe(false);
      expect(result.output).toContain('"nodes":8');
      expect(result.output).toContain('"first":"src_b_helper"');
      expect(result.output).toContain('"neighborIds":["src_a_alpha","src_b_helper","src_a"]');
      expect(result.output).toContain('"pathFound":true');
      expect(result.output).toContain('"distance":2');
    });
  });

  it('surfaces graph lookup errors through the tool result', async () => {
    await withTempDirAsync(async (dir) => {
      const tool = makeRunCodeTool(dir);
      const missing = await executeRunCodeTool(
        tool,
        'return await graphify.info();',
        'graph-missing',
      );
      expect(missing.isError).toBe(true);
      expect(missing.output).toContain('code graph not found at graphify-out/graph.json');
      expect(missing.output).toContain('/code-graph');
      expect(missing.output).not.toContain('/graphify');

      writeCodeGraphFixture(dir);
      const notFound = await executeRunCodeTool(
        tool,
        "return await graphify.node({ node: 'does-not-exist' });",
        'graph-node-missing',
      );
      expect(notFound.isError).toBe(true);
      expect(notFound.output).toContain('node not found: "does-not-exist"');
    });
  });

  it('enforces graph payload and result limits and recovers from serialization errors', async () => {
    const seen: string[] = [];
    const oversizedArgs = await runCodeInSubprocess(
      `
      try {
        await graphify.echo({ blob: 'x'.repeat(300 * 1024) });
        return 'unexpected';
      } catch (err) {
        return err.message;
      }
      `,
      {
        onGraphCall: ({ method }) => {
          seen.push(method);
          return Promise.resolve({ ok: true, output: { ok: true } });
        },
      },
    );
    expect(oversizedArgs.error).toBeUndefined();
    expect(oversizedArgs.value).toContain('arguments exceed payload limit');
    expect(seen).toEqual([]);

    const oversizedResult = await runCodeInSubprocess(
      `
      try {
        await graphify.echo({});
        return 'unexpected';
      } catch (err) {
        return err.message;
      }
      `,
      {
        onGraphCall: () => Promise.resolve({ ok: true, output: { blob: 'y'.repeat(300 * 1024) } }),
      },
    );
    expect(oversizedResult.error).toBeUndefined();
    expect(oversizedResult.value).toContain('exceeded the 256 KB limit');

    const circularSeen: string[] = [];
    const circular = await runCodeInSubprocess(
      `
      const loop = {};
      loop.self = loop;
      let caught = '';
      try {
        await graphify.search(loop);
      } catch (err) {
        caught = err.message;
      }
      const info = await graphify.info();
      return { caught, info };
      `,
      {
        onGraphCall: ({ method, args }) => {
          circularSeen.push(method);
          return Promise.resolve({ ok: true, output: args });
        },
      },
    );
    expect(circular.error).toBeUndefined();
    expect((circular.value as { caught: string }).caught.length).toBeGreaterThan(0);
    expect((circular.value as { info: unknown }).info).toEqual({});
    expect(circularSeen).toEqual(['info']);
  });

  it('converts synchronous graph bridge throws and pending timeouts into bounded errors', async () => {
    const throwing = (() => {
      throw new Error('sync boom');
    }) as unknown as CodeRunOptions['onGraphCall'];
    const thrown = await runCodeInSubprocess(
      `
      try {
        await graphify.info();
        return 'unexpected';
      } catch (err) {
        return err.message;
      }
      `,
      { timeoutMs: 1_000, onGraphCall: throwing },
    );
    expect(thrown.error).toBeUndefined();
    expect(thrown.value).toBe('sync boom');

    const timedOut = await runCodeInSubprocess('await graphify.info();', {
      timeoutMs: 1_000,
      timers: {
        _serviceBrand: undefined,
        setClampedTimeout: (callback) => globalThis.setTimeout(callback, 0),
        setTimeout: (callback) => globalThis.setTimeout(callback, 0),
        clearTimeout: (handle) => {
          globalThis.clearTimeout(handle as ReturnType<typeof globalThis.setTimeout>);
        },
      },
      onGraphCall: () => new Promise(() => {}),
    });
    expect(timedOut.error?.kind).toBe('timeout');
  });
});

describe('code-graph builtin skill', () => {
  it('is merged into the codeGraph module and listed as a builtin skill', () => {
    expect(CODE_GRAPH_SKILL.name).toBe('code-graph');
    expect(CODE_GRAPH_SKILL.source).toBe('builtin');
    expect(CODE_GRAPH_SKILL.description).toContain('graphify');
    expect(CODE_GRAPH_SKILL.content).toContain('graphify.affected');
    expect(CODE_GRAPH_SKILL.content).toContain('graphify-out/graph.json');
    expect(CODE_GRAPH_SKILL.content).toContain('graphify extract . --code-only');
    const skills = visibleBuiltinSkills(true).filter((entry) => entry.name === 'code-graph');
    expect(skills).toHaveLength(1);
    expect(skills[0]?.description).toBe(CODE_GRAPH_SKILL.description);
  });
});

function makeInstantiationWithExecutor(
  fakeExecutor: IAgentToolExecutorService,
): IInstantiationService {
  return {
    invokeFunction: <R>(fn: (accessor: { get: <T>(id: unknown) => T }) => R) =>
      fn({
        get: <T>(id: unknown) => {
          if (id === IAgentToolExecutorService) return fakeExecutor as T;
          throw new Error(`unexpected service ${String(id)}`);
        },
      }),
  } as unknown as IInstantiationService;
}

function asRunnableExecution(execution: ToolExecution): RunnableToolExecution {
  if (!('execute' in execution)) throw new Error('expected a runnable execution');
  return execution;
}

function dispatchMockTool(seen: string[], name: string, args: unknown) {
  seen.push(name);
  if (name === 'failing') {
    return Promise.resolve({ ok: false, error: (args as { reason: string }).reason });
  }
  return Promise.resolve({ ok: true, output: `val:${(args as { key: string }).key}` });
}
