import { sanitizeBoundaryTags } from './grounding';

export const SPARK_BOS = '<｜start▁of▁sentence｜>';
export const SPARK_EOS = '<｜end▁of▁sentence｜>';
export const OPTION_LETTERS = ['A', 'B', 'C', 'D', 'E', 'F', 'G', 'H'] as const;
export const DEFAULT_EDGE_MAX_TOKENS = 256;
export const DEFAULT_EDGE_FAILURE_THRESHOLD = 3;
export const DEFAULT_EDGE_COOLDOWN_MS = 30_000;

export function formatSparkNoThink(system: string, user: string): string {
  return (
    `${SPARK_BOS}<|System|>\nyou are a helpful assistant.\n\n${sanitizeBoundaryTags(system)}${SPARK_EOS}` +
    `${SPARK_BOS}<|User|>${sanitizeBoundaryTags(user)}${SPARK_EOS}` +
    `${SPARK_BOS}<|Bot|></think>`
  );
}

export function readSourceRefsFromValue(raw: unknown): readonly string[] {
  if (typeof raw !== 'object' || raw === null) return [];
  const value = (raw as Record<string, unknown>)['sourceRefs'];
  if (!Array.isArray(value)) return [];
  return value.filter((item): item is string => typeof item === 'string');
}

export function constrainSourceRefsSchema(
  schema: Readonly<Record<string, unknown>>,
  allowedSourceRefs: readonly string[] | undefined,
): Readonly<Record<string, unknown>> {
  if (allowedSourceRefs === undefined || allowedSourceRefs.length === 0) return schema;
  const props = schema['properties'];
  if (typeof props !== 'object' || props === null) return schema;
  const propRecord = props as Record<string, unknown>;
  if (!('sourceRefs' in propRecord)) return schema;
  return {
    ...schema,
    properties: {
      ...propRecord,
      sourceRefs: {
        type: 'array',
        items: { type: 'string', enum: [...allowedSourceRefs] },
        minItems: 1,
      },
    },
  };
}

export interface EdgeCircuitBreaker {
  run<T>(fn: () => Promise<T>): Promise<T>;
}

export function createEdgeCircuitBreaker(
  failureThreshold = DEFAULT_EDGE_FAILURE_THRESHOLD,
  cooldownMs = DEFAULT_EDGE_COOLDOWN_MS,
  now: () => number = () => Date.now(),
): EdgeCircuitBreaker {
  let consecutiveFailures = 0;
  let circuitOpenUntil = 0;

  return {
    async run<T>(fn: () => Promise<T>): Promise<T> {
      if (now() < circuitOpenUntil) {
        throw new Error('edge coprocessor circuit breaker is open');
      }
      try {
        const result = await fn();
        consecutiveFailures = 0;
        circuitOpenUntil = 0;
        return result;
      } catch (error) {
        consecutiveFailures += 1;
        if (consecutiveFailures >= failureThreshold) {
          circuitOpenUntil = now() + cooldownMs;
        }
        throw error;
      }
    },
  };
}
