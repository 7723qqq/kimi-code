import type { SessionMode } from '@agentclientprotocol/sdk';
import type { PermissionMode } from '@moonshot-ai/agent-core-v2';
import { t } from '@moonshot-ai/kimi-i18n';

export function acpModes(): readonly SessionMode[] {
  return [
    {
      id: 'default',
      name: t('acp.modes.default.name'),
      description: t('acp.modes.default.description'),
    },
    {
      id: 'plan',
      name: t('acp.modes.plan.name'),
      description: t('acp.modes.plan.description'),
    },
    {
      id: 'auto',
      name: t('acp.modes.auto.name'),
      description: t('acp.modes.auto.description'),
    },
    {
      id: 'yolo',
      name: t('acp.modes.yolo.name'),
      description: t('acp.modes.yolo.description'),
    },
  ];
}

export const ACP_MODES = acpModes();

export const DEFAULT_MODE_ID = 'default' as const;

export type AcpModeId = 'default' | 'plan' | 'auto' | 'yolo';

export function isAcpModeId(value: unknown): value is AcpModeId {
  return value === 'default' || value === 'plan' || value === 'auto' || value === 'yolo';
}

export interface AcpModeToggles {
  readonly plan: boolean;
  readonly permission: PermissionMode;
}

export function acpModeToToggles(id: AcpModeId): AcpModeToggles {
  switch (id) {
    case 'default':
      return { plan: false, permission: 'manual' };
    case 'plan':
      return { plan: true, permission: 'manual' };
    case 'auto':
      return { plan: false, permission: 'auto' };
    case 'yolo':
      return { plan: false, permission: 'yolo' };
    default: {
      const _exhaustive: never = id;
      throw new Error(`Unhandled AcpModeId: ${String(_exhaustive)}`);
    }
  }
}