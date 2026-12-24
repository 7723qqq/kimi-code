import { createDecorator, type ServiceIdentifier } from '#/_base/di/instantiation';
import type { SwarmModeTrigger } from '#/features/swarm/agent/swarm';

export type ExclusiveReviewMode = 'hello-world' | 'plan' | 'spec' | 'swarm' | 'tower' | 'superagent';

export interface ModeSwitchOptions {
  readonly trigger?: SwarmModeTrigger;
}

export interface IAgentModeMutexService {
  readonly _serviceBrand: undefined;

  activeMode(): ExclusiveReviewMode | null;

  activeModes(): readonly ExclusiveReviewMode[];

  beforeTowerEnter(): Promise<void>;

  switchTo(target: ExclusiveReviewMode, options?: ModeSwitchOptions): Promise<void>;

  leave(target: ExclusiveReviewMode): Promise<void>;
}

export const IAgentModeMutexService: ServiceIdentifier<IAgentModeMutexService> =
  createDecorator<IAgentModeMutexService>('agentModeMutexService');
