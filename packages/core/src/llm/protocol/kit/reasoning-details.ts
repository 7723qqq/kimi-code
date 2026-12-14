export interface ReasoningDetailsElement {
  readonly type?: string;
  readonly index: number;
  readonly summary?: string;
  readonly encrypted?: string;
}

export function toReasoningDetailsElement(
  value: unknown,
  position: number,
): ReasoningDetailsElement | undefined {
  if (typeof value !== 'object' || value === null) return undefined;
  const record = value as Record<string, unknown>;
  const rawType = typeof record['type'] === 'string' ? record['type'] : undefined;
  const type =
    rawType === 'reasoning.summary'
      ? 'summary'
      : rawType === 'reasoning.encrypted'
        ? 'encrypted'
        : rawType;
  if (type !== undefined && type !== 'summary' && type !== 'encrypted') return undefined;
  const index = typeof record['index'] === 'number' ? record['index'] : position;
  const rawSummary = record['summary'];
  const summary =
    typeof rawSummary === 'string'
      ? rawSummary
      : Array.isArray(rawSummary)
        ? rawSummary
            .flatMap((item) =>
              typeof item === 'object' &&
              item !== null &&
              typeof (item as Record<string, unknown>)['text'] === 'string'
                ? [(item as Record<string, unknown>)['text'] as string]
                : [],
            )
            .join('')
        : undefined;
  const encrypted =
    typeof record['encrypted'] === 'string'
      ? record['encrypted']
      : typeof record['data'] === 'string'
        ? record['data']
        : undefined;
  return { type, index, summary, encrypted };
}
