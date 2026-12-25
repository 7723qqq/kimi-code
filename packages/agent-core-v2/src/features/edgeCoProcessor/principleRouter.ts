import {
  formatNativeSparkPrompt,
  jsonSchemaToGbnf,
  type InProcessEdgeNativeRuntime,
} from './nativeRuntime';

export interface PrincipleVerificationResult {
  readonly answer: number;
  readonly proof: string;
}

export interface AtomicPrincipleCard {
  readonly id: string;
  readonly gateQuestion: string;
  readonly extractSystem: string;
  readonly schema: Readonly<Record<string, unknown>>;
  readonly verify: (params: Readonly<Record<string, unknown>>) => PrincipleVerificationResult;
}

export interface PrincipleRouteOptions {
  readonly gateThreshold?: number;
  readonly echoThreshold?: number;
  readonly maxTokens?: number;
  readonly onCompose?: (
    matchedIds: readonly string[],
    params: Readonly<Record<string, unknown>>,
  ) => PrincipleVerificationResult | undefined;
  readonly composeCard?: {
    readonly id: string;
    readonly extractSystem: string;
    readonly schema: Readonly<Record<string, unknown>>;
    readonly verify: (params: Readonly<Record<string, unknown>>) => PrincipleVerificationResult;
  };
}

export type PrincipleRouteOutcome =
  | {
      readonly matched: true;
      readonly principleId: string;
      readonly answer: number;
      readonly proof: string;
      readonly params: Readonly<Record<string, unknown>>;
      readonly retried: boolean;
      readonly escalated: false;
      readonly elapsedMs: number;
    }
  | {
      readonly matched: false;
      readonly escalated: true;
      readonly reason: 'no_principle_matched' | 'parse_error' | 'ungrounded_extraction';
      readonly elapsedMs: number;
      readonly ungroundedValues?: readonly number[];
    };

export function extractSourceNumbers(text: string): ReadonlySet<number> {
  const result = new Set<number>();
  const matches = text.replaceAll(',', '').matchAll(/-?\d+(?:\.\d+)?/g);
  for (const match of matches) {
    const num = Number(match[0]);
    if (Number.isFinite(num)) result.add(num);
  }
  return result;
}

export function findUngroundedNumbers(
  sourceText: string,
  params: Readonly<Record<string, unknown>>,
): readonly number[] {
  const sourceNums = extractSourceNumbers(sourceText);
  const missing: number[] = [];
  for (const value of Object.values(params)) {
    if (typeof value !== 'number' || !Number.isFinite(value)) continue;
    if (!sourceNums.has(value)) missing.push(value);
  }
  return missing;
}

export function solvePromoPrinciple(params: {
  readonly buy: number;
  readonly free: number;
  readonly unitPrice: number;
  readonly target: number;
  readonly mode: 'at_least' | 'exact';
}): PrincipleVerificationResult {
  const buy = Math.max(1, Math.round(params.buy));
  const free = Math.max(0, Math.round(params.free));
  const unitPrice = params.unitPrice;
  const target = Math.max(0, Math.round(params.target));
  const group = buy + free;
  let bestPaid = Number.POSITIVE_INFINITY;
  let bestGot = 0;
  let bestGroups = 0;
  let bestSingles = 0;
  const maxGroups = Math.ceil(target / Math.max(1, group)) + 2;
  for (let groups = 0; groups <= maxGroups; groups += 1) {
    for (let singles = 0; singles <= target + group; singles += 1) {
      const got = groups * group + singles;
      const paid = groups * buy + singles;
      const satisfied = params.mode === 'exact' ? got === target : got >= target;
      if (!satisfied) continue;
      if (paid < bestPaid || (paid === bestPaid && got === target)) {
        bestPaid = paid;
        bestGot = got;
        bestGroups = groups;
        bestSingles = singles;
      }
    }
  }
  const answer = bestPaid * unitPrice;
  return {
    answer,
    proof: `mode=${params.mode}, groups=${bestGroups}, singles=${bestSingles}, got=${bestGot}, paid=${bestPaid}*${unitPrice}=${answer}`,
  };
}

export function solveTwoGroupPairPrinciple(params: {
  readonly g1_targetA: number;
  readonly g1_targetB: number;
  readonly g1_other: number;
  readonly g2_targetA: number;
  readonly g2_targetB: number;
  readonly g2_other: number;
  readonly distinguishable: boolean;
}): PrincipleVerificationResult {
  const a1 = params.g1_targetA;
  const b1 = params.g1_targetB;
  const o1 = params.g1_other;
  const a2 = params.g2_targetA;
  const b2 = params.g2_targetB;
  const o2 = params.g2_other;
  const n1Max = a1 + b1 + o1;
  const n2Max = a2 + b2 + o2;

  const isGuaranteed = (x: number, y: number): boolean => {
    if (x <= o1 || y <= o2) return false;
    if (x <= b1 + o1 && y <= b2 + o2) return false;
    if (x <= a1 + o1 && y <= a2 + o2) return false;
    return true;
  };

  if (params.distinguishable) {
    let best = Number.POSITIVE_INFINITY;
    let bestPair: readonly [number, number] = [0, 0];
    for (let x = 0; x <= n1Max; x += 1) {
      for (let y = 0; y <= n2Max; y += 1) {
        if (isGuaranteed(x, y) && x + y < best) {
          best = x + y;
          bestPair = [x, y];
        }
      }
    }
    return {
      answer: best,
      proof: `distinguishable=true, pick=(${bestPair[0]},${bestPair[1]}), total=${best}`,
    };
  }

  for (let total = 0; total <= n1Max + n2Max; total += 1) {
    let holdsForAllSplits = true;
    const minX = Math.max(0, total - n2Max);
    const maxX = Math.min(total, n1Max);
    for (let x = minX; x <= maxX; x += 1) {
      if (!isGuaranteed(x, total - x)) {
        holdsForAllSplits = false;
        break;
      }
    }
    if (holdsForAllSplits) {
      return {
        answer: total,
        proof: `distinguishable=false, blind_min_total=${total}`,
      };
    }
  }
  return { answer: n1Max + n2Max, proof: 'fallback_full_bag' };
}

export const PROMO_PRINCIPLE_CARD: AtomicPrincipleCard = {
  id: 'p_group_promo',
  gateQuestion: 'Does this problem include a buy-M-get-K-free or price/cost promotion?',
  extractSystem:
    'Extract exact promo parameters. For "买M送K", buy=M, free=K. Set mode="exact" ONLY if extra items are explicitly forbidden; else "at_least". JSON only.',
  schema: {
    type: 'object',
    required: ['buy', 'free', 'unitPrice', 'target', 'mode'],
    properties: {
      buy: { type: 'integer' },
      free: { type: 'integer' },
      unitPrice: { type: 'number' },
      target: { type: 'integer' },
      mode: { type: 'string', enum: ['at_least', 'exact'] },
    },
  },
  verify: (params) =>
    solvePromoPrinciple({
      buy: Number(params['buy']),
      free: Number(params['free']),
      unitPrice: Number(params['unitPrice']),
      target: Number(params['target']),
      mode: params['mode'] === 'exact' ? 'exact' : 'at_least',
    }),
};

export const TWO_GROUP_PAIR_CARD: AtomicPrincipleCard = {
  id: 'p_adversarial_pigeonhole',
  gateQuestion:
    'Does this problem ask for the minimum draws to guarantee getting two different attributes from two groups (shapes/materials/colors)?',
  extractSystem:
    'Copy the group names (g1_name, g2_name) and map each number strictly to its OWN row/group (do NOT swap g1 and g2 values). distinguishable=true ONLY if groups can be felt or distinguished; else false. JSON only.',
  schema: {
    type: 'object',
    required: [
      'g1_name',
      'g1_targetA',
      'g1_targetB',
      'g1_other',
      'g2_name',
      'g2_targetA',
      'g2_targetB',
      'g2_other',
      'distinguishable',
    ],
    properties: {
      g1_name: { type: 'string' },
      g1_targetA: { type: 'integer' },
      g1_targetB: { type: 'integer' },
      g1_other: { type: 'integer' },
      g2_name: { type: 'string' },
      g2_targetA: { type: 'integer' },
      g2_targetB: { type: 'integer' },
      g2_other: { type: 'integer' },
      distinguishable: { type: 'boolean' },
    },
  },
  verify: (params) =>
    solveTwoGroupPairPrinciple({
      g1_targetA: Number(params['g1_targetA']),
      g1_targetB: Number(params['g1_targetB']),
      g1_other: Number(params['g1_other']),
      g2_targetA: Number(params['g2_targetA']),
      g2_targetB: Number(params['g2_targetB']),
      g2_other: Number(params['g2_other']),
      distinguishable: Boolean(params['distinguishable']),
    }),
};

export const DEFAULT_ATOMIC_PRINCIPLES: readonly AtomicPrincipleCard[] = [
  PROMO_PRINCIPLE_CARD,
  TWO_GROUP_PAIR_CARD,
];

export async function routeAndVerifyPrinciple(
  runtime: InProcessEdgeNativeRuntime,
  problemText: string,
  cards: readonly AtomicPrincipleCard[] = DEFAULT_ATOMIC_PRINCIPLES,
  options: PrincipleRouteOptions = {},
): Promise<PrincipleRouteOutcome> {
  const startedAt = performance.now();
  const gateThreshold = options.gateThreshold ?? 0.5;
  const echoThreshold = options.echoThreshold ?? 0.7;
  const maxTokens = options.maxTokens ?? 220;

  await runtime.ensureGpuStarted();

  const matchedCards: AtomicPrincipleCard[] = [];
  for (const card of cards) {
    const gate = await runtime.gpuDecideNoul(problemText, card.gateQuestion, { debias: true });
    if ((gate.probs[1] ?? 0) >= gateThreshold) {
      matchedCards.push(card);
    }
  }

  if (matchedCards.length === 0) {
    return {
      matched: false,
      escalated: true,
      reason: 'no_principle_matched',
      elapsedMs: performance.now() - startedAt,
    };
  }

  const activeSpec =
    matchedCards.length > 1 && options.composeCard !== undefined
      ? options.composeCard
      : matchedCards[0];

  if (activeSpec === undefined) {
    return {
      matched: false,
      escalated: true,
      reason: 'no_principle_matched',
      elapsedMs: performance.now() - startedAt,
    };
  }

  const grammar = jsonSchemaToGbnf(activeSpec.schema);

  const extractOnce = async (
    systemPrompt: string,
  ): Promise<Readonly<Record<string, unknown>> | undefined> => {
    const generated = await runtime.gpuGenerate(
      formatNativeSparkPrompt(systemPrompt, problemText),
      { maxTokens, grammar, grammarRoot: 'root' },
    );
    const parsed: unknown = JSON.parse(generated.text);
    if (typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) return undefined;
    return parsed as Readonly<Record<string, unknown>>;
  };

  let params = await extractOnce(activeSpec.extractSystem);
  if (params === undefined) {
    return {
      matched: false,
      escalated: true,
      reason: 'parse_error',
      elapsedMs: performance.now() - startedAt,
    };
  }

  let ungrounded = findUngroundedNumbers(problemText, params);
  const echo = await runtime.gpuDecideNoul(
    `Problem:\n${problemText}\n\nExtracted JSON:\n${JSON.stringify(params)}`,
    'Does every number and flag in the Extracted JSON match the Problem text accurately without swapping any two values?',
    { debias: true },
  );

  let retried = false;
  if (ungrounded.length > 0 || (echo.probs[1] ?? 0) < echoThreshold) {
    retried = true;
    const hint =
      ungrounded.length > 0
        ? ` The previous attempt invented numbers not in the text: [${ungrounded.join(', ')}]. Copy ONLY exact numbers appearing in the problem text.`
        : ' Double-check every row and field mapping against the problem text so no two values are swapped.';
    const retriedParams = await extractOnce(`${activeSpec.extractSystem}${hint}`);
    if (retriedParams === undefined) {
      return {
        matched: false,
        escalated: true,
        reason: 'parse_error',
        elapsedMs: performance.now() - startedAt,
      };
    }
    params = retriedParams;
    ungrounded = findUngroundedNumbers(problemText, params);
    if (ungrounded.length > 0) {
      return {
        matched: false,
        escalated: true,
        reason: 'ungrounded_extraction',
        elapsedMs: performance.now() - startedAt,
        ungroundedValues: ungrounded,
      };
    }
  }

  const verified = activeSpec.verify(params);
  return {
    matched: true,
    principleId: activeSpec.id,
    answer: verified.answer,
    proof: verified.proof,
    params,
    retried,
    escalated: false,
    elapsedMs: performance.now() - startedAt,
  };
}
