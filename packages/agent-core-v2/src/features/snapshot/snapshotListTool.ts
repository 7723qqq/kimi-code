import { toInputJsonSchema } from '#/tool/input-schema';
import { RepoMutations } from '#/tool/toolContract';
import { ToolAccesses } from '#/tool/toolContract';

import type { ToolExecuteContext, ToolPrepareContext, ToolPreparation, ToolReturn } from '@moonshot-ai/core/tool/types';
import type { AgentToolContext, AgentToolFields } from '#/agent/toolExecutor/toolExecutor';
import { toolResultToReturn, type AgentToolPrepared } from '#/agent/toolExecutor/toolPrepared';
import { ISnapshotService, type SnapshotRecord } from './snapshot';
import DESCRIPTION from './snapshot-list.md?raw';
import {
  ISnapshotListTool,
  SNAPSHOT_LIST_TOOL_NAME,
  SnapshotListInputSchema,
  type SnapshotListInput,
} from './snapshotList';

const HASH_PREFIX = 12;

export const SNAPSHOT_LIST_EMPTY_OUTPUT = 'No recorded versions of';

function ownerOf(record: SnapshotRecord): string {
  const parts: string[] = [];
  if (record.sessionId !== undefined) parts.push(`session=${record.sessionId}`);
  if (record.agentId !== undefined) parts.push(`agent=${record.agentId}`);
  return parts.join(' ');
}

function contentOf(record: SnapshotRecord): string {
  if (record.hash === '')
    return record.skipped === undefined ? 'no content' : `skipped:${record.skipped}`;
  return record.hash.slice(0, HASH_PREFIX);
}

export function formatSnapshotVersion(record: SnapshotRecord, index: number): string {
  const owner = ownerOf(record);
  const head = `${index + 1}. ${record.at}  ${record.tool}  ${record.size} B  ${contentOf(record)}`;
  return owner === '' ? head : `${head}  ${owner}`;
}

export class SnapshotListTool implements ISnapshotListTool {
  declare readonly _serviceBrand: undefined;
  readonly name = SNAPSHOT_LIST_TOOL_NAME;
  readonly repoMutation = RepoMutations.none;
  readonly description: string = DESCRIPTION;
  readonly parameters: Record<string, unknown> = toInputJsonSchema(SnapshotListInputSchema);

  constructor(@ISnapshotService private readonly snapshot: ISnapshotService) {}

  prepare({ args: _args }: ToolPrepareContext<SnapshotListInput>): ToolPreparation<AgentToolPrepared> {
    return {
      type: 'execute',
      prepared: {
        description: 'Listing the recorded versions of a file',
        accesses: ToolAccesses.none(),
        approvalRule: this.name
      },
    };
  }

  async execute({
    args,
  }: ToolExecuteContext<SnapshotListInput, AgentToolContext, AgentToolFields, AgentToolPrepared>): Promise<ToolReturn> {
    const path = args.path;
    const result = await (async () => {
      const records = await this.snapshot.list(path);
      if (records.length === 0) {
        return { isError: true, output: `${SNAPSHOT_LIST_EMPTY_OUTPUT} ${path}.` };
      }
      const lines = [
        `${records.length} recorded version(s) of ${path}, newest first`,
        ...records.map(formatSnapshotVersion),
      ];
      return { output: lines.join('\n') };
    })();
    return toolResultToReturn(result, this.name);
  }
}
