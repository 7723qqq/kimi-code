import { Feature } from '#/features/feature';
import { registerFeature } from '#/features/featureRegistry';

import { IAgentPersistentService } from './persistent';
import { AgentPersistentService } from './persistentService';

export class PersistentFeature extends Feature {
  static override readonly name = 'persistent';

  constructor() {
    super();
    this.contributeAgentService(IAgentPersistentService, AgentPersistentService);
  }
}

registerFeature(PersistentFeature);
