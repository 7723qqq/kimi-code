import { beforeEach, describe, expect, it } from 'bun:test';

import { type CollectionToken, type CollectionView } from '#/_base/di/collection';
import { ScopeActivation } from '#/_base/di/instantiation';
import { type InstantiationService } from '#/_base/di/instantiationService';
import { type Scope } from '#/_base/di/scope';
import { _clearScopedRegistryForTests, registerScopedService } from '#/_base/di/scope';
import { createScopedTestHost } from '#/_base/di/test';
import { AgentToolContribution } from '#/agent/toolRegistry/toolContribution';
import { IFeatureManager } from '#/app/feature/featureManager';
import { FeatureManagerService } from '#/app/feature/featureManagerService';
import { LifecycleScope } from '#/app/scopes';
import { IFeatureAssemblyService } from '#/features/featureAssembly';
import { FeatureAssemblyService } from '#/features/featureAssemblyService';
import { _clearFeatureRecipesForTests, registerFeature } from '#/features/featureRegistry';
import { IAgentSubagentModelsReminderService } from '#/features/subagent/agent/subagentModelsReminder';
import { ICloudSecondaryModelService } from '#/features/subagent/session/cloudSecondaryModel';
import { ISessionSubagentService } from '#/features/subagent/session/subagent';
import { ISessionSubagentScopeCacheService } from '#/features/subagent/session/subagentScopeCache';
import { SubagentFeature } from '#/features/subagent/subagentFeature';
import { ISubagentTool } from '#/features/subagent/tools/agent/agent';
import { SubagentTool } from '#/features/subagent/tools/agent/agentTool';

function collectionViewOf<T>(scope: Scope, token: CollectionToken<T>): CollectionView<T> {
  return (scope.instantiation as InstantiationService).fiberHost.collectionView(token);
}

describe('SubagentFeature — assembly (src/features/subagent)', () => {
  beforeEach(() => {
    _clearScopedRegistryForTests();
    _clearFeatureRecipesForTests();
    registerScopedService(
      LifecycleScope.App,
      IFeatureManager,
      FeatureManagerService,
      ScopeActivation.OnScopeCreated,
      'feature',
    );
    registerScopedService(
      LifecycleScope.App,
      IFeatureAssemblyService,
      FeatureAssemblyService,
      ScopeActivation.OnScopeCreated,
      'features',
    );
    registerFeature(SubagentFeature);
  });

  it('contributes session, agent, and tool registrations and retracts them on unprovide', async () => {
    const host = createScopedTestHost();
    const manager = host.app.accessor.get(IFeatureManager);
    expect(manager.units().map((unit) => unit.name)).toContain('subagent');

    expect(
      manager.contributedServices().map((entry) => ({ scope: entry.scope, id: String(entry.id) })),
    ).toEqual([
      { scope: LifecycleScope.App, id: String(ICloudSecondaryModelService) },
      { scope: LifecycleScope.Session, id: String(ISessionSubagentService) },
      { scope: LifecycleScope.Session, id: String(ISessionSubagentScopeCacheService) },
      { scope: LifecycleScope.Agent, id: String(IAgentSubagentModelsReminderService) },
      { scope: LifecycleScope.Agent, id: String(ISubagentTool) },
    ]);

    const toolView = collectionViewOf(host.app, AgentToolContribution);
    expect(toolView.items).toEqual([
      {
        id: ISubagentTool,
        ctor: SubagentTool,
        options: { name: 'Agent', domain: 'subagent', requiredEnvironmentCapabilities: ['process'] },
      },
    ]);

    await manager.unprovideUnit('subagent');
    await host.app.instantiation.cascade.whenIdle();

    expect(manager.units()).toHaveLength(0);
    expect(manager.contributedServices()).toHaveLength(0);
    expect(toolView.items).toHaveLength(0);

    host.dispose();
  });
});
