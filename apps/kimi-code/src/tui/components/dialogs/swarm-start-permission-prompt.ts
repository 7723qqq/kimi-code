import { t } from '#/i18n';

import {
  StartPermissionPromptComponent,
  type StartPermissionOption,
  type StartPermissionPromptOptions,
} from './start-permission-prompt';

export type SwarmStartPermissionChoice = 'auto' | 'yolo' | 'manual';

export interface SwarmStartPermissionPromptOptions
  extends Pick<StartPermissionPromptOptions<SwarmStartPermissionChoice>, 'layout'> {
  readonly onSelect: (choice: SwarmStartPermissionChoice) => void;
  readonly onCancel: () => void;
}

function swarmOptions(): readonly StartPermissionOption<SwarmStartPermissionChoice>[] {
  return [
    {
      value: 'auto',
      label: t('tui.dialogs.swarmStartPermissionPrompt.optionAutoLabel'),
      description: t('tui.dialogs.swarmStartPermissionPrompt.optionAutoDesc'),
    },
    {
      value: 'yolo',
      label: t('tui.dialogs.swarmStartPermissionPrompt.optionYoloLabel'),
      description: t('tui.dialogs.swarmStartPermissionPrompt.optionYoloDesc'),
    },
    {
      value: 'manual',
      label: t('tui.dialogs.swarmStartPermissionPrompt.optionManualLabel'),
      description: t('tui.dialogs.swarmStartPermissionPrompt.optionManualDesc'),
    },
  ];
}

function swarmNoticeLines(): readonly string[] {
  return [
    t('tui.dialogs.swarmStartPermissionPrompt.notice1'),
    t('tui.dialogs.swarmStartPermissionPrompt.notice2'),
    t('tui.dialogs.swarmStartPermissionPrompt.notice3'),
  ];
}

export class SwarmStartPermissionPromptComponent extends StartPermissionPromptComponent<SwarmStartPermissionChoice> {
  constructor(opts: SwarmStartPermissionPromptOptions) {
    super({
      title: t('tui.dialogs.swarmStartPermissionPrompt.title'),
      noticeLines: swarmNoticeLines(),
      options: swarmOptions(),
      initialValue: 'manual',
      onSelect: opts.onSelect,
      onCancel: opts.onCancel,
      layout: opts.layout,
    });
  }
}
