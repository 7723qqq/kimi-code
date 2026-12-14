import type { AgentContext } from '../../agent/agentContext/agentContext';
import type { TodoItem } from '../todo/todoItem';
import type { IAgentTodoService } from '../todo/todoService';
import { parsePlanToTodos } from './parsePlanToTodos';
import type { PlanData } from './plan';

export type PlanToTodoOutcome =
  | { readonly kind: 'converted'; readonly count: number }
  | {
      readonly kind: 'skipped';
      readonly reason: 'empty-plan' | 'no-structure' | 'existing-todos' | 'no-agent';
    };

export async function tryConvertPlanToTodos(
  planData: PlanData,
  todo: IAgentTodoService,
  agent: AgentContext | undefined,
): Promise<PlanToTodoOutcome> {
  if (agent === undefined) return { kind: 'skipped', reason: 'no-agent' };
  if (planData === null) return { kind: 'skipped', reason: 'empty-plan' };
  if (planData.content.trim() === '') return { kind: 'skipped', reason: 'empty-plan' };

  const items = parsePlanToTodos(planData.content);
  if (items === null || items.length === 0) {
    return { kind: 'skipped', reason: 'no-structure' };
  }

  const replaced =
    typeof todo.replaceIfEmpty === 'function'
      ? await todo.replaceIfEmpty(items)
      : await replaceWhenEmpty(todo, items);
  if (!replaced) {
    return { kind: 'skipped', reason: 'existing-todos' };
  }
  return { kind: 'converted', count: items.length };
}

async function replaceWhenEmpty(
  todo: IAgentTodoService,
  items: readonly TodoItem[],
): Promise<boolean> {
  if (todo.get().length > 0) return false;
  await todo.replace(items);
  return true;
}

export function outcomeSkippedReason(
  outcome: PlanToTodoOutcome,
): 'empty-plan' | 'no-structure' | 'existing-todos' | 'no-agent' | undefined {
  return outcome.kind === 'skipped' ? outcome.reason : undefined;
}
