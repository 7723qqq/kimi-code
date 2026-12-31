import {
  DEFAULT_KIMI_CODE_BASE_URL,
  DEFAULT_KIMI_CODE_OAUTH_HOST,
  kimiCodeEnvBaseUrl,
  kimiCodeEnvOAuthHost,
} from '@moonshot-ai/kimi-code-account';
import {
  KIMI_OPEN_PLATFORM_API_BASE_CN,
  KIMI_OPEN_PLATFORM_API_BASE_GLOBAL,
  KIMI_OPEN_PLATFORM_CONSOLE_CN,
  KIMI_OPEN_PLATFORM_CONSOLE_GLOBAL,
} from '@moonshot-ai/runtime-shared';
import { z } from 'zod';

export type KimiRegion = 'mainland-cn' | 'global';

export const kimiRegionSchema = z.enum(['mainland-cn', 'global']);

export interface KimiRegionProfile {
  readonly oauthHost: string;
  readonly baseUrl: string;
  readonly cdnBase: string;
  readonly siteBase: string;
  readonly telemetryEndpoint?: string;
  readonly relayOrigin: string;
  readonly openPlatformApiBase: string;
  readonly openPlatformConsole: string;
}

export const KIMI_REGION_PROFILES: Record<KimiRegion, KimiRegionProfile> = {
  'mainland-cn': {
    oauthHost: DEFAULT_KIMI_CODE_OAUTH_HOST,
    baseUrl: DEFAULT_KIMI_CODE_BASE_URL,
    cdnBase: 'https://code.kimi.com/kimi-code',
    siteBase: 'https://www.kimi.com',
    telemetryEndpoint: 'https://telemetry-logs.kimi.com/v1/event',
    relayOrigin: 'https://code-rc.kimi.com',
    openPlatformApiBase: KIMI_OPEN_PLATFORM_API_BASE_CN,
    openPlatformConsole: KIMI_OPEN_PLATFORM_CONSOLE_CN,
  },
  global: {
    oauthHost: 'https://auth.kimi.ai',
    baseUrl: 'https://api.kimi.ai/coding/v1',
    cdnBase: 'https://code.kimi.ai/kimi-code',
    siteBase: 'https://www.kimi.ai',
    telemetryEndpoint: 'https://telemetry-logs.kimi.ai/v1/event',
    relayOrigin: 'https://code-rc.kimi.ai',
    openPlatformApiBase: KIMI_OPEN_PLATFORM_API_BASE_GLOBAL,
    openPlatformConsole: KIMI_OPEN_PLATFORM_CONSOLE_GLOBAL,
  },
};

export function kimiRegionProfile(region: KimiRegion): KimiRegionProfile {
  return KIMI_REGION_PROFILES[region];
}

export function kimiCdnContentUrl(path: string): string {
  return `https://cdn.kimi.com/${path.replace(/^\/+/, '')}`;
}

export function kimiRegionLoginHosts(
  region: KimiRegion,
  env: NodeJS.ProcessEnv = process.env,
): { readonly oauthHost: string; readonly baseUrl: string } | undefined {
  if (kimiCodeEnvOAuthHost(env) !== undefined || kimiCodeEnvBaseUrl(env) !== undefined) {
    return undefined;
  }
  const profile = kimiRegionProfile(region);
  return { oauthHost: profile.oauthHost, baseUrl: profile.baseUrl };
}
