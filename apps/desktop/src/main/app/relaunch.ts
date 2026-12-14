import { app, type RelaunchOptions } from 'electron';

import { restoreRuntimeEnvironmentForRelaunch } from './runtime-environment';

export function relaunchDesktop(options?: RelaunchOptions): void {
  restoreRuntimeEnvironmentForRelaunch();
  app.relaunch(options);
}
