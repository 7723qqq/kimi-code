import { renderPrompt } from '#/_base/utils/render-prompt';

import compactionInstructionTemplate from './compaction-instruction.md?raw';
import type { CompactionSource } from './types';

export interface CompactionInstructionInput {
  readonly customInstruction?: string;
  readonly source?: CompactionSource;
}

export function renderCompactionInstruction(input: CompactionInstructionInput): string {
  const customInstruction = input.customInstruction?.trim() ?? '';
  const compactionReason =
    input.source === 'manual'
      ? 'The user requested context compaction.'
      : 'You are about to run out of context.';
  return renderPrompt(compactionInstructionTemplate, {
    compaction_reason: compactionReason,
    custom_instruction_block:
      customInstruction.length > 0 ? `\nOptional user instruction:\n${customInstruction}\n` : '',
  }).trimEnd();
}
