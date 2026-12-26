import { createDecorator, type ServiceIdentifier } from '#/_base/di/instantiation';
import type { AgentToolResultData } from '#/agent/toolExecutor/toolResult';

export interface ToolResultTruncationInput<T extends AgentToolResultData = AgentToolResultData> {
  readonly toolName: string;
  readonly toolCallId: string;
  readonly result: T;
  readonly filePath?: string;
}

export interface IAgentToolResultTruncationService {
  readonly _serviceBrand: undefined;

  truncateForModel<T extends AgentToolResultData>(input: ToolResultTruncationInput<T>): Promise<T>;

  isSpillFilePath(path: string): boolean;

  isWireJournalPath(path: string): boolean;
}

const FILE_PATH_ARG_KEYS = ['path', 'file_path', 'filePath', 'target_file', 'targetFile', 'file'] as const;

export function extractToolResultFilePath(args: unknown): string | undefined {
  if (typeof args !== 'object' || args === null || Array.isArray(args)) return undefined;
  const record = args as Record<string, unknown>;
  for (const key of FILE_PATH_ARG_KEYS) {
    const value = record[key];
    if (typeof value === 'string' && value.trim().length > 0) return value.trim();
  }
  const patch = record['patch'];
  if (typeof patch === 'string') {
    const match = /\*\*\*\s+(?:Update|Add|Delete)\s+File:\s*(.+)/.exec(patch);
    if (match?.[1] !== undefined) return match[1].trim();
  }
  return undefined;
}

export const IAgentToolResultTruncationService: ServiceIdentifier<IAgentToolResultTruncationService> =
  createDecorator<IAgentToolResultTruncationService>('agentToolResultTruncationService');
