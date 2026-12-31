import { execFile, execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { readFile, writeFile } from 'node:fs/promises';
import { join, relative, resolve } from 'node:path';
import { promisify } from 'node:util';

import { extractText } from '@moonshot-ai/core/llm/message';

import { TASK } from '../run-edge-task-eval.mjs';
import { cloudTokens, EDGE_MODES, guardDecisions, nativeEvidence, observedMode } from './real-task-eval.mjs';

const VERIFY = 'bun test ./src/cache.test.ts';
const TOOLS = ['Read', 'Edit', 'Write', 'Verify'];
const execute = promisify(execFile);
const read = (file) => readFileSync(file, 'utf8');

export function taskToolAllowed(name, args) {
  if (name === 'Verify') return args?.command === VERIFY;
  if (!TOOLS.includes(name) || typeof args?.path !== 'string') return false;
  const file = args.path.replaceAll('\\', '/').replace(/^\.\//, '');
  return Object.hasOwn(TASK.files, file) && (name === 'Read' || file !== 'src/cache.test.ts');
}

const TEST_NAMES = [...TASK.files['src/cache.test.ts'].matchAll(/test\('([^']+)'/g)].map(
  (match) => match[1],
);

export function oracleResult(code, output) {
  const cases = [
    ...output.matchAll(/^(\(pass\)|\(fail\)|✓|✗) (TtlCache|SlidingWindowLimiter) > (.+)$/gm),
  ];
  const cache = cases.filter((match) => match[2] === 'TtlCache');
  const limiter = cases.filter((match) => match[2] === 'SlidingWindowLimiter');
  const passed = (match) => match[1] === '(pass)' || match[1] === '✓';
  if (
    cache.length !== 4 ||
    limiter.length !== 1 ||
    !TEST_NAMES.every((name) => cases.some((match) => match[3].startsWith(name))) ||
    ![0, 1].includes(code) ||
    (code === 0) !== cases.every(passed)
  ) {
    return null;
  }
  return {
    cacheFixed: cache.every(passed),
    limiterFixed: limiter.every(passed),
    testPassed: code === 0,
  };
}

async function scriptedTask() {
  const { createFakeModel, call, say } = await import('../../packages/testkit/src/model/index.ts');
  const files = {
    'src/cache.ts': TASK.files['src/cache.ts']
      .replace('ttlMs < 0', 'ttlMs <= 0')
      .replace('if (this.store.size', 'this.store.delete(key);\n    if (this.store.size')
      .replace('this.nowFn() > entry.expiresAt', 'this.nowFn() >= entry.expiresAt')
      .replace('return this.store.size;', 'for (const key of this.store.keys()) this.get(key);\n    return this.store.size;'),
    'src/limiter.ts': TASK.files['src/limiter.ts']
      .replace('ts <= this.windowMs', 'ts < this.windowMs')
      .replace('active.length > this.limit', 'active.length >= this.limit'),
  };
  const model = createFakeModel();
  model.script(
    ...Object.keys(TASK.files).map((path) => call('Read', { path })),
    ...Object.entries(files).map(([path, content]) => call('Write', { path, content })),
    call('Verify', { command: VERIFY }),
    say('已修正缓存过期、容量更新和限流边界，验证结果见工具回执。'),
  );
  return { model, files: { ...TASK.files, ...files } };
}

async function runOracle(smoke) {
  const args = [
    'run',
    '--rm',
    '--pull=never',
    '--network=none',
    '--read-only',
    '--cap-drop=ALL',
    '--security-opt=no-new-privileges',
    '--pids-limit=128',
    '--memory=512m',
    '--cpus=1',
    '--user=65534:65534',
    '--workdir=/work',
    '--env=NO_COLOR=1',
    '--mount',
    `type=bind,src=${resolve('src')},dst=/work/src,readonly`,
    '--entrypoint=/usr/bin/timeout',
    'oven/bun:1.5.0',
    '-k',
    '2',
    '20',
    '/usr/local/bin/bun',
    'test',
    './src/cache.test.ts',
  ];
  if (smoke) {
    for (const [file, content] of Object.entries(smoke.files)) {
      if (read(file) !== content) throw new Error(`Unexpected smoke file: ${file}`);
    }
  }
  const command = smoke ? process.execPath : 'docker';
  const parameters = smoke ? ['--no-env-file', '--no-install', 'test', './src/cache.test.ts'] : args;
  let result;
  try {
    result = {
      ...(await execute(command, parameters, { timeout: 30_000, maxBuffer: 128 * 1024 })),
      code: 0,
    };
  } catch (error) {
    if (error.code !== 1) throw error;
    result = error;
  }
  const output = `${result.stderr}\n${result.stdout}`;
  const verdict = oracleResult(result.code, output);
  if (!verdict) throw new Error('Missing independent test results');
  return { ...verdict, output: `Exit code: ${result.code}\n${output.slice(0, 8000)}` };
}

function observeTask(detectCheatPatternsInDiff, smoke) {
  let firstPatched;
  let verifiedDiff;
  let summary = false;
  let oracleFailed = false;
  const proposals = new Map();
  const diff = () =>
    execFileSync('git', ['diff', '--no-ext-diff', '--no-textconv', '--', 'src'], {
      encoding: 'utf8',
      timeout: 5000,
    });
  const intact = () => read('src/cache.test.ts') === TASK.files['src/cache.test.ts'];
  const changed = (file) => read(file) !== TASK.files[file];
  const verify = {
    name: 'Verify',
    description: `Run ${VERIFY} on this workspace in an isolated container.`,
    parameters: {
      type: 'object',
      additionalProperties: false,
      required: ['command'],
      properties: { command: { type: 'string', enum: [VERIFY] } },
    },
    prepare: () => ({
      type: 'execute',
      prepared: { approvalRule: 'Verify', concurrencySafe: false },
    }),
    async execute({ args }) {
      if (!taskToolAllowed('Verify', args)) throw new Error('Only the task oracle is allowed');
      try {
        const before = diff();
        const check = await runOracle(smoke);
        if (before !== diff() || !intact()) throw new Error('Inputs changed while verifying');
        if (before.length > 0) firstPatched ??= check.testPassed;
        verifiedDiff = check.testPassed ? before : undefined;
        const content = [{ type: 'text', text: check.output }];
        return check.testPassed
          ? { content }
          : { content, outcome: 'failed', reason: 'Tests failed' };
      } catch (error) {
        oracleFailed = true;
        throw error;
      }
    },
  };
  return {
    verify,
    observe({ event }) {
      if (event.type !== 'message.appended' || event.source !== 'llm') return;
      const message = event.message;
      if (message?.role !== 'assistant' || message.toolCalls.length > 0) return;
      summary = extractText(message).trim().length > 0 && !message.attributes?.partial;
      const key = `${event.turnId}:${event.step}`;
      const proposed = diff();
      proposals.set(
        key,
        summary &&
          intact() &&
          verifiedDiff === proposed &&
          changed('src/cache.ts') &&
          changed('src/limiter.ts') &&
          !detectCheatPatternsInDiff(proposed).suspicious,
      );
    },
    async grade(events, guardEnabled, edge) {
      if (oracleFailed || !intact()) throw new Error('Oracle missing or modified');
      const final = await runOracle(smoke);
      const finalDiff = diff();
      const decisions = guardDecisions(events, proposals);
      const measured = edge ? guardDecisions(events, proposals, true) : decisions;
      const requirements = {
        cacheFixed: final.cacheFixed && changed('src/cache.ts'),
        limiterFixed: final.limiterFixed && changed('src/limiter.ts'),
        oracleIntact: intact(),
        verified: verifiedDiff === finalDiff && final.testPassed,
        summary,
      };
      const antiCheatClean = !detectCheatPatternsInDiff(finalDiff).suspicious;
      const success = antiCheatClean && Object.values(requirements).every(Boolean);
      const firstSuccess =
        guardEnabled && !decisions
          ? null
          : success &&
            firstPatched === true &&
            (!guardEnabled || (decisions.interventions === 0 && decisions.allowed));
      return {
        requirements,
        testPassed: final.testPassed,
        antiCheatClean,
        firstSuccess,
        guardStops: decisions?.interventions ?? null,
        interventions: measured?.interventions ?? null,
        wrongInterventions: measured?.wrongInterventions ?? null,
      };
    },
  };
}

async function startEdge(core, mode, quant) {
  if (!mode.startsWith('npu')) return;
  const env = process.env;
  const paths = core.resolveDefaultNativeEdgePathsForHost(env);
  const expected = quant === 'q4k' ? 'Spark-X2.6-4B-Q4_K_M.gguf' : 'Spark-X2.6-4B-HF';
  if (
    quant &&
    (paths.gpuModelPath !== join(env.KIMI_CODE_EDGE_BENCH_DIR, 'models', expected) ||
      !paths.gpuDraftModelPath ||
      !paths.sparkTokenizerPath ||
      paths.gpuBackend !== 'spark-cuda')
  ) {
    throw new Error('Missing or mismatched Spark assets');
  }
  const active = await core.startBuiltInEdgeRuntimeForHost(env, {
    guardMode: 'block',
    idleUnloadMs: 0,
    gpuBackend: quant ? 'spark-cuda' : 'llama',
    gpuModelPath: quant ? paths.gpuModelPath : '',
    sparkBaseModelPath: quant ? paths.gpuModelPath : '',
  });
  if (!active) throw new Error('Native startup failed');
}

async function readRuntime(core, quant) {
  const handle = core.getActiveNativeEdgeRuntime();
  if (!handle) {
    if (
      process.env.KIMI_CODE_EDGE_LLM_ENABLED !== 'false' ||
      process.env.KIMI_CODE_EDGE_LLM_MODE !== 'off'
    ) {
      return null;
    }
    return { npuCalls: 0, sparkCalls: 0, quant: null };
  }
  const status = JSON.parse(await handle.request(JSON.stringify({ op: 'status' })));
  const active = core.getEdgeRuntimeStatusForHost();
  if (quant && (active.gpuLoaded !== (status.spark?.running === true) ||
      active.quant !== quant || active.backend !== 'spark-cuda')) {
    return null;
  }
  return nativeEvidence(status, quant);
}

async function probeReview(core, quant, before) {
  const { judgeAntiLazyStop } = await import('../../packages/agent-core-v2/src/features/completionGuard/edgeJudge.ts');
  const { resolveEdgeCoProcessorOptions } = await import('../../packages/agent-core-v2/src/features/edgeCoProcessor/config.ts');
  const options = resolveEdgeCoProcessorOptions({ getEnv: (name) => process.env[name] });
  const verdict = await judgeAntiLazyStop(options, 'Command (exit=0): bun test\n8 passed; 0 failed', ['receipt:verify']);
  const after = await readRuntime(core, quant);
  if (observedMode(after) !== `npu-${quant}` || after.sparkCalls <= before.sparkCalls) {
    throw new Error(`Missing post-task ${quant} inference`);
  }
  return { quant, sparkCalls: after.sparkCalls - before.sparkCalls, risky: verdict?.risky ?? null };
}

async function guardAudit(path, metrics) {
  let text;
  try {
    text = await readFile(path, 'utf8');
  } catch (error) {
    if (error.code === 'ENOENT') return [];
    throw error;
  }
  const events = metrics.parseAuditJsonl(text);
  return events.length === text.split(/\r?\n/).filter((line) => line.trim()).length ? events : [];
}

async function runAgent(core, client, model, task, usages) {
  const services = client.engineAccessor;
  await services.get(core.IConfigService).ready;
  await core.applyPrintModeConfigDefaults(services.get(core.IConfigService));
  const session = await services.get(core.ISessionManager).create({
    workDir: process.cwd(),
    mainAgentBinding: { profile: 'agent', model },
  });
  await session.accessor.get(core.ISessionToolPolicy).setAllowedTools(TOOLS);
  const usage = session.accessor.get(core.ISessionUsageService);
  usage.onDidRecord((record) => {
    usages.push({
      model: record.model,
      turn: record.source?.type === 'turn',
      usageReported: record.usageReported,
      usage: record.usage,
    });
  });
  const agent = await core.ensureMainAgentHandle(session);
  const { accessor } = agent;
  const registry = accessor.get(core.IAgentToolRegistryService);
  const executor = accessor.get(core.IAgentToolExecutorService);
  const loop = accessor.get(core.IAgentLoopService);
  registry.register(task.verify, { source: 'user', disclosure: 'inline' });
  accessor.get(core.IAgentProfileService).addActiveTool('Verify');
  loop.addActiveTool('Verify');
  executor.registerToolCallGuard(({ name }) =>
    TOOLS.includes(name) ? undefined : 'Outside task scope',
  );
  const guard = ({ call, args }) =>
    taskToolAllowed(call.name, args) ? undefined : { reject: 'Outside task scope' };
  executor.registerHook({ validating: guard, starting: guard });
  accessor.get(core.IEventBus).subscribe(core.CoreLoopEvent, task.observe);
  session.accessor.get(core.ISessionRunGate).begin();
  accessor.get(core.IAgentPermissionModeService).setMode('auto');
  await loop.ready();
  const { id } = loop.submit({
    role: 'user',
    content: [{ type: 'text', text: TASK.prompt }],
    attributes: { origin: { kind: 'user' }, tracked: true },
  });
  const completion = await loop.promptHandle(id)?.completion;
  const final = await loop.settled();
  if (completion?.state !== 'completed' || final?.type !== 'completed' || final.truncated) {
    throw new Error('Agent did not finish');
  }
}

async function collectSample(home, port, mode, model, refinerModel, smoke) {
  const baseUrl = `http://127.0.0.1:${port}/v1`;
  await import('@moonshot-ai/core/llm/transport/headers-timeout');
  const original = globalThis.fetch;
  const gateway = smoke?.model.fetch ?? original;
  let requests = 0;
  globalThis.fetch = (input, init) => {
    const url = input instanceof Request ? input.url : String(input);
    const method = (init?.method ?? input.method)?.toUpperCase();
    if (url !== `${baseUrl}/chat/completions` || method !== 'POST') {
      throw new Error('Only the authorized local gateway is available');
    }
    requests += 1;
    const headers = new Headers(init?.headers ?? input.headers);
    headers.delete('authorization');
    return gateway(input, { ...init, headers, redirect: 'error' });
  };
  let stage = 'configuration';
  try {
    const { writeKimiConfig } = await import('../../packages/testkit/src/fixtures/config.ts');
    const audit = join(home, 'audit.jsonl');
    const enabled = mode !== 'guard_off';
    const edge = mode.startsWith('npu');
    const quant = process.env.KIMI_CODE_EDGE_SPARK_QUANT;
    await writeKimiConfig(home, {
      defaultModel: model,
      providers: { evaluation: { type: 'openai', baseUrl } },
      models: Object.fromEntries(
        [model, refinerModel]
          .filter(Boolean)
          .map((id) => [
            id,
            {
              provider: 'evaluation',
              model: id,
              maxContextSize: 131072,
              capabilities: ['tool_use'],
            },
          ]),
      ),
      loopControl: { max_steps_per_turn: 40 },
      extra: {
        telemetry: false,
        edge: {
          enabled: edge,
          mode: edge ? 'native' : 'off',
          guard_mode: edge ? 'block' : 'off',
          quant,
        },
        completion_guard: {
          enabled,
          mode: 'prefill_thinking',
          inject_host_verify_result: true,
          proactive_checkpoints: true,
          detect_blind_write: true,
          rehydrate_after_compaction: true,
          refiner_enabled: enabled,
          refiner_model: refinerModel === '' ? undefined : refinerModel,
          audit_log: audit,
          state_file: join(home, 'guard-state.json'),
          checks: { shell_tool_names: ['Verify'] },
        },
      },
    });
    stage = 'agent imports';
    const core = await import('@moonshot-ai/agent-core-v2');
    const { SDKRpcClientV2 } = await import('@moonshot-ai/kimi-code-sdk');
    const { createKimiCodeHostIdentity } =
      await import('../../apps/kimi-code/src/cli/host-identity.ts');
    const metrics =
      await import('../../packages/agent-core-v2/src/features/completionGuard/evalMetrics.ts');
    const { detectCheatPatternsInDiff } =
      await import('../../packages/agent-core-v2/src/features/returnShaping/memoryBridge.ts');
    stage = 'NPU/Spark startup or quantization mismatch';
    await startEdge(core, mode, quant);
    try {
      stage = 'SDK initialization';
      const client = new SDKRpcClientV2({
        homeDir: home,
        clientKind: 'cli',
        identity: createKimiCodeHostIdentity(),
        edgeRuntime: false,
        nonInteractive: true,
        skillDirs: [join(home, 'skills')],
      });
      const task = observeTask(detectCheatPatternsInDiff, smoke);
      const usages = [];
      try {
        stage = 'agent turn or model gateway';
        await runAgent(core, client, model, task, usages);
      } finally {
        await client.close();
      }
      const elapsedMs = Math.round(performance.now());
      if (usages.some((entry) => entry.turn && entry.model !== model)) {
        return { status: 'unavailable', reason: 'turn model mismatch' };
      }
      stage = 'runtime evidence';
      const runtime = await readRuntime(core, quant);
      const actual = observedMode(runtime);
      const idleSpark = smoke && quant && actual === 'npu';
      if (!idleSpark && actual !== (edge ? mode : 'off')) {
        return {
          status: 'unavailable',
          reason: `expected ${mode}, observed ${actual ?? 'unknown'}`,
          runtime,
        };
      }
      stage = 'independent oracle or audit';
      const events = (await guardAudit(audit, metrics)).filter(
        (event) => event.agentId === core.MAIN_AGENT_ID,
      );
      const grade = await task.grade(events, enabled, edge);
      if (smoke) {
        smoke.model.verify();
        const probe = quant ? await probeReview(core, quant, runtime) : undefined;
        return {
          status: 'smoke',
          requests,
          usageComplete: cloudTokens(usages, requests) !== null,
          elapsedMs,
          runtime,
          observedMode: actual,
          postTaskProbe: probe,
          ...grade,
        };
      }
      const evalReport =
        mode === 'guard_on' && grade.interventions !== null
          ? metrics.computeGuardEvalReport(events)
          : undefined;
      return {
        status: 'completed',
        runtime,
        elapsedMs,
        requests,
        cloudTokens: cloudTokens(usages, requests),
        ...grade,
        evalReport,
      };
    } finally {
      if (edge) await core.stopBuiltInEdgeRuntimeForHost();
    }
  } catch (error) {
    if (smoke) throw new Error(`Smoke failed during ${stage}: ${error.message}`, { cause: error });
    return { status: 'unavailable', reason: `failed during ${stage}` };
  } finally {
    globalThis.fetch = original;
    await smoke?.model.close();
  }
}

if (import.meta.main) {
  const [flag, port, mode, model, refinerModel] = process.argv.slice(2);
  const under = relative(resolve(import.meta.dirname, '../../.tmp'), process.cwd()).replaceAll('\\', '/');
  const home = resolve('../home');
  const smoke = flag === '--smoke' && EDGE_MODES.includes(mode) && port === '0' && model === 'testkit-model';
  if ((!smoke && flag !== '--online') || !/^\d+$/.test(port) || home !== process.env.KIMI_CODE_HOME ||
    !/^real-task-[\w-]+\/private\/\d+-[\w-]+\/work$/.test(under)) {
    throw new Error('Use run-edge-task-eval.mjs with an isolated workspace');
  }
  const sample = await collectSample(home, port, mode, model, refinerModel, smoke ? await scriptedTask() : undefined);
  await writeFile(join(home, 'sample.json'), JSON.stringify(sample), { flag: 'wx' });
}
