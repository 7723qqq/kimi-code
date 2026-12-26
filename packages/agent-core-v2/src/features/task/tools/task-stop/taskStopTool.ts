import type { ToolExecuteContext, ToolPrepareContext, ToolPreparation, ToolReturn } from '@moonshot-ai/core/tool/types';
import type { AgentToolContext, AgentToolFields } from '#/agent/toolExecutor/toolExecutor';
import { failedToolReturn, okTextToolReturn, type AgentToolPrepared } from '#/agent/toolExecutor/toolPrepared';
import { IAgentTaskService } from '#/features/task/agent/task';
import { TERMINAL_STATUSES } from '#/features/task/agent/types';
import { formatTaskWallTime } from '#/features/task/agent/wallTime';
import { registerAgentToolService } from '#/agent/toolRegistry/toolContribution';
import { NO_PARTIAL_OUTPUT, type SubagentTaskInfo } from '#/features/subagent/tools/agent/subagent-task';
import { taskToolPreparation } from '#/features/task/tools/taskPrepared';
import { toInputJsonSchema } from '#/tool/input-schema';
import { outputSizeLine } from '#/tool/outputPointer';
import { RepoMutations, ToolSideEffects } from '#/tool/toolContract';

import { ITaskStopTool, TaskStopInputSchema, type TaskStopInput } from './task-stop';
import TASK_STOP_DESCRIPTION from './task-stop.md?raw';

const OUTPUT_PREVIEW_BYTES = 32 * 1024;

export class TaskStopTool implements ITaskStopTool {
  declare readonly _serviceBrand: undefined;
  readonly name = 'TaskStop' as const;
  readonly sideEffect = ToolSideEffects.write;
  readonly repoMutation = RepoMutations.none;
  readonly description = TASK_STOP_DESCRIPTION;
  readonly parameters: Record<string, unknown> = toInputJsonSchema(TaskStopInputSchema);

  constructor(@IAgentTaskService private readonly tasks: IAgentTaskService) {}

  prepare({ args }: ToolPrepareContext<TaskStopInput>): ToolPreparation<AgentToolPrepared> {
    return taskToolPreparation(this.name, `Stopping task ${args.task_id}`, args.task_id);
  }

  async execute(
    ctx: ToolExecuteContext<TaskStopInput, AgentToolContext, AgentToolFields, AgentToolPrepared>,
  ): Promise<ToolReturn> {
    const taskId = ctx.args.task_id;
    const info = this.tasks.getTask(taskId);
    if (!info) {
      return failedToolReturn(`Task not found: ${taskId}`);
    }

    const trimmedReason = ctx.args.reason?.trim();
    const reason =
      trimmedReason === undefined || trimmedReason.length === 0
        ? 'Stopped by TaskStop'
        : trimmedReason;

    if (TERMINAL_STATUSES.has(info.status)) {
      return okTextToolReturn(
        ctx,
        `Wall time: ${formatTaskWallTime(info)}\n` +
          `task_id: ${info.taskId}\n` +
          `status: ${info.status}\n` +
          `reason: ${terminalStopReason(info.stopReason)}`,
      );
    }

    await this.tasks.suppressTerminalNotification(taskId);
    const result = await this.tasks.stop(taskId, reason);
    if (!result) {
      return failedToolReturn(`Failed to stop task: ${taskId}`);
    }

    const lines = [
      `Wall time: ${formatTaskWallTime(result)}`,
      `task_id: ${result.taskId}`,
      `status: ${result.status}`,
      `reason: ${result.stopReason ?? reason}`,
    ];
    if (result.kind === 'agent') {
      lines.push(...(await agentOutputLines(this.tasks, result)));
    }
    return okTextToolReturn(ctx, lines.join('\n'));
  }
}

registerAgentToolService(ITaskStopTool, TaskStopTool, { name: 'TaskStop', domain: 'agentTask' });

function terminalStopReason(reason: string | undefined): string {
  const trimmed = reason?.trim();
  return trimmed === undefined || trimmed.length === 0 ? 'Task already in terminal state' : trimmed;
}

async function agentOutputLines(
  tasks: IAgentTaskService,
  info: SubagentTaskInfo,
): Promise<string[]> {
  const output = await tasks.getOutputSnapshot(info.taskId, OUTPUT_PREVIEW_BYTES);
  const outputPath =
    output.fullOutputAvailable && output.outputPath !== undefined ? output.outputPath : undefined;
  const lines: string[] = [];
  if (info.agentId !== undefined) lines.push(`agent_id: ${info.agentId}`);
  if (outputPath !== undefined) {
    lines.push(`output_path: ${outputPath}`);
    lines.push(outputSizeLine('bytes', output.outputSizeBytes));
  }
  lines.push('');
  if (output.truncated) {
    lines.push(
      outputPath === undefined
        ? '[Truncated. No persisted full log is available for this task.]'
        : `[Truncated. Full output: ${outputPath}]`,
    );
  }
  lines.push(output.preview.length > 0 ? output.preview : NO_PARTIAL_OUTPUT);
  if (info.agentId !== undefined) {
    lines.push(
      '',
      `resume_hint: To continue this subagent from where it stopped, call Agent(resume="${info.agentId}", prompt="..."). Use agent_id ("${info.agentId}"), not task_id ("${info.taskId}").`,
    );
  }
  return lines;
}
