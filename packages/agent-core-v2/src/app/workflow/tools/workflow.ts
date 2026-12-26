import { z } from 'zod';

import type { ToolExecuteContext, ToolPrepareContext, ToolPreparation, ToolReturn } from '@moonshot-ai/core/tool/types';
import type { AgentToolContext, AgentToolFields } from '#/agent/toolExecutor/toolExecutor';
import { toolResultToReturn, type AgentToolPrepared } from '#/agent/toolExecutor/toolPrepared';
import { createDecorator } from '#/_base/di/instantiation';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { registerAgentToolService } from '#/agent/toolRegistry/toolContribution';
import { IBootstrapService } from '#/app/bootstrap/bootstrap';
import { getBuiltin, resolveUserWorkflow } from '#/app/workflow/workflowRegistry';
import { IWorkflowService } from '#/app/workflow/workflowService';
import { IAgentLifecycleService } from '#/session/agentLifecycle/agentLifecycle';
import { ISessionContext } from '#/session/sessionContext/sessionContext';
import { ISessionSubagentService } from '#/features/subagent/session/subagent';
import { BTW_AGENT_LABEL } from '#/features/btw/btw';
import { toInputJsonSchema } from '#/tool/input-schema';
import { ToolSideEffects, type AgentTool } from '#/tool/toolContract';

import DESCRIPTION from './workflow.md?raw';

const WorkflowOperationSchema = z.enum(['run', 'status', 'wait', 'cancel']);

export const WorkflowToolInputSchema = z
  .object({
    operation: WorkflowOperationSchema.describe('The workflow operation to perform.'),
    name: z
      .string()
      .optional()
      .describe('Built-in or user workflow name (for `run`). Mutually exclusive with `script`.'),
    script: z
      .string()
      .optional()
      .describe('Inline workflow script (for `run`). Mutually exclusive with `name`.'),
    args: z.string().optional().describe('Arguments to pass to the workflow (for `run`).'),
    run_id: z.string().optional().describe('Workflow run ID (for `status`, `wait`, `cancel`).'),
    timeout_ms: z.number().optional().describe('Timeout in milliseconds (for `wait`).'),
    deadline_ms: z
      .number()
      .optional()
      .describe(
        'Total runtime limit in milliseconds for the script (for `run`). Defaults to 1800000 (30 minutes).',
      ),
  })
  .strict();

export type WorkflowToolInput = z.infer<typeof WorkflowToolInputSchema>;

export interface IWorkflowTool extends AgentTool<WorkflowToolInput> {
  readonly _serviceBrand: undefined;
}

export const IWorkflowTool = createDecorator<IWorkflowTool>('workflowTool');

export class WorkflowTool implements IWorkflowTool {
  declare readonly _serviceBrand: undefined;
  readonly name = 'Workflow' as const;
  readonly sideEffect = ToolSideEffects.shell;
  readonly description: string = DESCRIPTION;
  readonly parameters: Record<string, unknown> = toInputJsonSchema(WorkflowToolInputSchema);

  constructor(
    @IWorkflowService private readonly workflow: IWorkflowService,
    @IBootstrapService private readonly bootstrap: IBootstrapService,
    @ISessionContext private readonly sessionContext: ISessionContext,
    @IAgentLifecycleService private readonly lifecycle: IAgentLifecycleService,
    @ISessionSubagentService private readonly subagents: ISessionSubagentService,
    @IAgentScopeContext private readonly scopeContext: IAgentScopeContext,
  ) {}

  prepare({ args }: ToolPrepareContext<WorkflowToolInput>): ToolPreparation<AgentToolPrepared> {
    return {
      type: 'execute',
      prepared: {
        description: `Workflow: ${args.operation}`,
        approvalRule: this.name
      },
    };
  }

  async execute({
    args,
  }: ToolExecuteContext<WorkflowToolInput, AgentToolContext, AgentToolFields, AgentToolPrepared>): Promise<ToolReturn> {
    const result = await (async () => {
      switch (args.operation) {
        case 'run':
          return this.handleRun(args);
        case 'status':
          return this.handleStatus(args);
        case 'wait':
          return this.handleWait(args);
        case 'cancel':
          return this.handleCancel(args);
        default:
          return {
            output: `Unknown workflow operation: ${String(args.operation)}`,
            isError: true,
          };
      }
    })();
    return toolResultToReturn(result, this.name);
  }

  private async handleRun(args: WorkflowToolInput) {
    if (!args.name && !args.script) {
      return { output: 'Either `name` or `script` is required for `run`.', isError: true };
    }
    if (args.name && args.script) {
      return { output: '`name` and `script` are mutually exclusive.', isError: true };
    }

    let script: string;
    let workflowName: string;

    if (args.name) {
      const builtin = getBuiltin(args.name);
      if (builtin) {
        script = builtin.script;
        workflowName = builtin.meta.name;
      } else {
        const userWf = await resolveUserWorkflow(this.bootstrap.homeDir, args.name);
        if (userWf === undefined) {
          return { output: `Workflow not found: ${args.name}`, isError: true };
        }
        script = userWf.script;
        workflowName = userWf.meta.name;
      }
    } else {
      script = args.script!;
      workflowName = 'inline';
    }

    const { runId } = await this.workflow.start({
      script,
      args: args.args,
      callerAgentId: this.scopeContext.agentId,
      sessionContext: this.sessionContext,
      lifecycle: this.lifecycle,
      subagents: this.subagents,
      ...(args.deadline_ms !== undefined ? { deadlineMs: args.deadline_ms } : {}),
    });

    return {
      output: `Workflow "${workflowName}" started. run_id: ${runId}\nUse Workflow({ operation: "wait", run_id: "${runId}" }) to block until it completes, or Workflow({ operation: "status", run_id: "${runId}" }) to check progress.`,
    };
  }

  private async handleStatus(args: WorkflowToolInput) {
    if (!args.run_id) {
      return { output: '`run_id` is required for `status`.', isError: true };
    }
    const result = this.workflow.status(args.run_id);
    if (result === undefined) {
      return { output: `Workflow run not found: ${args.run_id}` };
    }
    return { output: formatStatus(result) };
  }

  private async handleWait(args: WorkflowToolInput) {
    if (!args.run_id) {
      return { output: '`run_id` is required for `wait`.', isError: true };
    }
    const result = await this.workflow.wait(args.run_id, args.timeout_ms);
    if (result === undefined) {
      return { output: `Workflow run not found: ${args.run_id}` };
    }
    if (result.status === 'completed') {
      const resultStr =
        typeof result.result === 'string' ? result.result : JSON.stringify(result.result, null, 2);
      return {
        output: `Workflow completed.\nAgent runs: ${result.agentCount}\nDuration: ${((result.finishedAt ?? 0) - result.startedAt) / 1000}s\n\nResult:\n${resultStr}`,
        stopTurn: true,
      };
    }
    return { output: formatStatus(result) };
  }

  private async handleCancel(args: WorkflowToolInput) {
    if (!args.run_id) {
      return { output: '`run_id` is required for `cancel`.', isError: true };
    }
    await this.workflow.cancel(args.run_id);
    return { output: `Workflow cancelled: ${args.run_id}` };
  }
}

function formatStatus(result: {
  runId: string;
  status: string;
  currentPhase?: string;
  agentCount: number;
  error?: string;
  startedAt: number;
  finishedAt?: number;
}): string {
  const elapsed = ((result.finishedAt ?? Date.now()) - result.startedAt) / 1000;
  const lines = [
    `run_id: ${result.runId}`,
    `status: ${result.status}`,
    `agents: ${result.agentCount}`,
    `elapsed: ${elapsed.toFixed(1)}s`,
  ];
  if (result.currentPhase) lines.push(`phase: ${result.currentPhase}`);
  if (result.error) lines.push(`error: ${result.error}`);
  return lines.join('\n');
}

registerAgentToolService(IWorkflowTool, WorkflowTool, {
  name: 'Workflow',
  domain: 'workflow',
  when: (accessor) => {
    const scope = accessor.get(IAgentScopeContext);
    return scope.agentId === 'main' || scope.meta?.labels?.[BTW_AGENT_LABEL] === 'true';
  },
});
