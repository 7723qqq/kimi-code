import { IFlagService } from '#/app/flag/flag';
import { LifecycleScope } from '#/app/scopes';
import { Feature } from '#/features/feature';
import { registerFeature } from '#/features/featureRegistry';

import './errors';
import './goalOptimizerProfile';
import { GOAL_OPTIMIZER_FLAG_ID, ISessionGoalOptimizerService } from './goalOptimizer';
import { SessionGoalOptimizerService } from './goalOptimizerService';

export class GoalOptimizerFeature extends Feature {
  static override readonly name = 'goalOptimizer';

  constructor(@IFlagService flags: IFlagService) {
    super();
    if (!flags.enabled(GOAL_OPTIMIZER_FLAG_ID)) return;
    this.contributeService(
      LifecycleScope.Session,
      ISessionGoalOptimizerService,
      SessionGoalOptimizerService,
    );
  }
}

registerFeature(GoalOptimizerFeature);
