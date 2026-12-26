import { createDecorator } from '#/_base/di/instantiation';
import { ScopeActivation, registerScopedService } from '#/_base/di/scope';
import { Service } from '#/_base/di/service';
import { denyToolExecution } from '#/agent/toolApproval/toolApproval';
import { IAgentToolExecutorService } from '#/agent/toolExecutor/toolExecutor';
import { toolExecutionMetadata } from '#/agent/toolExecutor/toolPrepared';
import { rejectToolCall } from '#/agent/toolExecutor/toolResult';
import type { ToolSideEffect } from '#/tool/toolContract';
import { IConfigService } from '#/app/config/config';
import { LifecycleScope } from '#/app/scopes';
import { ISessionContext } from '#/session/sessionContext/sessionContext';

import { resolveSandboxPolicy, sandboxToolVeto } from './sandbox';

export interface ISandboxPolicyService {
  readonly _serviceBrand: undefined;
}

export const ISandboxPolicyService = createDecorator<ISandboxPolicyService>(
  'sandboxPolicyService',
);

export class SandboxPolicyService extends Service implements ISandboxPolicyService {
  declare readonly _serviceBrand: undefined;

  constructor(
    @IConfigService config: IConfigService,
    @ISessionContext sessionCtx: ISessionContext,
    @IAgentToolExecutorService toolExecutor: IAgentToolExecutorService,
  ) {
    super();
    const policy = resolveSandboxPolicy(config, sessionCtx.cwd);
    if (policy.mode === 'off') return;
    this._register(
      toolExecutor.registerHook({
        starting: (context) => {
          const tool = (context.context as { tool?: { readonly sideEffect?: ToolSideEffect } }).tool;
          const execution = toolExecutionMetadata(context.prepared, context.call.name);
          const message = sandboxToolVeto(
            policy,
            context.call.name,
            tool?.sideEffect,
            execution?.accesses,
          );
          return message === undefined
            ? undefined
            : rejectToolCall(context, denyToolExecution(message));
        },
      }),
    );
  }
}

registerScopedService(
  LifecycleScope.Agent,
  ISandboxPolicyService,
  SandboxPolicyService,
  ScopeActivation.OnScopeCreated,
  'sandbox',
);
