export type CompactionTriggerMode = 'tokens' | 'turns';

export function compactionSettings(loopControl: unknown) {
  const config = loopControl && typeof loopControl === 'object' && !Array.isArray(loopControl)
    ? (loopControl as Record<string, unknown>)
    : {};
  const mode = config['compaction_trigger_mode'] ?? config['compactionTriggerMode'];
  const turns = config['compaction_trigger_turns'] ?? config['compactionTriggerTurns'];
  const ratio = config['compaction_trigger_ratio'] ?? config['compactionTriggerRatio'];
  const reserved = config['reserved_context_size'] ?? config['reservedContextSize'];
  return {
    mode: mode === 'turns' ? 'turns' as const : 'tokens' as const,
    turns: typeof turns === 'number' && Number.isSafeInteger(turns) && turns > 0 ? turns : 80,
    ratio: typeof ratio === 'number' && ratio >= 0.5 && ratio <= 0.99 ? ratio : 0.85,
    reserved: typeof reserved === 'number' && Number.isFinite(reserved) && reserved >= 0
      ? Math.floor(reserved)
      : 50_000,
  };
}
