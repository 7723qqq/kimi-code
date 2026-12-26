import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { LifecycleScope } from '#/app/scopes';
import { BTW_AGENT_LABEL } from '#/features/btw/btw';
import { Feature } from '#/features/feature';
import { registerFeature } from '#/features/featureRegistry';

import { ISessionQueryService, SessionQueryService } from './sessionQueryService';
import { SessionQueryTool } from './sessionQueryTool';
import { ISessionQueryTool } from './toolContract';

export class SessionQueryFeature extends Feature {
  static override readonly name = 'sessionQuery';

  constructor() {
    super();
    this.contributeService(LifecycleScope.App, ISessionQueryService, SessionQueryService);
    this.contributeTool(ISessionQueryTool, SessionQueryTool, {
      name: 'session_query',
      domain: 'sessionQuery',
      when: (accessor) => {
        const scope = accessor.get(IAgentScopeContext);
        return scope.agentId === 'main' || scope.meta?.labels?.[BTW_AGENT_LABEL] === 'true';
      },
    });
  }
}

registerFeature(SessionQueryFeature);
