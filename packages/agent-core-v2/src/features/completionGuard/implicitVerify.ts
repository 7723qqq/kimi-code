import { findVerifyCommandIndex } from './classifier';
import type { EffectiveChecksConfig } from './completionGuardConfig';
import type { GoalCheckResult, WorkState } from './types';

export interface InferredVerifySignal {
  readonly seq: number;
  readonly cmd: string;
  readonly exitCode: number;
  readonly redCount: number | undefined;
  readonly outputTail: string;
}

const ANSI_ESCAPE_RE = /\u001B\[[0-9;]*[A-Za-z]/g;

export function isInferredVerifyCommand(cmd: string, checks: EffectiveChecksConfig): boolean {
  return findVerifyCommandIndex(cmd.trim(), checks.verifyPatterns, checks.goalCheckCmd) >= 0;
}

export function isEmptyTestRun(output: string): boolean {
  const text = output.replace(ANSI_ESCAPE_RE, '');
  if (/\bRan [1-9]\d* tests?\b|\b[1-9]\d* (?:pass(?:ed)?|fail(?:ed)?)\b/i.test(text)) return false;
  return /^\s*(?:Ran 0 tests?\b|No test(?: files?|s) (?:found|ran)\b|collected 0 items\b|0 pass\s+0 fail\b)/im.test(text);
}

export function parseFailureCount(outputText: string): number | undefined {
  const text = outputText.replace(ANSI_ESCAPE_RE, '');
  if (text.trim().length === 0) return undefined;

  const foundErrors = /\bFound\s+(\d+)\s+errors?\b/i.exec(text);
  if (foundErrors !== null) return Number.parseInt(foundErrors[1]!, 10);

  const cargoPrevious = /\bdue\s+to\s+(\d+)\s+previous\s+errors?\b/i.exec(text);
  if (cargoPrevious !== null) return Number.parseInt(cargoPrevious[1]!, 10);

  const eslintProblems = /(\d+)\s+problems?\s*\(\s*(\d+)\s+errors?/i.exec(text);
  if (eslintProblems !== null) return Number.parseInt(eslintProblems[2]!, 10);

  const bunFailLine = /^\s*(\d+)\s+fail\s*$/im.exec(text);
  if (bunFailLine !== null) return Number.parseInt(bunFailLine[1]!, 10);

  const failed = /\b(\d+)\s+failed\b/i.exec(text);
  if (failed !== null) return Number.parseInt(failed[1]!, 10);

  const failures = /\b(\d+)\s+failures?\b/i.exec(text);
  if (failures !== null) return Number.parseInt(failures[1]!, 10);

  const errors = /\b(\d+)\s+errors?\b/i.exec(text);
  if (errors !== null) return Number.parseInt(errors[1]!, 10);

  const tsErrors = text.match(/\berror\s+TS\d+\b/g);
  if (tsErrors !== null && tsErrors.length > 0) return tsErrors.length;

  const goFails = text.match(/^---\s+FAIL:/gm);
  if (goFails !== null && goFails.length > 0) return goFails.length;

  const cargoErrors = text.match(/^error(?:\[E\d+\])?:/gm);
  if (cargoErrors !== null && cargoErrors.length > 0) return cargoErrors.length;

  if (/^\s*0\s+fail\s*$/im.test(text)) return 0;

  return undefined;
}

export function inferInferredVerify(
  state: WorkState,
  checks: EffectiveChecksConfig,
): InferredVerifySignal | undefined {
  if (state.lastVerifySeq <= 0 || state.verificationPending) return undefined;
  if (state.noTestsRan && state.lastVerifyExit === 0) return undefined;
  const cmd = state.lastVerifyCmd;
  if (cmd === undefined || !isInferredVerifyCommand(cmd, checks)) return undefined;
  if (state.lastVerifySeq < state.lastEditSeq) return undefined;
  const exitCode = state.lastVerifyExit;
  if (exitCode === undefined) return undefined;
  const outputTail = state.lastVerifyTail ?? '';
  const redCount = exitCode === 0 ? 0 : parseFailureCount(outputTail);
  return { seq: state.lastVerifySeq, cmd, exitCode, redCount, outputTail };
}

export function inferredVerifyToGoalCheckResult(
  signal: InferredVerifySignal,
): GoalCheckResult {
  return {
    ok: signal.exitCode === 0,
    redCount: signal.redCount,
    exitCode: signal.exitCode,
    stdoutTail: signal.outputTail,
    stderrTail: '',
    timedOut: false,
    error: undefined,
  };
}