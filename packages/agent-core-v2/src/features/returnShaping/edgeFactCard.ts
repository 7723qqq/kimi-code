import type { IEdgeCoProcessorClient } from '#/features/edgeCoProcessor/types';

import { redactSecretsAndBlobs } from './redact';
import type { FactCard, ReturnReceipt } from './types';

const MAX_RECEIPTS_FOR_DISTILL = 16;
const MAX_CONSTRAINTS = 8;
const MAX_CONSTRAINT_CHARS = 120;

const FACT_CARD_CONSTRAINTS_SCHEMA: Readonly<Record<string, unknown>> = {
  type: 'object',
  properties: {
    establishedConstraints: {
      type: 'array',
      items: { type: 'string' },
    },
    sourceRefs: {
      type: 'array',
      items: { type: 'string' },
    },
  },
  required: ['establishedConstraints', 'sourceRefs'],
  additionalProperties: false,
};

export function collectAllowedReceiptRefs(receipts: readonly ReturnReceipt[]): readonly string[] {
  const refs = new Set<string>();
  for (const receipt of receipts.slice(-MAX_RECEIPTS_FOR_DISTILL)) {
    if (receipt.kind === 'read') {
      refs.add(receipt.path);
      refs.add(receipt.toolCallId);
    } else if (receipt.kind === 'edit') {
      refs.add(receipt.path);
      refs.add(receipt.toolCallId);
    } else if (receipt.kind === 'verify') {
      refs.add(receipt.toolCallId);
      if (receipt.spillRef !== undefined) refs.add(receipt.spillRef);
    } else if (receipt.kind === 'search') {
      refs.add(receipt.toolCallId);
    }
  }
  return [...refs];
}

function summarizeReceiptsForEdge(receipts: readonly ReturnReceipt[]): string {
  const lines: string[] = [];
  for (const receipt of receipts.slice(-MAX_RECEIPTS_FOR_DISTILL)) {
    if (receipt.kind === 'verify') {
      lines.push(`verify ${receipt.toolCallId} exit=${String(receipt.exitCode)}: ${receipt.cmd}`);
    } else if (receipt.kind === 'edit') {
      const err = receipt.isError ? ` error=${receipt.errorSig ?? 'unknown'}` : '';
      lines.push(`edit ${receipt.toolCallId} ${receipt.path} delta=${String(receipt.linesDelta)}${err}`);
    } else if (receipt.kind === 'read') {
      lines.push(`read ${receipt.toolCallId} ${receipt.path} lines=${String(receipt.lineCount)}`);
    } else if (receipt.kind === 'assistant') {
      lines.push(`assistant step=${String(receipt.step)} ${receipt.thinkClass}: ${receipt.summary}`);
    }
  }
  return redactSecretsAndBlobs(lines.join('\n')).text;
}

export async function distillFactCardConstraintsAsync(
  client: IEdgeCoProcessorClient,
  card: FactCard,
  receipts: readonly ReturnReceipt[],
): Promise<FactCard> {
  const allowedSourceRefs = collectAllowedReceiptRefs(receipts);
  if (allowedSourceRefs.length === 0) return card;
  const redactedState = summarizeReceiptsForEdge(receipts);
  if (redactedState.trim().length === 0) return card;
  const result = await client.editShort<{
    readonly establishedConstraints?: unknown;
    readonly sourceRefs?: unknown;
  }>(
    'memory',
    {
      system:
        'Extract only durable constraints explicitly evidenced by the receipts. Do not invent unverified claims or paths. Return JSON only.',
      state: redactedState,
      prompt: `Allowed sourceRefs: ${JSON.stringify(allowedSourceRefs)}`,
      schema: FACT_CARD_CONSTRAINTS_SCHEMA,
      schemaName: 'fact_card_constraints',
      allowedSourceRefs,
      maxTokens: 256,
      temperature: 0,
    },
    (raw) =>
      typeof raw === 'object' && raw !== null
        ? (raw as { establishedConstraints?: unknown; sourceRefs?: unknown })
        : {},
  );
  if (result.verifiedSourceRefs.length === 0) return card;
  const incoming = Array.isArray(result.value.establishedConstraints)
    ? result.value.establishedConstraints.filter(
        (item): item is string => typeof item === 'string',
      )
    : [];
  const merged = new Set<string>(card.establishedConstraints ?? []);
  for (const item of incoming) {
    const clean = redactSecretsAndBlobs(item).text.replaceAll(/\s+/g, ' ').trim();
    if (clean.length === 0 || clean.length > MAX_CONSTRAINT_CHARS) continue;
    merged.add(clean);
    if (merged.size >= MAX_CONSTRAINTS) break;
  }
  if (merged.size === (card.establishedConstraints?.length ?? 0)) return card;
  return {
    ...card,
    establishedConstraints: [...merged].slice(0, MAX_CONSTRAINTS),
  };
}
