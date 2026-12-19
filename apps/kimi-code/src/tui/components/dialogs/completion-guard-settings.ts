/**
 * CompletionGuardSettingsPanel — toggle completion_guard, pick its rewrite mode,
 * and toggle host verification injection / proactive checkpoints / compaction rehydration.
 */

import { Key, matchesKey, truncateToWidth, type Focusable } from '@moonshot-ai/pi-tui';

import { t } from '#/i18n';
import { SELECT_POINTER } from '#/tui/constant/symbols';
import { currentTheme } from '#/tui/theme';

export const COMPLETION_GUARD_MODES = [
  'prefill_thinking',
  'thinking_and_msg',
  'thinking_only',
  'msg_only',
  'observe',
  'off',
] as const;

export type CompletionGuardModeChoice = (typeof COMPLETION_GUARD_MODES)[number];

export interface CompletionGuardSettings {
  readonly enabled: boolean;
  readonly mode: CompletionGuardModeChoice;
  readonly injectHostVerifyResult: boolean;
  readonly proactiveCheckpoints: boolean;
  readonly rehydrateAfterCompaction: boolean;
}

export interface CompletionGuardSettingsOptions {
  readonly initial: CompletionGuardSettings;
  readonly onSave: (settings: CompletionGuardSettings) => void;
  readonly onCancel: () => void;
}

const ROWS = [
  'enabled',
  'mode',
  'injectHostVerifyResult',
  'proactiveCheckpoints',
  'rehydrateAfterCompaction',
] as const;

type RowKey = (typeof ROWS)[number];

export class CompletionGuardSettingsComponent implements Focusable {
  focused = false;
  private readonly opts: CompletionGuardSettingsOptions;
  private draft: {
    enabled: boolean;
    mode: CompletionGuardModeChoice;
    injectHostVerifyResult: boolean;
    proactiveCheckpoints: boolean;
    rehydrateAfterCompaction: boolean;
  };
  private rowIndex = 0;

  invalidate(): void {}

  constructor(opts: CompletionGuardSettingsOptions) {
    this.opts = opts;
    this.draft = { ...opts.initial };
  }

  handleInput(data: string): void {
    if (matchesKey(data, Key.escape)) {
      this.opts.onCancel();
      return;
    }
    if (matchesKey(data, Key.up)) {
      this.rowIndex = (this.rowIndex - 1 + ROWS.length) % ROWS.length;
      return;
    }
    if (matchesKey(data, Key.down)) {
      this.rowIndex = (this.rowIndex + 1) % ROWS.length;
      return;
    }
    if (matchesKey(data, Key.left)) {
      this.cycleRow(-1);
      return;
    }
    if (matchesKey(data, Key.right) || matchesKey(data, Key.space)) {
      this.cycleRow(1);
      return;
    }
    if (matchesKey(data, Key.enter)) {
      this.opts.onSave({ ...this.draft });
    }
  }

  private cycleRow(delta: 1 | -1): void {
    const key: RowKey = ROWS[this.rowIndex]!;
    if (key === 'mode') {
      const idx = COMPLETION_GUARD_MODES.indexOf(this.draft.mode);
      const nextIdx =
        (idx + delta + COMPLETION_GUARD_MODES.length) % COMPLETION_GUARD_MODES.length;
      this.draft.mode = COMPLETION_GUARD_MODES[nextIdx]!;
      return;
    }
    this.draft[key] = !this.draft[key];
  }

  private rowLabel(key: RowKey): string {
    switch (key) {
      case 'enabled':
        return t('tui.dialogs.completionGuardSettings.enabled');
      case 'mode':
        return t('tui.dialogs.completionGuardSettings.mode');
      case 'injectHostVerifyResult':
        return t('tui.dialogs.completionGuardSettings.hostVerify');
      case 'proactiveCheckpoints':
        return t('tui.dialogs.completionGuardSettings.proactive');
      case 'rehydrateAfterCompaction':
        return t('tui.dialogs.completionGuardSettings.rehydrate');
    }
  }

  private rowValue(key: RowKey): string {
    if (key === 'mode') return this.draft.mode;
    return this.draft[key]
      ? t('tui.dialogs.completionGuardSettings.on')
      : t('tui.dialogs.completionGuardSettings.off');
  }

  render(width: number): string[] {
    const rule = currentTheme.fg('primary', '─'.repeat(width));
    const lines: string[] = [
      rule,
      currentTheme.boldFg('primary', ` ${t('tui.dialogs.completionGuardSettings.title')}`),
      currentTheme.fg('textMuted', ` ${t('tui.dialogs.completionGuardSettings.hint')}`),
      '',
    ];
    for (const [i, key] of ROWS.entries()) {
      const selected = i === this.rowIndex;
      const pointer = selected ? SELECT_POINTER : ' ';
      const label = this.rowLabel(key);
      const value = this.rowValue(key);
      lines.push(
        currentTheme.fg(selected ? 'primary' : 'textDim', `  ${pointer} `) +
          (selected ? currentTheme.boldFg('primary', label) : currentTheme.fg('text', label)) +
          currentTheme.fg('textMuted', '  ') +
          (selected ? currentTheme.boldFg('primary', `[${value}]`) : currentTheme.fg('text', value)),
      );
    }
    lines.push('');
    lines.push(rule);
    return lines.map((line) => truncateToWidth(line, width));
  }
}
