import { createDecorator } from '#/_base/di/instantiation';
import { MAIN_AGENT_ID } from '#/session/agentLifecycle/agentLifecycle';

export const PERSISTENT_INJECTION_VARIANT = 'persistent';

export const PERSISTENT_DEADLINE_MS = 24 * 60 * 60 * 1000;

export const PERSISTENT_RENEWAL_INTERVAL_MS = 12 * 60 * 60 * 1000;

export interface PersistentInjectionDisclosure {
  readonly kind: 'persistent';
  readonly renewedAt: number;
  readonly deadlineAt: number;
}

export interface PersistentInjectionPlan {
  readonly kind: 'full' | 'renewal';
  readonly renewedAt: number;
  readonly deadlineAt: number;
}

export interface PersistentInjectionInput {
  readonly agentId: string;
  readonly enabled: boolean;
  readonly isNewTurn: boolean;
  readonly now: number;
  readonly lastDisclosure?: PersistentInjectionDisclosure;
}

export function planPersistentInjection(
  input: PersistentInjectionInput,
): PersistentInjectionPlan | undefined {
  if (!input.enabled || input.agentId !== MAIN_AGENT_ID) return undefined;
  if (input.isNewTurn || input.lastDisclosure === undefined) {
    return { kind: 'full', renewedAt: input.now, deadlineAt: input.now + PERSISTENT_DEADLINE_MS };
  }
  if (input.now - input.lastDisclosure.renewedAt < PERSISTENT_RENEWAL_INTERVAL_MS) return undefined;
  return { kind: 'renewal', renewedAt: input.now, deadlineAt: input.now + PERSISTENT_DEADLINE_MS };
}

export interface IAgentPersistentService {
  readonly _serviceBrand: undefined;
}

export const IAgentPersistentService =
  createDecorator<IAgentPersistentService>('agentPersistentService');
