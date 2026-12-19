import type { WorkState } from './types';

export type InvariantCode =
  | 'hallucinated_pass'
  | 'blind_write'
  | 'redundant_action_loop'
  | 'empty_or_invalid_tool_args'
  | 'unverified_line_budget';

export interface InvariantFinding {
  readonly code: InvariantCode;
  readonly severity: 'warn' | 'block';
  readonly message: string;
  readonly details?: Readonly<Record<string, unknown>>;
}

const HALLUCINATED_PASS_RE =
  /(?:全部通过|测试通过|验证通过|已通过验证|全部变绿|红项清零|RED:\s*0\b|all\s+(?:tests?|checks?)\s+(?:pass|passed|green)|verification\s+(?:passed|succeeded)|exited?\s+(?:with\s+(?:code\s+)?)?0\b)/i;

const NEGATED_PASS_RE =
  /(?:未(?:跑|运行|执行|通过|验证)|没有(?:跑|运行|验证|通过)|尚未(?:验证|通过)|not\s+(?:yet\s+)?(?:verified|passed|run)|haven't\s+(?:run|verified)|did\s+not\s+pass|failed\s+to\s+pass)/i;

export interface InvariantCheckOptions {
  readonly unverifiedLineThreshold: number;
  readonly repeatActionThreshold: number;
  readonly detectBlindWrite: boolean;
  readonly redCount?: number;
}

/**
 * Checks whether assistant prose claims verification succeeded while objective
 * trajectory state contradicts it (unverified edits, failed verify, or red > 0).
 */
export function detectHallucinatedPass(
  state: WorkState,
  redCount: number | undefined,
): InvariantFinding | undefined {
  const text = state.lastAssistantText.trim();
  if (text.length === 0) return undefined;

  const claimsPass = text
    .split(/\r?\n/)
    .some((line) => HALLUCINATED_PASS_RE.test(line) && !NEGATED_PASS_RE.test(line));
  if (!claimsPass) return undefined;

  const reasons: string[] = [];
  if (state.lastEditSeq > state.lastVerifySeq && state.editedFiles.length > 0) {
    reasons.push(`unverified edits remain (${state.editedFiles.join(', ')})`);
  }
  if (state.lastVerifyExit !== undefined && state.lastVerifyExit !== 0) {
    reasons.push(`last verification exited with code ${state.lastVerifyExit}`);
  }
  if (redCount !== undefined && redCount > 0) {
    reasons.push(`goal check still reports RED: ${redCount}`);
  }
  if (reasons.length === 0) return undefined;

  return {
    code: 'hallucinated_pass',
    severity: 'block',
    message: `Draft claims verification passed, contradicting objective state: ${reasons.join('; ')}`,
    details: { reasons },
  };
}

export function detectTrajectoryInvariants(
  state: WorkState,
  options: InvariantCheckOptions,
): InvariantFinding[] {
  const findings: InvariantFinding[] = [];

  const hallucinated = detectHallucinatedPass(state, options.redCount);
  if (hallucinated !== undefined) {
    findings.push(hallucinated);
  }

  if (
    state.lastEditSeq > state.lastVerifySeq &&
    state.unverifiedLines >= options.unverifiedLineThreshold &&
    options.unverifiedLineThreshold > 0
  ) {
    findings.push({
      code: 'unverified_line_budget',
      severity: 'warn',
      message: `${state.unverifiedLines} line(s) edited since last verification (threshold ${options.unverifiedLineThreshold})`,
      details: { unverifiedLines: state.unverifiedLines, threshold: options.unverifiedLineThreshold },
    });
  }

  if (options.detectBlindWrite && state.blindWrites.length > 0) {
    findings.push({
      code: 'blind_write',
      severity: 'warn',
      message: `Wrote/edited file(s) without reading target or matching source first: ${state.blindWrites.join(', ')}`,
      details: { files: state.blindWrites },
    });
  }

  if (state.repeatedAction !== undefined && state.repeatedAction.count >= options.repeatActionThreshold) {
    findings.push({
      code: 'redundant_action_loop',
      severity: 'warn',
      message: `Repeated identical call ${state.repeatedAction.count} times without edits in between: ${state.repeatedAction.signature}`,
      details: { ...state.repeatedAction },
    });
  }

  if (state.invalidToolArgErrors >= 1) {
    findings.push({
      code: 'empty_or_invalid_tool_args',
      severity: 'warn',
      message: `Detected ${state.invalidToolArgErrors} recent invalid/empty tool-argument error(s)`,
      details: { count: state.invalidToolArgErrors },
    });
  }

  return findings;
}
