import { t } from '#/i18n';
import {
  formatEdgeStackStatus,
  parseEdgeGuardMode,
  probeEdgeStackStatus,
  setEdgeGuardModeEnv,
  startEdgeStack,
  stopEdgeStack,
} from '#/utils/edge-stack';

import { formatErrorMessage } from '../utils/event-payload';
import type { SlashCommandHost } from './dispatch';

export async function handleEdgeCommand(host: SlashCommandHost, args: string): Promise<void> {
  const trimmed = args.trim();
  const parts = trimmed.length === 0 ? [] : trimmed.split(/\s+/);
  const sub = (parts[0] ?? 'status').toLowerCase();

  try {
    if (sub === 'status') {
      const status = await probeEdgeStackStatus();
      host.showNotice(t('tui.slashCommands.edge'), formatEdgeStackStatus(status));
      return;
    }

    if (sub === 'start' || sub === 'on') {
      const rawMode = parts[1];
      const guardMode = parseEdgeGuardMode(rawMode) ?? 'shadow';
      if (rawMode !== undefined && parseEdgeGuardMode(rawMode) === undefined) {
        host.showError(t('tui.slashCommands.edgeUsage'));
        return;
      }
      const status = await startEdgeStack({ guardMode });
      host.showNotice(t('tui.slashCommands.edge'), formatEdgeStackStatus(status));
      return;
    }

    if (sub === 'stop' || sub === 'off') {
      const status = await stopEdgeStack();
      host.showNotice(t('tui.slashCommands.edge'), formatEdgeStackStatus(status));
      return;
    }

    if (sub === 'mode') {
      const guardMode = parseEdgeGuardMode(parts[1]);
      if (guardMode === undefined) {
        host.showError(t('tui.slashCommands.edgeUsage'));
        return;
      }
      setEdgeGuardModeEnv(process.env, guardMode);
      const status = await probeEdgeStackStatus();
      host.showNotice(t('tui.slashCommands.edge'), formatEdgeStackStatus(status));
      return;
    }

    host.showError(t('tui.slashCommands.edgeUsage'));
  } catch (error) {
    host.showError(formatErrorMessage(error));
  }
}
