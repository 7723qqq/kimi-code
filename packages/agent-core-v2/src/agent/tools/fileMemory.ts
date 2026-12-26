import { IGitMemoryService } from '#/features/gitMemory/gitMemoryService';
import type { AgentToolResultData } from '#/agent/toolExecutor/toolResult';

export async function withFileMemory(
  result: AgentToolResultData,
  path: string,
  service: IGitMemoryService | undefined,
): Promise<AgentToolResultData> {
  if (result.isError === true || service === undefined) return result;
  let block: string;
  try {
    block = await service.fileBlock(path);
  } catch {
    return result;
  }
  if (block.length === 0) return result;
  const output = result.output;
  if (typeof output === 'string') {
    return { ...result, output: `${output}\n${block}` };
  }
  return { ...result, output: [...output, { type: 'text', text: `\n${block}` }] };
}
