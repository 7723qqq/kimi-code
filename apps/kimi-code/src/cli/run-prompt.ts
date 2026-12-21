/**
 * `kimi -p` (print mode) entry point and shared print-mode utilities.
 *
 * The engine is always agent-core-v2: `runPrompt` delegates to the native v2
 * runner (`./v2/run-v2-print.ts`), which talks to the v2 DI services directly
 * and owns the turn/goal/background policy. This module keeps the small
 * print-mode helpers the v2 runner shares with the CLI entry chain:
 * time-bounded cleanup (`raceWithTimeout`), termination-signal handling
 * (`installPromptTerminationCleanup` / `signalExitCode`), and model resolution
 * (`requireConfiguredModel` / `configuredModel`).
 */

import { readFile } from 'node:fs/promises';
import os from 'node:os';
import type { Readable } from 'node:stream';

import { t } from '#/i18n';
import {
  SYSTEM_RENDER_CLOCK,
  type RenderClock,
  type RenderTimerHandle,
} from '#/utils/render-clock';

import type { CLIOptions } from './options';

export type PromptClock = Pick<RenderClock, 'setTimeout' | 'clearTimeout'>;

export async function readStdinText(stdin: Readable = process.stdin): Promise<string> {
  const chunks: Buffer[] = [];
  for await (const chunk of stdin as AsyncIterable<Buffer | string>) {
    chunks.push(typeof chunk === 'string' ? Buffer.from(chunk, 'utf8') : chunk);
  }
  return Buffer.concat(chunks).toString('utf8');
}

export async function resolvePromptInput(opts: CLIOptions): Promise<CLIOptions> {
  if (opts.promptStdin === true) {
    let prompt: string;
    try {
      prompt = await readStdinText();
    } catch (error) {
      throw new Error(
        t('cli.errors.readPromptStdinFailed', {
          error: error instanceof Error ? error.message : String(error),
        }),
        { cause: error },
      );
    }
    return { ...opts, prompt, promptStdin: false };
  }
  const path = opts.promptFile;
  if (path === undefined) return opts;
  try {
    return { ...opts, prompt: await readFile(path, 'utf8'), promptFile: undefined };
  } catch (error) {
    throw new Error(
      t('cli.errors.readPromptFileFailed', {
        path,
        error: error instanceof Error ? error.message : String(error),
      }),
      { cause: error },
    );
  }
}

/**
 * Await `promise`, but stop waiting after `timeoutMs`.
 *
 * The timeout only bounds how long we WAIT — it does not change the outcome:
 *  - if `promise` settles first, its result is propagated (a rejection throws),
 *    so a cleanup step that actually fails in time still surfaces;
 *  - if the timeout wins, we resolve (give up waiting) and swallow the abandoned
 *    promise's eventual late rejection so it can't surface as an unhandled
 *    rejection.
 *
 * Used to bound shutdown so a wedged cleanup step can't keep a completed
 * headless run alive, without silently swallowing a cleanup that fails fast. The
 * timer stays ref'd so a cleanup step that suspends on an unref'd handle (e.g.
 * telemetry's retry backoff when the network is blocked) can't drain the event
 * loop and exit 0 before the rejection propagates — the timer keeps the loop
 * alive until it fires, then gives the rejection a chance to surface. A wedged
 * cleanup is still bounded by `timeoutMs`, so this can't hang the run forever.
 */
export async function raceWithTimeout(
  promise: Promise<void>,
  timeoutMs: number,
  clock: PromptClock = SYSTEM_RENDER_CLOCK,
): Promise<void> {
  // A non-positive timeout would make the timer fire immediately and silently
  // skip waiting entirely — reject clearly-invalid values instead.
  if (timeoutMs < 0) {
    throw new RangeError(`raceWithTimeout: timeoutMs must be >= 0, got ${timeoutMs}`);
  }
  let timedOut = false;
  let timer: RenderTimerHandle | undefined;
  // Attach the catch eagerly (synchronously) so `promise` is always consumed and
  // a late rejection can never become an unhandled rejection. Before the timeout
  // wins, the handler rethrows so a real cleanup failure still propagates.
  const guarded = promise.catch((error: unknown) => {
    if (timedOut) return;
    throw error;
  });
  const timedOutSignal = new Promise<void>((resolve) => {
    timer = clock.setTimeout(() => {
      timedOut = true;
      resolve();
    }, timeoutMs);
  });
  try {
    await Promise.race([guarded, timedOutSignal]);
  } finally {
    if (timer !== undefined) clock.clearTimeout(timer);
  }
}

interface PromptOutput {
  readonly columns?: number | undefined;
  write(chunk: string): boolean;
}

export interface PromptRunIO {
  readonly stdout?: PromptOutput;
  readonly stderr?: PromptOutput;
  readonly process?: PromptProcess;
}

export interface PromptProcess {
  on(signal: NodeJS.Signals, listener: () => Promise<void>): unknown;
  off(signal: NodeJS.Signals, listener: () => Promise<void>): unknown;
  exit(code?: number): never | void;
}

export async function runPrompt(
  opts: CLIOptions,
  version: string,
  io: PromptRunIO = {},
): Promise<void> {
  // The agent-core-v2 engine runs on its own native DI service runtime (see
  // v2/run-v2-print.ts). Loaded lazily so the v2 module graph stays off the
  // CLI startup path.
  const { runV2Print } = await import('./v2/run-v2-print');
  await runV2Print(opts, version, io);
}

export function requireConfiguredModel(...models: readonly (string | undefined)[]): string {
  const model = configuredModel(...models);
  if (model === undefined) {
    throw new Error(t('tui.statusMessages.noModelPrompt'));
  }
  return model;
}

export function configuredModel(...models: readonly (string | undefined)[]): string | undefined {
  return models.find((model) => model !== undefined && model.trim().length > 0);
}

export function installPromptTerminationCleanup(
  promptProcess: PromptProcess,
  cleanup: () => Promise<void>,
): () => void {
  let terminating = false;
  const handlers = (['SIGINT', 'SIGTERM', 'SIGHUP'] as const).map((signal) => {
    const exitCode = signalExitCode(signal);
    const handler = async (): Promise<void> => {
      if (terminating) {
        promptProcess.exit(exitCode);
        return;
      }
      terminating = true;
      try {
        await cleanup();
      } finally {
        // Exit regardless of cleanup outcome; the cleanup rejection propagates to
        // the (already-exiting) caller.
        promptProcess.exit(exitCode);
      }
    };
    promptProcess.on(signal, handler);
    return [signal, handler] as const;
  });
  return () => {
    for (const [signal, handler] of handlers) promptProcess.off(signal, handler);
  };
}

export function signalExitCode(signal: NodeJS.Signals): number {
  if (signal === 'SIGINT') return 128 + os.constants.signals.SIGINT;
  if (signal === 'SIGHUP') return 128 + os.constants.signals.SIGHUP;
  if (signal === 'SIGTERM') return 128 + os.constants.signals.SIGTERM;
  // Fall back to the SIGTERM convention (128 + 15) for any unhandled signal.
  return 128 + (os.constants.signals.SIGTERM ?? 15);
}
