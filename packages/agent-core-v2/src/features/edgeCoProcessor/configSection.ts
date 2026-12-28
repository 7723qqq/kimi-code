import { z } from 'zod';

import { registerConfigSection } from '#/app/config/configSectionContributions';
import { isPlainObject, plainObjectToToml, snakeToCamel } from '#/app/config/toml';

export const EDGE_CONFIG_SECTION = 'edge';

export const EdgeRuntimeModeSchema = z.enum(['auto', 'native', 'off']);
export type EdgeRuntimeMode = z.infer<typeof EdgeRuntimeModeSchema>;

export const EdgeQuantSchema = z.enum(['nvfp4', 'q4k']);
export type EdgeQuant = z.infer<typeof EdgeQuantSchema>;

export const EdgeGuardModeSchema = z.enum(['off', 'shadow', 'warn', 'block']);
export type EdgeGuardMode = z.infer<typeof EdgeGuardModeSchema>;

export const EdgeConfigSchema = z.object({
  enabled: z.boolean().optional(),
  mode: EdgeRuntimeModeSchema.optional(),
  quant: EdgeQuantSchema.optional(),
  idleUnloadMs: z.number().int().min(0).max(86_400_000).optional(),
  guardMode: EdgeGuardModeSchema.optional(),
  factCardDistill: z.boolean().optional(),
  interferenceThreshold: z.number().min(0).max(1).optional(),
  guardian: z.boolean().optional(),
  goalJudge: z.boolean().optional(),
  visionDigest: z.boolean().optional(),
  toolSelect: z.boolean().optional(),
  knowledgeLearner: z.boolean().optional(),
  contextProjector: z.boolean().optional(),
  localRefiner: z.boolean().optional(),
});

export type EdgeConfig = z.infer<typeof EdgeConfigSchema>;

export const DEFAULT_EDGE_CONFIG: Required<EdgeConfig> = {
  enabled: true,
  mode: 'auto',
  quant: 'nvfp4',
  idleUnloadMs: 600_000,
  guardMode: 'shadow',
  factCardDistill: true,
  interferenceThreshold: 0.02,
  guardian: true,
  goalJudge: true,
  visionDigest: true,
  toolSelect: true,
  knowledgeLearner: true,
  contextProjector: true,
  localRefiner: false,
};

function transformRecordKeys(
  raw: Record<string, unknown>,
  fn: (key: string) => string,
): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(raw)) {
    out[fn(key)] = value;
  }
  return out;
}

export function edgeFromToml(raw: unknown): unknown {
  if (!isPlainObject(raw)) return raw;
  return transformRecordKeys(raw, snakeToCamel);
}

export function edgeToToml(value: unknown, rawSnake: unknown): unknown {
  if (!isPlainObject(value)) return value;
  const rawRecord = isPlainObject(rawSnake) ? rawSnake : {};
  return plainObjectToToml(value, rawRecord);
}

registerConfigSection(EDGE_CONFIG_SECTION, EdgeConfigSchema, {
  fromToml: edgeFromToml,
  toToml: edgeToToml,
});
