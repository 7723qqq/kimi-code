import { afterEach, describe, expect, it, mock } from 'bun:test';

import chalk from 'chalk';

import type { SlashCommandHost } from '#/tui/commands';
import { handleThemeCommand, showSettingsSelector } from '#/tui/commands/config';
import { renderDiffLinesClustered } from '#/tui/components/media/diff-preview';
import { SettingsSelectorComponent } from '#/tui/components/dialogs/settings-selector';
import {
  DiffStyleSelectorComponent,
  ThemeSettingsComponent,
} from '#/tui/components/dialogs/theme-settings';
import {
  DEFAULT_DIFF_STYLE,
  parseTuiConfig,
  renderTuiConfig,
} from '#/tui/config';
import { currentTheme, darkColors } from '#/tui/theme';

function strip(text: string): string {
  return text.replaceAll(/\u001B\[[0-9;]*m/g, '');
}

const previousLevel = chalk.level;
afterEach(() => {
  chalk.level = previousLevel;
  currentTheme.setPalette(darkColors, 'dark');
  currentTheme.setDiffStyle('plain');
});

describe('diff style', () => {
  it('tints + and - rows in tinted mode and leaves context rows untinted', () => {
    chalk.level = 3;
    currentTheme.setPalette(darkColors, 'dark');
    currentTheme.setDiffStyle('tinted');

    const rows = renderDiffLinesClustered('A\nB\nC', 'A\nX\nC', 'f.ts').slice(1);
    const removedRow = rows.find((row) => strip(row).includes('- B'));
    const addedRow = rows.find((row) => strip(row).includes('+ X'));
    const contextRow = rows.find((row) => strip(row).includes('  A'));

    expect(removedRow).toContain('\u001B[48;2;46;20;22m');
    expect(addedRow).toContain('\u001B[48;2;18;51;38m');
    expect(contextRow).not.toContain('\u001B[48;2;');
  });

  it('keeps the default text-only look in plain mode', () => {
    chalk.level = 3;
    currentTheme.setPalette(darkColors, 'dark');
    currentTheme.setDiffStyle('plain');

    const rows = renderDiffLinesClustered('A\nB\nC', 'A\nX\nC', 'f.ts').slice(1);
    expect(rows.join('\n')).not.toContain('\u001B[48;2;');
  });

  it('parses and round-trips diff_style in tui.toml', () => {
    expect(DEFAULT_DIFF_STYLE).toBe('tinted');
    expect(parseTuiConfig('theme = "dark"\ndiff_style = "plain"').diffStyle).toBe('plain');
    expect(parseTuiConfig('theme = "dark"').diffStyle).toBeUndefined();
    expect(renderTuiConfig(parseTuiConfig('theme = "dark"\ndiff_style = "plain"'))).toContain(
      'diff_style = "plain"',
    );
  });

  it('shows the theme submenu entries and the diff style choices', () => {
    const onSelect = mock();
    const onCancel = mock();
    const submenu = new ThemeSettingsComponent({
      currentTheme: 'light',
      currentDiffStyle: 'plain',
      onSelect,
      onCancel,
    });
    const submenuText = strip(submenu.render(120).join('\n'));
    expect(submenuText).toContain('Theme');
    expect(submenuText).toContain('UI theme');
    expect(submenuText).toContain('Current: Light.');
    expect(submenuText).toContain('File-change colors');
    expect(submenuText).toContain('Current: Text only.');
    submenu.handleInput('\r');
    expect(onSelect).toHaveBeenCalledWith('theme');

    const diffSelect = mock();
    const picker = new DiffStyleSelectorComponent({
      currentValue: 'tinted',
      onSelect: diffSelect,
      onCancel: mock(),
    });
    const pickerText = strip(picker.render(120).join('\n'));
    expect(pickerText).toContain('Soft background ← current');
    expect(pickerText).toContain('Text only');
    picker.handleInput('\r');
    expect(diffSelect).toHaveBeenCalledWith('tinted');
  });

  it('opens the theme submenu from /theme and navigates into diff colors', async () => {
    const mounted: unknown[] = [];
    const host = {
      state: {
        appState: { theme: 'dark', diffStyle: undefined },
        terminal: { rows: 30 },
      },
      mountEditorReplacement: (panel: unknown) => {
        mounted.push(panel);
      },
      restoreEditor: () => {},
    } as unknown as SlashCommandHost;

    await handleThemeCommand(host, '');
    expect(mounted[0]).toBeInstanceOf(ThemeSettingsComponent);
    const submenu = mounted[0] as ThemeSettingsComponent;
    submenu.handleInput('\u001B[B');
    submenu.handleInput('\r');
    expect(mounted[1]).toBeInstanceOf(DiffStyleSelectorComponent);
  });

  it('opens the theme submenu from the Settings selector', () => {
    const mounted: unknown[] = [];
    const host = {
      state: {
        appState: { theme: 'dark', diffStyle: undefined },
        terminal: { rows: 30 },
        ui: { mode: 'fullscreen' },
      },
      mountEditorReplacement: (panel: unknown) => {
        mounted.push(panel);
      },
      restoreEditor: () => {},
    } as unknown as SlashCommandHost;

    showSettingsSelector(host);
    expect(mounted[0]).toBeInstanceOf(SettingsSelectorComponent);
    const settings = mounted[0] as SettingsSelectorComponent;
    settings.handleInput('\u001B[B');
    settings.handleInput('\u001B[B');
    settings.handleInput('\r');
    expect(mounted[1]).toBeInstanceOf(ThemeSettingsComponent);
  });
});
