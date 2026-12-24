const SPARK_BOUNDARY_REPLACEMENTS: readonly (readonly [string, string])[] = [
  ['<｜start▁of▁sentence｜>', ''],
  ['<｜end▁of▁sentence｜>', ''],
  ['<|System|>', '[System]'],
  ['<|User|>', '[User]'],
  ['<|Bot|>', '[Bot]'],
  ['<|Tool|>', '[Tool]'],
  ['<think>', '[think]'],
  ['</think>', '[/think]'],
  ['<tool_call>', '[tool_call]'],
  ['</tool_call>', '[/tool_call]'],
  ['<tool_response>', '[tool_response]'],
  ['</tool_response>', '[/tool_response]'],
];

const SOURCE_REF_PREFIX_RE = /^(?:files?:\/\/\/?|file:\s*)/i;

export function sanitizeBoundaryTags(text: string): string {
  let out = text;
  for (const [token, replacement] of SPARK_BOUNDARY_REPLACEMENTS) {
    out = out.replaceAll(token, replacement);
  }
  return out;
}

export function normalizeSourceRef(raw: string): string {
  return raw.trim().replace(SOURCE_REF_PREFIX_RE, '').trim();
}

export interface VerifiedSourceRefs {
  readonly verified: readonly string[];
  readonly rejected: readonly string[];
}

export function verifySourceRefs(
  candidates: readonly string[],
  allowed: readonly string[],
): VerifiedSourceRefs {
  const allowedSet = new Set(allowed.map((entry) => normalizeSourceRef(entry)));
  const seen = new Set<string>();
  const verified: string[] = [];
  const rejected: string[] = [];
  for (const raw of candidates) {
    const normalized = normalizeSourceRef(raw);
    if (normalized.length === 0) {
      rejected.push(raw);
      continue;
    }
    if (allowedSet.has(normalized)) {
      if (!seen.has(normalized)) {
        seen.add(normalized);
        verified.push(normalized);
      }
    } else {
      rejected.push(raw);
    }
  }
  return { verified, rejected };
}
