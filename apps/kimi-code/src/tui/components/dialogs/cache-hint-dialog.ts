import { t } from '#/i18n';
import { formatIdleDuration } from '#/tui/utils/cache-hint';
import { formatTokenCount } from '#/utils/usage/usage-format';

import {
  AlignedChoiceDialogComponent,
  type AlignedChoiceHeader,
  type AlignedChoiceItem,
} from './aligned-choice-dialog';

export type CacheHintAction = 'compact' | 'new' | 'continue' | 'never';

function getOptions(): readonly AlignedChoiceItem<CacheHintAction>[] {
  return [
    {
      value: 'compact',
      label: t('tui.dialogs.cacheHint.compactLabel'),
      description: t('tui.dialogs.cacheHint.compactDesc'),
    },
    {
      value: 'new',
      label: t('tui.dialogs.cacheHint.newLabel'),
      description: t('tui.dialogs.cacheHint.newDesc'),
    },
    {
      value: 'continue',
      label: t('tui.dialogs.cacheHint.continueLabel'),
      description: t('tui.dialogs.cacheHint.continueDesc'),
    },
    { value: 'never', label: t('tui.dialogs.cacheHint.neverLabel') },
  ];
}

export interface CacheHintDialogOptions {
  readonly idleSeconds: number;
  readonly totalTokens: number;
  readonly onSelect: (action: CacheHintAction) => void;
  readonly onCancel: () => void;
}

export class CacheHintDialogComponent extends AlignedChoiceDialogComponent<CacheHintAction> {
  private readonly opts: CacheHintDialogOptions;

  constructor(opts: CacheHintDialogOptions) {
    super(getOptions(), opts.onSelect, opts.onCancel);
    this.opts = opts;
  }

  protected header(): AlignedChoiceHeader {
    return {
      title: t('tui.dialogs.cacheHint.title', {
        idle: formatIdleDuration(this.opts.idleSeconds),
        tokens: formatTokenCount(this.opts.totalTokens),
      }),
      notes: [
        {
          text: t('tui.dialogs.cacheHint.expired'),
          tone: 'text',
        },
      ],
    };
  }
}
