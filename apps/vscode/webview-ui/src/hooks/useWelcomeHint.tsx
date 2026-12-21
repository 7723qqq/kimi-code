import { useState, useEffect, useMemo } from 'react';

import { t } from '@/i18n';
import { bridge } from '@/services';

export interface WelcomeHint {
  title: string;
  description: string;
  slashCommand?: string;
  component?: React.ReactNode;
}

function ShortcutRow({ kbd, children }: { kbd: string; children: React.ReactNode }) {
  return (
    <div className="flex justify-between items-start gap-3">
      <kbd className="kbd shrink-0">{kbd}</kbd>
      <span className="text-right">{children}</span>
    </div>
  );
}

function ShortcutGuide() {
  return (
    <div className="text-left text-xs mt-2 space-y-5 w-full max-w-96">
      <div>
        <div className="font-medium text-foreground mb-1.5">{t('welcomeHint.commandsTitle')}</div>
        <div className="text-muted-foreground space-y-1">
          <ShortcutRow kbd="/">{t('welcomeHint.viewAllCommands')}</ShortcutRow>
          <ShortcutRow kbd="/init">{t('welcomeHint.scanProject')}</ShortcutRow>
          <ShortcutRow kbd="/compact">{t('welcomeHint.trimContext')}</ShortcutRow>
        </div>
      </div>
      <div>
        <div className="font-medium text-foreground mb-1.5">{t('welcomeHint.tipsTitle')}</div>
        <div className="text-muted-foreground space-y-1">
          <ShortcutRow kbd="↑">{t('welcomeHint.browseHistory')}</ShortcutRow>
          <ShortcutRow kbd="@">{t('welcomeHint.addSearchFiles')}</ShortcutRow>
          <ShortcutRow kbd="Alt+K">{t('welcomeHint.addSelectedCode')}</ShortcutRow>
        </div>
      </div>
      <div>
        <div className="font-medium text-foreground mb-1.5">{t('welcomeHint.proTipsTitle')}</div>
        <ul className="list-disc list-outside pl-4 text-muted-foreground space-y-1">
          <li>{t('welcomeHint.yoloTip')}</li>
          <li>{t('welcomeHint.agentMdTip')}</li>
          <li>{t('welcomeHint.thinkingTip')}</li>
        </ul>
      </div>
    </div>
  );
}

function firstTimeHint(): WelcomeHint {
  return {
    title: t('welcomeHint.quickStartTitle'),
    description: '',
    component: <ShortcutGuide />,
  };
}

function agentMdHint(): WelcomeHint {
  return {
    title: t('welcomeHint.agentMdTitle'),
    description: t('welcomeHint.agentMdDesc'),
    slashCommand: '/init',
  };
}

function hintsPool(): WelcomeHint[] {
  return [
    firstTimeHint(),
    agentMdHint(),
    {
      title: t('welcomeHint.referenceCodeTitle'),
      description: t('welcomeHint.referenceCodeDesc'),
    },
    {
      title: t('welcomeHint.seeWhatCanDoTitle'),
      description: t('welcomeHint.seeWhatCanDoDesc'),
    },
    {
      title: t('welcomeHint.deeperAnalysisTitle'),
      description: t('welcomeHint.deeperAnalysisDesc'),
    },
    {
      title: t('welcomeHint.moreThanCodeTitle'),
      description: t('welcomeHint.moreThanCodeDesc'),
    },
    {
      title: t('welcomeHint.moreToolsTitle'),
      description: t('welcomeHint.moreToolsDesc'),
    },
    {
      title: t('welcomeHint.fewerInterruptionsTitle'),
      description: t('welcomeHint.fewerInterruptionsDesc'),
    },
    {
      title: t('welcomeHint.contextLongTitle'),
      description: t('welcomeHint.contextLongDesc'),
      slashCommand: '/compact',
    },
  ];
}

function pickRandom<T>(arr: T[]): T {
  return arr[Math.floor(Math.random() * arr.length)];
}

function withProbability(p: number): boolean {
  return Math.random() < p;
}

export function useWelcomeHint(): WelcomeHint {
  const [hasAgentMd, setHasAgentMd] = useState<boolean | null>(null);
  const [hasHistory, setHasHistory] = useState<boolean | null>(null);

  useEffect(() => {
    bridge
      .checkFileExists('AGENT.md')
      .then(setHasAgentMd)
      .catch(() => setHasAgentMd(false));
    bridge
      .getKimiSessions()
      .then((s) => setHasHistory(s.length > 0))
      .catch(() => setHasHistory(false));
  }, []);

  return useMemo(() => {
    if (hasHistory === false) {
      return firstTimeHint();
    }
    if (hasAgentMd === false && withProbability(0.3)) {
      return agentMdHint();
    }
    return pickRandom(hintsPool());
  }, [hasAgentMd, hasHistory]);
}
