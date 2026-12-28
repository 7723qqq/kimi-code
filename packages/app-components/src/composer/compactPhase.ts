export type CompactPhase = 'idle' | 'queued' | 'compacting';

type PendingCompactionPhase = { readonly promptId?: string } | null | undefined;
type QueuedCompactPhase = readonly { readonly kind?: string }[] | undefined;

export function resolveCompactPhase(
  compaction: { status?: string } | null | undefined,
  pendingCompaction: PendingCompactionPhase | QueuedCompactPhase,
): CompactPhase {
  if (compaction?.status === 'running') return 'compacting';
  if (Array.isArray(pendingCompaction)) {
    const queued = pendingCompaction as readonly { readonly kind?: string }[];
    return queued.some((item) => item.kind === 'compact') ? 'queued' : 'idle';
  }
  if (pendingCompaction !== undefined && pendingCompaction !== null) return 'queued';
  return 'idle';
}
