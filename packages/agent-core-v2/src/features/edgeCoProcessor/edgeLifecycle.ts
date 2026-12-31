import { createHash } from 'node:crypto';
import { existsSync, readFileSync } from 'node:fs';
import { readFile, stat } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { homedir } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';

import { guardTemperature } from './riskGate';

import {
  EDGE_NATIVE_RUNTIME_GLOBAL,
  type InProcessEdgeNativeRuntime,
  type NativePromptSegment,
} from './nativeRuntime';

export type EdgeHostGuardMode = 'off' | 'shadow' | 'warn' | 'block';

export const DEFAULT_EDGE_NPU_PORT = 8091;
export const DEFAULT_EDGE_GPU_PORT = 8090;
export const DEFAULT_EDGE_GUARD_MODE: EdgeHostGuardMode = 'shadow';
export const DEFAULT_EDGE_INTERFERENCE_THRESHOLD = 0.02;
export const DEFAULT_EDGE_NATIVE_GPU_CONTEXT_SIZE = 16384;
export const DEFAULT_EDGE_NATIVE_GPU_IDLE_UNLOAD_MS = 600_000;

export const EDGE_HOST_ENV_KEYS = [
  'KIMI_CODE_EXPERIMENTAL_ASSOCIATIVE_MEMORY',
  'KIMI_CODE_ASSOCIATIVE_MEMORY_EMBEDDINGS_URL',
  'KIMI_CODE_ASSOCIATIVE_MEMORY_EMBEDDINGS_MODEL',
  'KIMI_CODE_ASSOCIATIVE_MEMORY_INTERFERENCE_THRESHOLD',
  'KIMI_CODE_NPU_RISK_GATE_URL',
  'KIMI_CODE_EDGE_LLM_ENABLED',
  'KIMI_CODE_EDGE_LLM_URL',
  'KIMI_CODE_EDGE_LLM_MODE',
  'KIMI_CODE_EDGE_LLM_MODEL',
  'KIMI_CODE_EDGE_LLM_TIMEOUT_MS',
  'KIMI_CODE_COMPLETION_GUARD_EDGE_MODE',
] as const;

export const EDGE_NATIVE_ADDON_ENV = 'KIMI_CODE_EDGE_NATIVE_ADDON';
export const EDGE_NATIVE_RUNTIME_ENV = 'KIMI_CODE_EDGE_NATIVE_RUNTIME';
export const EDGE_NATIVE_MODELS_ENV = 'KIMI_CODE_EDGE_NATIVE_MODELS';
export const EDGE_NATIVE_CACHE_ENV = 'KIMI_CODE_EDGE_NATIVE_CACHE';
export const EDGE_NATIVE_RISK_MODEL_ENV = 'KIMI_CODE_EDGE_NATIVE_RISK_MODEL';
export const EDGE_NATIVE_GPU_RUNTIME_ENV = 'KIMI_CODE_EDGE_NATIVE_GPU_RUNTIME';
export const EDGE_NATIVE_GPU_MODEL_ENV = 'KIMI_CODE_EDGE_NATIVE_GPU_MODEL';
export const EDGE_NATIVE_GPU_DRAFT_ENV = 'KIMI_CODE_EDGE_NATIVE_GPU_DRAFT';
export const EDGE_NATIVE_GPU_IDLE_UNLOAD_ENV = 'KIMI_CODE_EDGE_GPU_IDLE_UNLOAD_MS';
export const EDGE_GPU_BACKEND_ENV = 'KIMI_CODE_EDGE_GPU_BACKEND';
export const EDGE_SPARK_TOKENIZER_ENV = 'KIMI_CODE_EDGE_SPARK_TOKENIZER';
export const EDGE_SPARK_BASE_MODEL_ENV = 'KIMI_CODE_EDGE_SPARK_BASE_MODEL';
export const EDGE_SPARK_DEFAULT_LORA_ENV = 'KIMI_CODE_EDGE_SPARK_DEFAULT_LORA';
export const EDGE_BENCH_DIR_ENV = 'KIMI_CODE_EDGE_BENCH_DIR';
const EDGE_NATIVE_RISK_GLOBAL = '__KIMI_CODE_EDGE_NPU_RISK_GATE__';
const DEFAULT_WINDOWS_EDGE_BENCH_DIR = 'D:\\kimi\\spark-bench';

export interface ResolvedDefaultNativeEdgePaths {
  readonly addonPath?: string;
  readonly npuRuntimeDir?: string;
  readonly npuModelsDir?: string;
  readonly npuCacheDir?: string;
  readonly gpuBackend?: EdgeNativeGpuBackend;
  readonly gpuModelPath?: string;
  readonly gpuDraftModelPath?: string;
  readonly sparkTokenizerPath?: string;
  readonly sparkBaseModelPath?: string;
  readonly sparkDefaultLoraPath?: string;
  readonly sparkImpPath?: string;
}

function walkUpForRepoRoot(start: string | undefined): string | undefined {
  if (start === undefined || start.trim().length === 0) return undefined;
  let cursor = start;
  for (let i = 0; i < 10; i += 1) {
    if (existsSync(join(cursor, 'specs', 'local-memory-model-rust', 'edge-models.manifest.json'))) {
      return cursor;
    }
    const parent = dirname(cursor);
    if (parent === cursor) break;
    cursor = parent;
  }
  return undefined;
}

function findRepoRootFromModule(): string | undefined {
  return (
    walkUpForRepoRoot(import.meta.dirname) ??
    walkUpForRepoRoot(dirname(process.execPath)) ??
    walkUpForRepoRoot(process.cwd())
  );
}

function readEdgeManifestDefaults(repoRoot: string | undefined): {
  readonly gpuBackend?: EdgeNativeGpuBackend;
  readonly gpuModel?: string;
  readonly sparkCudaDraft?: string;
  readonly gpuDefaultLora?: string;
} {
  if (repoRoot === undefined) return {};
  const manifestPath = join(
    repoRoot,
    'specs',
    'local-memory-model-rust',
    'edge-models.manifest.json',
  );
  if (!existsSync(manifestPath)) return {};
  try {
    const parsed = JSON.parse(readFileSync(manifestPath, 'utf8')) as {
      readonly defaults?: {
        readonly gpuBackend?: string;
        readonly gpuModel?: string;
        readonly sparkCudaDraft?: string;
        readonly gpuDefaultLora?: string;
      };
    };
    const rawBackend = parsed.defaults?.gpuBackend?.trim().toLowerCase();
    return {
      gpuBackend: rawBackend === 'spark-cuda' || rawBackend === 'llama' ? rawBackend : undefined,
      gpuModel: parsed.defaults?.gpuModel?.trim() ?? undefined,
      sparkCudaDraft: parsed.defaults?.sparkCudaDraft?.trim() ?? undefined,
      gpuDefaultLora: parsed.defaults?.gpuDefaultLora?.trim() ?? undefined,
    };
  } catch {
    return {};
  }
}

export type EdgeModuleSwitchKey =
  | 'guardian'
  | 'goalJudge'
  | 'visionDigest'
  | 'toolSelect'
  | 'knowledgeLearner'
  | 'contextProjector'
  | 'localRefiner';

const EDGE_MODULE_TOML_KEYS: Readonly<Record<string, EdgeModuleSwitchKey>> = {
  guardian: 'guardian',
  goal_judge: 'goalJudge',
  vision_digest: 'visionDigest',
  tool_select: 'toolSelect',
  knowledge_learner: 'knowledgeLearner',
  context_projector: 'contextProjector',
  local_refiner: 'localRefiner',
};

function readEdgeTomlDefaults(env: NodeJS.ProcessEnv = process.env): {
  readonly enabled?: boolean;
  readonly mode?: 'auto' | 'native' | 'off';
  readonly quant?: 'nvfp4' | 'q4k';
  readonly idleUnloadMs?: number;
  readonly guardMode?: EdgeHostGuardMode;
  readonly factCardDistill?: boolean;
  readonly interferenceThreshold?: number;
  readonly guardian?: boolean;
  readonly goalJudge?: boolean;
  readonly visionDigest?: boolean;
  readonly toolSelect?: boolean;
  readonly knowledgeLearner?: boolean;
  readonly contextProjector?: boolean;
  readonly localRefiner?: boolean;
} {
  try {
    const configuredHome = env['KIMI_CODE_HOME']?.trim();
    let shareDir: string;
    if (configuredHome) shareDir = configuredHome;
    else shareDir = join(homedir(), '.kimi-code');
    const cfgPath = join(shareDir, 'config.toml');
    if (!existsSync(cfgPath)) return {};
    const text = readFileSync(cfgPath, 'utf8');
    const sectionStart = text.search(/^\[edge\]\s*$/m);
    if (sectionStart === -1) return {};
    const afterHeader = text.slice(sectionStart).replace(/^\[edge\]\s*\r?\n?/, '');
    const nextSection = afterHeader.search(/^\[/m);
    const body = nextSection === -1 ? afterHeader : afterHeader.slice(0, nextSection);
    const out: Record<string, unknown> = {};
    for (const rawLine of body.split(/\r?\n/)) {
      const line = rawLine.trim();
      if (line.length === 0 || line.startsWith('#')) continue;
      const eq = line.indexOf('=');
      if (eq === -1) continue;
      const key = line.slice(0, eq).trim();
      const rawVal = line.slice(eq + 1).trim().replaceAll(/^["']|["']$/g, '');
      if (key === 'enabled' && (rawVal === 'true' || rawVal === 'false')) {
        out['enabled'] = rawVal === 'true';
      } else if (key === 'mode' && (rawVal === 'auto' || rawVal === 'native' || rawVal === 'off')) {
        out['mode'] = rawVal;
      } else if (key === 'quant' && (rawVal === 'nvfp4' || rawVal === 'q4k')) {
        out['quant'] = rawVal;
      } else if (key === 'idle_unload_ms') {
        const n = Number(rawVal);
        if (Number.isFinite(n) && n >= 0) out['idleUnloadMs'] = Math.trunc(n);
      } else if (key === 'guard_mode') {
        const gm = parseEdgeGuardModeForHost(rawVal);
        if (gm !== undefined) out['guardMode'] = gm;
      } else if (key === 'fact_card_distill' && (rawVal === 'true' || rawVal === 'false')) {
        out['factCardDistill'] = rawVal === 'true';
      } else if (key === 'interference_threshold') {
        const n = Number(rawVal);
        if (Number.isFinite(n) && n >= 0 && n <= 1) out['interferenceThreshold'] = n;
      } else if (key in EDGE_MODULE_TOML_KEYS && (rawVal === 'true' || rawVal === 'false')) {
        const moduleKey = EDGE_MODULE_TOML_KEYS[key];
        if (moduleKey !== undefined) out[moduleKey] = rawVal === 'true';
      }
    }
    return out;
  } catch {
    return {};
  }
}

export function isEdgeModuleEnabledForHost(
  moduleKey: EdgeModuleSwitchKey,
  env: NodeJS.ProcessEnv = process.env,
): boolean {
  const toml = readEdgeTomlDefaults(env);
  if (moduleKey === 'localRefiner') return toml.localRefiner === true;
  return toml[moduleKey] !== false;
}

export function isFactCardDistillEnabledForHost(env: NodeJS.ProcessEnv = process.env): boolean {
  return readEdgeTomlDefaults(env).factCardDistill !== false;
}

export function getEdgeRuntimeStatusForHost(env: NodeJS.ProcessEnv = process.env): {
  readonly active: boolean;
  readonly gpuLoaded: boolean;
  readonly quant: 'nvfp4' | 'q4k';
  readonly backend: string | undefined;
  readonly guardMode: EdgeHostGuardMode;
  readonly modelPath: string | undefined;
  readonly loraPath: string | undefined;
} {
  const defaults = resolveDefaultNativeEdgePathsForHost(env);
  const toml = readEdgeTomlDefaults(env);
  const envGuard = parseEdgeGuardModeForHost(env['KIMI_CODE_COMPLETION_GUARD_EDGE_MODE']);
  const isNvfp4 =
    defaults.gpuModelPath !== undefined && !defaults.gpuModelPath.toLowerCase().endsWith('.gguf');
  const lifecycleState = getNativeLifecycleState();
  return {
    active: lifecycleState.activeNativeHandle !== undefined,
    gpuLoaded: lifecycleState.activeNativeHandle !== undefined && lifecycleState.gpuLoaded,
    quant: isNvfp4 ? 'nvfp4' : 'q4k',
    backend: defaults.gpuBackend,
    guardMode: envGuard ?? toml.guardMode ?? DEFAULT_EDGE_GUARD_MODE,
    modelPath: defaults.gpuModelPath,
    loraPath: defaults.sparkDefaultLoraPath,
  };
}

export function resolveDefaultNativeEdgePathsForHost(
  env: NodeJS.ProcessEnv = process.env,
): ResolvedDefaultNativeEdgePaths {
  const repoRoot = findRepoRootFromModule();
  const manifest = readEdgeManifestDefaults(repoRoot);
  const benchRaw = env[EDGE_BENCH_DIR_ENV]?.trim();
  const benchDir =
    benchRaw !== undefined && benchRaw.length > 0
      ? benchRaw
      : process.platform === 'win32'
        ? DEFAULT_WINDOWS_EDGE_BENCH_DIR
        : undefined;
  const execDirAddon = join(dirname(process.execPath), 'kimi_edge_native.node');
  const repoAddon =
    repoRoot === undefined
      ? undefined
      : resolve(
          repoRoot,
          'rust',
          'memory-llm',
          'native',
          'target',
          'release',
          'kimi_edge_native.node',
        );
  const addonPath =
    existsSync(execDirAddon)
      ? execDirAddon
      : repoAddon !== undefined && existsSync(repoAddon)
        ? repoAddon
        : undefined;
  if (benchDir === undefined || !existsSync(benchDir)) {
    return { addonPath };
  }
  const existing = (p: string | undefined): string | undefined =>
    p !== undefined && existsSync(p) ? p : undefined;
  const npuRuntimeDir = existing(join(benchDir, 'npu-venv', 'Lib', 'site-packages', 'openvino', 'libs'));
  const npuModelsDir = existing(join(benchDir, 'npu-models'));
  const npuCacheDir = join(benchDir, 'npu-cache');
  const modelsDir = join(benchDir, 'models');
  const gpuModelFile = manifest.gpuModel ?? 'Spark-X2.6-4B-Q4_K_M.gguf';
  const draftFile = manifest.sparkCudaDraft ?? 'Spark-X2.6-4B-DSpark-Q4_0.gguf';
  const defaultLoraRel = manifest.gpuDefaultLora ?? 'loras/modular/task_core_unified.gguf';
  const tomlEdge = readEdgeTomlDefaults(env);
  const quantOverride = env['KIMI_CODE_EDGE_SPARK_QUANT']?.trim().toLowerCase() ?? tomlEdge.quant;
  const nvfp4DirCandidate = join(modelsDir, 'Spark-X2.6-4B-HF');
  const nvfp4Dir =
    quantOverride !== 'q4k' && existsSync(join(nvfp4DirCandidate, 'config.json'))
      ? nvfp4DirCandidate
      : undefined;
  const ggufModelPath = existing(join(modelsDir, gpuModelFile));
  const gpuModelPath = nvfp4Dir ?? ggufModelPath;
  const gpuDraftModelPath = existing(join(modelsDir, draftFile));
  const sparkTokenizerPath = existing(join(modelsDir, 'Spark-X2.6-4B-HF', 'tokenizer.json'));
  const sparkDefaultLoraPath = existing(join(modelsDir, defaultLoraRel));
  const sparkImpPath = existing(join(modelsDir, 'nvfp4_imp_4b.bin'));
  const gpuBackend: EdgeNativeGpuBackend | undefined =
    manifest.gpuBackend ?? (gpuDraftModelPath !== undefined && sparkTokenizerPath !== undefined ? 'spark-cuda' : undefined);
  return {
    addonPath,
    npuRuntimeDir,
    npuModelsDir,
    npuCacheDir: npuRuntimeDir !== undefined && npuModelsDir !== undefined ? npuCacheDir : undefined,
    gpuBackend,
    gpuModelPath,
    gpuDraftModelPath,
    sparkTokenizerPath,
    sparkBaseModelPath: gpuModelPath,
    sparkDefaultLoraPath,
    sparkImpPath,
  };
}

export type EdgeNativeGpuBackend = 'llama' | 'spark-cuda';

export interface NativeEdgeRuntimeHandle {
  request(body: string): Promise<string>;
}

interface RawNativeEdgeAddon {
  EdgeRuntime: new () => NativeEdgeRuntimeHandle;
}

export interface EdgeStackOwnerStateForHost {
  readonly npuPort: number;
  readonly gpuPort: number;
  readonly guardMode: EdgeHostGuardMode;
  readonly interferenceThreshold: number;
}

export interface EdgeHostEnvOptions {
  readonly npuPort?: number;
  readonly gpuPort?: number;
  readonly guardMode?: EdgeHostGuardMode;
  readonly interferenceThreshold?: number;
}

export interface NativeSparkStartOptionsForHost {
  readonly model: string;
  readonly draftModel: string;
  readonly tokenizer: string;
  readonly contextSize?: number;
  readonly mergeLora?: string;
  readonly mergeLoraScale?: number;
  readonly impPath?: string;
}

export interface NativeSparkStartResultForHost {
  readonly pid: number;
  readonly spark: {
    readonly running: true;
    readonly maxCtx: number;
    readonly calls: number;
  };
}

export interface NativeSparkStopResultForHost {
  readonly pid: number;
  readonly spark: {
    readonly running: false;
  };
}

export interface NativeSparkGenerateOptionsForHost {
  readonly segments?: readonly NativePromptSegment[];
  readonly maxTokens?: number;
  readonly temperature?: number;
  readonly topP?: number;
  readonly confThresh?: number;
  readonly loopEscape?: boolean;
  readonly escapeTemp?: number;
  readonly escapeBurst?: number;
  readonly repeatPenalty?: number;
  readonly grammar?: string;
  readonly grammarRoot?: string;
  readonly langVocab?: string;
  readonly stream?: boolean;
  readonly loras?: readonly { readonly name: string; readonly scale?: number }[];
}

export interface NativeSparkGenerateResultForHost {
  readonly text: string;
  readonly tokens: number;
  readonly wallMs: number;
  readonly tps: number;
  readonly stopReason: string;
  readonly steps: number;
  readonly drafted: number;
  readonly accepted: number;
  readonly m4Steps: number;
  readonly loopEscapes: number;
  readonly draftMs: number;
  readonly verifyMs: number;
  readonly injectMs: number;
  readonly prefillMs: number;
  readonly prefixReusedTokens?: number;
  readonly prefixCacheHit?: boolean;
  readonly calls: number;
}

export interface NativeStreamChunkForHost {
  readonly t_ms: number;
  readonly tok: number;
  readonly acc: number;
  readonly text: string;
}

export interface NativeStreamPollResultForHost {
  readonly chunks: readonly NativeStreamChunkForHost[];
  readonly done: boolean;
}

export interface NativeEdgeStatusSnapshot {
  readonly nativeRunning: boolean;
  readonly nativeGpuRunning: boolean;
  readonly nativeSparkRunning: boolean;
  readonly nativeLoadedLoras: readonly string[];
}

export interface StartBuiltInEdgeRuntimeOptions {
  readonly guardMode?: EdgeHostGuardMode;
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
  readonly idleUnloadMs?: number;
}

const EDGE_NATIVE_LIFECYCLE_GLOBAL = '__KIMI_CODE_EDGE_NATIVE_LIFECYCLE__';

interface NativeEdgeLifecycleState {
  activeNativeHandle: NativeEdgeRuntimeHandle | undefined;
  activeIdleTimer: ReturnType<typeof setInterval> | undefined;
  gpuLoaded: boolean;
}

function getNativeLifecycleState(): NativeEdgeLifecycleState {
  const host = globalThis as typeof globalThis & Record<string, unknown>;
  const existing = host[EDGE_NATIVE_LIFECYCLE_GLOBAL] as NativeEdgeLifecycleState | undefined;
  if (existing !== undefined) return existing;
  const created: NativeEdgeLifecycleState = {
    activeNativeHandle: undefined,
    activeIdleTimer: undefined,
    gpuLoaded: false,
  };
  host[EDGE_NATIVE_LIFECYCLE_GLOBAL] = created;
  return created;
}

export function getActiveNativeEdgeRuntime(): NativeEdgeRuntimeHandle | undefined {
  return getNativeLifecycleState().activeNativeHandle;
}

export function parseEdgeGuardModeForHost(raw: string | undefined): EdgeHostGuardMode | undefined {
  if (raw === undefined) return undefined;
  const normalized = raw.trim().toLowerCase();
  if (
    normalized === 'off' ||
    normalized === 'shadow' ||
    normalized === 'warn' ||
    normalized === 'block'
  ) {
    return normalized;
  }
  return undefined;
}

export function hasExplicitNativeEdgeEnv(env: NodeJS.ProcessEnv = process.env): boolean {
  return (
    env['KIMI_CODE_EDGE_LLM_MODE']?.trim().toLowerCase() === 'native' ||
    (env[EDGE_NATIVE_RUNTIME_ENV]?.trim().length ?? 0) > 0
  );
}

export function shouldAutoStartNativeEdgeForHost(env: NodeJS.ProcessEnv = process.env): boolean {
  if (process.platform !== 'win32') return false;
  const tomlEdge = readEdgeTomlDefaults(env);
  const mode = env['KIMI_CODE_EDGE_LLM_MODE']?.trim().toLowerCase();
  if (mode === 'off' || mode === 'none' || mode === 'disabled') return false;
  if (mode === undefined && (tomlEdge.enabled === false || tomlEdge.mode === 'off')) return false;
  const enabled = env['KIMI_CODE_EDGE_LLM_ENABLED']?.trim().toLowerCase();
  if (enabled === '0' || enabled === 'false' || enabled === 'no') return false;
  if (
    (mode === 'sidecar' || mode === 'llama-server') &&
    (env['KIMI_CODE_EDGE_LLM_URL']?.trim().length ?? 0) > 0
  ) {
    return false;
  }
  const defaults = resolveDefaultNativeEdgePathsForHost(env);
  return (
    defaults.addonPath !== undefined &&
    defaults.npuRuntimeDir !== undefined &&
    defaults.npuModelsDir !== undefined &&
    defaults.npuCacheDir !== undefined &&
    defaults.gpuModelPath !== undefined
  );
}

function parseNonNegativeInt(raw: string | undefined, fallback: number): number {
  if (raw === undefined || raw.trim().length === 0) return fallback;
  const value = Number(raw);
  if (!Number.isFinite(value) || value < 0) return fallback;
  return Math.trunc(value);
}

function isValidPort(value: unknown): value is number {
  return typeof value === 'number' && Number.isInteger(value) && value >= 1 && value <= 65535;
}

export function resolveEdgeStatePathForHost(
  env: NodeJS.ProcessEnv = process.env,
): string | undefined {
  const localAppData = env['LOCALAPPDATA'];
  if (localAppData === undefined || localAppData.trim().length === 0) return undefined;
  return join(localAppData, 'kimi-code', 'edge-stack-owner.json');
}

export async function readEdgeStackOwnerStateForHost(
  statePath: string,
): Promise<EdgeStackOwnerStateForHost | undefined> {
  if (!existsSync(statePath)) return undefined;
  try {
    const parsed = JSON.parse(await readFile(statePath, 'utf8')) as {
      readonly npuPort?: unknown;
      readonly gpuPort?: unknown;
      readonly guardMode?: unknown;
      readonly interferenceThreshold?: unknown;
    };
    if (!isValidPort(parsed.npuPort) || !isValidPort(parsed.gpuPort)) return undefined;
    const guardMode =
      typeof parsed.guardMode === 'string'
        ? (parseEdgeGuardModeForHost(parsed.guardMode) ?? DEFAULT_EDGE_GUARD_MODE)
        : DEFAULT_EDGE_GUARD_MODE;
    const threshold =
      typeof parsed.interferenceThreshold === 'number' &&
      Number.isFinite(parsed.interferenceThreshold) &&
      parsed.interferenceThreshold >= 0
        ? parsed.interferenceThreshold
        : DEFAULT_EDGE_INTERFERENCE_THRESHOLD;
    return {
      npuPort: parsed.npuPort,
      gpuPort: parsed.gpuPort,
      guardMode,
      interferenceThreshold: threshold,
    };
  } catch {
    return undefined;
  }
}

export function applyEdgeStackEnvForHost(
  env: NodeJS.ProcessEnv,
  options: EdgeHostEnvOptions = {},
): void {
  const npuPort = options.npuPort ?? DEFAULT_EDGE_NPU_PORT;
  const gpuPort = options.gpuPort ?? DEFAULT_EDGE_GPU_PORT;
  const guardMode = options.guardMode ?? DEFAULT_EDGE_GUARD_MODE;
  const threshold = options.interferenceThreshold ?? DEFAULT_EDGE_INTERFERENCE_THRESHOLD;
  env['KIMI_CODE_EXPERIMENTAL_ASSOCIATIVE_MEMORY'] = '1';
  env['KIMI_CODE_ASSOCIATIVE_MEMORY_EMBEDDINGS_URL'] = `http://127.0.0.1:${String(npuPort)}/v1`;
  env['KIMI_CODE_ASSOCIATIVE_MEMORY_EMBEDDINGS_MODEL'] = 'bge-small-zh-v1.5-fp16';
  env['KIMI_CODE_ASSOCIATIVE_MEMORY_INTERFERENCE_THRESHOLD'] = String(threshold);
  env['KIMI_CODE_NPU_RISK_GATE_URL'] = `http://127.0.0.1:${String(npuPort)}/v1`;
  env['KIMI_CODE_EDGE_LLM_ENABLED'] = 'true';
  env['KIMI_CODE_EDGE_LLM_URL'] = `http://127.0.0.1:${String(gpuPort)}`;
  env['KIMI_CODE_EDGE_LLM_MODE'] = 'sidecar';
  env['KIMI_CODE_EDGE_LLM_MODEL'] = 'spark-x2.6-4b';
  env['KIMI_CODE_EDGE_LLM_TIMEOUT_MS'] = '5000';
  env['KIMI_CODE_COMPLETION_GUARD_EDGE_MODE'] = guardMode;
}

export function applyEdgeStackEnvIfUnsetForHost(
  env: NodeJS.ProcessEnv,
  options: EdgeHostEnvOptions = {},
): void {
  const nextEnv: NodeJS.ProcessEnv = {};
  applyEdgeStackEnvForHost(nextEnv, options);
  for (const key of EDGE_HOST_ENV_KEYS) {
    if (env[key] === undefined && nextEnv[key] !== undefined) {
      env[key] = nextEnv[key];
    }
  }
}

export function clearEdgeStackEnvForHost(env: NodeJS.ProcessEnv): void {
  for (const key of EDGE_HOST_ENV_KEYS) {
    delete env[key];
  }
  env['KIMI_CODE_COMPLETION_GUARD_EDGE_MODE'] = 'off';
}

export function setEdgeGuardModeEnvForHost(
  env: NodeJS.ProcessEnv,
  mode: EdgeHostGuardMode,
): void {
  env['KIMI_CODE_COMPLETION_GUARD_EDGE_MODE'] = mode;
}

export async function attachRunningEdgeStackEnvForHost(
  options: {
    readonly env?: NodeJS.ProcessEnv;
    readonly statePath?: string;
    readonly fetchImpl?: typeof fetch;
    readonly timeoutMs?: number;
  } = {},
): Promise<boolean> {
  const env = options.env ?? process.env;
  const statePath = options.statePath ?? resolveEdgeStatePathForHost(env);
  if (statePath === undefined || !existsSync(statePath)) return false;
  const owner = await readEdgeStackOwnerStateForHost(statePath);
  if (owner === undefined) return false;
  const fetchImpl = options.fetchImpl ?? globalThis.fetch;
  const timeoutMs = options.timeoutMs ?? 400;
  try {
    const [npuRes, gpuRes] = await Promise.all([
      fetchImpl(`http://127.0.0.1:${String(owner.npuPort)}/health`, {
        signal: AbortSignal.timeout(timeoutMs),
      }),
      fetchImpl(`http://127.0.0.1:${String(owner.gpuPort)}/health`, {
        signal: AbortSignal.timeout(timeoutMs),
      }),
    ]);
    if (!npuRes.ok || !gpuRes.ok) return false;
    const [npuPayload, gpuPayload] = (await Promise.all([npuRes.json(), gpuRes.json()])) as [
      { readonly status?: string },
      { readonly status?: string },
    ];
    if (npuPayload.status !== 'ok' || gpuPayload.status !== 'ok') return false;
  } catch {
    return false;
  }
  applyEdgeStackEnvIfUnsetForHost(env, owner);
  return true;
}

const guardTemperatures = new WeakMap<NativeEdgeRuntimeHandle, number>();

function requireNativeEdgeRuntime(runtime?: NativeEdgeRuntimeHandle): NativeEdgeRuntimeHandle {
  const active = runtime ?? getNativeLifecycleState().activeNativeHandle;
  if (active === undefined) {
    throw new Error('Edge native runtime is stopped.');
  }
  return active;
}

function changingSparkModel(runtime?: NativeEdgeRuntimeHandle): NativeEdgeRuntimeHandle {
  const handle = requireNativeEdgeRuntime(runtime);
  guardTemperatures.delete(handle);
  return handle;
}

function parseNativeResponse(op: string, raw: string): Record<string, unknown> {
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch (error) {
    const detail = error instanceof Error ? error.message : String(error);
    throw new Error(`Invalid JSON response from native op ${op}: ${detail}`, { cause: error });
  }
  if (typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) {
    throw new Error(`Invalid response payload from native op ${op}: expected JSON object.`);
  }
  return parsed as Record<string, unknown>;
}

function expectNativeNumber(record: Record<string, unknown>, key: string, op: string): number {
  const value = record[key];
  if (typeof value !== 'number' || !Number.isFinite(value)) {
    throw new TypeError(
      `Invalid response payload from native op ${op}: expected finite number for ${key}.`,
    );
  }
  return value;
}

function expectNativeString(record: Record<string, unknown>, key: string, op: string): string {
  const value = record[key];
  if (typeof value !== 'string') {
    throw new TypeError(`Invalid response payload from native op ${op}: expected string for ${key}.`);
  }
  return value;
}

function expectNativeRecord(
  record: Record<string, unknown>,
  key: string,
  op: string,
): Record<string, unknown> {
  const value = record[key];
  if (typeof value !== 'object' || value === null || Array.isArray(value)) {
    throw new Error(`Invalid response payload from native op ${op}: expected object for ${key}.`);
  }
  return value as Record<string, unknown>;
}

export async function startNativeSparkForHost(
  options: NativeSparkStartOptionsForHost,
  runtime?: NativeEdgeRuntimeHandle,
): Promise<NativeSparkStartResultForHost> {
  const op = 'sparkStart';
  const active = changingSparkModel(runtime);
  const raw = await active.request(
    JSON.stringify({
      op,
      model: options.model,
      draft_model: options.draftModel,
      tokenizer: options.tokenizer,
      context_size: options.contextSize,
      ...(options.mergeLora === undefined ? {} : { merge_lora: options.mergeLora }),
      ...(options.mergeLoraScale === undefined ? {} : { merge_lora_scale: options.mergeLoraScale }),
      ...(options.impPath === undefined ? {} : { imp_path: options.impPath }),
    }),
  );
  const payload = parseNativeResponse(op, raw);
  const spark = expectNativeRecord(payload, 'spark', op);
  if (spark['running'] !== true) {
    throw new Error(
      `Invalid response payload from native op ${op}: expected spark.running to be true.`,
    );
  }
  return {
    pid: expectNativeNumber(payload, 'pid', op),
    spark: {
      running: true,
      maxCtx: expectNativeNumber(spark, 'maxCtx', op),
      calls: expectNativeNumber(spark, 'calls', op),
    },
  };
}

export async function stopNativeSparkForHost(
  runtime?: NativeEdgeRuntimeHandle,
): Promise<NativeSparkStopResultForHost> {
  const op = 'sparkStop';
  const active = requireNativeEdgeRuntime(runtime);
  const raw = await active.request(JSON.stringify({ op }));
  const payload = parseNativeResponse(op, raw);
  const spark = expectNativeRecord(payload, 'spark', op);
  if (spark['running'] !== false) {
    throw new Error(
      `Invalid response payload from native op ${op}: expected spark.running to be false.`,
    );
  }
  return {
    pid: expectNativeNumber(payload, 'pid', op),
    spark: {
      running: false,
    },
  };
}

export async function generateNativeSparkForHost(
  prompt: string,
  options: NativeSparkGenerateOptionsForHost = {},
  runtime?: NativeEdgeRuntimeHandle,
): Promise<NativeSparkGenerateResultForHost> {
  const op = 'sparkGenerate';
  const active = requireNativeEdgeRuntime(runtime);
  const raw = await active.request(
    JSON.stringify({
      op,
      ...(options.segments === undefined ? { prompt } : { segments: options.segments }),
      max_tokens: options.maxTokens,
      temperature: options.temperature,
      top_p: options.topP,
      conf_thresh: options.confThresh,
      loop_escape: options.loopEscape,
      escape_temp: options.escapeTemp,
      escape_burst: options.escapeBurst,
      repeat_penalty: options.repeatPenalty,
      grammar: options.grammar,
      grammar_root: options.grammarRoot,
      lang_vocab: options.langVocab,
      stream: options.stream,
      loras: options.loras,
    }),
  );
  const payload = parseNativeResponse(op, raw);
  const prefixReusedTokens =
    typeof payload['prefixReusedTokens'] === 'number' &&
    Number.isFinite(payload['prefixReusedTokens'])
      ? payload['prefixReusedTokens']
      : undefined;
  const prefixCacheHit =
    typeof payload['prefixCacheHit'] === 'boolean' ? payload['prefixCacheHit'] : undefined;
  return {
    text: expectNativeString(payload, 'text', op),
    tokens: expectNativeNumber(payload, 'tokens', op),
    wallMs: expectNativeNumber(payload, 'wallMs', op),
    tps: expectNativeNumber(payload, 'tps', op),
    stopReason: expectNativeString(payload, 'stopReason', op),
    steps: expectNativeNumber(payload, 'steps', op),
    drafted: expectNativeNumber(payload, 'drafted', op),
    accepted: expectNativeNumber(payload, 'accepted', op),
    m4Steps: expectNativeNumber(payload, 'm4Steps', op),
    loopEscapes: expectNativeNumber(payload, 'loopEscapes', op),
    draftMs: expectNativeNumber(payload, 'draftMs', op),
    verifyMs: expectNativeNumber(payload, 'verifyMs', op),
    injectMs: expectNativeNumber(payload, 'injectMs', op),
    prefillMs: expectNativeNumber(payload, 'prefillMs', op),
    ...(prefixReusedTokens === undefined ? {} : { prefixReusedTokens }),
    ...(prefixCacheHit === undefined ? {} : { prefixCacheHit }),
    calls: expectNativeNumber(payload, 'calls', op),
  };
}

export async function clearNativeSparkCacheForHost(
  runtime?: NativeEdgeRuntimeHandle,
): Promise<{ readonly cleared: boolean; readonly cachedTokens: number }> {
  const op = 'sparkClearCache';
  const active = requireNativeEdgeRuntime(runtime);
  const payload = parseNativeResponse(op, await active.request(JSON.stringify({ op })));
  return {
    cleared: payload['cleared'] === true,
    cachedTokens: expectNativeNumber(payload, 'cachedTokens', op),
  };
}

export async function loadNativeSparkLoraForHost(
  name: string,
  path: string,
  runtime?: NativeEdgeRuntimeHandle,
): Promise<readonly string[]> {
  const op = 'sparkLoadLora';
  const active = changingSparkModel(runtime);
  const payload = parseNativeResponse(
    op,
    await active.request(JSON.stringify({ op, name, path })),
  );
  const loaded = payload['loaded'];
  return Array.isArray(loaded) ? loaded.filter((x): x is string => typeof x === 'string') : [];
}

export async function setNativeSparkLorasForHost(
  adapters: readonly { readonly name: string; readonly scale?: number }[],
  runtime?: NativeEdgeRuntimeHandle,
): Promise<{ readonly active: number; readonly switchMs: number }> {
  const op = 'sparkSetLoras';
  const active = changingSparkModel(runtime);
  const payload = parseNativeResponse(
    op,
    await active.request(JSON.stringify({ op, adapters })),
  );
  return {
    active: expectNativeNumber(payload, 'active', op),
    switchMs: expectNativeNumber(payload, 'switchMs', op),
  };
}

export async function setNativeSparkLoraRouteForHost(
  name: string,
  routeEarlyId: number,
  runtime?: NativeEdgeRuntimeHandle,
): Promise<{ readonly name: string; readonly routeEarlyId: number }> {
  const op = 'sparkSetLoraRoute';
  const active = changingSparkModel(runtime);
  const payload = parseNativeResponse(
    op,
    await active.request(JSON.stringify({ op, name, route_early_id: routeEarlyId })),
  );
  return {
    name: expectNativeString(payload, 'name', op),
    routeEarlyId: expectNativeNumber(payload, 'routeEarlyId', op),
  };
}

export async function nativeSparkLogitsForHost(
  prompt: string,
  runtime?: NativeEdgeRuntimeHandle,
  loras?: readonly { readonly name: string; readonly scale?: number }[],
): Promise<readonly number[]> {
  const op = 'sparkLogits';
  const active = requireNativeEdgeRuntime(runtime);
  const payload = parseNativeResponse(
    op,
    await active.request(
      JSON.stringify({
        op,
        prompt,
        ...(loras === undefined ? {} : { loras }),
      }),
    ),
  );
  const logits = payload['logits'];
  if (!Array.isArray(logits)) {
    throw new TypeError(`Invalid response payload from native op ${op}: expected array for logits.`);
  }
  return logits as readonly number[];
}

export async function nativeSparkDecideForHost(
  prompt: string,
  candidates: readonly string[],
  options: {
    readonly segments?: readonly NativePromptSegment[];
    readonly temperatureScale?: number;
    readonly loras?: readonly { readonly name: string; readonly scale?: number }[];
  } = {},
  runtime?: NativeEdgeRuntimeHandle,
): Promise<{
  readonly logits: readonly number[];
  readonly probs: readonly number[];
  readonly selected: number;
  readonly confidence: number;
}> {
  const op = 'sparkDecide';
  const active = requireNativeEdgeRuntime(runtime);
  const payload = parseNativeResponse(
    op,
    await active.request(
      JSON.stringify({
        op,
        ...(options.segments === undefined ? { prompt } : { segments: options.segments }),
        candidates,
        ...(options.temperatureScale === undefined
          ? {}
          : { temperature_scale: options.temperatureScale }),
        ...(options.loras === undefined ? {} : { loras: options.loras }),
      }),
    ),
  );
  return {
    logits: (payload['logits'] as readonly number[]) ?? [],
    probs: (payload['probs'] as readonly number[]) ?? [],
    selected: expectNativeNumber(payload, 'selected', op),
    confidence: expectNativeNumber(payload, 'confidence', op),
  };
}

export async function loadNativeSparkPointerHeadForHost(
  name: string,
  path: string,
  runtime?: NativeEdgeRuntimeHandle,
): Promise<readonly string[]> {
  const op = 'sparkLoadPointerHead';
  const active = requireNativeEdgeRuntime(runtime);
  const payload = parseNativeResponse(op, await active.request(JSON.stringify({ op, name, path })));
  return (payload['loadedHeads'] as readonly string[] | undefined) ?? [];
}

export async function nativeSparkDecidePointerForHost(
  head: string,
  state: string,
  prompt: string,
  options: readonly string[],
  loras?: readonly { readonly name: string; readonly scale?: number }[],
  runtime?: NativeEdgeRuntimeHandle,
): Promise<{
  readonly scores: readonly number[];
  readonly probs: readonly number[];
  readonly selected: number;
  readonly confidence: number;
  readonly temperature: number;
  readonly calls: number;
  readonly prefixHits: number;
}> {
  const op = 'sparkDecidePointer';
  const active = requireNativeEdgeRuntime(runtime);
  const payload = parseNativeResponse(
    op,
    await active.request(
      JSON.stringify({
        op,
        head,
        state,
        prompt,
        options,
        ...(loras === undefined ? {} : { loras }),
      }),
    ),
  );
  return {
    scores: (payload['scores'] as readonly number[]) ?? [],
    probs: (payload['probs'] as readonly number[]) ?? [],
    selected: expectNativeNumber(payload, 'selected', op),
    confidence: expectNativeNumber(payload, 'confidence', op),
    temperature: expectNativeNumber(payload, 'temperature', op),
    calls: expectNativeNumber(payload, 'calls', op),
    prefixHits: expectNativeNumber(payload, 'prefixHits', op),
  };
}

export async function nativeSparkDecideNoulForHost(
  state: string,
  prompt: string,
  options: {
    readonly falseLabel?: string;
    readonly trueLabel?: string;
    readonly temperatureScale?: number;
    readonly debias?: boolean;
    readonly loras?: readonly { readonly name: string; readonly scale?: number }[];
  } = {},
  runtime?: NativeEdgeRuntimeHandle,
): Promise<{
  readonly probs: readonly number[];
  readonly selected: number;
  readonly confidence: number;
}> {
  const op = 'sparkDecideNoul';
  const active = requireNativeEdgeRuntime(runtime);
  const payload = parseNativeResponse(
    op,
    await active.request(
      JSON.stringify({
        op,
        state,
        prompt,
        ...(options.falseLabel === undefined ? {} : { false_label: options.falseLabel }),
        ...(options.trueLabel === undefined ? {} : { true_label: options.trueLabel }),
        ...(options.temperatureScale === undefined
          ? {}
          : { temperature_scale: options.temperatureScale }),
        ...(options.debias === undefined ? {} : { debias: options.debias }),
        ...(options.loras === undefined ? {} : { loras: options.loras }),
      }),
    ),
  );
  return {
    probs: (payload['probs'] as readonly number[]) ?? [],
    selected: expectNativeNumber(payload, 'selected', op),
    confidence: expectNativeNumber(payload, 'confidence', op),
  };
}

export async function pollNativeStreamForHost(
  runtime?: NativeEdgeRuntimeHandle,
): Promise<NativeStreamPollResultForHost> {
  const op = 'streamPoll';
  const active = requireNativeEdgeRuntime(runtime);
  const payload = parseNativeResponse(op, await active.request(JSON.stringify({ op })));
  return {
    chunks: Array.isArray(payload['chunks'])
      ? (payload['chunks'] as readonly NativeStreamChunkForHost[])
      : [],
    done: payload['done'] === true,
  };
}

export async function probeNativeEdgeStatusForHost(): Promise<NativeEdgeStatusSnapshot> {
  const activeNativeHandle = getNativeLifecycleState().activeNativeHandle;
  if (activeNativeHandle === undefined) {
    return {
      nativeRunning: false,
      nativeGpuRunning: false,
      nativeSparkRunning: false,
      nativeLoadedLoras: [],
    };
  }
  try {
    const raw = await activeNativeHandle.request(JSON.stringify({ op: 'status' }));
    const parsed = JSON.parse(raw) as {
      readonly npu?: unknown;
      readonly gpu?: {
        readonly running?: boolean;
        readonly loadedLoras?: readonly string[];
      } | null;
      readonly spark?: { readonly running?: boolean } | null;
    };
    return {
      nativeRunning: parsed.npu !== null && parsed.npu !== undefined,
      nativeGpuRunning: parsed.gpu?.running === true,
      nativeSparkRunning: parsed.spark?.running === true,
      nativeLoadedLoras: parsed.gpu?.loadedLoras ?? [],
    };
  } catch {
    return {
      nativeRunning: false,
      nativeGpuRunning: false,
      nativeSparkRunning: false,
      nativeLoadedLoras: [],
    };
  }
}

export async function startBuiltInEdgeRuntimeForHost(
  env: NodeJS.ProcessEnv = process.env,
  options: StartBuiltInEdgeRuntimeOptions = {},
): Promise<boolean> {
  const lifecycleState = getNativeLifecycleState();
  if (lifecycleState.activeNativeHandle !== undefined) return true;
  const defaults = resolveDefaultNativeEdgePathsForHost(env);
  const addonPath = options.addonPath ?? env[EDGE_NATIVE_ADDON_ENV] ?? defaults.addonPath;
  const runtime = options.npuRuntimeDir ?? env[EDGE_NATIVE_RUNTIME_ENV] ?? defaults.npuRuntimeDir;
  const models = options.npuModelsDir ?? env[EDGE_NATIVE_MODELS_ENV] ?? defaults.npuModelsDir;
  const cache = options.npuCacheDir ?? env[EDGE_NATIVE_CACHE_ENV] ?? defaults.npuCacheDir;
  if (
    addonPath === undefined ||
    runtime === undefined ||
    models === undefined ||
    cache === undefined ||
    [addonPath, runtime, models, cache].some((v) => v.trim().length === 0) ||
    !existsSync(addonPath)
  ) {
    return false;
  }
  const gpuRuntime = options.gpuRuntimeDir ?? env[EDGE_NATIVE_GPU_RUNTIME_ENV];
  const gpuModel = options.gpuModelPath ?? env[EDGE_NATIVE_GPU_MODEL_ENV] ?? defaults.gpuModelPath;
  const gpuDraft = options.gpuDraftModelPath ?? env[EDGE_NATIVE_GPU_DRAFT_ENV] ?? defaults.gpuDraftModelPath;
  const sparkTokenizer = options.sparkTokenizerPath ?? env[EDGE_SPARK_TOKENIZER_ENV] ?? defaults.sparkTokenizerPath;
  const sparkBaseModel = options.sparkBaseModelPath ?? env[EDGE_SPARK_BASE_MODEL_ENV] ?? defaults.sparkBaseModelPath;
  const sparkDefaultLora = options.sparkDefaultLoraPath ?? env[EDGE_SPARK_DEFAULT_LORA_ENV] ?? defaults.sparkDefaultLoraPath;
  const rawBackend = (options.gpuBackend ?? env[EDGE_GPU_BACKEND_ENV] ?? defaults.gpuBackend)?.trim().toLowerCase();
  const useSparkBackend = rawBackend === 'spark-cuda';
  const riskModel = options.riskModelPath ?? env[EDGE_NATIVE_RISK_MODEL_ENV];
  const tomlEdge = readEdgeTomlDefaults(env);
  const idleUnloadMs =
    options.idleUnloadMs ??
    parseNonNegativeInt(
      env[EDGE_NATIVE_GPU_IDLE_UNLOAD_ENV],
      tomlEdge.idleUnloadMs ?? DEFAULT_EDGE_NATIVE_GPU_IDLE_UNLOAD_MS,
    );
  const addon = createRequire(import.meta.url)(addonPath) as RawNativeEdgeAddon;
  const instance = new addon.EdgeRuntime();
  lifecycleState.activeNativeHandle = instance;
  let gpuStartPromise: Promise<void> | undefined;
  let gpuStarted = false;
  let activeSparkModelPath: string | undefined;
  let sparkOpChain: Promise<void> = Promise.resolve();
  let lastSparkUsedMs = 0;
  const withSparkLock = <T>(fn: () => Promise<T>): Promise<T> => {
    const next = sparkOpChain.then(fn, fn);
    sparkOpChain = next.then(
      () => { return; },
      () => { return; },
    );
    return next;
  };
  const ensureSparkModelLoadedLocked = async (targetModelPath: string): Promise<boolean> => {
    if (
      gpuDraft === undefined ||
      sparkTokenizer === undefined ||
      !existsSync(targetModelPath) ||
      !existsSync(gpuDraft) ||
      !existsSync(sparkTokenizer)
    ) {
      return false;
    }
    if (gpuStarted && activeSparkModelPath === targetModelPath) {
      lastSparkUsedMs = Date.now();
      return true;
    }
    if (gpuStarted) {
      await stopNativeSparkForHost(instance).catch(() => { return; });
      gpuStarted = false;
      lifecycleState.gpuLoaded = false;
      activeSparkModelPath = undefined;
    }
    const hasMergedLora =
      targetModelPath === gpuModel &&
      sparkDefaultLora !== undefined &&
      sparkDefaultLora.trim().length > 0 &&
      existsSync(sparkDefaultLora);
    let temperature = 1;
    if (hasMergedLora && (await stat(sparkDefaultLora)).size === 13_768_320) {
      const hash = createHash('sha256').update(await readFile(sparkDefaultLora)).digest('hex');
      temperature = guardTemperature(basename(targetModelPath), hash);
    }
    await startNativeSparkForHost(
      {
        model: targetModelPath,
        draftModel: gpuDraft,
        tokenizer: sparkTokenizer,
        contextSize: DEFAULT_EDGE_NATIVE_GPU_CONTEXT_SIZE,
        ...(hasMergedLora
          ? { mergeLora: sparkDefaultLora.trim(), mergeLoraScale: 1.0 }
          : {}),
        ...(defaults.sparkImpPath === undefined ? {} : { impPath: defaults.sparkImpPath }),
      },
      instance,
    );
    if (hasMergedLora) {
      await loadNativeSparkLoraForHost('default_core', sparkDefaultLora.trim(), instance);
      await setNativeSparkLorasForHost([{ name: 'default_core', scale: 1.0 }], instance);
    }
    guardTemperatures.set(instance, temperature);
    gpuStarted = true;
    lifecycleState.gpuLoaded = true;
    activeSparkModelPath = targetModelPath;
    lastSparkUsedMs = Date.now();
    return true;
  };
  const ensureSparkModelStarted = (modelPath?: string): Promise<boolean> => {
    if (!useSparkBackend) return Promise.resolve(false);
    const targetPath = (modelPath ?? sparkBaseModel)?.trim();
    if (targetPath === undefined || targetPath.length === 0 || !existsSync(targetPath)) {
      return Promise.resolve(false);
    }
    return withSparkLock(() => ensureSparkModelLoadedLocked(targetPath));
  };
  const ensureGpuStarted = async (): Promise<void> => {
    if (useSparkBackend) {
      if (
        gpuModel === undefined ||
        gpuDraft === undefined ||
        sparkTokenizer === undefined ||
        !existsSync(gpuModel) ||
        !existsSync(gpuDraft) ||
        !existsSync(sparkTokenizer)
      ) {
        throw new Error(
          'Edge spark-cuda backend requires model, draft model, and tokenizer paths.',
        );
      }
      const ok = await withSparkLock(() => ensureSparkModelLoadedLocked(gpuModel));
      if (!ok) {
        throw new Error('Edge spark-cuda backend failed to load configured model.');
      }
      return;
    }
    if (gpuStarted) return;
    if (
      gpuRuntime === undefined ||
      gpuModel === undefined ||
      !existsSync(gpuRuntime) ||
      !existsSync(gpuModel)
    ) {
      throw new Error('Edge native GPU runtime or model path is not configured.');
    }
    gpuStartPromise ??= (async () => {
      try {
        await instance.request(
          JSON.stringify({
            op: 'gpuStart',
            runtime: gpuRuntime,
            model: gpuModel,
            context_size: DEFAULT_EDGE_NATIVE_GPU_CONTEXT_SIZE,
            ...(gpuDraft !== undefined && gpuDraft.trim().length > 0 && existsSync(gpuDraft)
              ? { draft_model: gpuDraft }
              : {}),
          }),
        );
        gpuStarted = true;
      } catch (error) {
        gpuStartPromise = undefined;
        throw error;
      }
    })();
    await gpuStartPromise;
  };
  try {
    await instance.request(
      JSON.stringify({
        op: 'start',
        runtime,
        models,
        cache,
        ...(riskModel !== undefined && riskModel.trim().length > 0
          ? { risk_model: riskModel.trim() }
          : {}),
      }),
    );
    const gpuStopIfIdle = async (idleMs: number): Promise<boolean> => {
      if (!gpuStarted) return false;
      if (useSparkBackend) {
        return withSparkLock(async () => {
          if (!gpuStarted) return false;
          if (Date.now() - lastSparkUsedMs >= idleMs) {
            await stopNativeSparkForHost(instance);
            gpuStarted = false;
            lifecycleState.gpuLoaded = false;
            activeSparkModelPath = undefined;
            gpuStartPromise = undefined;
            return true;
          }
          return false;
        });
      }
      const raw = await instance.request(JSON.stringify({ op: 'gpuStopIfIdle', idle_ms: idleMs }));
      const parsed = JSON.parse(raw) as { readonly stopped?: boolean };
      if (parsed.stopped === true) {
        gpuStarted = false;
        lifecycleState.gpuLoaded = false;
        gpuStartPromise = undefined;
        return true;
      }
      return false;
    };
    if (idleUnloadMs > 0) {
      const tickMs = Math.min(30_000, Math.max(5_000, Math.trunc(idleUnloadMs / 4)));
      lifecycleState.activeIdleTimer = setInterval(() => {
        if (!gpuStarted) return;
        void gpuStopIfIdle(idleUnloadMs).catch(() => { return; });
      }, tickMs);
      lifecycleState.activeIdleTimer.unref?.();
    }
    const risk = async (text: string) => {
      const startedAt = Date.now();
      const raw = await instance.request(JSON.stringify({ op: 'risk', text }));
      const result = JSON.parse(raw) as Partial<{
        readonly risky: boolean;
        readonly riskProb: number;
        readonly supersedeProb: number;
        readonly loopProb: number;
        readonly route: string;
      }>;
      if (
        typeof result.risky !== 'boolean' ||
        typeof result.riskProb !== 'number' ||
        typeof result.supersedeProb !== 'number' ||
        typeof result.loopProb !== 'number' ||
        typeof result.route !== 'string'
      ) {
        return;
      }
      return {
        risky: result.risky,
        riskProb: result.riskProb,
        supersedeProb: result.supersedeProb,
        loopProb: result.loopProb,
        route: result.route,
        elapsedMs: Date.now() - startedAt,
      };
    };
    const fullRuntime: InProcessEdgeNativeRuntime = {
      get guardTemperature() {
        return gpuStarted ? guardTemperatures.get(instance) ?? 1 : 1;
      },
      risk,
      async embed(texts) {
        return JSON.parse(
          await instance.request(JSON.stringify({ op: 'embed', texts })),
        ) as number[][];
      },
      async rerank(query, documents) {
        return JSON.parse(
          await instance.request(JSON.stringify({ op: 'rerank', query, documents })),
        ) as number[];
      },
      async visionOcr(input) {
        return JSON.parse(
          await instance.request(
            JSON.stringify({
              op: 'visionOcr',
              ...(input.imageBase64 === undefined ? {} : { image_base64: input.imageBase64 }),
              ...(input.imageUrl === undefined ? {} : { image_url: input.imageUrl }),
            }),
          ),
        ) as { readonly sha256: string; readonly ocrText: string; readonly elapsedMs: number };
      },
      ensureGpuStarted,
      ensureSparkModelStarted,
      gpuStopIfIdle,
      async gpuLoadLora(name, path) {
        if (useSparkBackend) {
          return withSparkLock(() => {
            lastSparkUsedMs = Date.now();
            return loadNativeSparkLoraForHost(name, path, instance);
          });
        }
        const parsed = JSON.parse(
          await instance.request(JSON.stringify({ op: 'gpuLoadLora', name, path })),
        ) as { readonly loaded?: readonly string[] };
        return parsed.loaded ?? [];
      },
      async gpuSetLoras(adapters) {
        if (useSparkBackend) {
          return withSparkLock(() => {
            lastSparkUsedMs = Date.now();
            return setNativeSparkLorasForHost(adapters, instance);
          });
        }
        return JSON.parse(
          await instance.request(JSON.stringify({ op: 'gpuSetLoras', adapters })),
        ) as { readonly active: number; readonly switchMs: number };
      },
      async gpuDecide(prompt, candidates, temperatureScale, loras) {
        if (useSparkBackend) {
          return withSparkLock(async () => {
            if (gpuModel !== undefined) {
              const ok = await ensureSparkModelLoadedLocked(gpuModel);
              if (!ok) {
                throw new Error('Edge spark-cuda backend failed to load configured model.');
              }
            }
            lastSparkUsedMs = Date.now();
            return nativeSparkDecideForHost(
              prompt,
              candidates,
              {
                temperatureScale,
                ...(loras === undefined ? {} : { loras }),
              },
              instance,
            );
          });
        }
        return JSON.parse(
          await instance.request(
            JSON.stringify({
              op: 'gpuDecide',
              prompt,
              candidates,
              ...(temperatureScale === undefined ? {} : { temperature_scale: temperatureScale }),
              ...(loras === undefined ? {} : { loras }),
            }),
          ),
        ) as {
          readonly logits: readonly number[];
          readonly probs: readonly number[];
          readonly selected: number;
          readonly confidence: number;
        };
      },
      async gpuDecideNoul(state, prompt, options) {
        const loras = options?.loras;
        if (useSparkBackend) {
          return withSparkLock(async () => {
            if (gpuModel !== undefined) {
              const ok = await ensureSparkModelLoadedLocked(gpuModel);
              if (!ok) {
                throw new Error('Edge spark-cuda backend failed to load configured model.');
              }
            }
            lastSparkUsedMs = Date.now();
            return nativeSparkDecideNoulForHost(
              state,
              prompt,
              options,
              instance,
            );
          });
        }
        return JSON.parse(
          await instance.request(
            JSON.stringify({
              op: 'gpuDecideNoul',
              state,
              prompt,
              ...(options?.falseLabel === undefined ? {} : { false_label: options.falseLabel }),
              ...(options?.trueLabel === undefined ? {} : { true_label: options.trueLabel }),
              ...(options?.temperatureScale === undefined
                ? {}
                : { temperature_scale: options.temperatureScale }),
              ...(options?.debias === undefined ? {} : { debias: options.debias }),
              ...(loras === undefined ? {} : { loras }),
            }),
          ),
        ) as {
          readonly probs: readonly number[];
          readonly selected: number;
          readonly confidence: number;
        };
      },
      async gpuGenerate(prompt, options) {
        const loras = options?.loras;
        if (useSparkBackend) {
          return withSparkLock(async () => {
            if (gpuModel !== undefined) {
              const ok = await ensureSparkModelLoadedLocked(gpuModel);
              if (!ok) {
                throw new Error('Edge spark-cuda backend failed to load configured model.');
              }
            }
            lastSparkUsedMs = Date.now();
            const res = await generateNativeSparkForHost(
              prompt,
              {
                maxTokens: options?.maxTokens,
                temperature: 0,
                grammar: options?.grammar,
                grammarRoot: options?.grammarRoot,
                ...(loras === undefined ? {} : { loras }),
              },
              instance,
            );
            return {
              text: res.text,
              tokens: res.tokens,
              elapsedMs: res.wallMs + res.prefillMs,
            };
          });
        }
        return JSON.parse(
          await instance.request(
            JSON.stringify({
              op: 'gpuGenerate',
              prompt,
              ...(options?.maxTokens === undefined ? {} : { max_tokens: options.maxTokens }),
              ...(options?.grammar === undefined ? {} : { grammar: options.grammar }),
              ...(options?.grammarRoot === undefined ? {} : { grammar_root: options.grammarRoot }),
              ...(loras === undefined ? {} : { loras }),
            }),
          ),
        ) as {
          readonly text: string;
          readonly tokens: number;
          readonly elapsedMs: number;
        };
      },
      sparkStart: (sparkOptions) =>
        withSparkLock(async () => {
          const started = await startNativeSparkForHost(sparkOptions, instance);
          gpuStarted = true;
          activeSparkModelPath = sparkOptions.model;
          lastSparkUsedMs = Date.now();
          return started;
        }),
      sparkStop: () =>
        withSparkLock(async () => {
          const stopped = await stopNativeSparkForHost(instance);
          gpuStarted = false;
          activeSparkModelPath = undefined;
          return stopped;
        }),
      sparkClearCache: () =>
        withSparkLock(() => {
          lastSparkUsedMs = Date.now();
          return clearNativeSparkCacheForHost(instance);
        }),
      sparkLoadLora: (name, path) =>
        withSparkLock(() => {
          lastSparkUsedMs = Date.now();
          return loadNativeSparkLoraForHost(name, path, instance);
        }),
      sparkLoadPointerHead: (name, path) =>
        withSparkLock(() => {
          lastSparkUsedMs = Date.now();
          return loadNativeSparkPointerHeadForHost(name, path, instance);
        }),
      sparkSetLoras: (adapters) =>
        withSparkLock(() => {
          lastSparkUsedMs = Date.now();
          return setNativeSparkLorasForHost(adapters, instance);
        }),
      sparkSetLoraRoute: (name, routeEarlyId) =>
        withSparkLock(() => {
          lastSparkUsedMs = Date.now();
          return setNativeSparkLoraRouteForHost(name, routeEarlyId, instance);
        }),
      sparkLogits: (prompt, loras) =>
        withSparkLock(() => {
          lastSparkUsedMs = Date.now();
          return nativeSparkLogitsForHost(prompt, instance, loras);
        }),
      sparkDecide: (prompt, candidates, temperatureScale, loras, segments) =>
        withSparkLock(() => {
          lastSparkUsedMs = Date.now();
          return nativeSparkDecideForHost(
            prompt,
            candidates,
            { temperatureScale, loras, segments },
            instance,
          );
        }),
      sparkDecidePointer: (head, state, prompt, options, loras) =>
        withSparkLock(() => {
          lastSparkUsedMs = Date.now();
          return nativeSparkDecidePointerForHost(head, state, prompt, options, loras, instance);
        }),
      sparkDecideNoul: (state, prompt, options) =>
        withSparkLock(() => {
          lastSparkUsedMs = Date.now();
          return nativeSparkDecideNoulForHost(state, prompt, options, instance);
        }),
      sparkGenerate: (prompt, sparkOptions) =>
        withSparkLock(() => {
          lastSparkUsedMs = Date.now();
          return generateNativeSparkForHost(prompt, sparkOptions, instance);
        }),
      streamPoll: () => pollNativeStreamForHost(instance),
      stop: async () => {
        await stopBuiltInEdgeRuntimeForHost();
      },
    };
    const host = globalThis as typeof globalThis & Record<string, unknown>;
    host[EDGE_NATIVE_RISK_GLOBAL] = { risk };
    host[EDGE_NATIVE_RUNTIME_GLOBAL] = fullRuntime;
    env['KIMI_CODE_EXPERIMENTAL_ASSOCIATIVE_MEMORY'] ??= '1';
    env['KIMI_CODE_ASSOCIATIVE_MEMORY_INTERFERENCE_THRESHOLD'] ??= String(
      DEFAULT_EDGE_INTERFERENCE_THRESHOLD,
    );
    env['KIMI_CODE_EDGE_LLM_ENABLED'] ??= 'true';
    env['KIMI_CODE_EDGE_LLM_MODE'] ??= 'native';
    env['KIMI_CODE_EDGE_LLM_MODEL'] ??= 'spark-x2.6-4b';
    if (options.guardMode !== undefined) {
      env['KIMI_CODE_COMPLETION_GUARD_EDGE_MODE'] = options.guardMode;
    } else {
      const tomlEdge = readEdgeTomlDefaults(env);
      env['KIMI_CODE_COMPLETION_GUARD_EDGE_MODE'] ??= tomlEdge.guardMode ?? DEFAULT_EDGE_GUARD_MODE;
    }
    return true;
  } catch (error) {
    if (lifecycleState.activeIdleTimer !== undefined) {
      clearInterval(lifecycleState.activeIdleTimer);
      lifecycleState.activeIdleTimer = undefined;
    }
    lifecycleState.activeNativeHandle = undefined;
    throw error;
  }
}

export async function stopBuiltInEdgeRuntimeForHost(): Promise<void> {
  const lifecycleState = getNativeLifecycleState();
  if (lifecycleState.activeIdleTimer !== undefined) {
    clearInterval(lifecycleState.activeIdleTimer);
    lifecycleState.activeIdleTimer = undefined;
  }
  if (lifecycleState.activeNativeHandle === undefined) return;
  const runtime = lifecycleState.activeNativeHandle;
  lifecycleState.activeNativeHandle = undefined;
  lifecycleState.gpuLoaded = false;
  await runtime.request(JSON.stringify({ op: 'stop' }));
  const host = globalThis as typeof globalThis & Record<string, unknown>;
  delete host[EDGE_NATIVE_RISK_GLOBAL];
  delete host[EDGE_NATIVE_RUNTIME_GLOBAL];
}

export async function reconcileBuiltInEdgeRuntimeForHost(
  env: NodeJS.ProcessEnv = process.env,
  nextEdge?: {
    readonly enabled?: boolean;
    readonly mode?: 'auto' | 'native' | 'off';
    readonly quant?: 'nvfp4' | 'q4k';
    readonly guardMode?: EdgeHostGuardMode;
  },
): Promise<{
  readonly active: boolean;
  readonly gpuLoaded: boolean;
  readonly quant: 'nvfp4' | 'q4k';
  readonly backend: string | undefined;
  readonly guardMode: EdgeHostGuardMode;
  readonly modelPath: string | undefined;
  readonly loraPath: string | undefined;
}> {
  if (nextEdge?.guardMode !== undefined) {
    env['KIMI_CODE_COMPLETION_GUARD_EDGE_MODE'] = nextEdge.guardMode;
  }
  const shouldStop = nextEdge?.enabled === false || nextEdge?.mode === 'off';
  const lifecycleState = getNativeLifecycleState();
  if (shouldStop && lifecycleState.activeNativeHandle !== undefined) {
    await stopBuiltInEdgeRuntimeForHost();
    return getEdgeRuntimeStatusForHost(env);
  }
  if (nextEdge?.quant !== undefined && lifecycleState.activeNativeHandle !== undefined) {
    await stopBuiltInEdgeRuntimeForHost();
    if (shouldAutoStartNativeEdgeForHost(env)) {
      await startBuiltInEdgeRuntimeForHost(env).catch(() => false);
    }
    return getEdgeRuntimeStatusForHost(env);
  }
  if (!shouldStop && lifecycleState.activeNativeHandle === undefined) {
    await activateEdgeRuntimeForHost(env).catch(() => false);
  }
  return getEdgeRuntimeStatusForHost(env);
}

export async function activateEdgeRuntimeForHost(
  env: NodeJS.ProcessEnv = process.env,
): Promise<{ readonly builtInNativeActive: boolean; readonly attachedSidecar: boolean }> {
  if (process.platform !== 'win32') {
    return { builtInNativeActive: false, attachedSidecar: false };
  }
  if (hasExplicitNativeEdgeEnv(env) || shouldAutoStartNativeEdgeForHost(env)) {
    const builtInNativeActive = await startBuiltInEdgeRuntimeForHost(env).catch(() => false);
    if (builtInNativeActive) {
      return { builtInNativeActive: true, attachedSidecar: false };
    }
  }
  const attachedSidecar = await attachRunningEdgeStackEnvForHost({ env }).catch(() => false);
  return { builtInNativeActive: false, attachedSidecar };
}
