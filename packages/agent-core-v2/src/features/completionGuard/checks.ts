import { spawn } from 'node:child_process';

import type { GoalCheckResult } from './types';

const MAX_OUTPUT_BYTES = 8 * 1024;

function appendTail(current: string, text: string): string {
  if (text.length === 0) return current;
  const next = current + text;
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

  if (signal?.aborted) {
    return {
      ok: false,
      redCount: undefined,
      exitCode: null,
      stdoutTail: '',
      stderrTail: '',
      timedOut: false,
      error: 'aborted',
    };
  }

  return new Promise<GoalCheckResult>((resolve) => {
    let stdout = '';
    let stderr = '';
    const stdoutDecoder = new TextDecoder('utf-8');
    const stderrDecoder = new TextDecoder('utf-8');
    let settled = false;
    let timedOut = false;

    const child = spawn(trimmed, {
      cwd,
      shell: true,
      stdio: ['ignore', 'pipe', 'pipe'],
      windowsHide: true,
    });

    const flushDecoders = (): void => {
      stdout = appendTail(stdout, stdoutDecoder.decode());
      stderr = appendTail(stderr, stderrDecoder.decode());
    };

    const finish = (result: GoalCheckResult): void => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      signal?.removeEventListener('abort', onAbort);
      resolve(result);
    };

    const killChild = (): void => {
      try {
        if (process.platform === 'win32' && child.pid !== undefined) {
          spawn('taskkill', ['/pid', String(child.pid), '/T', '/F'], {
            stdio: 'ignore',
            windowsHide: true,
          }).on('error', () => {
            try {
              child.kill();
            } catch (killError) {
              const code = (killError as NodeJS.ErrnoException)?.code;
              if (code !== 'ESRCH' && code !== 'EPERM') {
                console.warn('[completion-guard] failed to kill check subprocess', killError);
              }
            }
          });
          return;
        }
        child.kill('SIGKILL');
      } catch (killError) {
        const code = (killError as NodeJS.ErrnoException)?.code;
        if (code !== 'ESRCH' && code !== 'EPERM') {
          console.warn('[completion-guard] failed to kill check subprocess', killError);
        }
      }
    };

    const onAbort = (): void => {
      killChild();
      flushDecoders();
      finish({
        ok: false,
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
      flushDecoders();
      finish({
        ok: false,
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
      stdout = appendTail(stdout, stdoutDecoder.decode(chunk, { stream: true }));
    });
    child.stderr?.on('data', (chunk: Buffer) => {
      stderr = appendTail(stderr, stderrDecoder.decode(chunk, { stream: true }));
    });
    child.on('error', (err) => {
      flushDecoders();
      finish({
        ok: false,
        redCount: undefined,
        exitCode: null,
        stdoutTail: stdout,
        stderrTail: stderr,
        timedOut,
        error: err.message,
      });
    });
    child.on('close', (code) => {
      flushDecoders();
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
