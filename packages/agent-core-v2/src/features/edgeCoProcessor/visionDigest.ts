import type { EdgeCoProcessorOptions } from './types';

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
  if (!options.enabled || options.mode !== 'sidecar') return undefined;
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
