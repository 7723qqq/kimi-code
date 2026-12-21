import type { ContextMessage } from '#/agent/contextMemory/types';

export interface ReminderCadenceDisclosure {
  readonly turnsSinceFull: number;
}

interface ReminderCadenceInput extends ReminderCadenceDisclosure {
  readonly history: readonly ContextMessage[];
  readonly lastInjectedAt: number | null;
  readonly sparseAfterTurns: number;
  readonly fullAfterTurns: number;
  readonly refreshOnUserMessage: 'any' | 'after_assistant';
}

export function resolveReminderCadence(input: ReminderCadenceInput): ReminderCadenceDisclosure & {
  readonly variant: 'full' | 'sparse' | null;
} {
  const { history, lastInjectedAt } = input;
  if (lastInjectedAt === null) return { variant: 'full', turnsSinceFull: 0 };
  let newTurns = 0;
  for (let i = lastInjectedAt + 1; i < history.length; i++) {
    const message = history[i];
    if (message?.role === 'assistant' && (message.toolCalls?.length ?? 0) === 0) newTurns += 1;
    if (
      message?.role === 'user' &&
      message.origin?.kind !== 'injection' &&
      (input.refreshOnUserMessage === 'any' || newTurns > 0)
    ) {
      return { variant: 'full', turnsSinceFull: 0 };
    }
  }
  const turnsSinceFull = input.turnsSinceFull + newTurns;
  if (turnsSinceFull >= input.fullAfterTurns) return { variant: 'full', turnsSinceFull: 0 };
  return { variant: newTurns >= input.sparseAfterTurns ? 'sparse' : null, turnsSinceFull };
}
