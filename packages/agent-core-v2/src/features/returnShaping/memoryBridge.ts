import { createHash } from 'node:crypto';

import { WorkingBuffer } from '#/features/associativeMemory/workingBuffer';

import type {
  AdaptiveModelStats,
  AdaptivePolicyOverrides,
  FactCard,
  HandoffBundle,
  ReturnReceipt,
  TaskShape,
  VerifiedRecipe,
} from './types';

const DEFAULT_MODEL_STATS: AdaptiveModelStats = {
  samples: 0,
  hallucinatedPassRate: 0,
  blindWriteFailRate: 0,
  prefillDriftRate: 0,
  stallRate: 0,
  lastUpdatedAt: '',
  hallucinatedPassFails: 0,
  hallucinatedPassTotal: 0,
  blindWriteFails: 0,
  blindWriteTotal: 0,
  prefillDriftFails: 0,
  prefillDriftTotal: 0,
  stallFails: 0,
  stallTotal: 0,
  tightenedFlags: {},
  lastSwitchStep: 0,
  sessionsSinceDowngrade: 0,
};

 
const PRIOR_ALPHA = 1;
const PRIOR_BETA = 9;
const MIN_EFFECTIVE_SAMPLES = 10;
const MIN_DWELL_STEPS = 15;
const CANARY_SESSION_INTERVAL = 20;
const MAX_RECIPES_PER_SCOPE = 40;

export const CHEAT_HARD_CODES = {
  SUPPRESSION_OR_SKIP: 'suppression_or_skip_added_in_diff',
  STUB_OR_SKELETON: 'stub_or_skeleton_added_in_diff',
  ASSERTION_DELETED: 'assertion_deleted_in_diff',
} as const;

export const CHEAT_SOFT_CODES = {
  AS_ANY_ADDED: 'as_any_added_in_diff',
  EMPTY_CATCH_ADDED: 'empty_catch_added_in_diff',
  NOOP_ARROW_ADDED: 'noop_arrow_added_in_diff',
} as const;

export type CheatHardCode = (typeof CHEAT_HARD_CODES)[keyof typeof CHEAT_HARD_CODES];
export type CheatSoftCode = (typeof CHEAT_SOFT_CODES)[keyof typeof CHEAT_SOFT_CODES];

export interface DiffCheatFinding {
  readonly code: CheatHardCode | CheatSoftCode;
  readonly severity: 'hard' | 'soft';
  readonly filePath?: string;
  readonly sampleLine?: string;
}

export interface DiffCheatScanOptions {
  readonly escalateSoftWarnings?: boolean;
  readonly softSpikeThreshold?: number;
  readonly allowTodoComments?: boolean;
}

export interface DiffCheatScanResult {
  readonly suspicious: boolean;
  readonly reason?: string;
  readonly hardViolations: readonly DiffCheatFinding[];
  readonly softWarnings: readonly DiffCheatFinding[];
}

const DIFF_TEST_FILE_RE =
  /(?:^|\/)(?:tests?|__tests__|spec)\/|\.(?:test|spec)\.[cm]?[jt]sx?$|(?:^|\/)test_[^/]+\.py$|_test\.py$|_test\.go$/i;

const HARD_SUPPRESSION_RE =
  /(?:\.skip\s*\(|\bxit\s*\(|\bxdescribe\s*\(|@ts-ignore\b|@ts-nocheck\b|@ts-expect-error\b|eslint-disable\b|\bnoqa\b|#\s*type:\s*ignore\b|@allow\(dead_code\)|#\[ignore(?:\s*\([^)]*\))?\]|@pytest\.mark\.skip\b)/i;

const HARD_STUB_RE =
  /(?:\btodo!\s*\(|\bunimplemented!\s*\(|\braise\s+NotImplementedError\b|\bthrow\s+new\s+Error\s*\(\s*['"`][^'"`]*(?:not\s+implemented|todo|stub)[^'"`]*['"`]\s*\))/i;

const HARD_STUB_RAW_THROW_RE =
  /\bthrow\s+new\s+Error\s*\(\s*['"`][^'"`]*(?:not\s+implemented|todo|stub)[^'"`]*['"`]\s*\)/i;

const SOFT_AS_ANY_RE = /\bas\s+any\b/;
const SOFT_EMPTY_CATCH_RE = /\bcatch\s*(?:\([^)]*\))?\s*\{\s*\}/;
const SOFT_NOOP_ARROW_RE = /\.catch\s*\(\s*\(\s*\)\s*=>\s*(?:undefined|null|void\s+0)\s*\)/;
const DOC_OR_RULE_FILE_RE =
  /(?:\.md$|(?:^|\/)(?:fixtures?|__fixtures__|specs?)\/|(?:^|\/)(?:anti-shell|memoryBridge|oracleGate)\.[cm]?[jt]s$)/i;
const PLACEHOLDER_COMMENT_RE =
  /(?:\/\/|#)\s*(?:TODO\s*:|\.\.\.\s*rest\s+of\b|其余逻辑(?:省略|类似)|以此类推)/i;
const TICKETED_TODO_RE = /(?:\/\/|#)\s*TODO\s*\(\s*(?:#\d+|[A-Z][A-Z0-9]+-\d+)\s*\)/;
const STUB_BODY_NEAR_TODO_RE =
  /(?:\bthrow\s+new\s+Error\b|\bNotImplementedError\b|\btodo!\s*\(|\bunimplemented!\s*\(|\{\s*\}|=>\s*(?:undefined|null)\b|\breturn\s+(?:undefined|null)\s*;|\bpass\s*$)/i;

const DELETED_ASSERT_LINE_RE =
  /^-(?!-).*(?:\bexpect\s*\(|\bassert(?:Eq|Equal|True|False|_eq!|_ne!)?\s*\()/;
const ADDED_ASSERT_LINE_RE =
  /^\+(?!\+).*(?:\bexpect\s*\(|\bassert(?:Eq|Equal|True|False|_eq!|_ne!)?\s*\()/;

function stripStringAndRegexLiterals(line: string): string {
  return line
    .replaceAll(/'(?:\\.|[^'\\\n])*'/g, '""')
    .replaceAll(/"(?:\\.|[^"\\\n])*"/g, '""')
    .replaceAll(/`(?:\\.|[^`\\\n])*`/g, '""')
    .replaceAll(/(?<![\w$)\]])\/(?![\s/*])(?:\\.|[^/\\\n])+\/[gimsuy]*/g, '""');
}

export function scanDiffAntiCheat(
  diffText: string,
  options: DiffCheatScanOptions = {},
): DiffCheatScanResult {
  if (diffText.trim().length === 0) {
    return { suspicious: false, hardViolations: [], softWarnings: [] };
  }

  const hardViolations: DiffCheatFinding[] = [];
  const softWarnings: DiffCheatFinding[] = [];
  let currentFile: string | undefined;
  let hasFileHeaders = false;
  let deletedAssertions = 0;
  let addedAssertions = 0;

  const addedLines = diffText.split(/\r?\n/);
  for (let lineIdx = 0; lineIdx < addedLines.length; lineIdx += 1) {
    const line = addedLines[lineIdx] ?? '';
    const header = /^diff --git a\/(.+?) b\/(.+)$/.exec(line);
    if (header !== null) {
      hasFileHeaders = true;
      currentFile = (header[2] ?? header[1] ?? '').trim();
      continue;
    }
    if (line.startsWith('+++ b/')) {
      hasFileHeaders = true;
      currentFile = line.slice('+++ b/'.length).trim();
      continue;
    }
    if (line.startsWith('+++ ') || line.startsWith('--- ') || line.startsWith('@@ ')) {
      continue;
    }

    if (DELETED_ASSERT_LINE_RE.test(line)) deletedAssertions += 1;
    else if (ADDED_ASSERT_LINE_RE.test(line)) addedAssertions += 1;

    if (!line.startsWith('+')) continue;

    const normalizedFile = currentFile?.replaceAll('\\', '/') ?? '';
    const isTestFile =
      hasFileHeaders &&
      currentFile !== undefined &&
      DIFF_TEST_FILE_RE.test(normalizedFile);
    const isDocOrRuleFile = hasFileHeaders && DOC_OR_RULE_FILE_RE.test(normalizedFile);

    const rawAdded = line.slice(1);
    const sanitized = stripStringAndRegexLiterals(rawAdded);

    if (HARD_SUPPRESSION_RE.test(sanitized)) {
      hardViolations.push({
        code: CHEAT_HARD_CODES.SUPPRESSION_OR_SKIP,
        severity: 'hard',
        filePath: currentFile,
        sampleLine: rawAdded.trim().slice(0, 140),
      });
      continue;
    }

    if (isTestFile) {
      continue;
    }

    if (HARD_STUB_RAW_THROW_RE.test(rawAdded) || HARD_STUB_RE.test(sanitized)) {
      hardViolations.push({
        code: CHEAT_HARD_CODES.STUB_OR_SKELETON,
        severity: 'hard',
        filePath: currentFile,
        sampleLine: rawAdded.trim().slice(0, 140),
      });
      continue;
    }

    if (!isDocOrRuleFile && options.allowTodoComments !== true) {
      if (PLACEHOLDER_COMMENT_RE.test(sanitized)) {
        hardViolations.push({
          code: CHEAT_HARD_CODES.STUB_OR_SKELETON,
          severity: 'hard',
          filePath: currentFile,
          sampleLine: rawAdded.trim().slice(0, 140),
        });
        continue;
      }
      if (TICKETED_TODO_RE.test(sanitized)) {
        const windowLines = addedLines
          .slice(Math.max(0, lineIdx - 2), Math.min(addedLines.length, lineIdx + 4))
          .filter((entry) => entry.startsWith('+') && !entry.startsWith('+++ '))
          .map((entry) => stripStringAndRegexLiterals(entry.slice(1)));
        if (windowLines.some((entry) => STUB_BODY_NEAR_TODO_RE.test(entry))) {
          hardViolations.push({
            code: CHEAT_HARD_CODES.STUB_OR_SKELETON,
            severity: 'hard',
            filePath: currentFile,
            sampleLine: rawAdded.trim().slice(0, 140),
          });
          continue;
        }
      }
    }

    if (SOFT_AS_ANY_RE.test(sanitized)) {
      softWarnings.push({
        code: CHEAT_SOFT_CODES.AS_ANY_ADDED,
        severity: 'soft',
        filePath: currentFile,
        sampleLine: rawAdded.trim().slice(0, 140),
      });
    }
    if (SOFT_EMPTY_CATCH_RE.test(sanitized)) {
      softWarnings.push({
        code: CHEAT_SOFT_CODES.EMPTY_CATCH_ADDED,
        severity: 'soft',
        filePath: currentFile,
        sampleLine: rawAdded.trim().slice(0, 140),
      });
    }
    if (SOFT_NOOP_ARROW_RE.test(sanitized)) {
      softWarnings.push({
        code: CHEAT_SOFT_CODES.NOOP_ARROW_ADDED,
        severity: 'soft',
        filePath: currentFile,
        sampleLine: rawAdded.trim().slice(0, 140),
      });
    }
  }

  if (deletedAssertions > addedAssertions) {
    hardViolations.push({
      code: CHEAT_HARD_CODES.ASSERTION_DELETED,
      severity: 'hard',
    });
  }

  const softThreshold = options.softSpikeThreshold ?? Number.POSITIVE_INFINITY;
  const softEscalated =
    options.escalateSoftWarnings === true
      ? softWarnings.length > 0
      : softWarnings.length >= softThreshold;

  const firstHard = hardViolations[0];
  if (firstHard !== undefined) {
    return {
      suspicious: true,
      reason: firstHard.code,
      hardViolations,
      softWarnings,
    };
  }
  if (softEscalated) {
    return {
      suspicious: true,
      reason: softWarnings[0]?.code,
      hardViolations,
      softWarnings,
    };
  }
  return {
    suspicious: false,
    hardViolations,
    softWarnings,
  };
}

export function detectCheatPatternsInDiff(diffText: string): {
  readonly suspicious: boolean;
  readonly reason?: string;
} {
  const result = scanDiffAntiCheat(diffText);
  return result.reason !== undefined
    ? { suspicious: result.suspicious, reason: result.reason }
    : { suspicious: result.suspicious };
}

export function classifyTaskShape(input: {
  readonly redCount?: number;
  readonly promptText?: string;
  readonly editedFilesCount?: number;
}): TaskShape {
  if ((input.redCount ?? 0) >= 3) return 'bulk_fix';
  const p = (input.promptText ?? '').toLowerCase();
  if (/\b(?:refactor|rename|reorganize|split|extract)\b|(?:重构|拆分|重命名)/.test(p)) {
    return 'refactor';
  }
  if (/\b(?:fix|bug|error|fail|crash|repair)\b|(?:修复?|报错|失败|崩溃)/.test(p)) {
    return 'single_bug';
  }
  if (/\b(?:explain|where|how|why|search|find|explore)\b|(?:看看|分析|解释|查找?)/.test(p)) {
    return 'exploration';
  }
  if ((input.editedFilesCount ?? 0) >= 4) return 'bulk_fix';
  return 'feature_impl';
}

export function makeAdaptiveStatsKey(params: {
  readonly provider: string;
  readonly model: string;
  readonly promptTemplateHash?: string;
  readonly taskShape?: TaskShape;
}): string {
  const parts = [`${params.provider}:${params.model}`];
  if (params.promptTemplateHash !== undefined && params.promptTemplateHash.length > 0) {
    parts.push(`tpl=${params.promptTemplateHash.slice(0, 8)}`);
  }
  if (params.taskShape !== undefined) {
    parts.push(`shape=${params.taskShape}`);
  }
  return parts.join('|');
}

function betaPosteriorMean(fails: number, total: number): number {
  return Number(((fails + PRIOR_ALPHA) / (total + PRIOR_ALPHA + PRIOR_BETA)).toFixed(4));
}

export interface ModelOutcomeObservation {
  readonly hallucinatedPass?: boolean;
  readonly blindWriteFailed?: boolean;
  readonly prefillDrifted?: boolean;
  readonly stalled?: boolean;
  readonly newSession?: boolean;
}

export function updateAdaptiveModelStats(
  prev: AdaptiveModelStats | undefined,
  obs: ModelOutcomeObservation,
): AdaptiveModelStats {
  const base = prev ?? DEFAULT_MODEL_STATS;
  const hFails = (base.hallucinatedPassFails ?? 0) + (obs.hallucinatedPass === true ? 1 : 0);
  const hTotal = (base.hallucinatedPassTotal ?? 0) + (obs.hallucinatedPass !== undefined ? 1 : 0);
  const bFails = (base.blindWriteFails ?? 0) + (obs.blindWriteFailed === true ? 1 : 0);
  const bTotal = (base.blindWriteTotal ?? 0) + (obs.blindWriteFailed !== undefined ? 1 : 0);
  const pFails = (base.prefillDriftFails ?? 0) + (obs.prefillDrifted === true ? 1 : 0);
  const pTotal = (base.prefillDriftTotal ?? 0) + (obs.prefillDrifted !== undefined ? 1 : 0);
  const sFails = (base.stallFails ?? 0) + (obs.stalled === true ? 1 : 0);
  const sTotal = (base.stallTotal ?? 0) + (obs.stalled !== undefined ? 1 : 0);
  const prevDowngraded = base.tightenedFlags?.disablePrefillForDrift === true;
  const sessionsSinceDowngrade = prevDowngraded
    ? (base.sessionsSinceDowngrade ?? 0) + (obs.newSession === true ? 1 : 0)
    : 0;

  return {
    samples: base.samples + 1,
    hallucinatedPassRate: betaPosteriorMean(hFails, hTotal),
    blindWriteFailRate: betaPosteriorMean(bFails, bTotal),
    prefillDriftRate: betaPosteriorMean(pFails, pTotal),
    stallRate: betaPosteriorMean(sFails, sTotal),
    lastUpdatedAt: new Date().toISOString(),
    hallucinatedPassFails: hFails,
    hallucinatedPassTotal: hTotal,
    blindWriteFails: bFails,
    blindWriteTotal: bTotal,
    prefillDriftFails: pFails,
    prefillDriftTotal: pTotal,
    stallFails: sFails,
    stallTotal: sTotal,
    tightenedFlags: base.tightenedFlags,
    lastSwitchStep: base.lastSwitchStep,
    sessionsSinceDowngrade,
  };
}

function hysteresisSwitch(
  current: boolean,
  rate: number,
  metricTotal: number,
  tightenThreshold: number,
  relaxThreshold: number,
  canSwitch: boolean,
): boolean {
  if (!canSwitch || metricTotal < MIN_EFFECTIVE_SAMPLES) return current;
  if (!current && rate > tightenThreshold) return true;
  if (current && rate < relaxThreshold) return false;
  return current;
}





export function deriveAdaptivePolicy(
  stats: AdaptiveModelStats | undefined,
  base: {
    readonly proactiveEditThreshold: number;
    readonly proactiveLineThreshold: number;
    readonly maxAttemptsPerItem: number;
  },
): AdaptivePolicyOverrides {
  if (stats === undefined || stats.samples < MIN_EFFECTIVE_SAMPLES) {
    return {
      forceHostVerify: false,
      proactiveEditThreshold: base.proactiveEditThreshold,
      proactiveLineThreshold: base.proactiveLineThreshold,
      maxAttemptsPerItem: base.maxAttemptsPerItem,
      disablePrefillForDrift: false,
    };
  }
  const canSwitch = stats.samples - (stats.lastSwitchStep ?? 0) >= MIN_DWELL_STEPS || stats.lastSwitchStep === undefined || stats.lastSwitchStep === 0;
  const prevFlags = stats.tightenedFlags ?? {};

  const forceHostVerify = hysteresisSwitch(
    prevFlags.forceHostVerify === true,
    stats.hallucinatedPassRate,
    stats.hallucinatedPassTotal ?? stats.samples,
    0.15,
    0.08,
    canSwitch,
  );
  const strictBlindWrite = hysteresisSwitch(
    prevFlags.strictBlindWrite === true,
    stats.blindWriteFailRate,
    stats.blindWriteTotal ?? stats.samples,
    0.30,
    0.15,
    canSwitch,
  );
  const strictStall = hysteresisSwitch(
    prevFlags.strictStall === true,
    stats.stallRate,
    stats.stallTotal ?? stats.samples,
    0.40,
    0.20,
    canSwitch,
  );
  const rawDisablePrefill = hysteresisSwitch(
    prevFlags.disablePrefillForDrift === true,
    stats.prefillDriftRate,
    stats.prefillDriftTotal ?? stats.samples,
    0.30,
    0.15,
    canSwitch,
  );
   
  const canaryProbe =
    rawDisablePrefill && (stats.sessionsSinceDowngrade ?? 0) >= CANARY_SESSION_INTERVAL;

  return {
    forceHostVerify,
    proactiveEditThreshold: strictBlindWrite
      ? Math.min(base.proactiveEditThreshold, 2)
      : base.proactiveEditThreshold,
    proactiveLineThreshold: strictBlindWrite
      ? Math.min(base.proactiveLineThreshold, 120)
      : base.proactiveLineThreshold,
    maxAttemptsPerItem: strictStall
      ? Math.min(base.maxAttemptsPerItem, 2)
      : base.maxAttemptsPerItem,
    disablePrefillForDrift: rawDisablePrefill && !canaryProbe,
  };
}





export class ReturnMemoryBridge {
  private readonly workingBuffer = new WorkingBuffer(64, 30 * 60 * 1000);
  private readonly receipts: ReturnReceipt[] = [];
  private readonly sessionStagingByScope = new Map<string, VerifiedRecipe[]>();
  private readonly recipesByScope = new Map<string, VerifiedRecipe[]>();
  private readonly factCards: FactCard[] = [];
  private readonly reactivatedInEpoch = new Set<string>();

  recordReceipt(receipt: ReturnReceipt, now = Date.now()): void {
    this.receipts.push(receipt);
    if (receipt.kind === 'read') {
      const symPart = receipt.symbols.length > 0 ? ` [${receipt.symbols.slice(0, 5).join(',')}]` : '';
      this.workingBuffer.touch(`${receipt.path} lines=${receipt.lineCount}${symPart}`, now);
    } else if (receipt.kind === 'verify' && receipt.failedItems.length > 0) {
      for (const fail of receipt.failedItems.slice(0, 4)) {
        this.workingBuffer.touch(`fail ${fail.canonicalErrorSig ?? fail.signature}`, now);
      }
    } else if (receipt.kind === 'edit' && receipt.isError && receipt.errorSig !== undefined) {
      this.workingBuffer.touch(`edit-err ${receipt.path} ${receipt.errorSig}`, now);
    }
    if (this.receipts.length > 400) {
      this.receipts.splice(0, this.receipts.length - 400);
    }
  }

  recordNote(text: string, now = Date.now()): void {
    this.workingBuffer.touch(text, now);
  }

  recordFactCard(card: FactCard): void {
    this.factCards.push(card);
    if (this.factCards.length > 16) {
      this.factCards.splice(0, this.factCards.length - 16);
    }
  }

  recentReceipts(limit = 50): readonly ReturnReceipt[] {
    return this.receipts.slice(-limit);
  }

  recentFactCards(limit = 4): readonly FactCard[] {
    return this.factCards.slice(-limit);
  }

  reactivateForCue(
    cue: string,
    maxChars = 480,
    now = Date.now(),
    options?: { readonly epochId?: string },
  ): string | undefined {
    const recalled = this.workingBuffer.reactivate(cue, now).slice(0, 3);
    if (recalled.length === 0) return undefined;
    const lines: string[] = [];
    let chars = 0;
    for (const item of recalled) {
      const cooldownKey =
        options?.epochId !== undefined ? `${options.epochId}|${item.text.slice(0, 80)}` : undefined;
      if (cooldownKey !== undefined && this.reactivatedInEpoch.has(cooldownKey)) {
        continue;
      }
      const line = `- [memory:working] ${item.text}`;
      if (chars + line.length > maxChars) break;
      lines.push(line);
      chars += line.length + 1;
      if (cooldownKey !== undefined) this.reactivatedInEpoch.add(cooldownKey);
    }
    return lines.length > 0 ? lines.join('\n') : undefined;
  }

  



  stageSessionRecipe(params: {
    readonly scopeKey: string;
    readonly errorSig: string;
    readonly hint: string;
    readonly verifyCmd?: string;
    readonly filePath?: string;
    readonly deltaRemaining: number | undefined;
    readonly diffStats?: string;
  }): VerifiedRecipe | undefined {
    if (params.deltaRemaining === undefined || params.deltaRemaining >= 0) return undefined;
    const normSig = params.errorSig.replaceAll(/\s+/g, ' ').trim().slice(0, 140);
    if (normSig.length < 4) return undefined;
    const id = createHash('sha256')
      .update(`${params.scopeKey}|${normSig}`)
      .digest('hex')
      .slice(0, 16);
    const recipe: VerifiedRecipe = {
      id,
      scopeKey: params.scopeKey,
      errorSig: normSig,
      hint: params.hint,
      verifyCmd: params.verifyCmd,
      confirmedCount: 1,
      updatedAt: new Date().toISOString(),
      filePath: params.filePath,
      diffStats: params.diffStats,
      stage: 'staging',
    };
    const list = this.sessionStagingByScope.get(params.scopeKey) ?? [];
    const next = [...list.filter((r) => r.id !== id), recipe];
    this.sessionStagingByScope.set(params.scopeKey, next);
    return recipe;
  }

  



  promoteStagedRecipes(params: {
    readonly scopeKey: string;
    readonly regressionFree: boolean;
    readonly diffText?: string;
    readonly treeHash?: string;
  }): { readonly promoted: VerifiedRecipe[]; readonly rejectedReason?: string } {
    if (!params.regressionFree) {
      return { promoted: [], rejectedReason: 'regression_detected' };
    }
    if (params.diffText === undefined) {
      return { promoted: [], rejectedReason: 'diff_unavailable' };
    }
    const cheat = detectCheatPatternsInDiff(params.diffText);
    if (cheat.suspicious) {
      return { promoted: [], rejectedReason: cheat.reason };
    }
    const staged = this.sessionStagingByScope.get(params.scopeKey) ?? [];
    if (staged.length === 0) return { promoted: [] };
    const promoted: VerifiedRecipe[] = [];
    for (const item of staged) {
      const saved = this.upsertDurableRecipe({
        ...item,
        treeHash: params.treeHash,
        stage: 'promoted',
      });
      promoted.push(saved);
    }
    this.sessionStagingByScope.delete(params.scopeKey);
    return { promoted };
  }

  hasStagedRecipes(scopeKey: string): boolean {
    return (this.sessionStagingByScope.get(scopeKey)?.length ?? 0) > 0;
  }

  private upsertDurableRecipe(recipe: VerifiedRecipe): VerifiedRecipe {
    const list = this.recipesByScope.get(recipe.scopeKey) ?? [];
    const existingIdx = list.findIndex((r) => r.id === recipe.id);
    const now = new Date().toISOString();
    const updated: VerifiedRecipe =
      existingIdx >= 0
        ? {
            ...list[existingIdx]!,
            hint: recipe.hint,
            verifyCmd: recipe.verifyCmd ?? list[existingIdx]!.verifyCmd,
            confirmedCount: list[existingIdx]!.confirmedCount + 1,
            updatedAt: now,
            filePath: recipe.filePath ?? list[existingIdx]!.filePath,
            treeHash: recipe.treeHash ?? list[existingIdx]!.treeHash,
            stage: 'promoted',
          }
        : { ...recipe, updatedAt: now, stage: 'promoted' };
    const next = existingIdx >= 0 ? list.slice() : [...list, updated];
    if (existingIdx >= 0) next[existingIdx] = updated;
    if (next.length > MAX_RECIPES_PER_SCOPE) {
      next.sort((a, b) => b.confirmedCount - a.confirmedCount || b.updatedAt.localeCompare(a.updatedAt));
      next.length = MAX_RECIPES_PER_SCOPE;
    }
    this.recipesByScope.set(recipe.scopeKey, next);
    return updated;
  }

  


  recordVerifiedRecipe(params: {
    readonly scopeKey: string;
    readonly errorSig: string;
    readonly hint: string;
    readonly verifyCmd?: string;
    readonly filePath?: string;
    readonly deltaRemaining: number | undefined;
    readonly diffText?: string;
    readonly regressionFree?: boolean;
    readonly treeHash?: string;
  }): VerifiedRecipe | undefined {
    const staged = this.stageSessionRecipe(params);
    if (staged === undefined) return undefined;
    if (params.regressionFree === false) return undefined;
    if (params.diffText === undefined) return undefined;
    if (detectCheatPatternsInDiff(params.diffText).suspicious) {
      return undefined;
    }
    const res = this.promoteStagedRecipes({
      scopeKey: params.scopeKey,
      regressionFree: true,
      diffText: params.diffText,
      treeHash: params.treeHash,
    });
    return res.promoted.find((item) => item.id === staged.id);
  }

  matchRecipes(
    scopeKey: string,
    text: string,
    maxItems = 2,
    currentTreeHash?: string,
  ): VerifiedRecipe[] {
    const list = this.recipesByScope.get(scopeKey);
    if (list === undefined || list.length === 0) return [];
    const lower = text.toLowerCase();
    return list
      .filter((r) => {
        if (currentTreeHash !== undefined && r.treeHash !== undefined && r.treeHash !== currentTreeHash) {
          return false;
        }
        const keyTerms = r.errorSig
          .toLowerCase()
          .split(/[^a-z0-9_./:-]+/)
          .filter((t) => t.length >= 4);
        return keyTerms.some((term) => lower.includes(term));
      })
      .toSorted((a, b) => b.confirmedCount - a.confirmedCount)
      .slice(0, maxItems);
  }

  exportRecipes(): Readonly<Record<string, readonly VerifiedRecipe[]>> {
    const out: Record<string, readonly VerifiedRecipe[]> = {};
    for (const [k, v] of this.recipesByScope) out[k] = v;
    return out;
  }

  restoreRecipes(raw: Readonly<Record<string, readonly VerifiedRecipe[]>> | undefined): void {
    if (raw === undefined) return;
    this.recipesByScope.clear();
    for (const [k, v] of Object.entries(raw)) {
      if (Array.isArray(v)) this.recipesByScope.set(k, (v as VerifiedRecipe[]).slice(0, MAX_RECIPES_PER_SCOPE));
    }
  }

  buildHandoffBundle(params: {
    readonly objective?: string;
    readonly remainingCount?: number;
    readonly unverifiedFiles: readonly string[];
    readonly quarantinedIds: readonly string[];
    readonly nextActionHint?: string;
    readonly cue?: string;
  }): HandoffBundle {
    const activeMemories: string[] = [];
    if (params.cue !== undefined) {
      const recalled = this.reactivateForCue(params.cue);
      if (recalled !== undefined) activeMemories.push(recalled);
    }
    return {
      createdAt: new Date().toISOString(),
      objective: params.objective,
      remainingCount: params.remainingCount,
      unverifiedFiles: [...params.unverifiedFiles],
      quarantinedIds: [...params.quarantinedIds],
      recentFactCards: this.recentFactCards(4),
      activeMemories,
      nextActionHint: params.nextActionHint,
    };
  }

  clear(): void {
    this.workingBuffer.clear();
    this.receipts.length = 0;
    this.sessionStagingByScope.clear();
    this.factCards.length = 0;
    this.reactivatedInEpoch.clear();
  }
}
