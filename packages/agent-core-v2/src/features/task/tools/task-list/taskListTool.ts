import type { ToolExecuteContext, ToolPrepareContext, ToolPreparation, ToolReturn } from '@moonshot-ai/core/tool/types';
import type { AgentToolContext, AgentToolFields } from '#/agent/toolExecutor/toolExecutor';
import { okTextToolReturn, type AgentToolPrepared } from '#/agent/toolExecutor/toolPrepared';
import { IAgentTaskService } from '#/features/task/agent/task';
import type { AgentTaskInfo } from '#/features/task/agent/task';
import { formatTaskRecord } from '#/features/task/agent/tools/format';
import { taskToolPreparation } from '#/features/task/tools/taskPrepared';
import { registerAgentToolService } from '#/agent/toolRegistry/toolContribution';
import { toInputJsonSchema } from '#/tool/input-schema';
import { RepoMutations, ToolSideEffects } from '#/tool/toolContract';

import { ITaskListTool, TaskListInputSchema, type TaskListInput } from './task-list';
import TASK_LIST_DESCRIPTION from './task-list.md?raw';

export interface TaskListFormatOptions {
  readonly totalCount?: number;
  readonly outputSizeBytes?: (taskId: string) => number | undefined;
}

export function formatTaskList(
  tasks: readonly AgentTaskInfo[],
  activeOnly: boolean,
  options: TaskListFormatOptions = {},
): string {
  const label = activeOnly ? 'active_background_tasks' : 'background_tasks';
  const header = `${label}: ${String(tasks.length)}`;
  if (tasks.length === 0) return `${header}\nNo background tasks found.`;
  const lines = [header];
  const totalCount = options.totalCount ?? tasks.length;
  if (totalCount > tasks.length) {
    lines.push(
      `note: Showing ${String(tasks.length)} of ${String(totalCount)} tasks; increase limit to see the rest.`,
    );
  }
  const records = tasks.map((task) =>
    formatTaskRecord({
      ...task,
      outputSizeBytes: options.outputSizeBytes?.(task.taskId),
    }),
  );
  lines.push(records.join('\n---\n'));
  return lines.join('\n');
}

export class TaskListTool implements ITaskListTool {
  declare readonly _serviceBrand: undefined;
  readonly name = 'TaskList' as const;
  readonly sideEffect = ToolSideEffects.read;
  readonly repoMutation = RepoMutations.none;
  readonly description = TASK_LIST_DESCRIPTION;
  readonly parameters: Record<string, unknown> = toInputJsonSchema(TaskListInputSchema);

  constructor(@IAgentTaskService private readonly tasks: IAgentTaskService) {}

  prepare({ args }: ToolPrepareContext<TaskListInput>): ToolPreparation<AgentToolPrepared> {
    const listScope = (args.active_only ?? true) ? 'active' : 'all';
    return taskToolPreparation(this.name, 'Listing background tasks', listScope);
  }

  execute(
    ctx: ToolExecuteContext<TaskListInput, AgentToolContext, AgentToolFields, AgentToolPrepared>,
  ): ToolReturn {
    const activeOnly = ctx.args.active_only ?? true;
    const limit = ctx.args.limit ?? 20;
    const all = this.tasks.list(activeOnly);
    return okTextToolReturn(
      ctx,
      formatTaskList(all.slice(0, limit), activeOnly, {
        totalCount: all.length,
        outputSizeBytes: (taskId) => this.tasks.outputSizeBytes?.(taskId),
      }),
    );
  }
}

registerAgentToolService(ITaskListTool, TaskListTool, { name: 'TaskList', domain: 'agentTask' });
