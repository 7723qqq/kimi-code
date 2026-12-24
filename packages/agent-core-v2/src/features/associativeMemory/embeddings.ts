export interface EmbeddingsOptions {
  readonly baseUrl: string;
  readonly apiKey: string;
  readonly model: string;
  readonly timeoutMs?: number;
}

export interface EmbeddingsClient {
  embed(texts: readonly string[]): Promise<readonly (readonly number[])[]>;
  rerank?(query: string, documents: readonly string[]): Promise<readonly number[]>;
}

export const EMBEDDINGS_URL_ENV = 'KIMI_CODE_ASSOCIATIVE_MEMORY_EMBEDDINGS_URL';
export const EMBEDDINGS_API_KEY_ENV = 'KIMI_CODE_ASSOCIATIVE_MEMORY_EMBEDDINGS_API_KEY';
export const EMBEDDINGS_MODEL_ENV = 'KIMI_CODE_ASSOCIATIVE_MEMORY_EMBEDDINGS_MODEL';
export const EMBEDDINGS_TIMEOUT_MS_ENV = 'KIMI_CODE_ASSOCIATIVE_MEMORY_EMBEDDINGS_TIMEOUT_MS';
export const EMBEDDINGS_RERANKER_ENV = 'KIMI_CODE_ASSOCIATIVE_MEMORY_EMBEDDINGS_RERANKER';
export const INTERFERENCE_THRESHOLD_ENV = 'KIMI_CODE_ASSOCIATIVE_MEMORY_INTERFERENCE_THRESHOLD';
export const DEFAULT_EMBEDDINGS_MODEL = 'text-embedding-3-small';
const DEFAULT_EMBEDDINGS_TIMEOUT_MS = 5_000;

export function resolveInterferenceThreshold(env: {
  getEnv(name: string): string | undefined;
}): number | undefined {
  const raw = env.getEnv(INTERFERENCE_THRESHOLD_ENV);
  if (raw === undefined || raw.trim().length === 0) return undefined;
  const value = Number(raw);
  if (!Number.isFinite(value) || value <= 0 || value >= 1) return undefined;
  return value;
}

export function resolveEmbeddingsReranker(env: {
  getEnv(name: string): string | undefined;
}): 'ebm' | undefined {
  const value = env.getEnv(EMBEDDINGS_RERANKER_ENV);
  if (value === undefined) return undefined;
  return value.trim().toLowerCase() === 'ebm' ? 'ebm' : undefined;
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

function parseTimeoutMs(raw: string | undefined): number | undefined {
  if (raw === undefined || raw.trim().length === 0) return undefined;
  const value = Number(raw);
  if (!Number.isFinite(value) || value < 1) return undefined;
  return Math.trunc(value);
}

export function resolveEmbeddingsOptions(env: {
  getEnv(name: string): string | undefined;
}): EmbeddingsOptions | undefined {
  const baseUrl = env.getEnv(EMBEDDINGS_URL_ENV);
  if (baseUrl === undefined || baseUrl.length === 0) return undefined;
  const normalizedBaseUrl = baseUrl.replace(/\/+$/, '');
  const apiKey = env.getEnv(EMBEDDINGS_API_KEY_ENV) ?? '';
  if (apiKey.length === 0 && !isLoopbackUrl(normalizedBaseUrl)) return undefined;
  const model = env.getEnv(EMBEDDINGS_MODEL_ENV) ?? DEFAULT_EMBEDDINGS_MODEL;
  const timeoutMs = parseTimeoutMs(env.getEnv(EMBEDDINGS_TIMEOUT_MS_ENV));
  return { baseUrl: normalizedBaseUrl, apiKey, model, timeoutMs };
}

export function createHttpEmbeddingsClient(options: EmbeddingsOptions): EmbeddingsClient {
  const timeoutMs = options.timeoutMs ?? DEFAULT_EMBEDDINGS_TIMEOUT_MS;
  const headers: Record<string, string> = { 'content-type': 'application/json' };
  if (options.apiKey.length > 0) headers['authorization'] = `Bearer ${options.apiKey}`;
  return {
    async embed(texts) {
      const response = await fetch(`${options.baseUrl}/embeddings`, {
        method: 'POST',
        headers,
        body: JSON.stringify({ model: options.model, input: texts }),
        signal: AbortSignal.timeout(timeoutMs),
      });
      if (!response.ok) {
        throw new Error(`embeddings request failed with status ${String(response.status)}`);
      }
      const payload = (await response.json()) as {
        data?: readonly { embedding?: readonly number[] }[];
      };
      return (payload.data ?? []).map((entry) => entry.embedding ?? []);
    },
    async rerank(query, documents) {
      if (documents.length === 0) return [];
      const response = await fetch(`${options.baseUrl}/rerank`, {
        method: 'POST',
        headers,
        body: JSON.stringify({ query, documents }),
        signal: AbortSignal.timeout(timeoutMs),
      });
      if (!response.ok) {
        throw new Error(`rerank request failed with status ${String(response.status)}`);
      }
      const payload = (await response.json()) as {
        scores?: readonly { index?: number; score?: number }[];
      };
      const out = documents.map(() => 0);
      for (const entry of payload.scores ?? []) {
        if (entry.index === undefined || entry.score === undefined) continue;
        if (entry.index >= 0 && entry.index < out.length) out[entry.index] = entry.score;
      }
      return out;
    },
  };
}
