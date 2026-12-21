import type { CodeAction, HardRule } from '../types';

const VALID_CODE_ACTIONS: ReadonlySet<string> = new Set<CodeAction>([
  'block_write',
  'block_recall',
  'pin',
  'supersede',
  'block_embed',
]);

function isCodeAction(value: unknown): value is CodeAction {
  return typeof value === 'string' && VALID_CODE_ACTIONS.has(value);
}

export function toHardRule(value: unknown): HardRule | undefined {
  if (typeof value !== 'object' || value === null) return undefined;
  const record = value as Record<string, unknown>;
  const id = record['id'];
  const pattern = record['pattern'];
  const action = record['action'];
  if (typeof id !== 'string' || typeof pattern !== 'string') return undefined;
  if (!isCodeAction(action)) return undefined;
  const scope = record['scope'];
  const reason = record['reason'];
  return {
    id,
    pattern,
    regex: record['regex'] === true,
    action,
    scope: scope === 'recall' || scope === 'atom' ? scope : 'note',
    reason: typeof reason === 'string' ? reason : id,
  };
}
