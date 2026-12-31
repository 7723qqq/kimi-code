import type { SessionContextItemSummary } from '@moonshot-ai/app-core/api';

export type CallState = 'success' | 'error' | 'pending';

export interface ContextCall {
  readonly index: number;
  readonly id: string;
  readonly title: string;
  readonly request: SessionContextItemSummary;
  response?: SessionContextItemSummary;
  status: CallState;
}

function argumentTitle(preview: string): string {
  try {
    const args: unknown = JSON.parse(preview);
    if (typeof args === 'object' && args !== null) {
      for (const key of ['description', 'path', 'file_path', 'command', 'pattern', 'query', 'url']) {
        const value = (args as Record<string, unknown>)[key];
        if (typeof value !== 'string' || !value.trim()) continue;
        if (key === 'path' || key === 'file_path') {
          const basename = value.split(/[/\\]/).at(-1);
          if (basename) return basename;
        }
        return value;
      }
    }
  } catch {
    // The outline can end in the middle of a string. Never infer state from its text.
    return preview;
  }
  return preview;
}

/** Associate results before applying any role, search or page constraints. */
export function buildContextTrace(items: readonly SessionContextItemSummary[]): {
  calls: ContextCall[];
  byItem: Map<string, ContextCall>;
} {
  const calls: ContextCall[] = [];
  const byItem = new Map<string, ContextCall>();
  const pending = new Map<string, ContextCall>();
  for (const item of items) {
    const id = item.tool_call_id;
    if (id === undefined) continue;
    if (item.segment === 'tool_call') {
      const call: ContextCall = {
        index: calls.length + 1,
        id,
        title: argumentTitle(item.preview),
        request: item,
        status: 'pending',
      };
      calls.push(call);
      pending.set(id, call);
      byItem.set(item.id, call);
    } else if (item.role === 'tool') {
      const call = pending.get(id);
      if (!call) continue;
      pending.delete(id);
      call.response = item;
      call.status = item.is_error ? 'error' : 'success';
      byItem.set(item.id, call);
    }
  }
  return { calls, byItem };
}
