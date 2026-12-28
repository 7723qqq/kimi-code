import { t } from '#/i18n';

import { ChoicePickerComponent, type ChoiceOption } from './choice-picker';

export const EDGE_GUARD_SECTIONS = [
  'runtime',
  'guard',
  'returnShaping',
  'copilot',
] as const;

export type EdgeGuardSection = (typeof EDGE_GUARD_SECTIONS)[number];

export interface EdgeGuardDirectoryOptions {
  readonly terminalRows?: () => number;
  readonly onSelect: (section: EdgeGuardSection) => void;
  readonly onCancel: () => void;
}

export class EdgeGuardDirectoryComponent extends ChoicePickerComponent {
  constructor(opts: EdgeGuardDirectoryOptions) {
    const options: readonly ChoiceOption[] = [
      {
        value: 'runtime',
        label: t('tui.dialogs.edgeGuard.runtimeTitle'),
        description: t('tui.dialogs.edgeGuard.runtimeDesc'),
      },
      {
        value: 'guard',
        label: t('tui.dialogs.edgeGuard.guardTitle'),
        description: t('tui.dialogs.edgeGuard.guardDesc'),
      },
      {
        value: 'returnShaping',
        label: t('tui.dialogs.edgeGuard.returnShapingTitle'),
        description: t('tui.dialogs.edgeGuard.returnShapingDesc'),
      },
      {
        value: 'copilot',
        label: t('tui.dialogs.edgeGuard.copilotTitle'),
        description: t('tui.dialogs.edgeGuard.copilotDesc'),
      },
    ];
    super({
      title: t('tui.dialogs.edgeGuard.title'),
      options,
      terminalRows: opts.terminalRows,
      onSelect: (value) => {
        if ((EDGE_GUARD_SECTIONS as readonly string[]).includes(value)) {
          opts.onSelect(value as EdgeGuardSection);
        }
      },
      onCancel: opts.onCancel,
    });
  }
}

export const MIGRATED_EDGE_GUARD_FLAG_IDS: ReadonlySet<string> = new Set([
  'prompt_prediction',
  'prompt_optimizer',
  'associative_memory',
  'auto_review',
]);
