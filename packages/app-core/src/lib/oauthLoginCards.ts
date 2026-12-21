
import type { OAuthRegion } from '../api/types';

export type OAuthRegionSupport = 'pending' | 'supported' | 'unsupported';

export interface OAuthLoginCard {
  region?: OAuthRegion;
  titleKey: string;
  hintKey?: string;
  domain?: string;
  disabled: boolean;
}

export interface OAuthLoginCardSpec {
  region: OAuthRegion;
  titleKey: string;
  hintKey?: string;
  domain?: string;
}

export function resolveOAuthLoginCards(
  support: OAuthRegionSupport,
  regionCards: ReadonlyArray<OAuthLoginCardSpec>,
  fallbackCard: { titleKey: string; hintKey: string },
): OAuthLoginCard[] {
  if (support === 'unsupported') {
    return [{ titleKey: fallbackCard.titleKey, hintKey: fallbackCard.hintKey, disabled: false }];
  }
  return regionCards.map((card) => ({ ...card, disabled: support === 'pending' }));
}

export interface OpenPlatformLoginOption {
  readonly id: string;
  readonly name: string;
  readonly consoleHost: string;
}

export const OPEN_PLATFORM_LOGIN_OPTIONS: readonly OpenPlatformLoginOption[] = [
  {
    id: 'moonshot-cn',
    name: 'Kimi Platform (API key · platform.kimi.com)',
    consoleHost: 'platform.kimi.com',
  },
  {
    id: 'moonshot-ai',
    name: 'Kimi Platform (API key · platform.kimi.ai)',
    consoleHost: 'platform.kimi.ai',
  },
  {
    id: 'google-aistudio',
    name: 'Google AI Studio (API key · aistudio.google.com)',
    consoleHost: 'aistudio.google.com',
  },
];
