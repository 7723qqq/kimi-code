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

function domSwarmOptions(): readonly StartPermissionOption<SwarmStartPermissionChoice>[] {
  return [
    {
      value: 'auto',
      label: t('tui.dialogs.swarmStartPermissionPromptDom.optionAutoLabel'),
      description: t('tui.dialogs.swarmStartPermissionPromptDom.optionAutoDesc'),
    },
    {
      value: 'yolo',
      label: t('tui.dialogs.swarmStartPermissionPromptDom.optionYoloLabel'),
      description: t('tui.dialogs.swarmStartPermissionPromptDom.optionYoloDesc'),
    },
    {
      value: 'manual',
      label: t('tui.dialogs.swarmStartPermissionPromptDom.optionManualLabel'),
      description: t('tui.dialogs.swarmStartPermissionPromptDom.optionManualDesc'),
    },
  ];
}

export class SwarmStartPermissionPromptComponent extends StartPermissionPromptComponent<SwarmStartPermissionChoice> {
  constructor(opts: SwarmStartPermissionPromptOptions) {
    const dom = opts.layout !== undefined;
    super({
      title: dom
        ? t('tui.dialogs.swarmStartPermissionPromptDom.title')
        : t('tui.dialogs.swarmStartPermissionPrompt.title'),
      noticeLines: dom
        ? [
            t('tui.dialogs.swarmStartPermissionPromptDom.notice1'),
            t('tui.dialogs.swarmStartPermissionPromptDom.notice2'),
          ]
        : swarmNoticeLines(),
      options: dom ? domSwarmOptions() : swarmOptions(),
      ...(dom ? {} : { initialValue: 'manual' }),
      onSelect: opts.onSelect,
      onCancel: opts.onCancel,
      layout: opts.layout,
    });
  }
}
