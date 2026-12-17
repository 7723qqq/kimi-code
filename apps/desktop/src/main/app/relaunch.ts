import { app, type RelaunchOptions } from 'electron';

import { extractDeepLink } from './deep-link';
import { markCleanExit } from './launch-state';
import { restoreRuntimeEnvironmentForRelaunch } from './runtime-environment';

export function relaunchDesktop(options?: RelaunchOptions): void {
  restoreRuntimeEnvironmentForRelaunch();
  app.relaunch(options);
}

export function scheduleDesktopRelaunch(): void {
  restoreRuntimeEnvironmentForRelaunch();
  setImmediate(() => {
    markCleanExit();
    const filteredArgs = process.argv
      .slice(1)
      .filter((arg) => arg !== '--no-pr-preview' && extractDeepLink([arg]) === undefined);
    app.relaunch({ args: filteredArgs });
    app.exit(0);
  });
}
