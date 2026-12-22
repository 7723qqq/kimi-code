import { OPEN_PLATFORMS } from '@moonshot-ai/kimi-code-account';

import { t } from '#/i18n';
import { KIMI_CODE_GLOBAL_PLATFORM_VALUE } from '#/utils/region';

import { ChoicePickerComponent, type ChoiceOption } from './choice-picker';

function platformOptions(): readonly ChoiceOption[] {
  return [
    { value: 'kimi-code', label: t('tui.dialogs.platformSelector.kimiCodeMainland') },
    {
      value: KIMI_CODE_GLOBAL_PLATFORM_VALUE,
      label: t('tui.dialogs.platformSelector.kimiCodeGlobal'),
    },
    { value: 'google-ai-plan', label: t('tui.dialogs.platformSelector.googleAIPlan') },
    ...OPEN_PLATFORMS.map((platform) => ({ value: platform.id, label: platform.name })),
  ];
}

export interface PlatformSelectorOptions {
  readonly onSelect: (platformId: string) => void;
  readonly onCancel: () => void;
}

export class PlatformSelectorComponent extends ChoicePickerComponent {
  constructor(opts: PlatformSelectorOptions) {
    super({
      title: t('tui.dialogs.platformSelector.title'),
      options: [...platformOptions()],
      onSelect: opts.onSelect,
      onCancel: opts.onCancel,
    });
  }
}
