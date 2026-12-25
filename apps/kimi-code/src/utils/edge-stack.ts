import { spawn } from 'node:child_process';
import { existsSync } from 'node:fs';
import { createRequire } from 'node:module';
import { mkdtemp, readFile, rm, rmdir } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { resolveCommandPath } from './process/resolve-command';

export type EdgeGuardMode = 'off' | 'shadow' | 'warn' | 'block';

export const DEFAULT_EDGE_NPU_PORT = 8091;
export const DEFAULT_EDGE_GPU_PORT = 8090;
export const DEFAULT_EDGE_GUARD_MODE: EdgeGuardMode = 'shadow';
export const DEFAULT_EDGE_INTERFERENCE_THRESHOLD = 0.02;

export const EDGE_STACK_ENV_KEYS = [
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

export interface NativeEdgeRuntime {
  request(body: string): Promise<string>;
}

export interface NativeSparkStartOptions {
  readonly model: string;
  readonly draftModel: string;
  readonly tokenizer: string;
  readonly contextSize?: number;
}

export interface NativeSparkStartResult {
  readonly pid: number;
  readonly spark: {
    readonly running: true;
    readonly maxCtx: number;
    readonly calls: number;
  };
}

export interface NativeSparkStopResult {
  readonly pid: number;
  readonly spark: {
    readonly running: false;
  };
}

export interface NativeSparkGenerateOptions {
  readonly maxTokens?: number;
  readonly temperature?: number;
  readonly topP?: number;
  readonly confThresh?: number;
  readonly loopEscape?: boolean;
  readonly escapeTemp?: number;
  readonly escapeBurst?: number;
  readonly repeatPenalty?: number;
}

export interface NativeSparkGenerateResult {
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
  readonly calls: number;
}

interface NativeEdgeAddon {
  EdgeRuntime: new () => NativeEdgeRuntime;
}

interface InProcessNpuRiskGate {
  risk(text: string): Promise<{
    readonly risky: boolean;
    readonly riskProb: number;
    readonly supersedeProb: number;
    readonly loopProb: number;
    readonly route: string;
    readonly elapsedMs: number;
  } | undefined>;
}

interface NativeRiskResult {
  readonly risky: boolean;
  readonly riskProb: number;
  readonly supersedeProb: number;
  readonly loopProb: number;
  readonly route: string;
}

const EDGE_NATIVE_ADDON_ENV = 'KIMI_CODE_EDGE_NATIVE_ADDON';
const EDGE_NATIVE_RUNTIME_ENV = 'KIMI_CODE_EDGE_NATIVE_RUNTIME';
const EDGE_NATIVE_MODELS_ENV = 'KIMI_CODE_EDGE_NATIVE_MODELS';
const EDGE_NATIVE_CACHE_ENV = 'KIMI_CODE_EDGE_NATIVE_CACHE';
const EDGE_NATIVE_GPU_RUNTIME_ENV = 'KIMI_CODE_EDGE_NATIVE_GPU_RUNTIME';
const EDGE_NATIVE_GPU_MODEL_ENV = 'KIMI_CODE_EDGE_NATIVE_GPU_MODEL';
const EDGE_NATIVE_GPU_DRAFT_ENV = 'KIMI_CODE_EDGE_NATIVE_GPU_DRAFT';
const EDGE_NATIVE_GLOBAL = '__KIMI_CODE_EDGE_NPU_RISK_GATE__';
const EDGE_NATIVE_RUNTIME_GLOBAL = '__KIMI_CODE_EDGE_NATIVE_RUNTIME__';
const DEFAULT_NATIVE_GPU_CONTEXT_SIZE = 4096;
let nativeEdgeRuntime: NativeEdgeRuntime | undefined;

async function startInProcessNpu(env: NodeJS.ProcessEnv): Promise<void> {
  if (nativeEdgeRuntime !== undefined) return;
  const addonPath = env[EDGE_NATIVE_ADDON_ENV];
  const runtime = env[EDGE_NATIVE_RUNTIME_ENV];
  const models = env[EDGE_NATIVE_MODELS_ENV];
  const cache = env[EDGE_NATIVE_CACHE_ENV];
  const gpuRuntime = env[EDGE_NATIVE_GPU_RUNTIME_ENV];
  const gpuModel = env[EDGE_NATIVE_GPU_MODEL_ENV];
  const gpuDraft = env[EDGE_NATIVE_GPU_DRAFT_ENV];
  if (addonPath === undefined || addonPath.trim().length === 0) return;
  if (runtime === undefined || runtime.trim().length === 0) return;
  if (models === undefined || models.trim().length === 0) return;
  if (cache === undefined || cache.trim().length === 0) return;
  if (!existsSync(addonPath)) throw new Error(`Edge native addon is missing: ${addonPath}`);
  const addon = createRequire(import.meta.url)(addonPath) as NativeEdgeAddon;
  const instance = new addon.EdgeRuntime();
  nativeEdgeRuntime = instance;
  let gpuStartPromise: Promise<void> | undefined;
  let gpuStarted = false;
  const ensureGpuStarted = async (): Promise<void> => {
    if (gpuStarted) return;
    if (gpuRuntime === undefined || gpuModel === undefined || !existsSync(gpuRuntime) || !existsSync(gpuModel)) {
      throw new Error('Edge native GPU runtime or model path is not configured.');
    }
    gpuStartPromise ??= (async () => {
      try {
        await instance.request(
          JSON.stringify({
            op: 'gpuStart',
            runtime: gpuRuntime,
            model: gpuModel,
            context_size: DEFAULT_NATIVE_GPU_CONTEXT_SIZE,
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
    await instance.request(JSON.stringify({ op: 'start', runtime, models, cache }));
    const provider: InProcessNpuRiskGate = {
      async risk(text) {
        const startedAt = Date.now();
        const raw = await instance.request(JSON.stringify({ op: 'risk', text }));
        const result = JSON.parse(raw) as Partial<NativeRiskResult>;
        if (
          typeof result.risky !== 'boolean' ||
          typeof result.riskProb !== 'number' ||
          typeof result.supersedeProb !== 'number' ||
          typeof result.loopProb !== 'number' ||
          typeof result.route !== 'string'
        ) return;
        return { ...result as NativeRiskResult, elapsedMs: Date.now() - startedAt };
      },
    };
    const fullRuntime = {
      risk: (text: string) => provider.risk(text),
      async embed(texts: readonly string[]) {
        const raw = await instance.request(JSON.stringify({ op: 'embed', texts }));
        return JSON.parse(raw) as number[][];
      },
      async rerank(query: string, documents: readonly string[]) {
        const raw = await instance.request(JSON.stringify({ op: 'rerank', query, documents }));
        return JSON.parse(raw) as number[];
      },
      ensureGpuStarted,
      async gpuLoadLora(name: string, path: string) {
        const raw = await instance.request(JSON.stringify({ op: 'gpuLoadLora', name, path }));
        const parsed = JSON.parse(raw) as { readonly loaded?: readonly string[] };
        return parsed.loaded ?? [];
      },
      async gpuSetLoras(adapters: readonly { readonly name: string; readonly scale?: number }[]) {
        const raw = await instance.request(JSON.stringify({ op: 'gpuSetLoras', adapters }));
        return JSON.parse(raw) as { readonly active: number; readonly switchMs: number };
      },
      async gpuDecide(
        prompt: string,
        candidates: readonly string[],
        temperatureScale?: number,
        loras?: readonly { readonly name: string; readonly scale?: number }[],
      ) {
        const raw = await instance.request(
          JSON.stringify({
            op: 'gpuDecide',
            prompt,
            candidates,
            ...(temperatureScale === undefined ? {} : { temperature_scale: temperatureScale }),
            ...(loras === undefined ? {} : { loras }),
          }),
        );
        return JSON.parse(raw) as {
          readonly logits: readonly number[];
          readonly probs: readonly number[];
          readonly selected: number;
          readonly confidence: number;
        };
      },
      async gpuDecideNoul(
        state: string,
        prompt: string,
        options?: {
          readonly falseLabel?: string;
          readonly trueLabel?: string;
          readonly temperatureScale?: number;
          readonly debias?: boolean;
          readonly loras?: readonly { readonly name: string; readonly scale?: number }[];
        },
      ) {
        const raw = await instance.request(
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
            ...(options?.loras === undefined ? {} : { loras: options.loras }),
          }),
        );
        return JSON.parse(raw) as {
          readonly probs: readonly number[];
          readonly selected: number;
          readonly confidence: number;
        };
      },
      async gpuGenerate(
        prompt: string,
        options?: {
          readonly maxTokens?: number;
          readonly grammar?: string;
          readonly grammarRoot?: string;
          readonly loras?: readonly { readonly name: string; readonly scale?: number }[];
        },
      ) {
        const raw = await instance.request(
          JSON.stringify({
            op: 'gpuGenerate',
            prompt,
            ...(options?.maxTokens === undefined ? {} : { max_tokens: options.maxTokens }),
            ...(options?.grammar === undefined ? {} : { grammar: options.grammar }),
            ...(options?.grammarRoot === undefined ? {} : { grammar_root: options.grammarRoot }),
            ...(options?.loras === undefined ? {} : { loras: options.loras }),
          }),
        );
        return JSON.parse(raw) as {
          readonly text: string;
          readonly tokens: number;
          readonly elapsedMs: number;
        };
      },
      sparkStart: (options: NativeSparkStartOptions) => startNativeSpark(options, instance),
      sparkStop: () => stopNativeSpark(instance),
      sparkGenerate: (prompt: string, options?: NativeSparkGenerateOptions) =>
        generateNativeSpark(prompt, options, instance),
      async stop() {
        await stopInProcessNpu();
      },
    };
    (globalThis as typeof globalThis & Record<string, unknown>)[EDGE_NATIVE_GLOBAL] = provider;
    (globalThis as typeof globalThis & Record<string, unknown>)[EDGE_NATIVE_RUNTIME_GLOBAL] = fullRuntime;
  } catch (error) {
    nativeEdgeRuntime = undefined;
    throw error;
  }
}

async function stopInProcessNpu(): Promise<void> {
  if (nativeEdgeRuntime === undefined) return;
  const runtime = nativeEdgeRuntime;
  nativeEdgeRuntime = undefined;
  await runtime.request(JSON.stringify({ op: 'stop' }));
  delete (globalThis as typeof globalThis & Record<string, unknown>)[EDGE_NATIVE_GLOBAL];
  delete (globalThis as typeof globalThis & Record<string, unknown>)[EDGE_NATIVE_RUNTIME_GLOBAL];
}

function requireNativeEdgeRuntime(runtime?: NativeEdgeRuntime): NativeEdgeRuntime {
  const active = runtime ?? nativeEdgeRuntime;
  if (active === undefined) {
    throw new Error('Edge native runtime is stopped.');
  }
  return active;
}

function parseNativeResponse(op: string, raw: string): Record<string, unknown> {
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch (error) {
    const detail = error instanceof Error ? error.message : String(error);
    throw new Error(`Invalid JSON response from native op ${op}: ${detail}`);
  }
  if (typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) {
    throw new Error(`Invalid response payload from native op ${op}: expected JSON object.`);
  }
  return parsed as Record<string, unknown>;
}

function expectNativeNumber(record: Record<string, unknown>, key: string, op: string): number {
  const value = record[key];
  if (typeof value !== 'number' || !Number.isFinite(value)) {
    throw new Error(`Invalid response payload from native op ${op}: expected finite number for ${key}.`);
  }
  return value;
}

function expectNativeString(record: Record<string, unknown>, key: string, op: string): string {
  const value = record[key];
  if (typeof value !== 'string') {
    throw new Error(`Invalid response payload from native op ${op}: expected string for ${key}.`);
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

export async function startNativeSpark(
  options: NativeSparkStartOptions,
  runtime?: NativeEdgeRuntime,
): Promise<NativeSparkStartResult> {
  const op = 'sparkStart';
  const active = requireNativeEdgeRuntime(runtime);
  const raw = await active.request(
    JSON.stringify({
      op,
      model: options.model,
      draft_model: options.draftModel,
      tokenizer: options.tokenizer,
      context_size: options.contextSize,
    }),
  );
  const payload = parseNativeResponse(op, raw);
  const spark = expectNativeRecord(payload, 'spark', op);
  if (spark['running'] !== true) {
    throw new Error(`Invalid response payload from native op ${op}: expected spark.running to be true.`);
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

export async function stopNativeSpark(
  runtime?: NativeEdgeRuntime,
): Promise<NativeSparkStopResult> {
  const op = 'sparkStop';
  const active = requireNativeEdgeRuntime(runtime);
  const raw = await active.request(JSON.stringify({ op }));
  const payload = parseNativeResponse(op, raw);
  const spark = expectNativeRecord(payload, 'spark', op);
  if (spark['running'] !== false) {
    throw new Error(`Invalid response payload from native op ${op}: expected spark.running to be false.`);
  }
  return {
    pid: expectNativeNumber(payload, 'pid', op),
    spark: {
      running: false,
    },
  };
}

export async function generateNativeSpark(
  prompt: string,
  options: NativeSparkGenerateOptions = {},
  runtime?: NativeEdgeRuntime,
): Promise<NativeSparkGenerateResult> {
  const op = 'sparkGenerate';
  const active = requireNativeEdgeRuntime(runtime);
  const raw = await active.request(
    JSON.stringify({
      op,
      prompt,
      max_tokens: options.maxTokens,
      temperature: options.temperature,
      top_p: options.topP,
      conf_thresh: options.confThresh,
      loop_escape: options.loopEscape,
      escape_temp: options.escapeTemp,
      escape_burst: options.escapeBurst,
      repeat_penalty: options.repeatPenalty,
    }),
  );
  const payload = parseNativeResponse(op, raw);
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
    calls: expectNativeNumber(payload, 'calls', op),
  };
}

export async function startBuiltInEdgeRuntime(
  options: {
    readonly guardMode?: EdgeGuardMode;
    readonly addonPath?: string;
    readonly npuRuntimeDir?: string;
    readonly npuModelsDir?: string;
    readonly npuCacheDir?: string;
    readonly gpuRuntimeDir?: string;
    readonly gpuModelPath?: string;
    readonly gpuDraftModelPath?: string;
    readonly env?: NodeJS.ProcessEnv;
  } = {},
): Promise<boolean> {
  const env = options.env ?? process.env;
  const addonCandidates = [
    options.addonPath,
    env[EDGE_NATIVE_ADDON_ENV],
    resolve(import.meta.dirname, '..', '..', '..', '..', 'rust', 'memory-llm', 'native', 'target', 'release', 'kimi_edge_native.node'),
  ].filter((x): x is string => x !== undefined && x.trim().length > 0);
  const addonPath = addonCandidates.find((p) => existsSync(p));
  if (addonPath === undefined) return false;
  const npuRuntime = options.npuRuntimeDir ?? env[EDGE_NATIVE_RUNTIME_ENV] ?? '';
  const npuModels = options.npuModelsDir ?? env[EDGE_NATIVE_MODELS_ENV] ?? '';
  const npuCache = options.npuCacheDir ?? env[EDGE_NATIVE_CACHE_ENV] ?? '';
  const gpuRuntime = options.gpuRuntimeDir ?? env[EDGE_NATIVE_GPU_RUNTIME_ENV] ?? '';
  const gpuModel = options.gpuModelPath ?? env[EDGE_NATIVE_GPU_MODEL_ENV] ?? '';
  const gpuDraft = options.gpuDraftModelPath ?? env[EDGE_NATIVE_GPU_DRAFT_ENV] ?? '';
  if ([npuRuntime, npuModels, npuCache].some((v) => v.trim().length === 0)) return false;
  env[EDGE_NATIVE_ADDON_ENV] = addonPath;
  env[EDGE_NATIVE_RUNTIME_ENV] = npuRuntime;
  env[EDGE_NATIVE_MODELS_ENV] = npuModels;
  env[EDGE_NATIVE_CACHE_ENV] = npuCache;
  if (gpuRuntime.trim().length > 0) env[EDGE_NATIVE_GPU_RUNTIME_ENV] = gpuRuntime;
  if (gpuModel.trim().length > 0) env[EDGE_NATIVE_GPU_MODEL_ENV] = gpuModel;
  if (gpuDraft.trim().length > 0) env[EDGE_NATIVE_GPU_DRAFT_ENV] = gpuDraft;
  await startInProcessNpu(env);
  env['KIMI_CODE_EDGE_LLM_ENABLED'] = 'true';
  env['KIMI_CODE_EDGE_LLM_MODE'] = 'native';
  env['KIMI_CODE_EDGE_LLM_MODEL'] = 'spark-x2.6-4b';
  env['KIMI_CODE_COMPLETION_GUARD_EDGE_MODE'] = options.guardMode ?? DEFAULT_EDGE_GUARD_MODE;
  return true;
}

export async function stopBuiltInEdgeRuntime(env: NodeJS.ProcessEnv = process.env): Promise<void> {
  await stopInProcessNpu();
  clearEdgeStackEnv(env);
}

export function parseEdgeGuardMode(raw: string | undefined): EdgeGuardMode | undefined {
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

export function resolveEdgeStatePath(env: NodeJS.ProcessEnv = process.env): string | undefined {
  const localAppData = env['LOCALAPPDATA'];
  if (localAppData === undefined || localAppData.trim().length === 0) return undefined;
  return join(localAppData, 'kimi-code', 'edge-stack-owner.json');
}

export interface EdgeStackOwnerState {
  readonly npuPort: number;
  readonly gpuPort: number;
  readonly guardMode: EdgeGuardMode;
  readonly interferenceThreshold: number;
}

function isValidPort(value: unknown): value is number {
  return typeof value === 'number' && Number.isInteger(value) && value >= 1 && value <= 65535;
}

export async function readEdgeStackOwnerState(
  statePath: string,
): Promise<EdgeStackOwnerState | undefined> {
  if (!existsSync(statePath)) return undefined;
  try {
    const raw = await readFile(statePath, 'utf8');
    const parsed = JSON.parse(raw) as {
      readonly npuPort?: unknown;
      readonly gpuPort?: unknown;
      readonly guardMode?: unknown;
      readonly interferenceThreshold?: unknown;
    };
    if (!isValidPort(parsed.npuPort) || !isValidPort(parsed.gpuPort)) return undefined;
    const guardMode =
      typeof parsed.guardMode === 'string'
        ? (parseEdgeGuardMode(parsed.guardMode) ?? DEFAULT_EDGE_GUARD_MODE)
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

export function applyEdgeStackEnv(
  env: NodeJS.ProcessEnv,
  options: EdgeStackOptions = {},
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

export function applyEdgeStackEnvIfUnset(
  env: NodeJS.ProcessEnv,
  options: EdgeStackOptions = {},
): void {
  const nextEnv: NodeJS.ProcessEnv = {};
  applyEdgeStackEnv(nextEnv, options);
  for (const key of EDGE_STACK_ENV_KEYS) {
    if (env[key] === undefined && nextEnv[key] !== undefined) {
      env[key] = nextEnv[key];
    }
  }
}

export async function attachRunningEdgeStackEnv(
  deps: EdgeStackDeps & { readonly statePath?: string; readonly timeoutMs?: number } = {},
): Promise<boolean> {
  const env = deps.env ?? process.env;
  const statePath = deps.statePath ?? resolveEdgeStatePath(env);
  if (statePath === undefined || !existsSync(statePath)) return false;
  const owner = await readEdgeStackOwnerState(statePath);
  if (owner === undefined) return false;
  const fetchImpl = deps.fetchImpl ?? globalThis.fetch;
  const timeoutMs = deps.timeoutMs ?? 400;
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
  applyEdgeStackEnvIfUnset(env, owner);
  return true;
}

export function clearEdgeStackEnv(env: NodeJS.ProcessEnv): void {
  for (const key of EDGE_STACK_ENV_KEYS) {
    delete env[key];
  }
  env['KIMI_CODE_COMPLETION_GUARD_EDGE_MODE'] = 'off';
}

export function setEdgeGuardModeEnv(env: NodeJS.ProcessEnv, mode: EdgeGuardMode): void {
  env['KIMI_CODE_COMPLETION_GUARD_EDGE_MODE'] = mode;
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
      child.once('exit', (code) => {
        clearTimeout(timer);
        if (timedOut) rejectPromise(new Error(`edge stack script timed out after ${timeoutSeconds}s`));
        else resolvePromise(code ?? 1);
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

  const guardMode = parseEdgeGuardMode(env['KIMI_CODE_COMPLETION_GUARD_EDGE_MODE']) ?? 'off';
  const envActive =
    env['KIMI_CODE_EDGE_LLM_ENABLED'] === 'true' ||
    (env['KIMI_CODE_NPU_RISK_GATE_URL'] !== undefined &&
      env['KIMI_CODE_NPU_RISK_GATE_URL'].length > 0);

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
  };
}

export async function startEdgeStack(
  options: EdgeStackOptions = {},
  deps: EdgeStackDeps = {},
): Promise<EdgeStackStatus> {
  if (process.platform !== 'win32' && deps.runPowerShell === undefined) {
    throw new Error('Local edge stack launcher currently supports Windows only.');
  }
  const scriptPath = resolveEdgeScriptPath(options.scriptPath);
  if (scriptPath === undefined) {
    throw new Error('Could not find scripts/start-edge-stack.ps1.');
  }
  const runner = deps.runPowerShell ?? defaultRunPowerShell;
  const result = await runner(scriptPath, buildStartEdgeScriptArgs(options));
  if (result.code !== 0) {
    const detail = result.stderr.trim() || result.stdout.trim() || `exit ${String(result.code)}`;
    throw new Error(`Failed to start edge stack: ${detail}`);
  }
  const env = deps.env ?? process.env;
  applyEdgeStackEnv(env, options);
  await startInProcessNpu(env);
  return probeEdgeStackStatus(options, deps);
}

export async function stopEdgeStack(
  options: EdgeStackOptions = {},
  deps: EdgeStackDeps = {},
): Promise<EdgeStackStatus> {
  if (process.platform !== 'win32' && deps.runPowerShell === undefined) {
    throw new Error('Local edge stack launcher currently supports Windows only.');
  }
  const scriptPath = resolveEdgeScriptPath(options.scriptPath);
  if (scriptPath === undefined) {
    throw new Error('Could not find scripts/start-edge-stack.ps1.');
  }
  const runner = deps.runPowerShell ?? defaultRunPowerShell;
  const result = await runner(scriptPath, buildStopEdgeScriptArgs(options));
  if (result.code !== 0) {
    const detail = result.stderr.trim() || result.stdout.trim() || `exit ${String(result.code)}`;
    throw new Error(`Failed to stop edge stack: ${detail}`);
  }
  await stopInProcessNpu();
  clearEdgeStackEnv(deps.env ?? process.env);
  return probeEdgeStackStatus(options, deps);
}

export function formatEdgeStackStatus(status: EdgeStackStatus): string {
  const npuLine = status.npuRunning
    ? `NPU (${String(status.npuPort)}): running [${status.npuDevices.join(', ') || 'NPU'}] (embed=${String(status.npuEmbedCalls)}, riskGate=${String(status.npuRiskGateCalls)})`
    : `NPU (${String(status.npuPort)}): stopped`;
  const gpuLine = status.gpuRunning
    ? `GPU (${String(status.gpuPort)}): ${status.gpuState} (upstreamRunning=${String(status.gpuUpstreamRunning)}, dspark=${String(status.gpuDspark)})`
    : `GPU (${String(status.gpuPort)}): stopped`;
  const modeLine = `Guard mode: ${status.guardMode} (sessionEnv=${status.envActive ? 'active' : 'inactive'})`;
  return [npuLine, gpuLine, modeLine].join('\n');
}
