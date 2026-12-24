import { t } from '#/i18n';

import {
  StartPermissionPromptComponent,
  type StartPermissionOption,
  type StartPermissionPromptOptions,
} from './start-permission-prompt';

export type GoalStartPermissionChoice = 'auto' | 'yolo' | 'manual' | 'cancel';

export interface GoalStartPermissionPromptOptions
  extends Pick<StartPermissionPromptOptions, 'layout'> {
  readonly mode: 'manual' | 'yolo';
  readonly onSelect: (choice: GoalStartPermissionChoice) => void;
  readonly onCancel: () => void;
}

export function goalManualOptions(): readonly StartPermissionOption[] {
  return [
    {
      value: 'auto',
      label: t('tui.dialogs.goalStartPermissionPrompt.optionAutoLabel'),
      description: t('tui.dialogs.goalStartPermissionPrompt.optionAutoDesc'),
    },
    {
      value: 'yolo',
      label: t('tui.dialogs.goalStartPermissionPrompt.optionYoloLabel'),
      description: t('tui.dialogs.goalStartPermissionPrompt.optionYoloDesc'),
    },
    {
      value: 'manual',
      label: t('tui.dialogs.goalStartPermissionPrompt.optionManualLabel'),
      description: t('tui.dialogs.goalStartPermissionPrompt.optionManualDesc'),
    },
    {
      value: 'cancel',
      label: t('tui.dialogs.goalStartPermissionPrompt.optionCancelLabel'),
      description: t('tui.dialogs.goalStartPermissionPrompt.optionCancelDesc'),
    },
  ];
}

export function goalYoloOptions(): readonly StartPermissionOption[] {
  return [
    {
      value: 'auto',
      label: t('tui.dialogs.goalStartPermissionPrompt.optionAutoLabel'),
      description: t('tui.dialogs.goalStartPermissionPrompt.optionAutoDesc'),
    },
    {
      value: 'yolo',
      label: t('tui.dialogs.goalStartPermissionPrompt.optionYoloKeepLabel'),
      description: t('tui.dialogs.goalStartPermissionPrompt.optionYoloKeepDesc'),
    },
    {
      value: 'cancel',
      label: t('tui.dialogs.goalStartPermissionPrompt.optionCancelLabel'),
      description: t('tui.dialogs.goalStartPermissionPrompt.optionCancelDesc'),
    },
  ];
}

export function goalStartOptions(mode: 'manual' | 'yolo'): readonly StartPermissionOption[] {
  return mode === 'yolo' ? goalYoloOptions() : goalManualOptions();
}

function manualNoticeLines(): readonly string[] {
  return [
    t('tui.dialogs.goalStartPermissionPrompt.notice1'),
    t('tui.dialogs.goalStartPermissionPrompt.notice2'),
    t('tui.dialogs.goalStartPermissionPrompt.notice3'),
  ];
}

function yoloNoticeLines(): readonly string[] {
  return [
    t('tui.dialogs.goalStartPermissionPrompt.yoloNotice1'),
    t('tui.dialogs.goalStartPermissionPrompt.yoloNotice2'),
    t('tui.dialogs.goalStartPermissionPrompt.yoloNotice3'),
  ];
}

function domManualOptions(): readonly StartPermissionOption[] {
  return [
    {
      value: 'auto',
      label: t('tui.dialogs.goalStartPermissionPromptDom.optionAutoLabel'),
      description: t('tui.dialogs.goalStartPermissionPromptDom.optionAutoDesc'),
    },
    {
      value: 'yolo',
      label: t('tui.dialogs.goalStartPermissionPromptDom.optionYoloLabel'),
      description: t('tui.dialogs.goalStartPermissionPromptDom.optionYoloDesc'),
    },
    {
      value: 'manual',
      label: t('tui.dialogs.goalStartPermissionPromptDom.optionManualLabel'),
      description: t('tui.dialogs.goalStartPermissionPromptDom.optionManualDesc'),
    },
    {
      value: 'cancel',
      label: t('tui.dialogs.goalStartPermissionPromptDom.optionCancelLabel'),
      description: t('tui.dialogs.goalStartPermissionPromptDom.optionCancelDesc'),
    },
  ];
}

function domYoloOptions(): readonly StartPermissionOption[] {
  return [
    {
      value: 'auto',
      label: t('tui.dialogs.goalStartPermissionPromptDom.optionAutoLabel'),
      description: t('tui.dialogs.goalStartPermissionPromptDom.optionAutoDesc'),
    },
    {
      value: 'yolo',
      label: t('tui.dialogs.goalStartPermissionPromptDom.optionYoloKeepLabel'),
      description: t('tui.dialogs.goalStartPermissionPromptDom.optionYoloKeepDesc'),
    },
    {
      value: 'cancel',
      label: t('tui.dialogs.goalStartPermissionPromptDom.optionCancelLabel'),
      description: t('tui.dialogs.goalStartPermissionPromptDom.optionCancelDesc'),
    },
  ];
}

export class GoalStartPermissionPromptComponent extends StartPermissionPromptComponent {
  constructor(opts: GoalStartPermissionPromptOptions) {
    const dom = opts.layout !== undefined;
    super({
      title: dom
        ? opts.mode === 'yolo'
          ? t('tui.dialogs.goalStartPermissionPromptDom.titleYolo')
          : t('tui.dialogs.goalStartPermissionPromptDom.titleManual')
        : opts.mode === 'yolo'
          ? t('tui.dialogs.goalStartPermissionPrompt.titleYolo')
          : t('tui.dialogs.goalStartPermissionPrompt.titleManual'),
      noticeLines: dom
        ? opts.mode === 'yolo'
          ? [
              t('tui.dialogs.goalStartPermissionPromptDom.yoloNotice1'),
              t('tui.dialogs.goalStartPermissionPromptDom.yoloNotice2'),
            ]
          : [
              t('tui.dialogs.goalStartPermissionPromptDom.noticeManual'),
              t('tui.dialogs.goalStartPermissionPromptDom.noticeBack'),
            ]
        : opts.mode === 'yolo'
          ? yoloNoticeLines()
          : manualNoticeLines(),
      options: dom
        ? opts.mode === 'yolo'
          ? domYoloOptions()
          : domManualOptions()
        : opts.mode === 'yolo'
          ? goalYoloOptions()
          : goalManualOptions(),
      ...(dom ? {} : { initialValue: opts.mode }),
      onSelect: opts.onSelect,
      onCancel: opts.onCancel,
      layout: opts.layout,
    });
  }
}
