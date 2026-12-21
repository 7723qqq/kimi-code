import { createHash } from 'node:crypto';

import { extractText, type Message } from '@moonshot-ai/core/llm/message';

import type {
  EliminatedHypothesis,
  FactCard,
  OpenFacts,
  ReturnReceipt,
  VerifiedChangeEntry,
} from './types';

export const DEFAULT_MAX_PINNED_TOKENS = 8_000;
const CHARS_PER_TOKEN_EST = 4;





export function isPinnedControlMessage(message: {
  readonly role: string;
  readonly toolCallId?: string;
  readonly content: readonly { readonly type: string; readonly text?: string }[];
  readonly attributes?: Readonly<Record<string, unknown>>;
}): boolean {
  if (message.attributes?.['source'] === 'completion_guard') return true;
  if (message.attributes?.['pinned'] === true) return true;
  if (message.role === 'tool' && message.toolCallId?.startsWith('cg_verify_') === true) {
    return true;
  }
  const text = message.content
    .filter((p) => p.type === 'text' && typeof p.text === 'string')
    .map((p) => p.text!)
    .join('\n');
  if (text.includes('<completion_ledger') || text.includes('[Host verification executed:')) {
    return true;
  }
  return false;
}

export function buildDeterministicTriedFingerprint(steps: readonly string[]): string {
  const joined = steps
    .map((s) => s.replaceAll(/\s+/g, ' ').trim())
    .filter(Boolean)
    .slice(0, 4)
    .join(' -> ');
  return joined.length > 0 ? joined.slice(0, 180) : 'attempt';
}

export function invalidateStaleHypotheses(
  card: FactCard,
  mutatedPaths: ReadonlySet<string>,
): FactCard {
  if (mutatedPaths.size === 0 || card.eliminatedHypotheses.length === 0) return card;
  const normMutated = [...mutatedPaths].map((p) => p.replaceAll('\\', '/').toLowerCase());
  let changed = false;
  const next = card.eliminatedHypotheses.map((h) => {
    if (h.status === 'stale_hint') return h;
    const deps = h.dependsOnPaths ?? [h.target];
    const hit = deps.some((d) => {
      const nd = d.replaceAll('\\', '/').toLowerCase();
      return normMutated.some((m) => m === nd || m.endsWith(`/${nd}`) || nd.endsWith(`/${m}`));
    });
    if (!hit) return h;
    changed = true;
    return { ...h, status: 'stale_hint' as const };
  });
  return changed ? { ...card, eliminatedHypotheses: next } : card;
}

export function buildFactCard(params: {
  readonly epochId: string;
  readonly stepRange: readonly [number, number];
  readonly receipts: readonly ReturnReceipt[];
  readonly openFacts: OpenFacts;
  readonly wireLines?: readonly [number, number];
  readonly createdAtMutationEpoch?: number;
  readonly establishedConstraints?: readonly string[];
}): FactCard {
  const verifiedPaths = new Set<string>();
  const editedPaths = new Map<string, { summary: string; diffStats: string; symbols: string[] }>();
  const symbolsByPath = new Map<string, string[]>();
  const spillRefs = new Set<string>();
  const eliminated: EliminatedHypothesis[] = [];
  const seenEliminated = new Set<string>();
  let verifyCmdHash = '';

  for (const r of params.receipts) {
    if (r.kind === 'read') {
      if (r.symbols.length > 0) symbolsByPath.set(r.path, r.symbols.slice(0, 6));
    } else if (r.kind === 'edit') {
      if (!r.isError) {
        const diffStats = r.diffStats ?? `delta=${r.linesDelta >= 0 ? '+' : ''}${r.linesDelta}L`;
        const symbols = symbolsByPath.get(r.path) ?? [];
        const symSuffix = symbols.length > 0 ? ` [${symbols.slice(0, 3).join(',')}]` : '';
        editedPaths.set(r.path, {
          summary: `${diffStats}${symSuffix}`,
          diffStats,
          symbols,
        });
      } else if (r.errorSig !== undefined) {
        const key = `${r.path}:${r.errorSig}`;
        if (!seenEliminated.has(key)) {
          seenEliminated.add(key);
          eliminated.push({
            target: r.path,
            tried: buildDeterministicTriedFingerprint([`edit ${r.path} @ step ${r.step}`]),
            errorSig: r.errorSig.slice(0, 120),
            dependsOnPaths: [r.path],
            status: 'active',
          });
        }
      }
    } else if (r.kind === 'verify') {
      if (r.spillRef !== undefined) spillRefs.add(r.spillRef);
      verifyCmdHash = createHash('sha256').update(r.cmd).digest('hex').slice(0, 8);
      if (r.exitCode === 0) {
        for (const path of editedPaths.keys()) verifiedPaths.add(path);
      } else {
        for (const fail of r.failedItems.slice(0, 4)) {
          const target = fail.file ?? fail.id;
          const key = `${target}:${fail.canonicalErrorSig ?? fail.signature}`;
          if (!seenEliminated.has(key)) {
            seenEliminated.add(key);
            eliminated.push({
              target,
              tried: buildDeterministicTriedFingerprint([
                `ran "${r.cmd}" @ step ${r.step}`,
                `failed with ${fail.signature.slice(0, 60)}`,
              ]),
              errorSig: (fail.signature ?? '').slice(0, 120),
              dependsOnPaths: fail.file !== undefined ? [fail.file] : [target],
              status: 'active',
            });
          }
        }
      }
    }
  }

  const verifiedChanges: VerifiedChangeEntry[] = [];
  for (const path of verifiedPaths) {
    const info = editedPaths.get(path);
    verifiedChanges.push({
      path,
      summary: info?.summary ?? 'verified',
      verifyExit: 0,
      symbols: info?.symbols,
      diffStats: info?.diffStats,
      verifyCmdHash: verifyCmdHash || undefined,
    });
  }

  return {
    epochId: params.epochId,
    stepRange: params.stepRange,
    createdAtMutationEpoch: params.createdAtMutationEpoch,
    backRef: {
      wireLines: params.wireLines,
      spillRefs: [...spillRefs],
    },
    verifiedChanges,
    eliminatedHypotheses: eliminated.slice(0, 8),
    establishedConstraints: params.establishedConstraints?.slice(0, 8),
    openFacts: params.openFacts,
  };
}

export function formatFactCard(
  card: FactCard,
  options?: { readonly compactVerified?: boolean; readonly dropStaleHints?: boolean },
): string {
  const lines: string[] = [
    `<fact_card epoch="${card.epochId}" steps="${card.stepRange[0]}-${card.stepRange[1]}">`,
  ];
  if (card.establishedConstraints !== undefined && card.establishedConstraints.length > 0) {
    lines.push(`constraints: ${card.establishedConstraints.slice(0, 8).join(' | ')}`);
  }
  if (card.verifiedChanges.length > 0) {
    if (options?.compactVerified === true) {
      lines.push(`verified: ${card.verifiedChanges.map((c) => c.path).join(', ')}`);
    } else {
      lines.push(
        `verified: ${card.verifiedChanges.map((c) => `${c.path}(${c.summary})`).join(', ')}`,
      );
    }
  }
  const hypotheses =
    options?.dropStaleHints === true
      ? card.eliminatedHypotheses.filter((h) => h.status !== 'stale_hint')
      : card.eliminatedHypotheses;
  if (hypotheses.length > 0) {
    lines.push('eliminated:');
    for (const h of hypotheses) {
      const statusTag = h.status === 'stale_hint' ? ' [stale_hint]' : '';
      lines.push(`  - ${h.target}${statusTag}: ${h.errorSig}`);
    }
  }
  const openParts: string[] = [];
  if (card.openFacts.unverifiedFiles.length > 0) {
    openParts.push(`unverified=${card.openFacts.unverifiedFiles.join(',')}`);
  }
  if (card.openFacts.activeFails.length > 0) {
    openParts.push(`failing=${card.openFacts.activeFails.join(',')}`);
  }
  if (card.openFacts.quarantined.length > 0) {
    openParts.push(`quarantined=${card.openFacts.quarantined.join(',')}`);
  }
  if (openParts.length > 0) {
    lines.push(`open: ${openParts.join(' | ')}`);
  }
  if (card.backRef.wireLines !== undefined) {
    lines.push(`wire_ref: lines ${card.backRef.wireLines[0]}-${card.backRef.wireLines[1]}`);
  }
  if (card.backRef.spillRefs.length > 0) {
    lines.push(`spill_refs: ${card.backRef.spillRefs.join(', ')}`);
  }
  lines.push('</fact_card>');
  return lines.join('\n');
}

function estimateTokens(text: string): number {
  return Math.ceil(text.length / CHARS_PER_TOKEN_EST);
}








export function prependPinnedLedgerToSummary(
  summary: string,
  pinned: {
    readonly remainingCount?: number;
    readonly unverifiedFiles: readonly string[];
    readonly quarantinedIds: readonly string[];
    readonly activeItemLabel?: string;
    readonly goalCheckCmd?: string;
    readonly establishedConstraints?: readonly string[];
    readonly recentFactCards?: readonly FactCard[];
    readonly contextWindowTokens?: number;
    readonly maxPinnedTokens?: number;
  },
): string {
  const windowCap =
    pinned.contextWindowTokens !== undefined && pinned.contextWindowTokens > 0
      ? Math.floor(pinned.contextWindowTokens * 0.1)
      : DEFAULT_MAX_PINNED_TOKENS;
  const maxTokens = Math.max(256, Math.min(pinned.maxPinnedTokens ?? DEFAULT_MAX_PINNED_TOKENS, windowCap));

  const coreLines: string[] = ['## Pinned Execution State (Authoritative — Do Not Drop)'];
  if (pinned.remainingCount !== undefined) {
    coreLines.push(`- Remaining red items: ${pinned.remainingCount}`);
  }
  if (pinned.goalCheckCmd !== undefined && pinned.goalCheckCmd.trim().length > 0) {
    coreLines.push(`- Verification command: \`${pinned.goalCheckCmd.trim()}\``);
  }
  if (pinned.establishedConstraints !== undefined && pinned.establishedConstraints.length > 0) {
    coreLines.push(`- Constraints: ${pinned.establishedConstraints.slice(0, 8).join(' | ')}`);
  }
  if (pinned.unverifiedFiles.length > 0) {
    coreLines.push(`- Unverified files: ${pinned.unverifiedFiles.join(', ')}`);
  }
  if (pinned.activeItemLabel !== undefined) {
    coreLines.push(`- Active item: ${pinned.activeItemLabel}`);
  }
  if (pinned.quarantinedIds.length > 0) {
    coreLines.push(`- Quarantined items: ${pinned.quarantinedIds.join(', ')}`);
  }

  const cards = pinned.recentFactCards ?? [];
  const renderWithCards = (
    subset: readonly FactCard[],
    cardOpts?: { readonly compactVerified?: boolean; readonly dropStaleHints?: boolean },
  ): string[] => [...coreLines, ...subset.map((c) => formatFactCard(c, cardOpts))];

  let headerLines = renderWithCards(cards);
  if (estimateTokens(headerLines.join('\n')) > maxTokens && cards.length > 0) {
    headerLines = renderWithCards(cards, { compactVerified: true, dropStaleHints: true });
  }
  if (estimateTokens(headerLines.join('\n')) > maxTokens && cards.length > 1) {
    const kept = cards.slice(-1);
    const droppedCount = cards.length - kept.length;
    headerLines = [
      ...coreLines,
      `- (${droppedCount} older fact_card(s) omitted under pinned token cap; consult spill/wire refs)`,
      ...kept.map((c) => formatFactCard(c, { compactVerified: true, dropStaleHints: true })),
    ];
  }
  if (estimateTokens(headerLines.join('\n')) > maxTokens) {
    headerLines = coreLines;
  }

  if (headerLines.length === 1) return summary;
  return `${headerLines.join('\n')}\n\n${summary}`;
}

export function extractMessageTextForPinnedCheck(message: Message): string {
  return extractText(message);
}
