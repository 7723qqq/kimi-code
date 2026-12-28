import { describe, expect, it, mock, type Mock } from 'bun:test';

import type { Component, Focusable } from '@moonshot-ai/pi-tui';

import type { SlashCommandHost } from '#/tui/commands';
import {
  saveCompletionGuardSettings,
  showCompletionGuardSettingsPanel,
} from '#/tui/commands/config';
import {
  CompletionGuardSettingsComponent,
  type CompletionGuardSettings,
} from '#/tui/components/dialogs/completion-guard-settings';
import { darkColors } from '#/tui/theme/colors';

void mock.module('#/i18n', () => ({
  t: (key: string) => {
    const map: Record<string, string> = {
      'tui.dialogs.completionGuardSettings.title': 'Completion guard',
      'tui.dialogs.completionGuardSettings.hint': '↑↓ field · ←→/Space toggle · Enter save · Esc cancel',
      'tui.dialogs.completionGuardSettings.enabled': 'Enable completion guard',
      'tui.dialogs.completionGuardSettings.mode': 'Intervention mode',
      'tui.dialogs.completionGuardSettings.hostVerify': 'Inject host verification result',
      'tui.dialogs.completionGuardSettings.proactive': 'Proactive inline checkpoints',
      'tui.dialogs.completionGuardSettings.rehydrate': 'Rehydrate ledger after compaction',
      'tui.dialogs.completionGuardSettings.on': 'On',
      'tui.dialogs.completionGuardSettings.off': 'Off',
      'tui.dialogs.completionGuardSettings.saved': 'Completion guard settings saved.',
    };
    return map[key] ?? key;
  },
  setLocale: mock(),
  getLocale: () => 'en',
}));

type Panel = Component & Focusable & { handleInput(data: string): void };
const ANSI = /\u001B\[[0-9;]*m/g;

function makeHost(config: Record<string, unknown> = {}) {
  const mounted: Panel[] = [];
  const host = {
    state: { theme: { palette: darkColors }, appState: { availableModels: {} } },
    harness: {
      getConfig: mock(() => Promise.resolve(config)),
      setConfig: mock(() => Promise.resolve({})),
    },
    mountEditorReplacement: mock((panel: Panel) => {
      mounted.push(panel);
    }),
    restoreEditor: mock(),
    showStatus: mock(),
    showError: mock(),
  } as unknown as SlashCommandHost & {
    harness: { getConfig: Mock<(...args: any[]) => any>; setConfig: Mock<(...args: any[]) => any> };
    restoreEditor: Mock<(...args: any[]) => any>;
    showStatus: Mock<(...args: any[]) => any>;
  };
  return { host, mounted };
}

function plain(panel: Panel, width = 80): string {
  return panel
    .render(width)
    .map((line) => line.replaceAll(ANSI, ''))
    .join('\n');
}

describe('completionGuard settings panel', () => {
  it('prefills from reloaded config and saves while preserving extra keys', async () => {
    const { host, mounted } = makeHost({
      completionGuard: {
        enabled: true,
        mode: 'msg_only',
        auditLog: 'C:/tmp/audit.jsonl',
      },
    });
    await showCompletionGuardSettingsPanel(host);
    const panel = mounted.at(-1)!;
    expect(panel).toBeInstanceOf(CompletionGuardSettingsComponent);
    const text = plain(panel);
    expect(text).toContain('Completion guard');
    expect(text).toContain('msg_only');

    await saveCompletionGuardSettings(host, {
      enabled: false,
      mode: 'prefill_thinking',
      injectHostVerifyResult: true,
      proactiveCheckpoints: false,
      rehydrateAfterCompaction: true,
    });
    expect(host.harness.setConfig).toHaveBeenCalledWith({
      completionGuard: {
        enabled: false,
        mode: 'prefill_thinking',
        auditLog: 'C:/tmp/audit.jsonl',
        injectHostVerifyResult: true,
        proactiveCheckpoints: false,
        rehydrateAfterCompaction: true,
      },
    });
    expect(host.restoreEditor).toHaveBeenCalled();
    expect(host.showStatus).toHaveBeenCalledWith('Completion guard settings saved.', 'success');
  });

  it('cycles mode and toggles booleans via keyboard input', () => {
    let saved: CompletionGuardSettings | undefined;
    const panel = new CompletionGuardSettingsComponent({
      initial: {
        enabled: false,
        mode: 'prefill_thinking',
        injectHostVerifyResult: true,
        proactiveCheckpoints: true,
        rehydrateAfterCompaction: true,
      },
      onSave: (s) => {
        saved = s;
      },
      onCancel: () => {},
    });
    panel.handleInput(' '); // toggle enabled -> true
    panel.handleInput('\u001B[B'); // down -> mode
    panel.handleInput('\u001B[C'); // right -> thinking_and_msg
    panel.handleInput('\r'); // enter -> save
    expect(saved).toEqual({
      enabled: true,
      mode: 'thinking_and_msg',
      injectHostVerifyResult: true,
      proactiveCheckpoints: true,
      rehydrateAfterCompaction: true,
    });
  });

  it('lists all four two-level Edge & Guard sections and migrated flags', async () => {
    const { EdgeGuardDirectoryComponent, MIGRATED_EDGE_GUARD_FLAG_IDS } = await import(
      '#/tui/components/dialogs/edge-guard-selector'
    );
    expect([...MIGRATED_EDGE_GUARD_FLAG_IDS].toSorted()).toEqual([
      'associative_memory',
      'auto_review',
      'prompt_optimizer',
      'prompt_prediction',
    ]);
    const picked: string[] = [];
    const dir = new EdgeGuardDirectoryComponent({
      onSelect: (section) => picked.push(section),
      onCancel: () => {},
    });
    dir.handleInput('\r');
    dir.handleInput('\u001B[B');
    dir.handleInput('\r');
    expect(picked).toEqual(['runtime', 'guard']);
  });
});
