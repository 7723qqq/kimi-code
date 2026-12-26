import { onUnexpectedError } from '#/_base/errors/unexpectedError';
import { sliceOnCodePointBoundary } from '@moonshot-ai/core/utils/code-points';
import { abortedToolOutput, userCancellationReason } from '#/_base/utils/abort';
import type { IAgentTaskService } from '#/features/task/agent/task';
import type { IHostProcess } from '#/os/interface/hostProcess';
import { type ToolOutputAccumulatorResult, ToolOutputAccumulator } from '#/tool/output-accumulator';
import { outputSizeLine } from '#/tool/outputPointer';
import {
  DEFAULT_TOOL_RESULT_MAX_CHARS,
  type ToolExecutionOrigin,
} from '#/tool/toolContract';

import {
  BASH_INTERRUPTED_BY_USER,
  DEFAULT_TIMEOUT_S,
  MAX_BACKGROUND_TIMEOUT_S,
  MAX_TIMEOUT_S,
} from '../bash/bash';
import type { AgentToolResultData } from '#/agent/toolExecutor/toolResult';

export const MS_PER_SECOND = 1000;

export type BackgroundStartScenario =
  | 'background_started'
  | 'foreground_detached'
  | 'foreground_detached_by_user';

export interface ShellToolCommandInput {
  readonly command: string;
  readonly run_in_background?: boolean | undefined;
  readonly description?: string | undefined;
}

export function timeoutCapS(isBackground: boolean): number {
  return isBackground ? MAX_BACKGROUND_TIMEOUT_S : MAX_TIMEOUT_S;
}

export function normalizeTimeoutMs(timeout: number | undefined, isBackground: boolean): number {
  const value = timeout ?? DEFAULT_TIMEOUT_S;
  return Math.min(value, timeoutCapS(isBackground)) * MS_PER_SECOND;
}

export function formatTimeoutLabel(timeoutMs: number): string {
  return timeoutMs % 1000 === 0 ? `${String(timeoutMs / 1000)}s` : `${String(timeoutMs)}ms`;
}

export function foregroundDescription(
  label: string,
  command: string,
  description: string | undefined,
): string {
  const explicit = description?.trim();
  if (explicit !== undefined && explicit.length > 0) return explicit;
  const preview = command.length > 60 ? `${command.slice(0, 60)}…` : command;
  return `${label}: ${preview}`;
}

export async function disposeProcess(proc: IHostProcess): Promise<void> {
  try {
    await proc.dispose();
  } catch (error) {
    onUnexpectedError(error);
  }
}

export async function killSpawnedProcess(proc: IHostProcess): Promise<void> {
  try {
    await proc.kill('SIGTERM');
  } catch (error) {
    onUnexpectedError(error);
  } finally {
    await disposeProcess(proc);
  }
}

export class ShellToolResults {
  constructor(
    private readonly tasks: IAgentTaskService,
    private readonly allowBackground: () => boolean,
    private readonly toolName: string,
  ) {}

  validateRunRequest(
    args: ShellToolCommandInput,
    signal: AbortSignal,
  ): AgentToolResultData | undefined {
    if (signal.aborted) return { isError: true, output: 'Aborted before command started' };
    if (args.command.length === 0) return { isError: true, output: 'Command cannot be empty.' };
    if (args.run_in_background !== true) return undefined;
    if (!this.allowBackground()) {
      return {
        isError: true,
        output: 'Background execution is not available for this agent. Run in the foreground with a bounded timeout.',
      };
    }
    if (!args.description?.trim()) {
      return {
        isError: true,
        output: 'description is required when run_in_background is true.',
      };
    }
    return undefined;
  }

  async foregroundCompletionResult(
    taskId: string,
    proc: IHostProcess,
    builder: ToolOutputAccumulator,
    foregroundTimeoutMs: number,
    signalAborted = false,
    origin?: ToolExecutionOrigin,
  ): Promise<AgentToolResultData> {
    const current = this.tasks.getTask(taskId);
    const exitCode = current?.kind === 'process' ? current.exitCode : proc.exitCode;
    const stopReason =
      current?.status === 'failed' || current?.status === 'killed' ? current.stopReason : undefined;
    const externalStop =
      current?.status === 'killed' && stopReason !== undefined && !signalAborted;
    let result: ToolOutputAccumulatorResult;
    if (current?.status === 'timed_out') {
      const timeoutLabel = formatTimeoutLabel(foregroundTimeoutMs);
      result = builder.error(`Command killed by timeout (${timeoutLabel})`, {
        brief: `Killed by timeout (${timeoutLabel})`,
      });
    } else if (stopReason === userCancellationReason().message && !externalStop) {
      if (builder.totalChars > DEFAULT_TOOL_RESULT_MAX_CHARS) {
        const base = builder.error('');
        result =
          origin === 'shellCommand'
            ? base
            : {
                ...base,
                spill: {
                  ...base.spill,
                  totalChars: builder.totalChars,
                  separateNotice: abortedToolOutput(this.toolName, userCancellationReason()),
                },
              };
      } else {
        result = builder.error(BASH_INTERRUPTED_BY_USER, { brief: BASH_INTERRUPTED_BY_USER });
      }
    } else if (externalStop && stopReason !== userCancellationReason().message) {
      result = { isError: true, output: stopReason };
    } else if (stopReason !== undefined) {
      result = this.stopReasonResult(builder, stopReason);
    } else if (exitCode === 0) {
      result = builder.ok('Command executed successfully.');
    } else {
      if (builder.nChars === 0) builder.write(`Process exited with code ${String(exitCode)}`);
      result = builder.error(`Command failed with exit code: ${String(exitCode)}.`, {
        brief: `Failed with exit code: ${String(exitCode)}`,
      });
    }
    return this.addForegroundOutputReference(taskId, result, builder.totalChars);
  }

  private stopReasonResult(
    builder: ToolOutputAccumulator,
    reason: string,
  ): ToolOutputAccumulatorResult {
    if (builder.totalChars <= DEFAULT_TOOL_RESULT_MAX_CHARS) {
      return builder.error(reason, { brief: reason });
    }
    const base = builder.error('');
    return {
      ...base,
      spill: {
        ...base.spill,
        totalChars: builder.totalChars,
        separateNotice: reason,
      },
    };
  }

  async addForegroundOutputReference(
    taskId: string,
    result: ToolOutputAccumulatorResult,
    totalChars: number,
  ): Promise<AgentToolResultData> {
    if (totalChars <= DEFAULT_TOOL_RESULT_MAX_CHARS) return result;
    const output = await this.tasks.getOutputSnapshot(taskId, 0);
    if (!output.fullOutputAvailable || output.outputPath === undefined) {
      return result;
    }

    const taskInfo = `task_id: ${taskId}\n${outputSizeLine('bytes', output.outputSizeBytes)}`;
    const existingSuffix = result.spill?.suffix;
    return {
      ...result,
      spill: {
        ...result.spill,
        outputPath: output.outputPath,
        totalChars,
        suffix: existingSuffix !== undefined ? `${existingSuffix}\n${taskInfo}` : taskInfo,
      },
    };
  }

  backgroundStartedResult(
    taskId: string,
    proc: IHostProcess,
    description: string,
    labels: { title: string; brief: string },
    builder = new ToolOutputAccumulator(),
    scenario: BackgroundStartScenario = 'background_started',
  ): AgentToolResultData {
    const current = this.tasks.getTask(taskId);
    const status = current?.status ?? 'running';
    const outputPath = current?.outputPath;
    const detachedByUser =
      scenario === 'foreground_detached_by_user' ? 'detached_by_user: true\n' : '';
    const metadata =
      `task_id: ${taskId}\n` +
      `pid: ${String(proc.pid)}\n` +
      `description: ${description}\n` +
      `status: ${status}\n` +
      (outputPath === undefined ? '' : `output_path: ${outputPath}\n`) +
      detachedByUser +
      `automatic_notification: true\n` +
      this.nextStepLines(scenario) +
      'human_shell_hint: The task is visible in the background-task panel.';

    const foregroundResult = builder.ok('');
    const retainedOutput = foregroundResult.output.length > 0 ? foregroundResult.output : '';
    const foregroundOutput = sliceOnCodePointBoundary(retainedOutput, DEFAULT_TOOL_RESULT_MAX_CHARS);
    let truncationNotice = '';
    if (foregroundOutput.length < retainedOutput.length) {
      const fullOutputHint = this.allowBackground()
        ? `use TaskOutput(task_id="${taskId}", timeout=0) to read incremental output, including output produced after this message`
        : 'you will be automatically notified when it completes';
      truncationNotice =
        `\n[foreground output truncated: ${String(builder.totalChars)} characters were produced ` +
        `before this task moved to the background; only the first ${String(foregroundOutput.length)} are shown. ` +
        `The task is still running and its output keeps growing — ${fullOutputHint}.]`;
    }
    const result: AgentToolResultData & {
      readonly brief: string;
    } = {
      isError: false,
      output:
        foregroundOutput.length === 0
          ? metadata
          : `${metadata}\n\nforeground_output:\n${foregroundOutput}${truncationNotice}`,
      brief: labels.brief,
    };
    return result;
  }

  nextStepLines(scenario: BackgroundStartScenario): string {
    if (scenario === 'foreground_detached' || scenario === 'foreground_detached_by_user') {
      const avoid = this.allowBackground()
        ? 'do NOT wait or poll it with TaskOutput'
        : 'do NOT wait or poll';
      const moved =
        scenario === 'foreground_detached_by_user'
          ? 'The user moved this task to the background.'
          : 'The task now runs in the background.';
      return (
        `next_step: ${moved} You will be automatically notified ` +
        `when it completes — ${avoid}; continue with your current work.\n`
      );
    }
    if (!this.allowBackground()) {
      return 'next_step: You will be automatically notified when it completes.\n';
    }
    return (
      'next_step: The completion arrives automatically in a later turn — do NOT wait or poll it ' +
      'with TaskOutput right after starting; continue with your current work. Use TaskList to check current tasks, and TaskOutput only when you genuinely need its output or completion.\n' +
      'next_step: Use TaskStop only if the task must be cancelled.\n'
    );
  }
}
