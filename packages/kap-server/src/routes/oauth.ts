import { IConfigService, IOAuthService, type Scope } from '@moonshot-ai/agent-core-v2';
import { join } from 'node:path';
import {
  managedUsageResultSchema,
  managedUserInfoResultSchema,
  oauthFlowSnapshotSchema,
  oauthFlowStartSchema,
  oauthLoginCancelResponseSchema,
  oauthLogoutResponseSchema,
  oauthManagedWorkspacesResultSchema,
  oauthWorkspaceSwitchResponseSchema,
  oauthRegionResultSchema,
} from '@moonshot-ai/agent-core-v2/features/auth/oauthProtocol';
import {
  applyGoogleAIPlanConfig,
  applyOpenPlatformConfig,
  fetchOpenPlatformModels,
  filterModelsByPrefix,
  getOpenPlatformById,
  GOOGLE_AI_PLAN_DEFAULT_MODEL_ID,
  GoogleAIPlanOAuthManager,
  isBusinessMembershipRevokedCode,
  KIMI_CODE_PROVIDER_NAME,
  type ManagedKimiCodeModelInfo,
  type ManagedKimiConfigShape,
} from '@moonshot-ai/kimi-code-account';
import {
  inspectRemoteControlLock,
  type RemoteControlDeviceClient,
  type RemoteControlManager,
} from '@moonshot-ai/remote-control';
import { z } from 'zod';

import { errEnvelope, okEnvelope } from '../envelope';
import { requestLog } from '../lib/requestLog';
import { defineRoute } from '../middleware/defineRoute';
import { ErrorCode } from '../protocol/error-codes';
import {
  oauthLoginQuerySchema,
  oauthLoginStartRequestSchema,
  oauthLogoutRequestSchema,
  oauthQuotaResetCardActionQuerySchema,
  oauthQuotaResetCardEligibilityResultSchema,
  oauthQuotaResetCardParamsSchema,
  oauthQuotaResetCardsQuerySchema,
  oauthQuotaResetCardsResultSchema,
  oauthQuotaResetCardUseRequestSchema,
  oauthQuotaResetCardUseResultSchema,
  oauthWorkspaceSwitchRequestSchema,
  openPlatformApplyRequestSchema,
  openPlatformApplyResponseSchema,
  openPlatformModelsRequestSchema,
  openPlatformModelsResponseSchema,
  googleAIPlanCancelResponseSchema,
  googleAIPlanLoginStateSchema,
  type GoogleAIPlanLoginState,
  type OpenPlatformModel,
} from '../protocol/rest-oauth';
import {
  acquireRemoteControlStartGate,
  REMOTE_CONTROL_LOGOUT_GATE_ORIGIN,
  waitForLockRelease,
  type RemoteControlTimings,
} from './remoteControl';

interface RouteHost {
  get(
    path: string,
    options: { preHandler?: unknown[]; schema?: Record<string, unknown> },
    handler: (
      req: { id: string; query: unknown; params: unknown },
      reply: { send(payload: unknown): void },
    ) => Promise<void> | void,
  ): unknown;
  post(
    path: string,
    options: { preHandler?: unknown[]; schema?: Record<string, unknown> },
    handler: (
      req: { id: string; body: unknown; params: unknown },
      reply: { send(payload: unknown): void },
    ) => Promise<void> | void,
  ): unknown;
  delete(
    path: string,
    options: { preHandler?: unknown[]; schema?: Record<string, unknown> },
    handler: (
      req: { id: string; query: unknown },
      reply: { send(payload: unknown): void },
    ) => Promise<void> | void,
  ): unknown;
}

const oauthFlowSnapshotOrNullSchema = z.union([oauthFlowSnapshotSchema, z.null()]);

const LOGOUT_TUNNEL_TEARDOWN_DELAY_MS = 250;

export function registerOAuthRoutes(
  app: RouteHost,
  core: Scope,
  remoteControl: RemoteControlManager,
  remoteControlDevices: Pick<RemoteControlDeviceClient, 'clear' | 'deactivateDevice'>,
  homeDir: string,
  timings: RemoteControlTimings = {},
): void {
  const loginStartRoute = defineRoute(
    {
      method: 'POST',
      path: '/oauth/login',
      body: oauthLoginStartRequestSchema,
      success: { data: oauthFlowStartSchema },
      description: 'Start an OAuth device-code flow',
      tags: ['auth'],
    },
    async (req, reply) => {
      const result = await core.accessor
        .get(IOAuthService)
        .startLogin(req.body.provider, { region: req.body.region });
      requestLog(req)?.info(
        { provider: req.body.provider, action: 'login' },
        'oauth login started',
      );
      reply.send(okEnvelope(result, req.id));
    },
  );
  app.post(
    loginStartRoute.path,
    loginStartRoute.options,
    loginStartRoute.handler as Parameters<RouteHost['post']>[2],
  );

  const loginPollRoute = defineRoute(
    {
      method: 'GET',
      path: '/oauth/login',
      querystring: oauthLoginQuerySchema,
      success: { data: oauthFlowSnapshotOrNullSchema },
      description: 'Poll the current OAuth device-code flow',
      tags: ['auth'],
    },
    async (req, reply) => {
      const snapshot = core.accessor.get(IOAuthService).getFlow(req.query.provider);
      reply.send(okEnvelope(snapshot ?? null, req.id));
    },
  );
  app.get(
    loginPollRoute.path,
    loginPollRoute.options,
    loginPollRoute.handler as Parameters<RouteHost['get']>[2],
  );

  const loginCancelRoute = defineRoute(
    {
      method: 'DELETE',
      path: '/oauth/login',
      querystring: oauthLoginQuerySchema,
      success: { data: oauthLoginCancelResponseSchema },
      description: 'Cancel the current OAuth device-code flow',
      tags: ['auth'],
    },
    async (req, reply) => {
      const result = await core.accessor.get(IOAuthService).cancelLogin(req.query.provider);
      requestLog(req)?.info(
        { provider: req.query.provider, action: 'cancel_login' },
        'oauth login cancelled',
      );
      reply.send(okEnvelope(result, req.id));
    },
  );
  app.delete(
    loginCancelRoute.path,
    loginCancelRoute.options,
    loginCancelRoute.handler as Parameters<RouteHost['delete']>[2],
  );

  let kimiLogoutQueue: Promise<void> = Promise.resolve();
  const enqueueKimiAuthMutation = <T>(work: () => Promise<T>): Promise<T> => {
    const run = kimiLogoutQueue.then(work, work);
    kimiLogoutQueue = run.then(
      () => {},
      () => {},
    );
    return run;
  };

  const logoutRoute = defineRoute(
    {
      method: 'POST',
      path: '/oauth/logout',
      body: oauthLogoutRequestSchema,
      success: { data: oauthLogoutResponseSchema },
      errors: { [ErrorCode.INTERNAL_ERROR]: {} },
      description: 'Logout the managed OAuth provider',
      tags: ['auth'],
    },
    async (req, reply) => {
      const provider = req.body.provider ?? KIMI_CODE_PROVIDER_NAME;
      const logoutOptions =
        req.body.reason === 'revoked' ? { reason: 'revoked' as const } : undefined;
      if (provider !== KIMI_CODE_PROVIDER_NAME) {
        const result = await core.accessor.get(IOAuthService).logout(req.body.provider, logoutOptions);
        requestLog(req)?.info({ provider: req.body.provider, action: 'logout' }, 'oauth logout');
        reply.send(okEnvelope(result, req.id));
        return;
      }
      await enqueueKimiAuthMutation(async () => {
        try {
          const status = remoteControl.status();
          if (status.state === 'on') {
            remoteControlDevices.clear();
            const result = await core.accessor.get(IOAuthService).logout(req.body.provider, logoutOptions);
            remoteControlDevices.clear();
            requestLog(req)?.info({ provider, action: 'logout' }, 'oauth logout');
            reply.send(okEnvelope(result, req.id));
            void (async () => {
              await new Promise((resolve) => {
                setTimeout(resolve, timings.logoutTeardownDelayMs ?? LOGOUT_TUNNEL_TEARDOWN_DELAY_MS);
              });
              for (let attempt = 0; ; attempt += 1) {
                try {
                  await remoteControl.disable();
                  return;
                } catch (error) {
                  if (attempt >= 2) {
                    requestLog(req)?.error(
                      { err: error },
                      'remote-control teardown after logout failed',
                    );
                    return;
                  }
                  requestLog(req)?.warn(
                    { err: error },
                    'remote-control teardown after logout failed; retrying',
                  );
                  await new Promise((resolve) => {
                    setTimeout(
                      resolve,
                      (timings.logoutTeardownRetryBaseMs ?? 1000) * (attempt + 1),
                    );
                  });
                }
              }
            })();
            return;
          }
          if (status.state !== 'off') {
            await remoteControl.disable();
          } else {
            const holder = await inspectRemoteControlLock(homeDir);
            if (holder !== undefined) {
              if (holder.localOrigin !== REMOTE_CONTROL_LOGOUT_GATE_ORIGIN) {
                await remoteControlDevices.deactivateDevice(holder.deviceId);
              }
              await waitForLockRelease(homeDir, timings);
            }
          }
          const gate = await acquireRemoteControlStartGate(
            homeDir,
            remoteControlDevices,
            timings,
          );
          const releaseGate = async (): Promise<void> => {
            for (let attempt = 0; ; attempt += 1) {
              try {
                await gate.release();
                return;
              } catch (error) {
                if (attempt >= 2) {
                  requestLog(req)?.error(
                    { err: error },
                    'remote-control start gate release failed',
                  );
                  return;
                }
                await new Promise((resolve) => {
                  setTimeout(resolve, 200);
                });
              }
            }
          };
          try {
            remoteControlDevices.clear();
            const result = await core.accessor.get(IOAuthService).logout(req.body.provider, logoutOptions);
            remoteControlDevices.clear();
            await releaseGate();
            requestLog(req)?.info({ provider, action: 'logout' }, 'oauth logout');
            reply.send(okEnvelope(result, req.id));
          } catch (error) {
            await releaseGate();
            throw error;
          }
        } catch (error) {
          requestLog(req)?.error({ err: error }, 'remote-control cleanup around logout failed');
          reply.send(
            errEnvelope(
              ErrorCode.INTERNAL_ERROR,
              error instanceof Error ? error.message : String(error),
              req.id,
            ),
          );
        }
      });
    },
  );
  app.post(
    logoutRoute.path,
    logoutRoute.options,
    logoutRoute.handler as Parameters<RouteHost['post']>[2],
  );

  const usageRoute = defineRoute(
    {
      method: 'GET',
      path: '/oauth/usage',
      querystring: oauthLoginQuerySchema,
      success: { data: managedUsageResultSchema },
      description: 'Get the managed account usage summary',
      tags: ['auth'],
    },
    async (req, reply) => {
      const result = await core.accessor.get(IOAuthService).getManagedUsage(req.query.provider);
      reply.send(okEnvelope(result, req.id));
    },
  );
  app.get(
    usageRoute.path,
    usageRoute.options,
    usageRoute.handler as Parameters<RouteHost['get']>[2],
  );

  const userInfoRoute = defineRoute(
    {
      method: 'GET',
      path: '/oauth/userinfo',
      querystring: oauthLoginQuerySchema,
      success: { data: managedUserInfoResultSchema },
      description: 'Get the managed account profile',
      tags: ['auth'],
    },
    async (req, reply) => {
      const result = await core.accessor.get(IOAuthService).getManagedUserInfo(req.query.provider);
      reply.send(okEnvelope(result, req.id));
    },
  );
  app.get(
    userInfoRoute.path,
    userInfoRoute.options,
    userInfoRoute.handler as Parameters<RouteHost['get']>[2],
  );


  const workspacesRoute = defineRoute(
    {
      method: 'GET',
      path: '/oauth/workspaces',
      querystring: oauthLoginQuerySchema,
      success: { data: oauthManagedWorkspacesResultSchema },
      description: 'List managed personal and business workspaces for the signed-in account',
      tags: ['auth'],
    },
    async (req, reply) => {
      const result = await core.accessor
        .get(IOAuthService)
        .listManagedWorkspaces(req.query.provider);
      reply.send(okEnvelope(result, req.id));
    },
  );
  app.get(
    workspacesRoute.path,
    workspacesRoute.options,
    workspacesRoute.handler as Parameters<RouteHost['get']>[2],
  );

  const switchWorkspaceRoute = defineRoute(
    {
      method: 'POST',
      path: '/oauth/workspaces/switch',
      body: oauthWorkspaceSwitchRequestSchema,
      success: { data: oauthWorkspaceSwitchResponseSchema },
      errors: { [ErrorCode.VALIDATION_FAILED]: {} },
      description: 'Switch the active managed workspace without restarting OAuth login',
      tags: ['auth'],
    },
    async (req, reply) => {
      const provider = req.body.provider ?? KIMI_CODE_PROVIDER_NAME;
      const runSwitch = () =>
        core.accessor.get(IOAuthService).switchManagedWorkspace(req.body.target, req.body.provider);
      const result =
        provider === KIMI_CODE_PROVIDER_NAME
          ? await enqueueKimiAuthMutation(async () => {
              const switched = await runSwitch();
              if (
                switched.kind === 'ok' ||
                isBusinessMembershipRevokedCode(switched.error_code)
              ) {
                remoteControlDevices.clear();
              }
              return switched;
            })
          : await runSwitch();
      requestLog(req)?.info(
        {
          provider,
          targetKind: req.body.target.kind,
          ok: result.kind === 'ok',
        },
        'oauth switch workspace',
      );
      reply.send(okEnvelope(result, req.id));
    },
  );
  app.post(
    switchWorkspaceRoute.path,
    switchWorkspaceRoute.options,
    switchWorkspaceRoute.handler as Parameters<RouteHost['post']>[2],
  );

  const regionRoute = defineRoute(
    {
      method: 'GET',
      path: '/oauth/region',
      success: { data: oauthRegionResultSchema },
      description: 'Resolve the client region (mainland-cn/global)',
      tags: ['auth'],
    },
    async (req, reply) => {
      const region = await core.accessor.get(IOAuthService).getRegionAsync();
      reply.send(okEnvelope({ region }, req.id));
    },
  );
  app.get(
    regionRoute.path,
    regionRoute.options,
    regionRoute.handler as Parameters<RouteHost['get']>[2],
  );

  const openPlatformModelsRoute = defineRoute(
    {
      method: 'POST',
      path: '/oauth/open-platform/models',
      body: openPlatformModelsRequestSchema,
      success: { data: openPlatformModelsResponseSchema },
      description: 'Verify an open platform API key and list its available models',
      tags: ['auth'],
    },
    async (req, reply) => {
      const platform = getOpenPlatformById(req.body.platform_id);
      if (platform === undefined) {
        reply.send(
          errEnvelope(
            ErrorCode.VALIDATION_FAILED,
            `Unknown open platform: ${req.body.platform_id}`,
            req.id,
          ),
        );
        return;
      }
      try {
        const models = filterModelsByPrefix(
          await fetchOpenPlatformModels(platform, req.body.api_key),
          platform,
        );
        reply.send(okEnvelope({ models: models.map(toOpenPlatformWireModel) }, req.id));
      } catch (error) {
        reply.send(
          errEnvelope(ErrorCode.VALIDATION_FAILED, errorMessageOf(error), req.id),
        );
      }
    },
  );
  app.post(
    openPlatformModelsRoute.path,
    openPlatformModelsRoute.options,
    openPlatformModelsRoute.handler as Parameters<RouteHost['post']>[2],
  );

  const openPlatformApplyRoute = defineRoute(
    {
      method: 'POST',
      path: '/oauth/open-platform/apply',
      body: openPlatformApplyRequestSchema,
      success: { data: openPlatformApplyResponseSchema },
      description: 'Configure a provider from an open platform API key and selected model',
      tags: ['auth'],
    },
    async (req, reply) => {
      const platform = getOpenPlatformById(req.body.platform_id);
      if (platform === undefined) {
        reply.send(
          errEnvelope(
            ErrorCode.VALIDATION_FAILED,
            `Unknown open platform: ${req.body.platform_id}`,
            req.id,
          ),
        );
        return;
      }
      try {
        const models = filterModelsByPrefix(
          await fetchOpenPlatformModels(platform, req.body.api_key),
          platform,
        );
        const selected = models.find((model) => model.id === req.body.model_id);
        if (selected === undefined) {
          reply.send(
            errEnvelope(
              ErrorCode.VALIDATION_FAILED,
              `Model "${req.body.model_id}" is not available for ${platform.id}`,
              req.id,
            ),
          );
          return;
        }
        const effort =
          req.body.effort !== undefined &&
          (selected.supportEfforts === undefined ||
            selected.supportEfforts.includes(req.body.effort))
            ? req.body.effort
            : undefined;
        const config = core.accessor.get(IConfigService);
        await config.ready;
        const shape = structuredClone(config.getAll()) as unknown as ManagedKimiConfigShape;
        shape.providers = shape.providers ?? {};
        const applied = applyOpenPlatformConfig(shape, {
          platform,
          models,
          selectedModel: selected,
          thinking: req.body.thinking ?? true,
          ...(effort === undefined ? {} : { effort }),
          credential: { apiKey: req.body.api_key },
        });
        await persistManagedShape(core, shape);
        requestLog(req)?.info(
          { provider: platform.id, action: 'open_platform_login' },
          'open platform configured',
        );
        reply.send(
          okEnvelope(
            {
              default_model: applied.defaultModel,
              default_thinking: applied.defaultThinking,
            },
            req.id,
          ),
        );
      } catch (error) {
        reply.send(
          errEnvelope(ErrorCode.VALIDATION_FAILED, errorMessageOf(error), req.id),
        );
      }
    },
  );
  app.post(
    openPlatformApplyRoute.path,
    openPlatformApplyRoute.options,
    openPlatformApplyRoute.handler as Parameters<RouteHost['post']>[2],
  );

  let googlePlanState: GoogleAIPlanLoginState = { status: 'idle' };
  let googlePlanAbort: AbortController | undefined;
  let googlePlanGeneration = 0;

  const googlePlanStartRoute = defineRoute(
    {
      method: 'POST',
      path: '/oauth/google-ai-plan/login',
      success: { data: googleAIPlanLoginStateSchema },
      description: 'Start the Google AI Plan OAuth login flow',
      tags: ['auth'],
    },
    async (req, reply) => {
      if (googlePlanState.status === 'pending') {
        reply.send(okEnvelope(googlePlanState, req.id));
        return;
      }
      googlePlanAbort?.abort();
      const controller = new AbortController();
      googlePlanAbort = controller;
      const generation = ++googlePlanGeneration;
      googlePlanState = { status: 'pending' };
      let markReady: () => void = () => {};
      const ready = new Promise<void>((resolve) => {
        markReady = () =>{  resolve(); };
      });
      const manager = new GoogleAIPlanOAuthManager({
        credentialsDir: join(homeDir, 'credentials'),
      });
      void manager
        .startLoginFlow({
          signal: controller.signal,
          onAuthUrl: (url) => {
            if (generation !== googlePlanGeneration) return;
            googlePlanState = { status: 'pending', auth_url: url };
            markReady();
          },
        })
        .then(async (result) => {
          if (generation !== googlePlanGeneration) return;
          try {
            const config = core.accessor.get(IConfigService);
            await config.ready;
            const shape = structuredClone(config.getAll()) as unknown as ManagedKimiConfigShape;
            shape.providers = shape.providers ?? {};
            const applied = applyGoogleAIPlanConfig(shape, {
              selectedModel: GOOGLE_AI_PLAN_DEFAULT_MODEL_ID,
              thinking: true,
              effort: 'high',
            });
            await persistManagedShape(core, shape);
            if (generation !== googlePlanGeneration) return;
            googlePlanState = {
              status: 'authenticated',
              default_model: applied.defaultModel,
              ...(result.email === undefined ? {} : { email: result.email }),
            };
            requestLog(req)?.info({ provider: 'google-ai-plan', action: 'login' }, 'google ai plan login complete');
          } catch (error) {
            if (generation !== googlePlanGeneration) return;
            googlePlanState = { status: 'failed', error: errorMessageOf(error) };
          }
        })
        .catch((error: unknown) => {
          if (generation !== googlePlanGeneration) return;
          googlePlanState = {
            status: controller.signal.aborted ? 'cancelled' : 'failed',
            ...(controller.signal.aborted ? {} : { error: errorMessageOf(error) }),
          };
          markReady();
        })
        .finally(() => {
          markReady();
        });
      await ready;
      reply.send(okEnvelope(googlePlanState, req.id));
    },
  );
  app.post(
    googlePlanStartRoute.path,
    googlePlanStartRoute.options,
    googlePlanStartRoute.handler as Parameters<RouteHost['post']>[2],
  );

  const googlePlanStatusRoute = defineRoute(
    {
      method: 'GET',
      path: '/oauth/google-ai-plan/login',
      success: { data: googleAIPlanLoginStateSchema },
      description: 'Poll the Google AI Plan OAuth login flow',
      tags: ['auth'],
    },
    async (req, reply) => {
      reply.send(okEnvelope(googlePlanState, req.id));
    },
  );
  app.get(
    googlePlanStatusRoute.path,
    googlePlanStatusRoute.options,
    googlePlanStatusRoute.handler as Parameters<RouteHost['get']>[2],
  );

  const googlePlanCancelRoute = defineRoute(
    {
      method: 'DELETE',
      path: '/oauth/google-ai-plan/login',
      success: { data: googleAIPlanCancelResponseSchema },
      description: 'Cancel the Google AI Plan OAuth login flow',
      tags: ['auth'],
    },
    async (req, reply) => {
      if (googlePlanState.status === 'pending') {
        googlePlanGeneration += 1;
        googlePlanAbort?.abort();
        googlePlanAbort = undefined;
        googlePlanState = { status: 'cancelled' };
      }
      reply.send(okEnvelope({ cancelled: true as const }, req.id));
    },
  );
  app.delete(
    googlePlanCancelRoute.path,
    googlePlanCancelRoute.options,
    googlePlanCancelRoute.handler as Parameters<RouteHost['delete']>[2],
  );

  const quotaResetCardsRoute = defineRoute(
    {
      method: 'GET',
      path: '/oauth/quota-reset-cards',
      querystring: oauthQuotaResetCardsQuerySchema,
      success: { data: oauthQuotaResetCardsResultSchema },
      errors: { [ErrorCode.VALIDATION_FAILED]: {} },
      description: 'List available and recent 90-day historical quota reset cards',
      tags: ['auth'],
    },
    async (req, reply) => {
      const result = await core.accessor.get(IOAuthService).listQuotaResetCards({
        provider: req.query.provider,
        language: req.query.language,
        pageSize: req.query.page_size,
        pageToken: req.query.page_token,
      });
      reply.send(okEnvelope(result, req.id));
    },
  );
  app.get(
    quotaResetCardsRoute.path,
    quotaResetCardsRoute.options,
    quotaResetCardsRoute.handler as Parameters<RouteHost['get']>[2],
  );

  const quotaResetCardEligibilityRoute = defineRoute(
    {
      method: 'GET',
      path: '/oauth/quota-reset-cards/{card_id}/eligibility',
      params: oauthQuotaResetCardParamsSchema,
      querystring: oauthQuotaResetCardActionQuerySchema,
      success: { data: oauthQuotaResetCardEligibilityResultSchema },
      errors: { [ErrorCode.VALIDATION_FAILED]: {} },
      description: 'Check eligibility before using a quota reset card',
      tags: ['auth'],
    },
    async (req, reply) => {
      const result = await core.accessor
        .get(IOAuthService)
        .getQuotaResetCardEligibility(req.params.card_id, {
          provider: req.query.provider,
          language: req.query.language,
        });
      reply.send(okEnvelope(result, req.id));
    },
  );
  app.get(
    quotaResetCardEligibilityRoute.path,
    quotaResetCardEligibilityRoute.options,
    quotaResetCardEligibilityRoute.handler as Parameters<RouteHost['get']>[2],
  );

  const quotaResetCardUseRoute = defineRoute(
    {
      method: 'POST',
      path: '/oauth/quota-reset-cards/{card_id}/use',
      params: oauthQuotaResetCardParamsSchema,
      body: oauthQuotaResetCardUseRequestSchema,
      success: { data: oauthQuotaResetCardUseResultSchema },
      errors: { [ErrorCode.VALIDATION_FAILED]: {} },
      description: 'Redeem a quota reset card',
      tags: ['auth'],
    },
    async (req, reply) => {
      const result = await core.accessor
        .get(IOAuthService)
        .useQuotaResetCard(req.params.card_id, {
          provider: req.body.provider,
          language: req.body.language,
        });
      requestLog(req)?.info(
        {
          cardId: req.params.card_id,
          ok: result.kind === 'ok',
        },
        'oauth use quota reset card',
      );
      reply.send(okEnvelope(result, req.id));
    },
  );
  app.post(
    quotaResetCardUseRoute.path,
    quotaResetCardUseRoute.options,
    quotaResetCardUseRoute.handler as Parameters<RouteHost['post']>[2],
  );
}
function errorMessageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function toOpenPlatformWireModel(model: ManagedKimiCodeModelInfo): OpenPlatformModel {
  return {
    id: model.id,
    context_length: model.contextLength,
    supports_reasoning: model.supportsReasoning,
    supports_image_in: model.supportsImageIn,
    supports_video_in: model.supportsVideoIn,
    ...(model.displayName === undefined ? {} : { display_name: model.displayName }),
    ...(model.supportsToolUse === undefined ? {} : { supports_tool_use: model.supportsToolUse }),
    ...(model.supportsThinkingType === undefined
      ? {}
      : { supports_thinking_type: model.supportsThinkingType }),
    ...(model.supportEfforts === undefined ? {} : { support_efforts: [...model.supportEfforts] }),
    ...(model.defaultEffort === undefined ? {} : { default_effort: model.defaultEffort }),
  };
}

async function persistManagedShape(core: Scope, shape: ManagedKimiConfigShape): Promise<void> {
  const config = core.accessor.get(IConfigService);
  await config.ready;
  await config.set('providers', shape.providers);
  await config.set('models', shape.models ?? {});
  await config.set('defaultModel', shape.defaultModel);
  await config.set('thinking', shape.thinking ?? {});
}