import {
  ErrorCodes,
  getEdgeRuntimeStatusForHost,
  IConfigRegistry,
  IConfigService,
  IKosongConfigService,
  ITelemetryService,
  PROVIDER_REGISTRIES_SECTION,
  isError2,
  reconcileBuiltInEdgeRuntimeForHost,
  resolveProviderWireCapabilities,
  type Scope,
} from '@moonshot-ai/agent-core-v2';
import { applySectionToToml } from '@moonshot-ai/agent-core-v2/app/config/toml';
import { IProviderCatalogService } from '@moonshot-ai/agent-core-v2/features/providerCatalog/catalog/providerCatalogService';
import { secondaryModelConfigSavedProperties } from '@moonshot-ai/agent-core-v2/features/subagent/session/secondaryModelTelemetry';
import { declaredProviderCredential } from '@moonshot-ai/kimi-code-account/provider-credential';

import { errEnvelope, okEnvelope } from '../envelope';
import { requestLog } from '../lib/requestLog';
import { defineRoute } from '../middleware/defineRoute';
import { ErrorCode } from '../protocol/error-codes';
import { configResponseSchema, patchConfigRequestSchema } from '../protocol/rest-config';
import type { ConfigResponse } from '../protocol/rest-config';
import { z } from 'zod';

const wireCapabilityRowSchema = z.object({
  label: z.string(),
  provider_family: z.string(),
  allow_prefill_thinking: z.boolean(),
  supports_thinking_shaping: z.boolean(),
  refiner_injection_channel: z.string(),
  thinking_fold_strategy: z.string(),
  cache_read_multiplier: z.number(),
  cache_write_multiplier: z.number(),
});

const edgeStatusResponseSchema = z.object({
  active: z.boolean(),
  gpu_loaded: z.boolean(),
  quant: z.enum(['nvfp4', 'q4k']),
  backend: z.string().optional(),
  guard_mode: z.enum(['off', 'shadow', 'warn', 'block']),
  model_path: z.string().optional(),
  lora_path: z.string().optional(),
  wire_matrix: z.array(wireCapabilityRowSchema),
});

const WIRE_MATRIX_PROBES = [
  { label: 'anthropic', provider: 'anthropic', model: 'claude-sonnet-4', protocol: 'anthropic' },
  { label: 'minimax DeepSeek-Flash', provider: 'minimax-cn-coding-plan', model: 'DeepSeek-Flash', protocol: 'anthropic' },
  { label: 'gemini', provider: 'google', model: 'gemini-2.5-pro', protocol: 'google-genai' },
  { label: 'openai_reasoning', provider: 'openai', model: 'o3-mini', protocol: 'openai' },
  { label: 'kimi_reasoning', provider: 'moonshot', model: 'kimi-k2', protocol: 'openai' },
  { label: 'longcat', provider: 'LongCat', model: 'LongCat-2.6-Flash-Preview', protocol: 'anthropic' },
] as const;

type ProviderResponse = ConfigResponse['providers'][string];

interface ConfigRouteHost {
  get(
    path: string,
    options: { schema?: Record<string, unknown> },
    handler: (req: { id: string }, reply: { send(payload: unknown): void }) => Promise<void> | void,
  ): unknown;
  post(
    path: string,
    options: { schema?: Record<string, unknown> },
    handler: (
      req: { id: string; body: unknown },
      reply: { send(payload: unknown): void },
    ) => Promise<void> | void,
  ): unknown;
}

export function registerConfigRoutes(app: ConfigRouteHost, core: Scope): void {
  const registry = core.accessor.get(IConfigRegistry);
  const getRoute = defineRoute(
    {
      method: 'GET',
      path: '/config',
      success: { data: configResponseSchema },
      description: 'Get the global Kimi configuration (secrets redacted)',
      tags: ['config'],
    },
    async (req, reply) => {
      const config = core.accessor.get(IConfigService);
      await config.ready;
      reply.send(okEnvelope(toConfigResponse(config.getAll(), registry, config.diagnostics()), req.id));
    },
  );
  app.get(
    getRoute.path,
    getRoute.options,
    getRoute.handler as Parameters<ConfigRouteHost['get']>[2],
  );

  const setRoute = defineRoute(
    {
      method: 'POST',
      path: '/config',
      body: patchConfigRequestSchema,
      success: { data: configResponseSchema },
      errors: {
        [ErrorCode.VALIDATION_FAILED]: {},
        [ErrorCode.PERSISTENCE_FAILURE]: {},
      },
      description: 'Update the global Kimi configuration (merge semantics; null deletes a secondary_model key or pool entry)',
      tags: ['config'],
    },
    async (req, reply) => {
      const applied: string[] = [];
      let failedDomain: string | undefined;
      try {
        const config = core.accessor.get(IConfigService);
        await config.ready;
        const { raw, ...fields } = req.body;
        const patchInput = { ...raw, ...fields };
        const validated = patchConfigRequestSchema.omit({ raw: true }).parse(patchInput);
        const camelPatch = convertKeysSnakeToCamel(validated) as Record<string, unknown>;
        if (camelPatch['yolo'] === true) {
          camelPatch['defaultPermissionMode'] = 'yolo';
        }
        delete camelPatch['yolo'];
        for (const domain of Object.keys(camelPatch)) {
          failedDomain = domain;
          const patch = camelPatch[domain];
          if (domain === 'secondaryModel') {
            await core.accessor.get(IKosongConfigService).ready;
            const catalog = core.accessor.get(IProviderCatalogService);
            const telemetry = core.accessor.get(ITelemetryService);
            try {
              await config.set(domain, patch);
            } catch (error) {
              telemetry.track2(
                'secondary_model_config_saved',
                secondaryModelConfigSavedProperties(config, catalog, 'error', error),
              );
              throw error;
            }
            telemetry.track2(
              'secondary_model_config_saved',
              secondaryModelConfigSavedProperties(config, catalog, 'ok'),
            );
          } else if (domain === 'promptOptimizer' && typeof patch === 'object' && patch !== null) {
            const entries = patch as Record<string, unknown>;
            if (Object.values(entries).some((value) => value === null)) {
              const current = config.inspect<Record<string, unknown>>('promptOptimizer').userValue ?? {};
              const next: Record<string, unknown> = { ...current };
              for (const [key, value] of Object.entries(entries)) {
                if (value === null) delete next[key];
                else if (value !== undefined) next[key] = value;
              }
              await config.replace(domain, next);
            } else {
              await config.set(domain, patch);
            }
          } else {
            await config.set(domain, patch);
            if (domain === 'edge' && typeof patch === 'object' && patch !== null) {
              const edgePatch = patch as {
                enabled?: boolean;
                mode?: 'auto' | 'native' | 'off';
                quant?: 'nvfp4' | 'q4k';
                guardMode?: 'off' | 'shadow' | 'warn' | 'block';
              };
              await reconcileBuiltInEdgeRuntimeForHost(process.env, edgePatch);
            }
          }
          applied.push(domain);
        }
        const response = toConfigResponse(config.getAll(), registry, config.diagnostics());
        const changedFields = Object.keys(req.body as Record<string, unknown>);
        requestLog(req)?.info({ changedFields }, 'config updated');
        reply.send(okEnvelope(response, req.id));
      } catch (error) {
        const message = error instanceof Error ? error.message : String(error);
        if (isError2(error) && error.code === ErrorCodes.CONFIG_PERSIST_BLOCKED) {
          const progress = `applied: ${applied.length === 0 ? '(none)' : applied.join(', ')}; failed: ${failedDomain ?? '(unknown)'}`;
          requestLog(req)?.error(
            { err: error, applied, failed: failedDomain },
            'config update could not be persisted',
          );
          reply.send(
            errEnvelope(ErrorCode.PERSISTENCE_FAILURE, `${message} (${progress})`, req.id),
          );
          return;
        }
        requestLog(req)?.error({ err: error }, 'config update failed');
        reply.send(errEnvelope(ErrorCode.VALIDATION_FAILED, message, req.id));
      }
    },
  );
  app.post(
    setRoute.path,
    setRoute.options,
    setRoute.handler as Parameters<ConfigRouteHost['post']>[2],
  );

  const edgeStatusRoute = defineRoute(
    {
      method: 'GET',
      path: '/edge/status',
      success: { data: edgeStatusResponseSchema },
      description: 'Get live local 4B edge runtime status',
      tags: ['config'],
    },
    (req, reply) => {
      const s = getEdgeRuntimeStatusForHost(process.env);
      const wire_matrix = WIRE_MATRIX_PROBES.map((probe) => {
        const caps = resolveProviderWireCapabilities(probe.provider, probe.model, probe.protocol);
        return {
          label: probe.label,
          provider_family: caps.providerFamily,
          allow_prefill_thinking: caps.allowPrefillThinking,
          supports_thinking_shaping: caps.supportsThinkingShaping,
          refiner_injection_channel: caps.refinerInjectionChannel,
          thinking_fold_strategy: caps.thinkingFoldStrategy,
          cache_read_multiplier: caps.cacheReadMultiplier,
          cache_write_multiplier: caps.cacheWriteMultiplier,
        };
      });
      reply.send(
        okEnvelope(
          {
            active: s.active,
            gpu_loaded: s.gpuLoaded,
            quant: s.quant,
            backend: s.backend,
            guard_mode: s.guardMode,
            model_path: s.modelPath,
            lora_path: s.loraPath,
            wire_matrix,
          },
          req.id,
        ),
      );
    },
  );
  app.get(
    edgeStatusRoute.path,
    edgeStatusRoute.options,
    edgeStatusRoute.handler as Parameters<ConfigRouteHost['get']>[2],
  );
}

export function toConfigResponse(
  resolved: Record<string, unknown>,
  registry: IConfigRegistry,
  diagnostics: readonly { domain?: string; message: string }[] = [],
): ConfigResponse {
  const wire: Record<string, unknown> = {};
  const registries = resolved[PROVIDER_REGISTRIES_SECTION];
  for (const [domain, value] of Object.entries(resolved)) {
    if (domain === PROVIDER_REGISTRIES_SECTION) continue;
    let output = value;
    const key = camelToSnake(domain);
    if (domain === 'hosts' || domain === 'promptOptimizer' || domain === 'advisor' ||
        domain === 'completionGuard' || domain === 'edge') {
      const section: Record<string, unknown> = {};
      applySectionToToml(section, domain, value, registry);
      output = section[key];
    }
    wire[key] =
      domain === 'providers'
        ? toProviderResponses(value, registries)
        : domain === 'models'
          ? toModelResponses(value)
          : domain === 'services'
            ? toServiceResponses(value)
            : output;
  }
  const defaultPermissionMode = resolved['defaultPermissionMode'];
  if (typeof defaultPermissionMode === 'string') {
    wire['yolo'] = defaultPermissionMode === 'yolo';
  }
  if (wire['providers'] === undefined) {
    wire['providers'] = {};
  }
  if (diagnostics.length > 0) {
    wire['warnings'] = diagnostics.map((diagnostic) =>
      diagnostic.domain === undefined
        ? { message: diagnostic.message }
        : { domain: diagnostic.domain, message: diagnostic.message },
    );
  }
  return wire as ConfigResponse;
}

interface ProviderLike {
  readonly type?: unknown;
  readonly baseUrl?: unknown;
  readonly defaultModel?: unknown;
  readonly apiKey?: unknown;
  readonly apiKeyEnv?: unknown;
  readonly oauth?: unknown;
  readonly registry?: unknown;
}

function toProviderResponses(
  value: unknown,
  registries: unknown,
): Record<string, ProviderResponse> {
  const result: Record<string, ProviderResponse> = {};
  if (!isPlainObject(value)) return result;
  for (const [id, raw] of Object.entries(value)) {
    const provider = raw as ProviderLike;
    const registryId = nonEmpty(provider.registry);
    const registry =
      registryId !== undefined && isPlainObject(registries) && isPlainObject(registries[registryId])
        ? registries[registryId]
        : undefined;
    result[id] = {
      type: typeof provider.type === 'string' ? provider.type : '',
      base_url: nonEmpty(provider.baseUrl),
      default_model: nonEmpty(provider.defaultModel),
      api_key_env: nonEmpty(registryId === undefined ? provider.apiKeyEnv : registry?.['apiKeyEnv']),
      has_api_key:
        registryId === undefined
          ? hasProviderCredential(provider)
          : hasRegistryCredential(id, provider, registry),
    };
  }
  return result;
}

function hasRegistryCredential(
  id: string,
  provider: ProviderLike,
  registry: Record<string, unknown> | undefined,
): boolean {
  const declared = declaredProviderCredential(provider, id, registry);
  if (declared.kind === 'inline') return true;
  if (declared.kind === 'env') return nonEmpty(process.env[declared.apiKeyEnv]) !== undefined;
  return false;
}

function hasProviderCredential(provider: ProviderLike): boolean {
  if (nonEmpty(provider.apiKey) !== undefined) return true;
  const apiKeyEnv = nonEmpty(provider.apiKeyEnv);
  if (apiKeyEnv !== undefined) return nonEmpty(process.env[apiKeyEnv]) !== undefined;
  if (provider.oauth !== undefined) return true;
  return false;
}

interface ModelLike {
  readonly apiKey?: unknown;
  readonly oauth?: unknown;
}

function toModelResponses(value: unknown): Record<string, unknown> {
  const result: Record<string, unknown> = {};
  if (!isPlainObject(value)) return result;
  for (const [id, raw] of Object.entries(value)) {
    if (!isPlainObject(raw)) {
      result[id] = raw;
      continue;
    }
    const { apiKey: _apiKey, oauth: _oauth, ...rest } = raw as ModelLike & Record<string, unknown>;
    result[id] = { ...rest, has_api_key: hasModelCredential(raw as ModelLike) };
  }
  return result;
}

function hasModelCredential(model: ModelLike): boolean {
  if (nonEmpty(model.apiKey) !== undefined) return true;
  if (model.oauth !== undefined) return true;
  return false;
}

function toServiceResponses(value: unknown): Record<string, unknown> {
  const result: Record<string, unknown> = {};
  if (!isPlainObject(value)) return result;
  for (const [id, raw] of Object.entries(value)) {
    if (!isPlainObject(raw)) {
      result[id] = raw;
      continue;
    }
    const {
      apiKey: _apiKey,
      oauth: _oauth,
      customHeaders,
      ...rest
    } = raw as ModelLike & {
      customHeaders?: unknown;
    } & Record<string, unknown>;
    result[id] = {
      ...rest,
      has_api_key: hasModelCredential(raw as ModelLike),
      custom_header_keys: isPlainObject(customHeaders) ? Object.keys(customHeaders) : undefined,
    };
  }
  return result;
}

function nonEmpty(value: unknown): string | undefined {
  if (typeof value !== 'string') return undefined;
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : undefined;
}

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

const MAP_VALUED_CONFIG_KEYS = new Set(['providers', 'models']);
const VERBATIM_SUBTREE_CONFIG_KEYS = new Set(['experimental', 'raw']);

function convertKeysSnakeToCamel(
  obj: unknown,
  mode: 'camel' | 'map-keys' | 'verbatim' = 'camel',
): unknown {
  if (mode === 'verbatim') {
    if (Array.isArray(obj)) {
      return obj.map((item) => convertKeysSnakeToCamel(item, 'verbatim'));
    }
    if (isPlainObject(obj)) {
      const result: Record<string, unknown> = {};
      for (const [key, value] of Object.entries(obj)) {
        result[key] = convertKeysSnakeToCamel(value, 'verbatim');
      }
      return result;
    }
    return obj;
  }
  if (Array.isArray(obj)) {
    return obj.map((item) => convertKeysSnakeToCamel(item, 'camel'));
  }
  if (isPlainObject(obj)) {
    const result: Record<string, unknown> = {};
    for (const [key, value] of Object.entries(obj)) {
      const nextMode =
        mode === 'camel' && VERBATIM_SUBTREE_CONFIG_KEYS.has(key)
          ? 'verbatim'
          : mode === 'camel' && MAP_VALUED_CONFIG_KEYS.has(key)
            ? 'map-keys'
            : 'camel';
      result[mode === 'map-keys' ? key : snakeToCamel(key)] = convertKeysSnakeToCamel(
        value,
        nextMode,
      );
    }
    return result;
  }
  return obj;
}

function snakeToCamel(str: string): string {
  return str.replaceAll(/_([a-z])/g, (_, ch: string) => ch.toUpperCase());
}

function camelToSnake(str: string): string {
  return str.replaceAll(/[A-Z]/g, (ch) => `_${ch.toLowerCase()}`);
}
