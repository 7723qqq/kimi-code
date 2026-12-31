import type { Translator } from '@moonshot-ai/app-core/contracts';

export type PanelQuickAction = 'newWeb' | 'bottomTerm' | 'projectInfo';

export interface PanelQuickActionItem {
  action: PanelQuickAction;
  icon: string;
  label: string;
  disabled: boolean;
}

export function panelQuickActionItems(
  t: Translator,
  options: { canOpenBrowser: boolean; canOpenBottomTerm: boolean },
): PanelQuickActionItem[] {
  return [
    {
      action: 'newWeb',
      icon: 'tab-new-right',
      label: t('panel.launcherNewWebTab'),
      disabled: !options.canOpenBrowser,
    },
    {
      action: 'bottomTerm',
      icon: 'terminal',
      label: t('panel.launcherBottomTerminal'),
      disabled: !options.canOpenBottomTerm,
    },
    {
      action: 'projectInfo',
      icon: 'info',
      label: t('panel.launcherProjectInfo'),
      disabled: false,
    },
  ];
}
