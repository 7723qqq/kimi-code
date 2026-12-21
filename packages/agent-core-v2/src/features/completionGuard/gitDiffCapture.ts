import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { open } from 'node:fs/promises';
import { join } from 'pathe';

const DEFAULT_GIT_DIFF_TIMEOUT_MS = 3_000;
const DEFAULT_GIT_DIFF_MAX_BYTES = 256 * 1024;
const MAX_UNTRACKED_FILES_INSPECTED = 8;
const MAX_UNTRACKED_FILE_BYTES = 8 * 1024;
const UNTRACKED_CODE_FILE_RE = /\.(?:ts|tsx|js|jsx|mjs|cjs|py|rs|go)$/i;

export interface GitDiffCaptureOptions {
  readonly timeoutMs?: number;
  readonly maxBytes?: number;
  readonly signal?: AbortSignal;
}

export type WorkspaceGitState =
  | {
      readonly ok: true;
      readonly diff: string;
      readonly treeHash: string;
      readonly truncated: boolean;
    }
  | { readonly ok: false; readonly reason: string };

interface GitCommandResult {
  readonly stdout: string;
  readonly exitCode: number | null;
  readonly error?: string;
  readonly truncated: boolean;
}

function runGit(
  cwd: string,
  args: readonly string[],
  timeoutMs: number,
  maxBytes: number,
  signal?: AbortSignal,
): Promise<GitCommandResult> {
  return new Promise<GitCommandResult>((resolve) => {
    const chunks: Buffer[] = [];
    let collectedBytes = 0;
    let truncated = false;
    let settled = false;

    const decodeStdout = (): string =>
      chunks.length === 0 ? '' : Buffer.concat(chunks, collectedBytes).toString('utf8');

    const child = spawn('git', args, {
      cwd,
      stdio: ['ignore', 'pipe', 'ignore'],
      windowsHide: true,
    });

    const finish = (result: GitCommandResult): void => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      signal?.removeEventListener('abort', onAbort);
      resolve(result);
    };

    const killChild = (): void => {
      try {
        child.kill();
      } catch (killError) {
        const code = (killError as NodeJS.ErrnoException)?.code;
        if (code !== 'ESRCH' && code !== 'EPERM') {
          console.warn('[completion-guard] failed to kill git subprocess', killError);
        }
      }
    };

    const onAbort = (): void => {
      killChild();
      finish({ stdout: decodeStdout(), exitCode: null, error: 'aborted', truncated });
    };

    const timer = setTimeout(() => {
      killChild();
      finish({
        stdout: decodeStdout(),
        exitCode: null,
        error: `git timed out after ${timeoutMs}ms`,
        truncated,
      });
    }, timeoutMs);

    if (signal?.aborted) {
      onAbort();
      return;
    }
    signal?.addEventListener('abort', onAbort, { once: true });

    child.stdout?.on('data', (chunk: Buffer) => {
      if (collectedBytes >= maxBytes) {
        truncated = true;
        return;
      }
      const remaining = maxBytes - collectedBytes;
      if (chunk.byteLength > remaining) {
        chunks.push(chunk.subarray(0, remaining));
        collectedBytes += remaining;
        truncated = true;
        return;
      }
      chunks.push(chunk);
      collectedBytes += chunk.byteLength;
    });
    child.on('error', (err) => {
      finish({ stdout: decodeStdout(), exitCode: null, error: err.message, truncated });
    });
    child.on('close', (code) => {
      finish({ stdout: decodeStdout(), exitCode: code, truncated });
    });
  });
}

export async function captureWorkspaceGitState(
  cwd: string,
  options: GitDiffCaptureOptions = {},
): Promise<WorkspaceGitState> {
  if (cwd.trim().length === 0) return { ok: false, reason: 'cwd_unavailable' };
  const timeoutMs = options.timeoutMs ?? DEFAULT_GIT_DIFF_TIMEOUT_MS;
  const maxBytes = options.maxBytes ?? DEFAULT_GIT_DIFF_MAX_BYTES;
  const commonArgs = ['diff', '--no-color', '--unified=0'];

  let diff = await runGit(cwd, [...commonArgs, 'HEAD'], timeoutMs, maxBytes, options.signal);
  if (diff.error !== undefined) return { ok: false, reason: diff.error };
  if (diff.exitCode !== 0) {
    diff = await runGit(cwd, commonArgs, timeoutMs, maxBytes, options.signal);
    if (diff.error !== undefined) return { ok: false, reason: diff.error };
    if (diff.exitCode !== 0) return { ok: false, reason: 'not_a_git_repository' };
  }

  const untrackedRes = await runGit(
    cwd,
    ['ls-files', '--others', '--exclude-standard'],
    timeoutMs,
    maxBytes,
    options.signal,
  );
  const untrackedFiles =
    untrackedRes.error === undefined && untrackedRes.exitCode === 0
      ? untrackedRes.stdout
          .split(/\r?\n/)
          .map((line) => line.trim())
          .filter((line) => line.length > 0)
          .sort()
      : [];

  let combinedDiff = diff.stdout;
  let truncated = diff.truncated;
  let remainingBytes = Math.max(0, maxBytes - Buffer.byteLength(combinedDiff, 'utf8'));
  let inspected = 0;
  for (const relPath of untrackedFiles) {
    if (inspected >= MAX_UNTRACKED_FILES_INSPECTED || remainingBytes <= 0) break;
    if (!UNTRACKED_CODE_FILE_RE.test(relPath)) continue;
    inspected += 1;
    try {
      const readCap = Math.min(MAX_UNTRACKED_FILE_BYTES, remainingBytes);
      const handle = await open(join(cwd, relPath), 'r');
      let slice: Buffer;
      try {
        const buf = Buffer.allocUnsafe(readCap + 1);
        const { bytesRead } = await handle.read(buf, 0, readCap + 1, 0);
        if (bytesRead > readCap) {
          truncated = true;
          slice = buf.subarray(0, readCap);
        } else {
          slice = buf.subarray(0, bytesRead);
        }
      } finally {
        await handle.close();
      }
      const text = slice.toString('utf8');
      const normalizedText = text.endsWith('\r\n')
        ? text.slice(0, -2)
        : text.endsWith('\n')
          ? text.slice(0, -1)
          : text;
      const lines = normalizedText.length === 0 ? [] : normalizedText.split(/\r?\n/);
      if (lines.length === 0) continue;
      const addedBody = lines.map((line) => `+${line}`).join('\n');
      const block = `${combinedDiff.length > 0 && !combinedDiff.endsWith('\n') ? '\n' : ''}diff --git a/${relPath} b/${relPath}\nnew file mode 100644\n--- /dev/null\n+++ b/${relPath}\n@@ -0,0 +1,${lines.length} @@\n${addedBody}\n`;
      const blockBytes = Buffer.byteLength(block, 'utf8');
      if (blockBytes > remainingBytes) {
        truncated = true;
        break;
      }
      combinedDiff += block;
      remainingBytes -= blockBytes;
    } catch (readError) {
      const code = (readError as NodeJS.ErrnoException)?.code;
      if (code === 'ENOENT' || code === 'EACCES' || code === 'EISDIR') {
        continue;
      }
      truncated = true;
    }
  }

  const headTree = await runGit(
    cwd,
    ['rev-parse', '--verify', 'HEAD^{tree}'],
    timeoutMs,
    maxBytes,
    options.signal,
  );
  const headTreeText =
    headTree.error === undefined && headTree.exitCode === 0 ? headTree.stdout.trim() : 'unborn';
  const treeHash = createHash('sha256')
    .update(`${headTreeText}\0${combinedDiff}\0${untrackedFiles.join('\n')}`)
    .digest('hex')
    .slice(0, 24);

  return { ok: true, diff: combinedDiff, treeHash, truncated };
}

export async function captureWorkspaceGitDiff(
  cwd: string,
  options: GitDiffCaptureOptions = {},
): Promise<string | undefined> {
  const state = await captureWorkspaceGitState(cwd, options);
  return state.ok && state.diff.length > 0 ? state.diff : undefined;
}