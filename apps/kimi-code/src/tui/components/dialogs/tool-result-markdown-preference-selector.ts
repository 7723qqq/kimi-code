import { t } from '#/i18n';
import type { ToolResultMarkdownMode } from '#/tui/utils/markdown-options';

import { ChoicePickerComponent, type ChoiceOption } from './choice-picker';

function getToolResultMarkdownPreferenceOptions(): readonly ChoiceOption[] {
  return [
    {
      value: 'markdown',
      label: t('tui.dialogs.toolResultMarkdownPreferenceSelector.markdown'),
      description: t('tui.dialogs.toolResultMarkdownPreferenceSelector.markdownDescription'),
    },
    {
      value: 'plain',
      label: t('tui.dialogs.toolResultMarkdownPreferenceSelector.plain'),
      description: t('tui.dialogs.toolResultMarkdownPreferenceSelector.plainDescription'),
    },
  ];
}

export interface ToolResultMarkdownPreferenceSelectorOptions {
  readonly currentValue: ToolResultMarkdownMode;
  readonly onSelect: (value: ToolResultMarkdownMode) => void;
  readonly onCancel: () => void;
}

export class ToolResultMarkdownPreferenceSelectorComponent extends ChoicePickerComponent {
  constructor(opts: ToolResultMarkdownPreferenceSelectorOptions) {
    super({
      title: t('tui.dialogs.toolResultMarkdownPreferenceSelector.title'),
      options: [...getToolResultMarkdownPreferenceOptions()],
      currentValue: opts.currentValue,
      onSelect: (value) => {
        opts.onSelect(value === 'plain' ? 'plain' : 'markdown');
      },
      onCancel: opts.onCancel,
    });
  }
}
