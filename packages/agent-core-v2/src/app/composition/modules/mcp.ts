import { ScopeActivation } from '#/_base/di/scope';
import { IAgentMcpService } from '#/features/mcp/agent/mcp';
import { AgentMcpService } from '#/features/mcp/agent/mcpService';
import type { CompositionModule } from '#/app/composition/module';
import { IMcpConfigEditor, McpConfigEditor } from '#/features/mcp/app/mcpConfig/configEditor';
import { IMcpConfigStore, McpConfigStore } from '#/features/mcp/app/mcpConfig/configStore';
import { AppMcpOAuthService, IMcpOAuthService } from '#/features/mcp/app/mcpConfig/oauthService';
import { IMcpOAuthStore, McpOAuthStoreAdapter } from '#/features/mcp/app/mcpConfig/oauthStore';
import { IMcpManagementService } from '#/features/mcp/app/mcpManagement/mcpManagement';
import { McpManagementService } from '#/features/mcp/app/mcpManagement/mcpManagementService';
import { IMcpRegistryService } from '#/features/mcp/app/mcpRegistry/mcpRegistry';
import { McpRegistryService } from '#/features/mcp/app/mcpRegistry/mcpRegistryService';

export function mcpModule(): CompositionModule {
  return {
    name: 'mcp',
    app: (add) => {
      add(IMcpOAuthStore, McpOAuthStoreAdapter, ScopeActivation.OnScopeCreated, 'mcpConfig');
      add(IMcpOAuthService, AppMcpOAuthService, ScopeActivation.OnScopeCreated, 'mcpConfig');
      add(IMcpConfigStore, McpConfigStore, ScopeActivation.OnScopeCreated, 'mcpConfig');
      add(IMcpConfigEditor, McpConfigEditor, ScopeActivation.OnDemand, 'mcpConfig');
      add(IMcpRegistryService, McpRegistryService, ScopeActivation.OnScopeCreated, 'mcpRegistry');
      add(IMcpManagementService, McpManagementService, ScopeActivation.OnScopeCreated, 'mcpManagement');
    },
    agent: (add) => {
      add(IAgentMcpService, AgentMcpService, ScopeActivation.OnScopeCreated, 'mcp');
    },
  };
}
