import type { EdgeBackendMode, EdgeCoProcessorOptions } from './types';

export const EDGE_LLM_ENABLED_ENV = 'KIMI_CODE_EDGE_LLM_ENABLED';
export const EDGE_LLM_URL_ENV = 'KIMI_CODE_EDGE_LLM_URL';
export const EDGE_LLM_API_KEY_ENV = 'KIMI_CODE_EDGE_LLM_API_KEY';
export const EDGE_LLM_MODEL_ENV = 'KIMI_CODE_EDGE_LLM_MODEL';
export const EDGE_LLM_MODE_ENV = 'KIMI_CODE_EDGE_LLM_MODE';
export const EDGE_LLM_TIMEOUT_MS_ENV = 'KIMI_CODE_EDGE_LLM_TIMEOUT_MS';
export const EDGE_LLM_TEMP_SCALE_ENV = 'KIMI_CODE_EDGE_LLM_TEMP_SCALE';

export const DEFAULT_EDGE_LLM_MODEL = 'spark-x2.6-4b';
export const DEFAULT_EDGE_DECIDE_TIMEOUT_MS = 1_500;
export const DEFAULT_EDGE_EDIT_TIMEOUT_MS = 5_000;
export const DEFAULT_EDGE_TEMP_SCALE = 1.0;

export interface EdgeEnvReader {
  getEnv(name: string): string | undefined;
}

function isLoopbackUrl(raw: string): boolean {
  let url: URL;
  try {
    url = new URL(raw);
  } catch {
    return false;
  }
  if (url.protocol !== 'http:' && url.protocol !== 'https:') return false;
  const rawHost = url.hostname;
  const host =
    rawHost.startsWith('[') && rawHost.endsWith(']') ? rawHost.slice(1, -1) : rawHost;
  return host === 'localhost' || host === '::1' || /^127\.\d+\.\d+\.\d+$/.test(host);
}

function parsePositiveInt(raw: string | undefined): number | undefined {
  if (raw === undefined || raw.trim().length === 0) return undefined;
  const value = Number(raw);
  if (!Number.isFinite(value) || value < 1) return undefined;
  return Math.trunc(value);
}

function parsePositiveFloat(raw: string | undefined): number | undefined {
  if (raw === undefined || raw.trim().length === 0) return undefined;
  const value = Number(raw);
  if (!Number.isFinite(value) || value <= 0) return undefined;
  return value;
}

function parseEnabled(raw: string | undefined): boolean {
  if (raw === undefined) return false;
  const normalized = raw.trim().toLowerCase();
  return normalized === '1' || normalized === 'true' || normalized === 'yes';
}

function parseMode(raw: string | undefined): EdgeBackendMode {
  if (raw === undefined) return 'llama-server';
  const normalized = raw.trim().toLowerCase();
  if (normalized === 'native') return 'native';
  return normalized === 'sidecar' ? 'sidecar' : 'llama-server';
}

export function resolveEdgeCoProcessorOptions(
  env: EdgeEnvReader,
): EdgeCoProcessorOptions | undefined {
  if (!parseEnabled(env.getEnv(EDGE_LLM_ENABLED_ENV))) return undefined;
  const mode = parseMode(env.getEnv(EDGE_LLM_MODE_ENV));
  const rawBaseUrl = env.getEnv(EDGE_LLM_URL_ENV) ?? '';
  const normalizedBaseUrl = rawBaseUrl.trim().replace(/\/+$/, '');
  const apiKey = env.getEnv(EDGE_LLM_API_KEY_ENV) ?? '';
  if (mode !== 'native') {
    if (normalizedBaseUrl.length === 0) return undefined;
    if (apiKey.length === 0 && !isLoopbackUrl(normalizedBaseUrl)) return undefined;
  }
  const overrideTimeout = parsePositiveInt(env.getEnv(EDGE_LLM_TIMEOUT_MS_ENV));
  const modelRaw = env.getEnv(EDGE_LLM_MODEL_ENV)?.trim();
  const model = modelRaw === undefined || modelRaw.length === 0 ? DEFAULT_EDGE_LLM_MODEL : modelRaw;
  const temperatureScale =
    parsePositiveFloat(env.getEnv(EDGE_LLM_TEMP_SCALE_ENV)) ?? DEFAULT_EDGE_TEMP_SCALE;
  return {
    enabled: true,
    baseUrl: normalizedBaseUrl,
    apiKey,
    model,
    mode,
    decideTimeoutMs: overrideTimeout ?? DEFAULT_EDGE_DECIDE_TIMEOUT_MS,
    editTimeoutMs: overrideTimeout ?? DEFAULT_EDGE_EDIT_TIMEOUT_MS,
    temperatureScale,
    debiasNoul: true,
  };
}
