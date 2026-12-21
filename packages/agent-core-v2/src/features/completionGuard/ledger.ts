import type { GoalCheckResult } from './types';

export const LEDGER_ITEM_STATUSES = {
  PENDING: 'pending',
  ACTIVE: 'active',
  DONE: 'done',
  CANDIDATE_DONE: 'candidate_done',
  VERIFIED_DONE: 'verified_done',
  NEEDS_HUMAN: 'needs_human',
  BLOCKED_BY: 'blocked_by',
  QUARANTINED: 'quarantined',
} as const;

export type LedgerItemStatus =
  (typeof LEDGER_ITEM_STATUSES)[keyof typeof LEDGER_ITEM_STATUSES];

export interface ReviewEvidence {
  readonly file: string;
  readonly lineRange: string;
  readonly symbol: string;
  readonly verdict: string;
  readonly evidenceQuote: string;
}

export interface LedgerItem {
  readonly id: string;
  readonly label: string;
  readonly status: LedgerItemStatus;
  readonly attempts: number;
  readonly lastReason: string | undefined;
  readonly blockedBy?: string;
  readonly reviewEvidence?: ReviewEvidence;
}

export interface ExecutionLedgerSnapshot {
  readonly items: readonly LedgerItem[];
  readonly activeItemId: string | undefined;
  readonly remainingCount: number | undefined;
  readonly unverifiedFiles: readonly string[];
  readonly unverifiedLines: number;
  readonly lastVerifyExit: number | undefined;
  readonly lastGoalObjective: string | undefined;
  readonly updatedAt: string;
}

function normalizeItemId(raw: string): string {
  return raw
    .trim()
    .replace(/\(\d+\)\s*$/, '')
    .trim()
    .toLowerCase();
}

   
                                                                                                             
   
export function parseGoalCheckItems(goalCheck: GoalCheckResult | undefined): string[] {
  if (goalCheck === undefined) return [];
  const text = `${goalCheck.stdoutTail}\n${goalCheck.stderrTail}`;
  const found: string[] = [];
  const seen = new Set<string>();

  const push = (raw: string): void => {
    const cleaned = raw.trim().replace(/[。；;,.]+$/, '');
    if (cleaned.length === 0) return;
    const id = normalizeItemId(cleaned);
    if (id.length === 0 || seen.has(id)) return;
    seen.add(id);
    found.push(cleaned);
  };

  for (const line of text.split(/\r?\n/)) {
    const inline = /^\s*(?:unported|remaining|pending|missing)\s*[:：]\s*(.+)$/i.exec(line);
    if (inline?.[1] !== undefined) {
      for (const token of inline[1].split(/[,，;；]+/)) {
        push(token);
      }
      continue;
    }
    const bullet = /^\s*[-*]\s*([^:\n]{1,80}):\s*(?:unported|FAIL|missing|error)\b/i.exec(line);
    if (bullet?.[1] !== undefined) {
      push(bullet[1]);
    }
  }
  return found;
}

   
                                                                                   
                                                                               
                                                                   
   
export class ExecutionLedger {
  private readonly items = new Map<string, LedgerItem>();
  private activeItemId: string | undefined;
  private remainingCount: number | undefined;
  private unverifiedFiles: string[] = [];
  private unverifiedLines = 0;
  private lastVerifyExit: number | undefined;
  private lastGoalObjective: string | undefined;

  syncFromGoalCheck(
    goalCheck: GoalCheckResult | undefined,
    work: {
      readonly unverifiedFiles: readonly string[];
      readonly unverifiedLines: number;
      readonly lastVerifyExit: number | undefined;
      readonly goalObjective?: string;
    },
  ): void {
    this.unverifiedFiles = [...work.unverifiedFiles];
    this.unverifiedLines = work.unverifiedLines;
    this.lastVerifyExit = work.lastVerifyExit;
    if (work.goalObjective !== undefined && work.goalObjective.trim().length > 0) {
      this.lastGoalObjective = work.goalObjective.trim();
    }
    if (goalCheck === undefined) return;
    if (goalCheck.redCount !== undefined) {
      this.remainingCount = goalCheck.redCount;
    }

    const parsedLabels = parseGoalCheckItems(goalCheck);
    if (parsedLabels.length === 0) {
      if (goalCheck.ok && (goalCheck.redCount === undefined || goalCheck.redCount === 0)) {
        for (const [id, item] of this.items) {
          if (item.status !== 'done') {
            this.items.set(id, { ...item, status: 'done' });
          }
        }
        this.activeItemId = undefined;
      }
      return;
    }

    const liveIds = new Set<string>();
    for (const label of parsedLabels) {
      const id = normalizeItemId(label);
      liveIds.add(id);
      const existing = this.items.get(id);
      if (existing === undefined) {
        this.items.set(id, {
          id,
          label,
          status: 'pending',
          attempts: 0,
          lastReason: undefined,
        });
      } else if (existing.status === 'done') {
        this.items.set(id, { ...existing, label, status: 'pending' });
      } else {
        this.items.set(id, { ...existing, label });
      }
    }

    for (const [id, item] of this.items) {
      if (!liveIds.has(id) && item.status !== 'done') {
        this.items.set(id, { ...item, status: 'done' });
      }
    }

    this.selectNextActive();
  }

  recordAttempt(
    itemIdOrLabel: string | undefined,
    maxAttemptsPerItem: number,
    reason?: string,
  ): { readonly quarantined: LedgerItem | undefined; readonly nextActive: LedgerItem | undefined } {
    const id =
      itemIdOrLabel !== undefined ? normalizeItemId(itemIdOrLabel) : this.activeItemId;
    if (id === undefined) {
      return { quarantined: undefined, nextActive: this.activeItem() };
    }
    const existing = this.items.get(id);
    if (existing === undefined) {
      return { quarantined: undefined, nextActive: this.activeItem() };
    }
    const attempts = existing.attempts + 1;
    const shouldQuarantine = attempts >= maxAttemptsPerItem && this.hasOtherPending(id);
    const updated: LedgerItem = {
      ...existing,
      attempts,
      lastReason: reason ?? existing.lastReason,
      status: shouldQuarantine ? 'quarantined' : 'active',
    };
    this.items.set(id, updated);
    if (shouldQuarantine) {
      this.activeItemId = undefined;
      this.selectNextActive();
      return { quarantined: updated, nextActive: this.activeItem() };
    }
    this.activeItemId = id;
    return { quarantined: undefined, nextActive: updated };
  }

  private hasOtherPending(excludeId: string): boolean {
    for (const [id, item] of this.items) {
      if (id !== excludeId && (item.status === 'pending' || item.status === 'active')) {
        return true;
      }
    }
    return false;
  }

  private selectNextActive(): void {
    const current = this.activeItemId !== undefined ? this.items.get(this.activeItemId) : undefined;
    if (current !== undefined && (current.status === 'active' || current.status === 'pending')) {
      return;
    }
    for (const [id, item] of this.items) {
      if (item.status === 'pending' || item.status === 'active') {
        this.activeItemId = id;
        if (item.status === 'pending') {
          this.items.set(id, { ...item, status: 'active' });
        }
        return;
      }
    }
    this.activeItemId = undefined;
  }

  activeItem(): LedgerItem | undefined {
    this.selectNextActive();
    return this.activeItemId !== undefined ? this.items.get(this.activeItemId) : undefined;
  }

  quarantinedItems(): LedgerItem[] {
    return [...this.items.values()].filter((i) => i.status === 'quarantined');
  }

  doneCount(): number {
    let count = 0;
    for (const item of this.items.values()) {
      if (item.status === 'done' || item.status === 'verified_done') count += 1;
    }
    return count;
  }

  registerItem(idOrLabel: string, label = idOrLabel): LedgerItem {
    const id = normalizeItemId(idOrLabel);
    const existing = this.items.get(id);
    if (existing !== undefined) return existing;
    const item: LedgerItem = {
      id,
      label,
      status: LEDGER_ITEM_STATUSES.PENDING,
      attempts: 0,
      lastReason: undefined,
    };
    this.items.set(id, item);
    return item;
  }

  markCandidateDone(itemIdOrLabel: string): LedgerItem | undefined {
    const id = normalizeItemId(itemIdOrLabel);
    const existing = this.items.get(id);
    if (existing === undefined) return undefined;
    const updated: LedgerItem = {
      ...existing,
      status: LEDGER_ITEM_STATUSES.CANDIDATE_DONE,
    };
    this.items.set(id, updated);
    if (this.activeItemId === id) {
      this.activeItemId = undefined;
      this.selectNextActive();
    }
    return updated;
  }

  promoteToVerifiedDone(itemIdOrLabel: string): LedgerItem | undefined {
    const id = normalizeItemId(itemIdOrLabel);
    const existing = this.items.get(id);
    if (existing === undefined) return undefined;
    const updated: LedgerItem = {
      ...existing,
      status: LEDGER_ITEM_STATUSES.VERIFIED_DONE,
    };
    this.items.set(id, updated);
    if (this.activeItemId === id) {
      this.activeItemId = undefined;
      this.selectNextActive();
    }
    return updated;
  }

  markNeedsHuman(
    itemIdOrLabel: string,
    reason: string,
    dependentIds: readonly string[] = [],
  ): { readonly item: LedgerItem | undefined; readonly frozenDependentIds: readonly string[] } {
    const id = normalizeItemId(itemIdOrLabel);
    const existing = this.items.get(id);
    if (existing === undefined) {
      return { item: undefined, frozenDependentIds: [] };
    }
    const updated: LedgerItem = {
      ...existing,
      status: LEDGER_ITEM_STATUSES.NEEDS_HUMAN,
      lastReason: reason,
    };
    this.items.set(id, updated);
    const frozenDependentIds: string[] = [];
    for (const depRaw of dependentIds) {
      const depId = normalizeItemId(depRaw);
      const dep = this.items.get(depId);
      if (dep === undefined) continue;
      if (dep.status === LEDGER_ITEM_STATUSES.DONE || dep.status === LEDGER_ITEM_STATUSES.VERIFIED_DONE) {
        continue;
      }
      this.items.set(depId, {
        ...dep,
        status: LEDGER_ITEM_STATUSES.BLOCKED_BY,
        blockedBy: id,
        lastReason: `Blocked by needs_human item: ${id}`,
      });
      frozenDependentIds.push(depId);
    }
    if (this.activeItemId === id || frozenDependentIds.includes(this.activeItemId ?? '')) {
      this.activeItemId = undefined;
      this.selectNextActive();
    }
    return { item: updated, frozenDependentIds };
  }

  recordReviewEvidence(itemIdOrLabel: string, evidence: ReviewEvidence): LedgerItem | undefined {
    const id = normalizeItemId(itemIdOrLabel);
    const existing = this.items.get(id);
    if (existing === undefined) return undefined;
    const valid =
      evidence.file.trim().length > 0 &&
      evidence.lineRange.trim().length > 0 &&
      evidence.symbol.trim().length > 0 &&
      evidence.verdict.trim().length > 0 &&
      evidence.evidenceQuote.trim().length > 0;
    if (!valid) return undefined;
    const updated: LedgerItem = {
      ...existing,
      reviewEvidence: evidence,
      status: LEDGER_ITEM_STATUSES.VERIFIED_DONE,
    };
    this.items.set(id, updated);
    if (this.activeItemId === id) {
      this.activeItemId = undefined;
      this.selectNextActive();
    }
    return updated;
  }

  canSignOffReviewItem(itemIdOrLabel: string): boolean {
    const id = normalizeItemId(itemIdOrLabel);
    const existing = this.items.get(id);
    return existing?.reviewEvidence !== undefined;
  }

  formatInlineTag(): string {
    const parts: string[] = [];
    if (this.unverifiedFiles.length > 0) {
      const files =
        this.unverifiedFiles.length <= 4
          ? this.unverifiedFiles.join(',')
          : `${this.unverifiedFiles.slice(0, 4).join(',')}+${this.unverifiedFiles.length - 4}`;
      parts.push(`unverified_files=${files}`);
    }
    if (this.unverifiedLines > 0) {
      parts.push(`unverified_lines=${this.unverifiedLines}`);
    }
    if (this.lastVerifyExit !== undefined) {
      parts.push(`last_verify_exit=${this.lastVerifyExit}`);
    }
    if (this.remainingCount !== undefined) {
      parts.push(`remaining=${this.remainingCount}`);
    }
    const active = this.activeItem();
    if (active !== undefined) {
      parts.push(`active=${active.label}(try:${active.attempts})`);
    }
    const quarantined = this.quarantinedItems();
    if (quarantined.length > 0) {
      parts.push(`quarantined=${quarantined.map((q) => q.id).join(',')}`);
    }
    const done = this.doneCount();
    if (done > 0) {
      parts.push(`done=${done}`);
    }
    return parts.length === 0 ? '<completion_ledger />' : `<completion_ledger ${parts.join(' ')} />`;
  }

  exportSnapshot(): ExecutionLedgerSnapshot {
    return {
      items: [...this.items.values()].map((item) => ({ ...item })),
      activeItemId: this.activeItemId,
      remainingCount: this.remainingCount,
      unverifiedFiles: [...this.unverifiedFiles],
      unverifiedLines: this.unverifiedLines,
      lastVerifyExit: this.lastVerifyExit,
      lastGoalObjective: this.lastGoalObjective,
      updatedAt: new Date().toISOString(),
    };
  }

  restoreSnapshot(snapshot: ExecutionLedgerSnapshot): void {
    this.items.clear();
    for (const item of snapshot.items) {
      this.items.set(item.id, { ...item });
    }
    this.activeItemId = snapshot.activeItemId;
    this.remainingCount = snapshot.remainingCount;
    this.unverifiedFiles = [...snapshot.unverifiedFiles];
    this.unverifiedLines = snapshot.unverifiedLines;
    this.lastVerifyExit = snapshot.lastVerifyExit;
    this.lastGoalObjective = snapshot.lastGoalObjective;
  }

  clear(): void {
    this.items.clear();
    this.activeItemId = undefined;
    this.remainingCount = undefined;
    this.unverifiedFiles = [];
    this.unverifiedLines = 0;
    this.lastVerifyExit = undefined;
    this.lastGoalObjective = undefined;
  }
}
