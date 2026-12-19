import { ScopeActivation } from '#/_base/di/instantiation';
import { Feature } from '#/features/feature';
import { registerFeature } from '#/features/featureRegistry';

import './completionGuardConfigSection';
import { ICompletionGuardService } from './completionGuard';
import { CompletionGuardService } from './completionGuardService';

export class CompletionGuardFeature extends Feature {
  static override readonly name = 'completionGuard';

  constructor() {
    super();
    this.contributeAgentService(ICompletionGuardService, CompletionGuardService, {
      activation: ScopeActivation.OnScopeCreated,
    });
  }
}

registerFeature(CompletionGuardFeature);
