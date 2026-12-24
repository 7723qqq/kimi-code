import { afterEach, beforeEach, describe, expect, it, mock } from 'bun:test';

import { SyncDescriptor } from '#/_base/di/descriptors';
import { DisposableStore } from '#/_base/di/lifecycle';
import { type IAgentScopeHandle } from '#/_base/di/scope';
import { TestInstantiationService } from '#/_base/di/test';
import { Event } from '#/_base/event';
import { ILogService } from '#/_base/log/log';
import { IAgentPermissionModeService } from '#/agent/permissionMode/permissionMode';
import { IAgentProfileService, type ProfileData } from '#/agent/profile/profile';
import { IAgentEnvironmentBindingService } from '#/agent/environmentBinding/environmentBinding';
import { IAgentEnvironmentService } from '#/agent/environmentBinding/agentEnvironment';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { IAgentUserToolService } from '#/agent/userTool/userTool';
import {
  normalizeAgentProfile,
  type AgentProfile,
} from '#/app/agentProfileCatalog/agentProfileCatalog';
import { IConfigService } from '#/app/config/config';
import { IFlagService } from '#/app/flag/flag';
import { LifecycleScope } from '#/app/scopes';
import { ITelemetryService, noopTelemetryService } from '#/app/telemetry/telemetry';
import { Error2, ErrorCodes, isError2 } from '#/errors';
import type { Model as ProviderModel } from '#/features/providerCatalog/catalog/model/catalog';
import { IProviderCatalogService } from '#/features/providerCatalog/catalog/providerCatalogService';
import { UNKNOWN_CAPABILITY } from '#/llm-adapter/contract/capability';
import { IModelCatalog, type Model } from '#/llm-adapter/model/catalog';
import { FakeEnvironment } from '#/environment/fakeEnvironment';
import { type EnvironmentLease } from '#/environment/environment';
import { IAgentLifecycleService } from '#/session/agentLifecycle/agentLifecycle';
import { MAX_SUBAGENT_DEPTH } from '#/session/agentLifecycle/subagentMetadata';
import { ISessionAgentProfileCatalog } from '#/session/sessionAgentProfileCatalog/sessionAgentProfileCatalog';
import { ISessionContext } from '#/session/sessionContext/sessionContext';
import { ISessionMetadata, type AgentMeta } from '#/session/sessionMetadata/sessionMetadata';
import { SECONDARY_MODEL_SECTION } from '#/features/subagent/session/configSection';
import {
  type SpawnedSubagent,
  type SpawnSubagentOptions,
  type SubagentSpawnPlan,
  type SubagentSpawnPlanInput,
} from '#/features/subagent/session/spawn';
import { ISessionSubagentService } from '#/features/subagent/session/subagent';
import { SessionSubagentService } from '#/features/subagent/session/subagentService';

import { stubLog } from '../../../_base/log/stubs';
import { stubAgentContext } from '../../../agent/agentContext/stubs';
import { stubFlag } from '../../../app/flag/stubs';
import { StubConfigService } from '../../../stubs';

const CALLER_ID = 'main';

describe('SessionSubagentService planSpawn and spawn', () => {
  let disposables: DisposableStore;
  let ix: TestInstantiationService;
  let callerData: ProfileData;
  let profiles: AgentProfile[];
  let modelIds: Set<string>;
  let modelMeta: Map<string, Partial<Model>>;
  let caller: IAgentScopeHandle;
  let createdHandles: Map<string, IAgentScopeHandle>;
  let createAgent: ReturnType<typeof mock>;
  let acquireRuntime: ReturnType<typeof mock>;
  let callerPermissionMode: { mode: string; setMode: ReturnType<typeof mock> };
  let createdPermissionMode: { mode: string; setMode: ReturnType<typeof mock> };
  let callerUserTools: IAgentUserToolService;
  let createdUserTools: IAgentUserToolService;
  let lease: EnvironmentLease;
  let sessionAgents: Record<string, AgentMeta>;
  let telemetryRecords: Array<{ event: string; properties: unknown }>;

  function userToolsStub(): IAgentUserToolService {
    return {
      _serviceBrand: undefined,
      list: () => [],
      inheritUserTools: mock(),
      register: mock(),
      unregister: mock(),
    } as unknown as IAgentUserToolService;
  }

  function profileServiceStub(data: ProfileData): IAgentProfileService {
    return {
      _serviceBrand: undefined,
      data: () => data,
      getActiveToolNames: () => data.activeToolNames,
    } as unknown as IAgentProfileService;
  }

  function createdHandle(agentId: string): IAgentScopeHandle {
    return {
      id: agentId,
      kind: LifecycleScope.Agent,
      accessor: {
        get: (serviceId: unknown) => {
          if (serviceId === IAgentProfileService) {
            return profileServiceStub({ ...callerData, modelCapabilities: {} as never });
          }
          if (serviceId === IAgentPermissionModeService) return createdPermissionMode;
          if (serviceId === IAgentUserToolService) return createdUserTools;
          return undefined;
        },
      } as IAgentScopeHandle['accessor'],
      dispose: () => {},
    };
  }

  beforeEach(() => {
    disposables = new DisposableStore();
    ix = disposables.add(new TestInstantiationService());
    ix.stub(IFlagService, stubFlag(true));
    callerData = {
      profileName: 'orchestrator',
      modelAlias: 'main-model',
      thinkingLevel: 'high',
      systemPrompt: 'caller prompt',
      modelCapabilities: {} as never,
    };
    profiles = [
      normalizeAgentProfile({
        name: 'coder',
        description: 'Coder',
        systemPrompt: () => 'coder',
      }),
      normalizeAgentProfile({
        name: 'explore',
        description: 'Explorer',
        systemPrompt: () => 'explore',
      }),
    ];
    modelIds = new Set(['main-model']);
    modelMeta = new Map();
    callerPermissionMode = { mode: 'auto', setMode: mock() };
    createdPermissionMode = { mode: 'manual', setMode: mock() };
    callerUserTools = userToolsStub();
    createdUserTools = userToolsStub();
    lease = {
      environment: new FakeEnvironment({ environmentId: 'acp:s1', generation: 'g1' }),
      track: (resource) => resource,
      dispose: mock(),
    };
    acquireRuntime = mock(() => lease);
    telemetryRecords = [];
    caller = {
      id: CALLER_ID,
      kind: LifecycleScope.Agent,
      accessor: {
        get: (serviceId: unknown) => {
          if (serviceId === IAgentProfileService) return profileServiceStub(callerData);
          if (serviceId === ITelemetryService) {
            return {
              ...noopTelemetryService,
              track2: (event: string, properties: unknown) => {
                telemetryRecords.push({ event, properties });
              },
            };
          }
          if (serviceId === IAgentPermissionModeService) return callerPermissionMode;
          if (serviceId === IAgentUserToolService) return callerUserTools;
          if (serviceId === IAgentEnvironmentService) {
            return {
              _serviceBrand: undefined,
              acquire: acquireRuntime,
              acquireWhenReady: acquireRuntime,
              isAvailable: () => true,
              inspect: () => ({ identity: { environmentId: 'acp:s1', generation: 'g1' } }),
            };
          }
          if (serviceId === IAgentEnvironmentBindingService) {
            return {
              _serviceBrand: undefined,
              onDidChange: () => ({ dispose: () => {} }),
              current: { environmentId: 'acp:s1' },
              bind: () => ({ environmentId: 'acp:s1' }),
            };
          }
          if (serviceId === IAgentScopeContext) {
            return {
              _serviceBrand: undefined,
              agentId: CALLER_ID,
              agentContext: stubAgentContext(CALLER_ID, 1),
              scope: () => '',
            };
          }
          return undefined;
        },
      } as IAgentScopeHandle['accessor'],
      dispose: () => {},
    };
    createdHandles = new Map();
    createAgent = mock(async (input: { readonly agentId?: string } = {}) => {
      const agentId = input.agentId ?? 'agent-child';
      createdHandles.set(agentId, createdHandle(agentId));
      return stubAgentContext(agentId, 1);
    });
    ix.stub(IAgentLifecycleService, {
      _serviceBrand: undefined,
      onDidCreate: Event.None,
      onDidCreateScope: Event.None,
      onWillClose: Event.None,
      onDidClose: Event.None,
      create: createAgent,
      get: (agentId: string) =>
        agentId === CALLER_ID ? stubAgentContext(CALLER_ID, 1) : undefined,
      handleOf: (agentId: string) => (agentId === CALLER_ID ? caller : createdHandles.get(agentId)),
      list: () => [stubAgentContext(CALLER_ID, 1)],
      remove: async () => {},
    } as unknown as IAgentLifecycleService);
    ix.stub(ISessionAgentProfileCatalog, {
      _serviceBrand: undefined,
      ready: Promise.resolve(),
      onDidChange: Event.None,
      get: (name: string) => profiles.find((profile) => profile.name === name),
      getDefault: () => profiles[0]!,
      list: () => profiles,
      inspect: (name: string) =>
        profiles.some((profile) => profile.name === name) ? { sourceId: 'builtin' } : undefined,
    } as unknown as ISessionAgentProfileCatalog);
    ix.stub(IModelCatalog, {
      _serviceBrand: undefined,
      get: (alias: string) => {
        if (!modelIds.has(alias)) {
          throw new Error2(
            ErrorCodes.CONFIG_INVALID,
            `Model "${alias}" is not configured in config.toml.`,
            { details: { model: alias } },
          );
        }
        return { id: alias, ...modelMeta.get(alias) } as Model;
      },
    } as unknown as IModelCatalog);
    ix.stub(IProviderCatalogService, {
      _serviceBrand: undefined,
      aliases: () => [...modelIds],
      providerIds: () => [],
      lookup: (alias: string) => {
        if (!modelIds.has(alias)) return undefined;
        const meta = modelMeta.get(alias) as Partial<Model> | undefined;
        return {
          id: alias,
          spec: {
            provider: 'test',
            name: alias,
            capability: meta?.capabilities,
            thinking: {
              supportEfforts: meta?.supportEfforts,
              defaultEffort: meta?.defaultEffort,
            },
          },
        } as unknown as ProviderModel;
      },
      get: (alias: string) => {
        if (!modelIds.has(alias)) {
          throw new Error2(
            ErrorCodes.CONFIG_INVALID,
            `Model "${alias}" is not configured in config.toml.`,
            { details: { model: alias } },
          );
        }
        const meta = modelMeta.get(alias) as Partial<Model> | undefined;
        return {
          id: alias,
          spec: {
            provider: 'test',
            name: alias,
            capability: meta?.capabilities,
            thinking: {
              supportEfforts: meta?.supportEfforts,
              defaultEffort: meta?.defaultEffort,
            },
          },
        } as unknown as ProviderModel;
      },
    } as unknown as IProviderCatalogService);
    ix.stub(ISessionContext, {
      _serviceBrand: undefined,
      cwd: '/repo',
    } as unknown as ISessionContext);
    sessionAgents = {};
    ix.stub(ISessionMetadata, {
      _serviceBrand: undefined,
      ready: Promise.resolve(),
      onDidChangeMetadata: Event.None,
      read: async () => ({
        id: 'session-1',
        createdAt: 0,
        updatedAt: 0,
        archived: false,
        agents: sessionAgents,
      }),
    } as unknown as ISessionMetadata);
    ix.stub(ILogService, stubLog());
  });

  afterEach(() => {
    disposables.dispose();
  });

  function service(configValues: Record<string, unknown> = {}): ISessionSubagentService {
    ix.stub(IConfigService, new StubConfigService(configValues));
    ix.set(ISessionSubagentService, new SyncDescriptor(SessionSubagentService));
    return ix.get(ISessionSubagentService);
  }

  async function planSpawnError(
    svc: ISessionSubagentService,
    input: SubagentSpawnPlanInput,
  ): Promise<Error2> {
    try {
      await svc.planSpawn(input);
    } catch (error) {
      if (!isError2(error)) throw error;
      return error;
    }
    throw new Error('planSpawn did not throw');
  }

  async function spawnError(
    svc: ISessionSubagentService,
    options: SpawnSubagentOptions,
  ): Promise<Error2> {
    try {
      await svc.spawn(options);
    } catch (error) {
      if (!isError2(error)) throw error;
      return error;
    }
    throw new Error('spawn did not throw');
  }

  function spawnChild(svc: ISessionSubagentService): Promise<SpawnedSubagent> {
    return svc.spawn({
      callerAgentId: CALLER_ID,
      plan: {
        profileName: 'coder',
        model: 'provider/fast',
        modelSource: 'secondary_pool',
        thinking: 'low',
      },
      labels: { parentAgentId: 'main' },
      prompt: 'Review the file',
    });
  }

  it('rejects an unknown subagent type', async () => {
    const svc = service();

    const error = await planSpawnError(svc, { callerAgentId: CALLER_ID, profileName: 'ghost' });

    expect(error.code).toBe(ErrorCodes.PROFILE_UNKNOWN);
    expect(error.message).toBe('Unknown agent type: "ghost"');
  });

  it('rejects a subagent type outside the caller allowlist', async () => {
    callerData = { ...callerData, subagents: ['explore'] };
    const svc = service();

    const error = await planSpawnError(svc, { callerAgentId: CALLER_ID, profileName: 'coder' });

    expect(error.code).toBe(ErrorCodes.AGENT_TYPE_NOT_ALLOWED);
    expect(error.message).toBe(
      'Subagent type "coder" is not allowed for this agent. Allowed subagent types: explore.',
    );
  });

  it('rejects when the caller agent has no model bound', async () => {
    callerData = { ...callerData, modelAlias: undefined };
    const svc = service();

    const error = await planSpawnError(svc, { callerAgentId: CALLER_ID, profileName: 'coder' });

    expect(error.code).toBe(ErrorCodes.MODEL_NOT_CONFIGURED);
    expect(error.message).toBe('Caller agent has no model bound');
  });

  it('wraps an unresolvable pool model with the secondary-model config hint', async () => {
    const svc = service({
      [SECONDARY_MODEL_SECTION]: {
        models: { 'provider/bad': 'broken' },
      },
    });

    const error = await planSpawnError(svc, {
      callerAgentId: CALLER_ID,
      profileName: 'coder',
      model: 'provider/bad',
    });

    expect(error.code).toBe(ErrorCodes.CONFIG_INVALID);
    expect(error.message).toContain('Model "provider/bad" is not configured in config.toml.');
    expect(error.message).toContain('comes from [secondary_model.models]');
    expect(telemetryRecords).toContainEqual({
      event: 'subagent_spawn_failed',
      properties: expect.objectContaining({
        subagent_name: 'coder',
        parent_agent_id: CALLER_ID,
        caller_model: 'main-model',
        bound_model: 'provider/bad',
        reason: 'model_invalid',
        error_code: 'config.invalid',
      }),
    });
  });

  it('tracks subagent_spawn_failed when planSpawn rejects an out-of-pool model', async () => {
    modelIds.add('provider/fast');
    const svc = service({
      [SECONDARY_MODEL_SECTION]: { models: { 'provider/fast': 'fast' } },
    });

    const error = await planSpawnError(svc, {
      callerAgentId: CALLER_ID,
      profileName: 'coder',
      model: 'main-model',
    });

    expect(error.code).toBe(ErrorCodes.CONFIG_INVALID);
    expect(telemetryRecords).toEqual([
      {
        event: 'subagent_spawn_failed',
        properties: {
          subagent_name: 'coder',
          parent_agent_id: CALLER_ID,
          caller_model: 'main-model',
          requested_model: 'main-model',
          bound_model: undefined,
          pool_models: 'provider/fast',
          pool_size: 1,
          follow_main: false,
          reason: 'out_of_pool',
          error_code: 'config.invalid',
        },
      },
    ]);
  });

  it('passes the pool entry effort as the explicit subagent thinking', async () => {
    modelIds.add('provider/fast');
    modelMeta.set('provider/fast', {
      capabilities: { ...UNKNOWN_CAPABILITY, thinking: true },
      supportEfforts: ['low', 'high', 'max'],
      defaultEffort: 'high',
    });
    const svc = service({
      [SECONDARY_MODEL_SECTION]: {
        models: { 'provider/fast': { description: 'fast model', effort: 'max' } },
      },
      thinking: { enabled: false },
    });

    const plan = await svc.planSpawn({
      callerAgentId: CALLER_ID,
      profileName: 'coder',
      model: 'provider/fast',
    });

    expect(plan).toEqual({
      profileName: 'coder',
      model: 'provider/fast',
      modelSource: 'secondary_pool',
      thinking: 'max',
    });
  });

  it('rejects a pool effort the bound model cannot honor at plan time', async () => {
    modelIds.add('provider/fast');
    modelMeta.set('provider/fast', {
      capabilities: { ...UNKNOWN_CAPABILITY, thinking: true },
      supportEfforts: ['low', 'high'],
    });
    const entryEffort = service({
      [SECONDARY_MODEL_SECTION]: {
        models: { 'provider/fast': { description: 'fast', effort: 'max' } },
      },
    });
    const entryError = await planSpawnError(entryEffort, {
      callerAgentId: CALLER_ID,
      profileName: 'coder',
      model: 'provider/fast',
    });
    expect(entryError.code).toBe(ErrorCodes.CONFIG_INVALID);
    expect(entryError.message).toBe(
      '[secondary_model.models]."provider/fast".effort "max" is not supported by model "provider/fast". Supported efforts: low, high.',
    );
  });

  it('auto-binds a single candidate and requires the model parameter when multiple candidates exist', async () => {
    modelIds.add('provider/fast').add('provider/smart');
    const lone = service({ [SECONDARY_MODEL_SECTION]: { models: { 'provider/fast': 'fast' } } });
    const lonePlan = await lone.planSpawn({ callerAgentId: CALLER_ID, profileName: 'coder' });
    expect(lonePlan).toEqual({
      profileName: 'coder',
      model: 'provider/fast',
      modelSource: 'secondary_pool',
      thinking: 'off',
    });

    const multi = service({
      [SECONDARY_MODEL_SECTION]: {
        models: { 'provider/fast': 'fast', 'provider/smart': 'smart' },
      },
    });
    const multiError = await planSpawnError(multi, { callerAgentId: CALLER_ID, profileName: 'coder' });
    expect(multiError.code).toBe(ErrorCodes.VALIDATION_FAILED);
    expect(multiError.message).toBe(
      'The model parameter is required because multiple subagent models are configured. Available models: provider/fast, provider/smart.',
    );
  });

  it('falls back to the bound model default_effort when the section declares none', async () => {
    modelIds.add('provider/fast');
    modelMeta.set('provider/fast', {
      capabilities: { ...UNKNOWN_CAPABILITY, thinking: true },
      supportEfforts: ['low', 'high', 'max'],
      defaultEffort: 'max',
    });
    const svc = service({
      [SECONDARY_MODEL_SECTION]: {
        models: { 'provider/fast': 'fast model' },
      },
    });

    const plan = await svc.planSpawn({
      callerAgentId: CALLER_ID,
      profileName: 'coder',
      model: 'provider/fast',
    });

    expect(plan.thinking).toBe('max');
  });

  it('keeps the bound model default_effort when thinking is disabled globally', async () => {
    modelIds.add('provider/fast');
    modelMeta.set('provider/fast', {
      capabilities: { ...UNKNOWN_CAPABILITY, thinking: true },
      supportEfforts: ['low', 'high', 'max'],
      defaultEffort: 'max',
    });
    const svc = service({
      [SECONDARY_MODEL_SECTION]: {
        models: { 'provider/fast': 'fast model' },
      },
      thinking: { enabled: false },
    });

    const plan = await svc.planSpawn({
      callerAgentId: CALLER_ID,
      profileName: 'coder',
      model: 'provider/fast',
    });

    expect(plan.thinking).toBe('max');
  });

  it('falls back to a supported effort when the bound model default_effort is unsupported', async () => {
    modelIds.add('provider/fast');
    modelMeta.set('provider/fast', {
      capabilities: { ...UNKNOWN_CAPABILITY, thinking: true },
      supportEfforts: ['low', 'high'],
      defaultEffort: 'max',
    });
    const svc = service({
      [SECONDARY_MODEL_SECTION]: {
        models: { 'provider/fast': 'fast model' },
      },
    });

    const plan = await svc.planSpawn({
      callerAgentId: CALLER_ID,
      profileName: 'coder',
      model: 'provider/fast',
    });

    expect(plan.thinking).toBe('high');
  });

  it('inherits the caller model and thinking when no pool is configured', async () => {
    const svc = service({});

    const plan = await svc.planSpawn({ callerAgentId: CALLER_ID, profileName: 'coder' });

    expect(plan).toEqual({
      profileName: 'coder',
      model: 'main-model',
      modelSource: 'inherited',
      thinking: 'high',
    });
  });

  it('creates the child with the plan binding', async () => {
    const svc = service();

    await spawnChild(svc);

    expect(createAgent).toHaveBeenCalledWith(
      expect.objectContaining({
        binding: { profile: 'coder', model: 'provider/fast', thinking: 'low' },
      }),
    );
  });

  it('creates the child with the task labels and the stamped depth', async () => {
    const svc = service();

    await spawnChild(svc);

    expect(createAgent).toHaveBeenCalledWith(
      expect.objectContaining({ labels: { parentAgentId: 'main', subagentDepth: '1' } }),
    );
  });

  it('stamps the child depth one generation above the caller depth', async () => {
    const svc = service();
    sessionAgents[CALLER_ID] = { labels: { subagentDepth: '3' } };

    await spawnChild(svc);

    expect(createAgent).toHaveBeenCalledWith(
      expect.objectContaining({ labels: { parentAgentId: 'main', subagentDepth: '4' } }),
    );
  });

  it('stamps depth one for a caller without session metadata', async () => {
    const svc = service();

    await spawnChild(svc);

    expect(createAgent).toHaveBeenCalledWith(
      expect.objectContaining({ labels: { parentAgentId: 'main', subagentDepth: '1' } }),
    );
  });

  it('rejects spawning from a caller at the maximum delegation depth', async () => {
    const svc = service();
    sessionAgents[CALLER_ID] = { labels: { subagentDepth: String(MAX_SUBAGENT_DEPTH) } };

    const error = await spawnError(svc, {
      callerAgentId: CALLER_ID,
      plan: { profileName: 'coder', model: 'main-model', modelSource: 'inherited' },
      prompt: 'One level too deep',
    });

    expect(error.code).toBe(ErrorCodes.SUBAGENT_DEPTH_EXCEEDED);
    expect(createAgent).not.toHaveBeenCalled();
    expect(acquireRuntime).not.toHaveBeenCalled();
  });

  it('creates the child on the acquired runtime lease', async () => {
    const svc = service();

    await spawnChild(svc);

    expect(createAgent).toHaveBeenCalledWith(expect.objectContaining({ environmentId: 'acp:s1' }));
  });

  it('inherits the caller permission mode and user tools', async () => {
    const svc = service();

    await spawnChild(svc);

    expect(createdPermissionMode.setMode).toHaveBeenCalledWith('auto');
    expect(createdUserTools.inheritUserTools).toHaveBeenCalledWith(callerUserTools);
  });

  it('applies the profile prompt prefix to the spawned prompt', async () => {
    profiles = [
      normalizeAgentProfile({
        name: 'coder',
        description: 'Coder',
        promptPrefix: async () => 'FIXED-PREFIX',
        systemPrompt: () => 'coder',
      }),
    ];
    const svc = service();

    const spawned = await spawnChild(svc);

    expect(spawned).toEqual({
      agentId: 'agent-child',
      profileName: 'coder',
      model: 'provider/fast',
      modelSource: 'secondary_pool',
      promptText: 'FIXED-PREFIX\n\nReview the file',
    });
  });

  it('releases the runtime lease after spawn', async () => {
    const svc = service();

    await spawnChild(svc);

    expect(lease.dispose).toHaveBeenCalled();
  });

  it('wraps a create rejection with the secondary-model config hint', async () => {
    createAgent.mockRejectedValueOnce(
      new Error2(
        ErrorCodes.CONFIG_INVALID,
        'Model "provider/bad" is not configured in config.toml.',
        { details: { model: 'provider/bad' } },
      ),
    );
    const svc = service();

    const error = await spawnError(svc, {
      callerAgentId: CALLER_ID,
      plan: {
        profileName: 'coder',
        model: 'provider/bad',
        modelSource: 'secondary_pool',
        thinking: 'low',
      },
      prompt: 'Review the file',
    });

    expect(error.code).toBe(ErrorCodes.CONFIG_INVALID);
    expect(error.message).toContain('Model "provider/bad" is not configured in config.toml.');
    expect(error.message).toContain('comes from [secondary_model.models]');
  });

  it('spawn throws before creating anything when the caller runtime lease fails', async () => {
    acquireRuntime.mockImplementation(() => {
      throw new Error('process capability is no longer available');
    });
    const svc = service();
    const plan: SubagentSpawnPlan = {
      profileName: 'coder',
      model: 'main-model',
      thinking: 'high',
    };

    await expect(
      svc.spawn({ callerAgentId: CALLER_ID, plan, prompt: 'Review the file' }),
    ).rejects.toThrow('process capability is no longer available');

    expect(createAgent).not.toHaveBeenCalled();
  });
});
