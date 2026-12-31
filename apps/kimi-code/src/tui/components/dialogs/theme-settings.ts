import { t } from '#/i18n';
import type { DiffStyle } from '#/tui/config';
import type { ThemeName } from '#/tui/theme';

import { ChoicePickerComponent, type ChoiceOption } from './choice-picker';

export type ThemeSettingsSelection = 'theme' | 'diffStyle';

export function themeOptionLabel(theme: ThemeName): string {
  switch (theme) {
    case 'auto':
      return t('tui.dialogs.themeSelector.auto');
    case 'dark':
      return t('tui.dialogs.themeSelector.dark');
    case 'light':
      return t('tui.dialogs.themeSelector.light');
    default:
      return t('tui.dialogs.themeSelector.custom', { name: theme });
  }
}

export function diffStyleOptionLabel(style: DiffStyle): string {
  return style === 'tinted'
    ? t('tui.dialogs.diffStyleSelector.tinted')
    : t('tui.dialogs.diffStyleSelector.plain');
}

export interface ThemeSettingsOptions {
  readonly currentTheme: ThemeName;
  readonly currentDiffStyle: DiffStyle;
  readonly terminalRows?: () => number;
  readonly onSelect: (value: ThemeSettingsSelection) => void;
  readonly onCancel: () => void;
}

export class ThemeSettingsComponent extends ChoicePickerComponent {
  constructor(opts: ThemeSettingsOptions) {
    const options: readonly ChoiceOption[] = [
      {
        value: 'theme',
        label: t('tui.dialogs.themeSettings.theme'),
        description: t('tui.dialogs.themeSettings.themeDesc', {
          current: themeOptionLabel(opts.currentTheme),
        }),
      },
      {
        value: 'diffStyle',
        label: t('tui.dialogs.themeSettings.diffStyle'),
        description: t('tui.dialogs.themeSettings.diffStyleDesc', {
          current: diffStyleOptionLabel(opts.currentDiffStyle),
        }),
      },
    ];
    super({
      title: t('tui.dialogs.themeSettings.title'),
      options,
      terminalRows: opts.terminalRows,
      onSelect: (value) => {
        if (value === 'theme' || value === 'diffStyle') opts.onSelect(value);
      },
      onCancel: opts.onCancel,
    });
  }
}

export interface DiffStyleSelectorOptions {
  readonly currentValue: DiffStyle;
  readonly terminalRows?: () => number;
  readonly onSelect: (style: DiffStyle) => void;
  readonly onCancel: () => void;
}

export class DiffStyleSelectorComponent extends ChoicePickerComponent {
  constructor(opts: DiffStyleSelectorOptions) {
    const options: readonly (ChoiceOption & { readonly style: DiffStyle })[] = [
      {
        value: 'plain',
        style: 'plain',
        label: t('tui.dialogs.diffStyleSelector.plain'),
        description: t('tui.dialogs.diffStyleSelector.plainDesc'),
      },
      {
        value: 'tinted',
        style: 'tinted',
        label: t('tui.dialogs.diffStyleSelector.tinted'),
        description: t('tui.dialogs.diffStyleSelector.tintedDesc'),
      },
    ];
    super({
      title: t('tui.dialogs.diffStyleSelector.title'),
      options,
      currentValue: opts.currentValue,
      terminalRows: opts.terminalRows,
      onSelect: (value) => {
        const matched = options.find((option) => option.value === value);
        if (matched !== undefined) opts.onSelect(matched.style);
      },
      onCancel: opts.onCancel,
    });
  }
}
