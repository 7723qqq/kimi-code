import { isEdgeModuleEnabledForHost } from './edgeLifecycle';
import {
  createNativeEdgeCoProcessorClient,
  getInProcessEdgeNativeRuntime,
} from './nativeRuntime';
import type { EdgeCoProcessorOptions } from './types';

const VISION_DIGEST_SCHEMA: Readonly<Record<string, unknown>> = {
  type: 'object',
  properties: {
    errorText: { type: 'string' },
    uiElements: { type: 'array', items: { type: 'string' } },
    status: { type: 'string', enum: ['ok', 'warn', 'error', 'unknown'] },
    paths: { type: 'array', items: { type: 'string' } },
    summary: { type: 'string' },
  },
  required: ['errorText', 'uiElements', 'status', 'paths', 'summary'],
  additionalProperties: false,
};

export interface VisionDigestBody {
  readonly errorText: string;
  readonly uiElements: readonly string[];
  readonly status: 'ok' | 'warn' | 'error' | 'unknown';
  readonly paths: readonly string[];
  readonly summary: string;
}

export interface VisionDigestResponse {
  readonly sha256: string;
  readonly cacheHit: boolean;
  readonly ocrText: string;
  readonly digest: VisionDigestBody;
  readonly elapsedMs: number;
}

export function formatVisionDigestNote(response: VisionDigestResponse): string {
  const parts: string[] = [
    `[vision_digest sha256=${response.sha256.slice(0, 12)} status=${response.digest.status}]`,
    response.digest.summary,
  ];
  if (response.digest.errorText.trim().length > 0) {
    parts.push(`error=${response.digest.errorText.trim().slice(0, 240)}`);
  }
  if (response.digest.paths.length > 0) {
    parts.push(`paths=${response.digest.paths.slice(0, 8).join(', ')}`);
  }
  if (response.digest.uiElements.length > 0) {
    parts.push(`ui=${response.digest.uiElements.slice(0, 8).join(', ')}`);
  }
  return parts.join('\n');
}

export async function requestVisionDigest(
  options: EdgeCoProcessorOptions,
  imageUrl: string,
  fetchImpl: typeof fetch = globalThis.fetch,
): Promise<VisionDigestResponse | undefined> {
  if (!options.enabled || !isEdgeModuleEnabledForHost('visionDigest')) return undefined;
  if (options.mode === 'native') {
    const runtime = getInProcessEdgeNativeRuntime();
    if (runtime?.visionOcr === undefined) return undefined;
    const startedAt = performance.now();
    const ocr = await runtime.visionOcr({ imageUrl });
    const client = createNativeEdgeCoProcessorClient(runtime, options);
    const edited = await client.editShort<VisionDigestBody>(
      'memory',
      {
        system:
          'Fix minor OCR spacing/punctuation noise from a UI/terminal screenshot and extract a grounded JSON digest. Never invent text or paths not implied by the OCR.',
        state: ocr.ocrText,
        prompt: 'Return JSON with errorText, uiElements, status, paths, and summary.',
        schema: VISION_DIGEST_SCHEMA,
        schemaName: 'vision_digest',
        maxTokens: 256,
        temperature: 0,
      },
      (raw) => {
        const record =
          typeof raw === 'object' && raw !== null ? (raw as Record<string, unknown>) : {};
        const statusRaw = record['status'];
        const status: VisionDigestBody['status'] =
          statusRaw === 'ok' || statusRaw === 'warn' || statusRaw === 'error'
            ? statusRaw
            : 'unknown';
        const normalizedOcr = ocr.ocrText.toLowerCase();
        const groundedPaths = Array.isArray(record['paths'])
          ? record['paths'].filter((x): x is string => {
              if (typeof x !== 'string') return false;
              const trimmed = x.trim();
              if (trimmed.length === 0) return false;
              const withoutLine = trimmed.replace(/:\d+(?:-\d+)?$/, '').toLowerCase();
              const base = withoutLine.split(/[\\/]/).pop() ?? withoutLine;
              return (
                normalizedOcr.includes(trimmed.toLowerCase()) ||
                normalizedOcr.includes(withoutLine) ||
                (base.length >= 3 && normalizedOcr.includes(base))
              );
            })
          : [];
        return {
          errorText: typeof record['errorText'] === 'string' ? record['errorText'] : '',
          uiElements: Array.isArray(record['uiElements'])
            ? record['uiElements'].filter((x): x is string => typeof x === 'string')
            : [],
          status,
          paths: groundedPaths,
          summary: typeof record['summary'] === 'string' ? record['summary'] : '',
        };
      },
    );
    return {
      sha256: ocr.sha256,
      cacheHit: false,
      ocrText: ocr.ocrText,
      digest: edited.value,
      elapsedMs: performance.now() - startedAt,
    };
  }
  if (options.mode !== 'sidecar') return undefined;
  const headers: Record<string, string> = { 'content-type': 'application/json' };
  if (options.apiKey.length > 0) headers['authorization'] = `Bearer ${options.apiKey}`;
  const response = await fetchImpl(`${options.baseUrl}/v1/vision/digest`, {
    method: 'POST',
    headers,
    body: JSON.stringify({ imageUrl }),
    signal: AbortSignal.timeout(options.editTimeoutMs),
  });
  if (!response.ok) {
    throw new Error(`vision digest request failed with status ${String(response.status)}`);
  }
  return (await response.json()) as VisionDigestResponse;
}
