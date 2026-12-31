import {
  KIMI_OPEN_PLATFORM_API_BASE_CN,
  KIMI_OPEN_PLATFORM_API_BASE_GLOBAL,
  KIMI_OPEN_PLATFORM_CONSOLE_CN,
  KIMI_OPEN_PLATFORM_CONSOLE_GLOBAL,
} from '@moonshot-ai/runtime-shared';

export interface OpenPlatformDefinition {
  readonly id: string;
  readonly name: string;
  readonly baseUrl: string;
  readonly consoleUrl?: string;
  readonly providerType?: string;
  readonly allowedPrefixes?: readonly string[] | undefined;
}

export const OPEN_PLATFORMS: readonly OpenPlatformDefinition[] = [
  {
    id: 'moonshot-cn',
    name: 'Kimi Platform (API key · platform.kimi.com)',
    baseUrl: KIMI_OPEN_PLATFORM_API_BASE_CN,
    consoleUrl: KIMI_OPEN_PLATFORM_CONSOLE_CN,
    allowedPrefixes: ['kimi-k'],
  },
  {
    id: 'moonshot-ai',
    name: 'Kimi Platform (API key · platform.kimi.ai)',
    baseUrl: KIMI_OPEN_PLATFORM_API_BASE_GLOBAL,
    consoleUrl: KIMI_OPEN_PLATFORM_CONSOLE_GLOBAL,
    allowedPrefixes: ['kimi-k'],
  },
  {
    id: 'google-aistudio',
    name: 'Google AI Studio (API key · aistudio.google.com)',
    baseUrl: 'https://generativelanguage.googleapis.com',
    consoleUrl: 'https://aistudio.google.com',
    providerType: 'google-genai',
  },
];

export function getOpenPlatformById(id: string): OpenPlatformDefinition | undefined {
  return OPEN_PLATFORMS.find((p) => p.id === id);
}

export function isOpenPlatformId(id: string): boolean {
  return OPEN_PLATFORMS.some((p) => p.id === id);
}
