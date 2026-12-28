import { spawn } from 'node:child_process';
import { existsSync } from 'node:fs';
import { mkdtemp, readFile, rm, rmdir } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { resolve, join } from 'node:path';
import { t } from '#/i18n';
import {
  applyEdgeStackEnvForHost,
  applyEdgeStackEnvIfUnsetForHost,
  attachRunningEdgeStackEnvForHost,
  clearEdgeStackEnvForHost,
  DEFAULT_EDGE_GPU_PORT,
  DEFAULT_EDGE_GUARD_MODE,
  DEFAULT_EDGE_INTERFERENCE_THRESHOLD,
  DEFAULT_EDGE_NPU_PORT,
  EDGE_GPU_BACKEND_ENV,
  EDGE_HOST_ENV_KEYS,
  EDGE_NATIVE_ADDON_ENV,
  EDGE_NATIVE_CACHE_ENV,
  EDGE_NATIVE_GPU_DRAFT_ENV,
  EDGE_NATIVE_GPU_MODEL_ENV,
  EDGE_NATIVE_GPU_RUNTIME_ENV,
  EDGE_NATIVE_MODELS_ENV,
  EDGE_NATIVE_RISK_MODEL_ENV,
  EDGE_NATIVE_RUNTIME_ENV,
  EDGE_SPARK_BASE_MODEL_ENV,
  EDGE_SPARK_DEFAULT_LORA_ENV,
  EDGE_SPARK_TOKENIZER_ENV,
  generateNativeSparkForHost,
  hasExplicitNativeEdgeEnv,
  parseEdgeGuardModeForHost,
  probeNativeEdgeStatusForHost,
  readEdgeStackOwnerStateForHost,
  resolveDefaultNativeEdgePathsForHost,
  resolveEdgeStatePathForHost,
  setEdgeGuardModeEnvForHost,
  setNativeSparkLoraRouteForHost,
  shouldAutoStartNativeEdgeForHost,
  startBuiltInEdgeRuntimeForHost,
  startNativeSparkForHost,
  stopBuiltInEdgeRuntimeForHost,
  stopNativeSparkForHost,
  type EdgeHostGuardMode,
  type EdgeNativeGpuBackend,
  type EdgeStackOwnerStateForHost,
  type NativeEdgeRuntimeHandle,
  type NativeSparkGenerateOptionsForHost,
  type NativeSparkGenerateResultForHost,
  type NativeSparkStartOptionsForHost,
  type NativeSparkStartResultForHost,
  type NativeSparkStopResultForHost,
} from '@moonshot-ai/agent-core-v2';
import { resolveCommandPath } from './process/resolve-command';

export type EdgeGuardMode = EdgeHostGuardMode;
export type EdgeStackOwnerState = EdgeStackOwnerStateForHost;
export type NativeEdgeRuntime = NativeEdgeRuntimeHandle;
export type NativeSparkStartOptions = NativeSparkStartOptionsForHost;
export type NativeSparkStartResult = NativeSparkStartResultForHost;
export type NativeSparkStopResult = NativeSparkStopResultForHost;
export type NativeSparkGenerateOptions = NativeSparkGenerateOptionsForHost;
export type NativeSparkGenerateResult = NativeSparkGenerateResultForHost;

export {
  DEFAULT_EDGE_GPU_PORT,
  DEFAULT_EDGE_GUARD_MODE,
  DEFAULT_EDGE_INTERFERENCE_THRESHOLD,
  DEFAULT_EDGE_NPU_PORT,
};

export const EDGE_STACK_ENV_KEYS = EDGE_HOST_ENV_KEYS;

export interface EdgeStackOptions {
  readonly npuPort?: number;
  readonly gpuPort?: number;
  readonly guardMode?: EdgeGuardMode;
  readonly interferenceThreshold?: number;
  readonly build?: boolean;
  readonly scriptPath?: string;
}

export interface EdgeStackStatus {
  readonly npuPort: number;
  readonly gpuPort: number;
  readonly npuRunning: boolean;
  readonly npuDevices: readonly string[];
  readonly npuEmbedCalls: number;
  readonly npuRiskGateCalls: number;
  readonly gpuRunning: boolean;
  readonly gpuState: string;
  readonly gpuUpstreamRunning: boolean;
  readonly gpuDspark: boolean;
  readonly guardMode: EdgeGuardMode;
  readonly envActive: boolean;
  readonly nativeRunning?: boolean;
  readonly nativeGpuRunning?: boolean;
  readonly nativeSparkRunning?: boolean;
  readonly nativeLoadedLoras?: readonly string[];
}

export interface EdgeStackDeps {
  readonly fetchImpl?: typeof fetch;
  readonly env?: NodeJS.ProcessEnv;
  readonly runPowerShell?: (scriptPath: string, args: readonly string[]) => Promise<{
    readonly code: number;
    readonly stdout: string;
    readonly stderr: string;
  }>;
}

export const startNativeSpark = startNativeSparkForHost;
export const stopNativeSpark = stopNativeSparkForHost;
export const generateNativeSpark = generateNativeSparkForHost;
export const setNativeSparkLoraRoute = setNativeSparkLoraRouteForHost;
export const parseEdgeGuardMode = parseEdgeGuardModeForHost;
export const resolveEdgeStatePath = resolveEdgeStatePathForHost;
export const readEdgeStackOwnerState = readEdgeStackOwnerStateForHost;
export const applyEdgeStackEnv = applyEdgeStackEnvForHost;
export const applyEdgeStackEnvIfUnset = applyEdgeStackEnvIfUnsetForHost;
export const clearEdgeStackEnv = clearEdgeStackEnvForHost;
export const setEdgeGuardModeEnv = setEdgeGuardModeEnvForHost;

export function shouldAutoStartBuiltInEdge(env: NodeJS.ProcessEnv = process.env): boolean {
  return hasExplicitNativeEdgeEnv(env) || shouldAutoStartNativeEdgeForHost(env);
}

export async function startBuiltInEdgeRuntime(
  options: {
    readonly guardMode?: EdgeGuardMode;
    readonly addonPath?: string;
    readonly npuRuntimeDir?: string;
    readonly npuModelsDir?: string;
    readonly npuCacheDir?: string;
    readonly riskModelPath?: string;
    readonly gpuRuntimeDir?: string;
    readonly gpuModelPath?: string;
    readonly gpuDraftModelPath?: string;
    readonly gpuBackend?: EdgeNativeGpuBackend;
    readonly sparkTokenizerPath?: string;
    readonly sparkBaseModelPath?: string;
    readonly sparkDefaultLoraPath?: string;
    readonly env?: NodeJS.ProcessEnv;
  } = {},
): Promise<boolean> {
  const env = options.env ?? process.env;
  const defaults = resolveDefaultNativeEdgePathsForHost(env);
  const addonCandidates = [
    options.addonPath,
    env[EDGE_NATIVE_ADDON_ENV],
    defaults.addonPath,
    resolve(
      import.meta.dirname,
      '..',
      '..',
      '..',
      '..',
      'rust',
      'memory-llm',
      'native',
      'target',
      'release',
      'kimi_edge_native.node',
    ),
  ].filter((x): x is string => x !== undefined && x.trim().length > 0);
  const addonPath = addonCandidates.find((p) => existsSync(p));
  if (addonPath === undefined) return false;
  const npuRuntime = options.npuRuntimeDir ?? env[EDGE_NATIVE_RUNTIME_ENV] ?? defaults.npuRuntimeDir ?? '';
  const npuModels = options.npuModelsDir ?? env[EDGE_NATIVE_MODELS_ENV] ?? defaults.npuModelsDir ?? '';
  const npuCache = options.npuCacheDir ?? env[EDGE_NATIVE_CACHE_ENV] ?? defaults.npuCacheDir ?? '';
  const gpuRuntime = options.gpuRuntimeDir ?? env[EDGE_NATIVE_GPU_RUNTIME_ENV] ?? '';
  const gpuModel = options.gpuModelPath ?? env[EDGE_NATIVE_GPU_MODEL_ENV] ?? defaults.gpuModelPath ?? '';
  const gpuDraft = options.gpuDraftModelPath ?? env[EDGE_NATIVE_GPU_DRAFT_ENV] ?? defaults.gpuDraftModelPath ?? '';
  const sparkTokenizer = options.sparkTokenizerPath ?? env[EDGE_SPARK_TOKENIZER_ENV] ?? defaults.sparkTokenizerPath ?? '';
  const sparkBaseModel = options.sparkBaseModelPath ?? env[EDGE_SPARK_BASE_MODEL_ENV] ?? defaults.sparkBaseModelPath ?? '';
  const sparkDefaultLora = options.sparkDefaultLoraPath ?? env[EDGE_SPARK_DEFAULT_LORA_ENV] ?? defaults.sparkDefaultLoraPath ?? '';
  const rawBackend = (options.gpuBackend ?? env[EDGE_GPU_BACKEND_ENV] ?? defaults.gpuBackend)?.trim().toLowerCase();
  const gpuBackend: EdgeNativeGpuBackend | undefined =
    rawBackend === 'spark-cuda' || rawBackend === 'llama' ? rawBackend : undefined;
  const riskModel = options.riskModelPath ?? env[EDGE_NATIVE_RISK_MODEL_ENV];
  if ([npuRuntime, npuModels, npuCache].some((v) => v.trim().length === 0)) return false;
  env[EDGE_NATIVE_ADDON_ENV] = addonPath;
  env[EDGE_NATIVE_RUNTIME_ENV] = npuRuntime;
  env[EDGE_NATIVE_MODELS_ENV] = npuModels;
  env[EDGE_NATIVE_CACHE_ENV] = npuCache;
  if (riskModel !== undefined && riskModel.trim().length > 0) {
    env[EDGE_NATIVE_RISK_MODEL_ENV] = riskModel.trim();
  }
  if (gpuRuntime.trim().length > 0) env[EDGE_NATIVE_GPU_RUNTIME_ENV] = gpuRuntime;
  if (gpuModel.trim().length > 0) env[EDGE_NATIVE_GPU_MODEL_ENV] = gpuModel;
  if (gpuDraft.trim().length > 0) env[EDGE_NATIVE_GPU_DRAFT_ENV] = gpuDraft;
  if (gpuBackend !== undefined) env[EDGE_GPU_BACKEND_ENV] = gpuBackend;
  if (sparkTokenizer.trim().length > 0) env[EDGE_SPARK_TOKENIZER_ENV] = sparkTokenizer;
  if (sparkBaseModel.trim().length > 0) env[EDGE_SPARK_BASE_MODEL_ENV] = sparkBaseModel;
  if (sparkDefaultLora.trim().length > 0) env[EDGE_SPARK_DEFAULT_LORA_ENV] = sparkDefaultLora;
  const started = await startBuiltInEdgeRuntimeForHost(env, {
    addonPath,
    npuRuntimeDir: npuRuntime,
    npuModelsDir: npuModels,
    npuCacheDir: npuCache,
    riskModelPath: riskModel,
    gpuRuntimeDir: gpuRuntime.trim().length > 0 ? gpuRuntime : undefined,
    gpuModelPath: gpuModel.trim().length > 0 ? gpuModel : undefined,
    gpuDraftModelPath: gpuDraft.trim().length > 0 ? gpuDraft : undefined,
    gpuBackend,
    sparkTokenizerPath: sparkTokenizer.trim().length > 0 ? sparkTokenizer : undefined,
    sparkBaseModelPath: sparkBaseModel.trim().length > 0 ? sparkBaseModel : undefined,
    sparkDefaultLoraPath: sparkDefaultLora.trim().length > 0 ? sparkDefaultLora : undefined,
    guardMode: options.guardMode ?? DEFAULT_EDGE_GUARD_MODE,
  });
  if (!started) return false;
  env['KIMI_CODE_EDGE_LLM_ENABLED'] = 'true';
  env['KIMI_CODE_EDGE_LLM_MODE'] = 'native';
  env['KIMI_CODE_EDGE_LLM_MODEL'] = 'spark-x2.6-4b';
  env['KIMI_CODE_COMPLETION_GUARD_EDGE_MODE'] = options.guardMode ?? DEFAULT_EDGE_GUARD_MODE;
  return true;
}

export async function stopBuiltInEdgeRuntime(env: NodeJS.ProcessEnv = process.env): Promise<void> {
  await stopBuiltInEdgeRuntimeForHost();
  clearEdgeStackEnvForHost(env);
}

export function resolveEdgeScriptPath(explicitPath?: string): string | undefined {
  if (explicitPath !== undefined && explicitPath.trim().length > 0) {
    return existsSync(explicitPath) ? explicitPath : undefined;
  }
  const candidates = [
    resolve(process.cwd(), 'scripts', 'start-edge-stack.ps1'),
    resolve(import.meta.dirname, '..', '..', '..', '..', 'scripts', 'start-edge-stack.ps1'),
  ];
  for (const candidate of candidates) {
    if (existsSync(candidate)) return candidate;
  }
  return undefined;
}

export async function attachRunningEdgeStackEnv(
  deps: EdgeStackDeps & { readonly statePath?: string; readonly timeoutMs?: number } = {},
): Promise<boolean> {
  return attachRunningEdgeStackEnvForHost({
    env: deps.env,
    statePath: deps.statePath,
    fetchImpl: deps.fetchImpl,
    timeoutMs: deps.timeoutMs,
  });
}

async function defaultRunPowerShell(
  scriptPath: string,
  args: readonly string[],
): Promise<{ readonly code: number; readonly stdout: string; readonly stderr: string }> {
  const executable = resolveCommandPath('powershell.exe');
  if (executable === undefined) throw new Error('Could not locate Windows PowerShell on PATH.');
  const timeoutSeconds = args.includes('-Build') ? 600 : 60;
  const diagnosticDir = await mkdtemp(join(tmpdir(), 'kimi-edge-'));
  const errorPath = join(diagnosticDir, 'error.txt');
  try {
    const code = await new Promise<number>((resolvePromise, rejectPromise) => {
      const child = spawn(
        executable,
        ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', scriptPath, ...args, '-ErrorPath', errorPath],
        { windowsHide: true, stdio: 'ignore' },
      );
      let timedOut = false;
      const timer = setTimeout(() => {
        timedOut = true;
        child.kill();
      }, timeoutSeconds * 1000);
      child.once('error', (error) => {
        clearTimeout(timer);
        rejectPromise(error);
      });
      child.once('exit', (exitCode) => {
        clearTimeout(timer);
        if (timedOut) rejectPromise(new Error(t('cli.edge.scriptTimeout', { seconds: timeoutSeconds })));
        else resolvePromise(exitCode ?? 1);
      });
    });
    let stderr = '';
    if (code !== 0) {
      try {
        stderr = await readFile(errorPath, 'utf8');
      } catch (error) {
        if ((error as NodeJS.ErrnoException).code !== 'ENOENT') throw error;
      }
    }
    return { code, stdout: '', stderr };
  } finally {
    await rm(errorPath, { force: true });
    await rmdir(diagnosticDir);
  }
}

export function buildStartEdgeScriptArgs(options: EdgeStackOptions = {}): string[] {
  const args = [
    '-NpuPort',
    String(options.npuPort ?? DEFAULT_EDGE_NPU_PORT),
    '-GpuPort',
    String(options.gpuPort ?? DEFAULT_EDGE_GPU_PORT),
    '-GuardMode',
    options.guardMode ?? DEFAULT_EDGE_GUARD_MODE,
    '-InterferenceThreshold',
    String(options.interferenceThreshold ?? DEFAULT_EDGE_INTERFERENCE_THRESHOLD),
  ];
  if (options.build === true) args.push('-Build');
  return args;
}

export function buildStopEdgeScriptArgs(options: EdgeStackOptions = {}): string[] {
  return [
    '-NpuPort',
    String(options.npuPort ?? DEFAULT_EDGE_NPU_PORT),
    '-GpuPort',
    String(options.gpuPort ?? DEFAULT_EDGE_GPU_PORT),
    '-Stop',
  ];
}

export async function probeEdgeStackStatus(
  options: EdgeStackOptions = {},
  deps: EdgeStackDeps = {},
): Promise<EdgeStackStatus> {
  const fetchImpl = deps.fetchImpl ?? globalThis.fetch;
  const env = deps.env ?? process.env;
  const npuPort = options.npuPort ?? DEFAULT_EDGE_NPU_PORT;
  const gpuPort = options.gpuPort ?? DEFAULT_EDGE_GPU_PORT;

  let npuRunning = false;
  let npuDevices: readonly string[] = [];
  let npuEmbedCalls = 0;
  let npuRiskGateCalls = 0;
  try {
    const res = await fetchImpl(`http://127.0.0.1:${String(npuPort)}/health`, {
      signal: AbortSignal.timeout(1_200),
    });
    if (res.ok) {
      const payload = (await res.json()) as {
        readonly status?: string;
        readonly embedCalls?: number;
        readonly riskGateCalls?: number;
        readonly executionDevices?: {
          readonly embed?: readonly string[];
          readonly rerank?: readonly string[];
          readonly riskGate?: readonly string[];
        };
      };
      npuRunning = payload.status === 'ok';
      npuEmbedCalls = payload.embedCalls ?? 0;
      npuRiskGateCalls = payload.riskGateCalls ?? 0;
      const devSet = new Set<string>([
        ...(payload.executionDevices?.embed ?? []),
        ...(payload.executionDevices?.rerank ?? []),
        ...(payload.executionDevices?.riskGate ?? []),
      ]);
      npuDevices = [...devSet];
    }
  } catch {
    npuRunning = false;
  }

  let gpuRunning = false;
  let gpuState = 'stopped';
  let gpuUpstreamRunning = false;
  let gpuDspark = false;
  try {
    const res = await fetchImpl(`http://127.0.0.1:${String(gpuPort)}/health`, {
      signal: AbortSignal.timeout(1_200),
    });
    if (res.ok) {
      const payload = (await res.json()) as {
        readonly status?: string;
        readonly state?: string;
        readonly upstreamRunning?: boolean;
        readonly dsparkEnabled?: boolean;
      };
      gpuRunning = payload.status === 'ok';
      gpuState = payload.state ?? 'unknown';
      gpuUpstreamRunning = payload.upstreamRunning === true;
      gpuDspark = payload.dsparkEnabled === true;
    }
  } catch {
    gpuRunning = false;
  }

  const guardMode = parseEdgeGuardModeForHost(env['KIMI_CODE_COMPLETION_GUARD_EDGE_MODE']) ?? 'off';
  const envActive =
    env['KIMI_CODE_EDGE_LLM_ENABLED'] === 'true' ||
    (env['KIMI_CODE_NPU_RISK_GATE_URL'] !== undefined &&
      env['KIMI_CODE_NPU_RISK_GATE_URL'].length > 0);
  const native = await probeNativeEdgeStatusForHost();

  return {
    npuPort,
    gpuPort,
    npuRunning,
    npuDevices,
    npuEmbedCalls,
    npuRiskGateCalls,
    gpuRunning,
    gpuState,
    gpuUpstreamRunning,
    gpuDspark,
    guardMode,
    envActive,
    ...(native.nativeRunning ? native : {}),
  };
}

export async function startEdgeStack(
  options: EdgeStackOptions = {},
  deps: EdgeStackDeps = {},
): Promise<EdgeStackStatus> {
  if (process.platform !== 'win32' && deps.runPowerShell === undefined) {
    throw new Error(t('cli.edge.windowsOnly'));
  }
  const scriptPath = resolveEdgeScriptPath(options.scriptPath);
  if (scriptPath === undefined) {
    throw new Error(t('cli.edge.scriptMissing'));
  }
  const runner = deps.runPowerShell ?? defaultRunPowerShell;
  const result = await runner(scriptPath, buildStartEdgeScriptArgs(options));
  if (result.code !== 0) {
    const detail = result.stderr.trim() || result.stdout.trim() || `exit ${String(result.code)}`;
    throw new Error(t('cli.edge.startFailed', { detail }));
  }
  const env = deps.env ?? process.env;
  const wantsNative = hasExplicitNativeEdgeEnv(env);
  applyEdgeStackEnvForHost(env, options);
  if (wantsNative) {
    await startBuiltInEdgeRuntimeForHost(env, { guardMode: options.guardMode });
  }
  return probeEdgeStackStatus(options, deps);
}

export async function stopEdgeStack(
  options: EdgeStackOptions = {},
  deps: EdgeStackDeps = {},
): Promise<EdgeStackStatus> {
  if (process.platform !== 'win32' && deps.runPowerShell === undefined) {
    throw new Error(t('cli.edge.windowsOnly'));
  }
  const scriptPath = resolveEdgeScriptPath(options.scriptPath);
  if (scriptPath === undefined) {
    throw new Error(t('cli.edge.scriptMissing'));
  }
  const runner = deps.runPowerShell ?? defaultRunPowerShell;
  const result = await runner(scriptPath, buildStopEdgeScriptArgs(options));
  if (result.code !== 0) {
    const detail = result.stderr.trim() || result.stdout.trim() || `exit ${String(result.code)}`;
    throw new Error(t('cli.edge.stopFailed', { detail }));
  }
  await stopBuiltInEdgeRuntimeForHost();
  clearEdgeStackEnvForHost(deps.env ?? process.env);
  return probeEdgeStackStatus(options, deps);
}

export function formatEdgeStackStatus(status: EdgeStackStatus): string {
  const npuLine = status.npuRunning
    ? t('cli.edge.npuRunning', {
        port: status.npuPort,
        devices: status.npuDevices.join(', ') || 'NPU',
        embed: status.npuEmbedCalls,
        riskGate: status.npuRiskGateCalls,
      })
    : t('cli.edge.npuStopped', { port: status.npuPort });
  const gpuLine = status.gpuRunning
    ? t('cli.edge.gpuRunning', {
        port: status.gpuPort,
        state: status.gpuState,
        upstream: String(status.gpuUpstreamRunning),
        dspark: String(status.gpuDspark),
      })
    : t('cli.edge.gpuStopped', { port: status.gpuPort });
  const modeLine = t('cli.edge.guardModeStatus', {
    mode: status.guardMode,
    env: status.envActive ? 'active' : 'inactive',
  });
  if (status.nativeRunning === true) {
    const loraText = (status.nativeLoadedLoras ?? []).join(', ') || 'none';
    const nativeLine = t('cli.edge.nativeRunning', {
      gpu: String(status.nativeGpuRunning === true),
      spark: String(status.nativeSparkRunning === true),
      loras: loraText,
    });
    return [npuLine, gpuLine, nativeLine, modeLine].join('\n');
  }
  return [npuLine, gpuLine, modeLine].join('\n');
}
