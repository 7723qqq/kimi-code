import { spawn } from 'node:child_process';

import type { GoalCheckResult } from './types';

const MAX_OUTPUT_BYTES = 8 * 1024;

function appendTail(current: string, chunk: Buffer): string {
  const next = current + chunk.toString('utf8');
  return next.length <= MAX_OUTPUT_BYTES ? next : next.slice(next.length - MAX_OUTPUT_BYTES);
}

export function parseRedCount(output: string, regexSource: string): number | undefined {
  let regex: RegExp;
  try {
    regex = new RegExp(regexSource, 'im');
  } catch {
    return undefined;
  }
  const match = regex.exec(output);
  if (match === null) return undefined;
  const raw = match[1] ?? match[0];
  const parsed = Number.parseInt(raw, 10);
  return Number.isInteger(parsed) && parsed >= 0 ? parsed : undefined;
}

export async function runGoalCheck(
  command: string,
  redRegex: string,
  timeoutMs: number,
  cwd: string,
  signal?: AbortSignal,
): Promise<GoalCheckResult> {
  const trimmed = command.trim();
  if (trimmed.length === 0) {
    return {
      ok: true,
      redCount: undefined,
      exitCode: 0,
      stdoutTail: '',
      stderrTail: '',
      timedOut: false,
      error: undefined,
    };
  }

  return await new Promise<GoalCheckResult>((resolve) => {
    let stdout = '';
    let stderr = '';
    let settled = false;
    let timedOut = false;

    const child = spawn(trimmed, {
      cwd,
      shell: true,
      stdio: ['ignore', 'pipe', 'pipe'],
      windowsHide: true,
    });

    const finish = (result: GoalCheckResult): void => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      signal?.removeEventListener('abort', onAbort);
      resolve(result);
    };

    const killChild = (): void => {
      try {
        child.kill();
      } catch {
        // Ignore already-exited processes.
      }
    };

    const onAbort = (): void => {
      killChild();
      finish({
        ok: true,
        redCount: undefined,
        exitCode: null,
        stdoutTail: stdout,
        stderrTail: stderr,
        timedOut: false,
        error: 'aborted',
      });
    };

    const timer = setTimeout(() => {
      timedOut = true;
      killChild();
      finish({
        ok: true,
        redCount: undefined,
        exitCode: null,
        stdoutTail: stdout,
        stderrTail: stderr,
        timedOut: true,
        error: `goal_check_cmd timed out after ${timeoutMs}ms`,
      });
    }, timeoutMs);

    if (signal?.aborted) {
      onAbort();
      return;
    }
    signal?.addEventListener('abort', onAbort, { once: true });

    child.stdout?.on('data', (chunk: Buffer) => {
      stdout = appendTail(stdout, chunk);
    });
    child.stderr?.on('data', (chunk: Buffer) => {
      stderr = appendTail(stderr, chunk);
    });
    child.on('error', (err) => {
      finish({
        ok: true,
        redCount: undefined,
        exitCode: null,
        stdoutTail: stdout,
        stderrTail: stderr,
        timedOut,
        error: err.message,
      });
    });
    child.on('close', (code) => {
      const combined = `${stdout}\n${stderr}`;
      const redCount = parseRedCount(combined, redRegex);
      finish({
        ok: code === 0 && (redCount === undefined || redCount === 0),
        redCount,
        exitCode: code,
        stdoutTail: stdout,
        stderrTail: stderr,
        timedOut,
        error: undefined,
      });
    });
  });
}
