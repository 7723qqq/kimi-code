import type {
  ConversationItem,
  ConversationMessage,
  ConversationTurnHeader,
  TurnsFailedMessage,
  TurnsMessage,
} from '../../protocol/conversation';
import type {
  DebugConversationItem,
  DebugConversationTurn,
  ModelContextItem,
  ModelContextSnapshot,
} from './modelContext';

type Unframed<T> = T extends unknown
  ? Omit<T, 'session_id' | 'agent_id' | 'event_created_at'>
  : never;

export type ConversationEvent = Unframed<
  Exclude<ConversationMessage, TurnsMessage | TurnsFailedMessage>
>;

export type ModelContextEvent =
  | { readonly type: 'item.ended'; readonly turn_id: string; readonly item: ModelContextItem }
  | ({ readonly type: 'model_context.snapshot' } & ModelContextSnapshot);

export type FeedEvent = ConversationEvent | ModelContextEvent;

export function isModelContextEvent(event: FeedEvent): event is ModelContextEvent {
  return (
    event.type === 'model_context.snapshot' ||
    (event.type === 'item.ended' && event.item.type === 'model_context')
  );
}

export const CONVERSATION_PAGE_BYTES = 1024 * 1024;
export const CONVERSATION_PAGE_ENVELOPE_BYTES = 4 * 1024;

export function headerOf(turn: DebugConversationTurn): ConversationTurnHeader {
  const { items: _items, ...header } = turn;
  return header;
}

export function turnBytes(turn: DebugConversationTurn): number {
  return Buffer.byteLength(JSON.stringify(turn)) + 1;
}

export function changedFields<T extends object>(before: T, after: T): Partial<T> {
  const set: Partial<T> = {};
  for (const key of Object.keys(after) as (keyof T)[]) {
    if (after[key] !== undefined && !sameJson(before[key], after[key])) set[key] = after[key];
  }
  return set;
}

export function sameJson(a: unknown, b: unknown): boolean {
  if (Object.is(a, b)) return true;
  return canonicalJson(a) === canonicalJson(b);
}

function canonicalJson(value: unknown): string | undefined {
  return JSON.stringify(value, (_key, field: unknown) =>
    field !== null && typeof field === 'object' && !Array.isArray(field)
      ? Object.fromEntries(
          Object.entries(field).toSorted(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)),
        )
      : field,
  );
}

export async function sliceConversationPage<T extends DebugConversationTurn>(
  turns: readonly T[],
  before: number | undefined,
  limit: number,
  prepareTurn: (turn: T) => Promise<T>,
): Promise<{ turns: T[]; has_more: boolean }> {
  const end =
    before === undefined ? turns.length : turns.findIndex((turn) => turn.ordinal >= before);
  const stop = end === -1 ? turns.length : end;
  const start = Math.max(0, stop - limit);
  const selected = turns.slice(start, stop);
  const page: T[] = [];
  let bytes = 0;
  for (const rawTurn of selected.toReversed()) {
    const remaining = CONVERSATION_PAGE_BYTES - CONVERSATION_PAGE_ENVELOPE_BYTES - bytes;
    if (page.length > 0 && turnBytes(rawTurn) > remaining) break;
    const loaded = await prepareTurn(rawTurn);
    const size = turnBytes(loaded);
    if (page.length > 0 && size > remaining) break;
    bytes += size;
    page.unshift(loaded);
  }
  return { turns: page, has_more: start > 0 || page.length < selected.length };
}

export function emitItemChange(
  emit: (event: FeedEvent) => void,
  turnId: string,
  before: ConversationItem | undefined,
  after: ConversationItem,
): void {
  if (after.status === 'ended') {
    if (before?.status !== 'ended') {
      emit({ type: 'item.ended', turn_id: turnId, item: after });
      return;
    }
    if (!sameJson(before, after)) {
      if (sameJson({ ...before, debug: undefined }, { ...after, debug: undefined })) {
        emit({ type: 'item.updated', turn_id: turnId, item_id: after.item_id, set: { debug: after.debug } });
      } else {
        emit({ type: 'item.ended', turn_id: turnId, item: after });
      }
    }
    return;
  }
  if (before === undefined) {
    emit({ type: 'item.started', turn_id: turnId, item: after });
    return;
  }
  if (before.type !== 'tool_call' || after.type !== 'tool_call') return;
  const set = changedFields(before, after);
  if (Object.keys(set).length > 0) {
    emit({ type: 'item.updated', turn_id: turnId, item_id: after.item_id, set });
  }
}

export function emitTurnUpdates(
  emit: (event: FeedEvent) => void,
  previous: ConversationTurnHeader,
  header: ConversationTurnHeader,
): void {
  const earlier = new Map(previous.steps.map((step) => [step.index, step]));
  const steps = header.steps.filter((step) => !sameJson(earlier.get(step.index), step));
  for (const step of steps) {
    emit({ type: 'turn.updated', turn_id: header.turn_id, step, retry: header.retry });
  }
  if (
    steps.length === 0 &&
    header.status === 'running' &&
    !sameJson(previous.retry, header.retry)
  ) {
    emit({ type: 'turn.updated', turn_id: header.turn_id, retry: header.retry });
  }
}

export function diffConversationTurns(
  sentById: Map<string, DebugConversationTurn>,
  next: readonly DebugConversationTurn[],
  emit: (event: FeedEvent) => void,
  opts?: {
    onRemoved?: (gone: ReadonlySet<string>) => void;
    resolveEarlierItem?: (
      old: ConversationItem | undefined,
      itemId: string,
    ) => ConversationItem | undefined;
    resolveCurrentItem?: (item: ConversationItem) => ConversationItem;
    onTurnSettled?: (turn: DebugConversationTurn) => void;
  },
): void {
  const changed: [DebugConversationTurn | undefined, DebugConversationTurn][] = [];
  let matched = 0;
  for (const turn of next) {
    const before = sentById.get(turn.turn_id);
    if (before !== undefined) matched += 1;
    if (before !== turn) changed.push([before, turn]);
  }

  if (sentById.size > matched) {
    const nextIds = new Set(next.map((turn) => turn.turn_id));
    const removed: string[] = [];
    for (const id of sentById.keys()) {
      if (!nextIds.has(id)) removed.push(id);
    }
    const gone = new Set(removed);
    for (const id of removed) sentById.delete(id);
    opts?.onRemoved?.(gone);
    emit({ type: 'turns.removed', turn_ids: removed });
  }

  for (const [before, turn] of changed) {
    sentById.set(turn.turn_id, turn);
    const header = headerOf(turn);
    const previousHeader = before === undefined ? undefined : headerOf(before);
    if (
      previousHeader === undefined ||
      (previousHeader.status === 'ended' && header.status === 'running')
    ) {
      emit({ type: 'turn.started', turn: header });
    }
    const previousItems = new Map<string, DebugConversationItem>(
      before?.items.map((item) => [item.item_id, item]),
    );
    const keptItems = new Set(turn.items.map((item) => item.item_id));
    for (const itemId of previousItems.keys()) {
      if (!keptItems.has(itemId)) {
        emit({ type: 'item.removed', turn_id: turn.turn_id, item_id: itemId });
      }
    }
    for (const rawItem of turn.items) {
      const old = previousItems.get(rawItem.item_id);
      if (old === rawItem) continue;
      if (rawItem.type === 'model_context') {
        if (old === undefined) emit({ type: 'item.ended', turn_id: turn.turn_id, item: rawItem });
        continue;
      }
      const prev = old?.type === 'model_context' ? undefined : old;
      const earlier = opts?.resolveEarlierItem
        ? opts.resolveEarlierItem(prev, rawItem.item_id)
        : prev;
      const current = opts?.resolveCurrentItem ? opts.resolveCurrentItem(rawItem) : rawItem;
      if (earlier !== undefined && sameJson(earlier, current)) continue;
      emitItemChange(emit, turn.turn_id, earlier, current);
    }
    opts?.onTurnSettled?.(turn);
    if (previousHeader !== undefined) emitTurnUpdates(emit, previousHeader, header);
    if (
      header.status === 'ended' &&
      (previousHeader?.status !== 'ended' || !sameJson(previousHeader, header))
    ) {
      emit({ type: 'turn.ended', turn: header });
    }
  }
}
