import { createDecorator } from '#/_base/di/instantiation';
import type { Event } from '#/_base/event';
import type { ITaskHandle } from '#/app/task/task';

import type { AgentTask, AgentTaskInfo, AgentTaskInfoBase, AgentTaskStatus } from './types';

export { AgentTaskPersistence } from './persist';
export type {
  AgentTask,
  AgentTaskInfo,
  AgentTaskInfoBase,
  AgentTaskKind,
  AgentTaskStatus,
} from './types';

export interface AgentTaskLoadOptions {
  readonly replace?: boolean;
}

export interface AgentTaskOutputSnapshot {
  readonly outputPath?: string;
  readonly outputSizeBytes: number;
  readonly previewBytes: number;
  readonly truncated: boolean;
  readonly fullOutputAvailable: boolean;
  readonly preview: string;
}

export interface AgentTaskOutputChunk {
  readonly taskId: string;
  readonly offset: number;
  readonly text: string;
}

export interface AgentTaskOutputTail {
  readonly offset: number;
  readonly data: Uint8Array;
}

export interface AgentTaskIncrementalOutput {
  readonly outputPath?: string;
  readonly outputSizeBytes: number;
  readonly previousCursorBytes?: number;
  readonly oldEndBytes: number;
  readonly newStartBytes: number;
  readonly cursorBytes: number;
  readonly oldOutput: string;
  readonly newOutput: string;
  readonly newOutputBytes: number;
  readonly omittedBytes: number;
  readonly truncated: boolean;
  readonly fullOutputAvailable: boolean;
}

export interface RegisterAgentTaskOptions {
  readonly taskId?: string;
  readonly externalOutputFile?: string;
  readonly maxExternalOutputBytes?: number;
  readonly detached?: boolean;
  readonly detachable?: boolean;
  readonly timeoutMs?: number;
  readonly detachTimeoutMs?: number;
  readonly autoBackgroundOnTimeout?: boolean;
  readonly signal?: AbortSignal;
}

export type ForegroundTaskReleaseReason = 'detached' | 'timeout_detached' | 'terminal';

export interface AgentTaskTrackOptions {
  readonly idPrefix?: string;
  readonly description: string;
  readonly detached?: boolean;
  readonly timeoutMs?: number;
  readonly detachTimeoutMs?: number;
  readonly signal?: AbortSignal;
  readonly forceStop?: () => Promise<void>;
  readonly onDetach?: () => void;
  readonly toInfo: (base: AgentTaskInfoBase) => AgentTaskInfo;
}

export interface IAgentTaskEntry {
  readonly taskId: string;
  readonly onDidDetach: Promise<ForegroundTaskReleaseReason>;
}

export interface AgentTaskNotificationContext {
  readonly agentId: string;
  readonly notificationType: string;
  readonly title: string;
  readonly body: string;
  readonly severity: 'info' | 'warning';
  readonly sourceKind: string;
  readonly sourceId: string;
}

export interface AgentTaskWaitDelivery {
  readonly taskId: string;
  readonly status: AgentTaskStatus;
}

export interface IAgentTaskService {
  readonly _serviceBrand: undefined;

  readonly onDidAppendOutput: Event<AgentTaskOutputChunk>;
  readonly onDidChangeTask: Event<AgentTaskInfo>;
  readonly taskOutputPhysicalPath?: (taskId: string) => string;

  refresh(taskId: string): void;

  track(handle: ITaskHandle, options: AgentTaskTrackOptions): IAgentTaskEntry;
  registerTask(task: AgentTask, options?: RegisterAgentTaskOptions): string;
  getTask(taskId: string): AgentTaskInfo | undefined;
  outputSizeBytes?(taskId: string): number | undefined;
  list(activeOnly?: boolean, limit?: number): readonly AgentTaskInfo[];
  reconcile(): Promise<readonly AgentTaskInfo[]>;
  persistOutput(taskId: string): void;
  getOutputSnapshot(taskId: string, maxPreviewBytes: number): Promise<AgentTaskOutputSnapshot>;
  readOutput(taskId: string, tail?: number): Promise<string>;
  readOutputTail(taskId: string, maxBytes: number): Promise<AgentTaskOutputTail>;
  readIncrementalOutput(
    taskId: string,
    maxNewBytes?: number,
    oldLines?: number,
  ): Promise<AgentTaskIncrementalOutput | undefined>;
  suppressTerminalNotification(taskId: string): Promise<void>;
  suppressAllTerminalNotifications(): Promise<void>;
  markTasksDeliveredViaWait(tasks: readonly AgentTaskWaitDelivery[]): void;
  detach(taskId: string): AgentTaskInfo | undefined;
  stop(taskId: string, reason?: string): Promise<AgentTaskInfo | undefined>;
  stopByUser(taskId: string): Promise<AgentTaskInfo | undefined>;
  stopAll(reason?: string): Promise<readonly AgentTaskInfo[]>;
  stopAllOnExit(reason: string): Promise<readonly AgentTaskInfo[]>;
  drainWrites(): Promise<void>;
  hasPendingNotifications?(): boolean;
  wait(
    taskId: string,
    timeoutMs?: number,
    signal?: AbortSignal,
  ): Promise<AgentTaskInfo | undefined>;
  waitForForegroundRelease(taskId: string): Promise<ForegroundTaskReleaseReason | undefined>;
}

export const IAgentTaskService = createDecorator<IAgentTaskService>('agentTaskService');
