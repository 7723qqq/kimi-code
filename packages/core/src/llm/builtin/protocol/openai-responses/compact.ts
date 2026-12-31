import type OpenAI from 'openai';
import { APIError } from 'openai';

import type { ProtocolReply } from '@moonshot-ai/core/llm/protocol/protocol';
import { mergeUsagePatch } from '@moonshot-ai/core/llm/usage';

import { asRawObject, parseUsage } from './decode';
import type { Request } from './lower';

export class ResponsesCompactionUnavailableError extends Error {}

export async function sendWithCompaction<T>(
  client: OpenAI,
  request: Request,
  signal: AbortSignal,
  send: (params: Request['params']) => Promise<ProtocolReply<T>>,
): Promise<ProtocolReply<T>> {
  const params = request.params;
  if (!request.compactBeforeSummary) return send(params);
  const items = params.input;
  if (!Array.isArray(items) || items.length < 2) {
    if (request.compactBeforeSummary === 'preferred') return send(params);
    throw new ResponsesCompactionUnavailableError('Missing history for Responses compaction');
  }
  const instruction = items.at(-1);
  if (!instruction || !('role' in instruction) || instruction.role !== 'user') {
    throw new Error('Responses compaction needs a trailing summary instruction');
  }
  signal.throwIfAborted();
  let window: OpenAI.Responses.CompactedResponse;
  try {
    window = await client.responses.compact({
      model: params.model ?? null,
      instructions: params.instructions,
      input: items.slice(0, -1),
    }, { signal });
  } catch (error) {
    signal.throwIfAborted();
    if (error instanceof APIError &&
      (error.status === 404 || error.status === 405 || error.status === 501) &&
      error.code !== 'model_not_found') {
      if (request.compactBeforeSummary === 'preferred') return send(params);
      throw new ResponsesCompactionUnavailableError('Responses compaction is unavailable', { cause: error });
    }
    throw error;
  }
  signal.throwIfAborted();
  const output: unknown = window?.output;
  if (!isCompactedInput(output)) {
    throw new ResponsesCompactionUnavailableError('Responses compaction returned no usable context window');
  }
  const usage = parseUsage(asRawObject(window.usage));
  const reply = await send({ ...params, input: [...output, instruction] });
  return usage === undefined ? reply : { ...reply, additionalUsage: mergeUsagePatch(undefined, usage) };
}

function isCompactedInput(value: unknown): value is OpenAI.Responses.ResponseInputItem[] {
  if (!Array.isArray(value)) return false;
  let hasCompaction = false;
  for (const entry of value) {
    const item = asRawObject(entry);
    if (item === null || typeof item['type'] !== 'string') return false;
    if (item['type'] === 'compaction') {
      const content = item['encrypted_content'];
      if (typeof content !== 'string' || content.trim().length === 0) return false;
      hasCompaction = true;
    }
  }
  return hasCompaction;
}
