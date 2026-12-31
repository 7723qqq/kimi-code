export interface ActivityRecord {
  id: string;
  text: string;
  time: string;
}

interface Entry {
  readonly type: string;
  readonly item_id: string;
  readonly created_at: string;
  readonly name?: string;
  readonly input?: unknown;
}

function activityLabel(item: Entry, thinking: string): string | undefined {
  if (item.type === 'reasoning') return thinking;
  if (item.type !== 'tool_call') return undefined;
  const input = item.input;
  if (typeof input === 'object' && input !== null && 'description' in input &&
      typeof input.description === 'string' && input.description.trim()) {
    return input.description.trim();
  }
  return item.name;
}

export function activityTimeline(
  turns: readonly { readonly items: readonly Entry[] }[],
  thinking: string,
  clock: (at: string) => string,
  frozen: readonly ActivityRecord[] | null,
): { events: ActivityRecord[]; pending: number } {
  const events: ActivityRecord[] = [];
  const anchor = frozen?.[0]?.id;
  let pending = 0;
  for (let i = turns.length - 1; i >= 0; i--) {
    const turn = turns[i];
    if (turn === undefined) throw new TypeError(`Missing activity turn at index ${i}`);
    const items = turn.items;
    for (let j = items.length - 1; j >= 0; j--) {
      const item = items[j];
      if (item === undefined) throw new TypeError(`Missing activity item at index ${j}`);
      const text = activityLabel(item, thinking);
      if (!text) continue;
      if (frozen !== null) {
        if (item.item_id === anchor) return { events, pending };
        pending++;
      } else {
        events.push({ id: item.item_id, text, time: clock(item.created_at) });
        if (events.length === 60) return { events, pending };
      }
    }
  }
  return { events, pending };
}
