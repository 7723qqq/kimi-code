import { Service } from '#/_base/di/service';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import { IFlagService } from '#/app/flag/flag';
import {
  resolveReminderCadence,
  type ReminderCadenceDisclosure,
} from '#/features/reminder/reminderCadence';
import type { IAgentReminderService } from '#/features/reminder/reminderService';
import type { ContextInjectionResult } from '#/features/reminder/types';
import { IAgentTowerService, TOWER_FLAG_ID } from '#/features/tower/tower';

import TOWER_MODE_EXIT_REMINDER from './tower-mode-exit-reminder.md?raw';
import TOWER_MODE_FULL_REMINDER from './tower-mode-full-reminder.md?raw';
import TOWER_MODE_SPARSE_REMINDER from './tower-mode-sparse-reminder.md?raw';

const TOWER_MODE_DEDUP_MIN_TURNS = 2;
const TOWER_MODE_FULL_REFRESH_TURNS = 5;
const TOWER_MODE_INJECTION_VARIANT = 'tower_mode';
const TOWER_MODE_EXIT_DISCLOSURE = 'exit';

interface TowerModeReminderDisclosure extends ReminderCadenceDisclosure {
  readonly kind: typeof TOWER_MODE_INJECTION_VARIANT;
}

export class TowerModeInjection extends Service {
  constructor(
    injector: IAgentReminderService,
    @IAgentTowerService private readonly tower: IAgentTowerService,
    @IAgentContextMemoryService private readonly context: IAgentContextMemoryService,
    @IFlagService private readonly flags: IFlagService,
  ) {
    super();
    this._register(
      injector.register<TowerModeReminderDisclosure | typeof TOWER_MODE_EXIT_DISCLOSURE>(
        TOWER_MODE_INJECTION_VARIANT,
        ({ injectedPositions, lastInjectedAt, lastDisclosure }) => {
          if (!this.tower.isActive) {
            if (injectedPositions.length === 0 || lastDisclosure === TOWER_MODE_EXIT_DISCLOSURE) {
              return undefined;
            }
            return { content: TOWER_MODE_EXIT_REMINDER, disclosure: TOWER_MODE_EXIT_DISCLOSURE };
          }
          if (!this.flags.enabled(TOWER_FLAG_ID)) return undefined;
          if (injectedPositions.length === 0 || lastDisclosure === TOWER_MODE_EXIT_DISCLOSURE) {
            return reminderResult(TOWER_MODE_FULL_REMINDER, 0);
          }
          const cadence = resolveReminderCadence({
            lastInjectedAt,
            history: this.context.get(),
            turnsSinceFull:
              typeof lastDisclosure === 'object' && lastDisclosure !== null
                ? lastDisclosure.turnsSinceFull
                : 0,
            sparseAfterTurns: TOWER_MODE_DEDUP_MIN_TURNS,
            fullAfterTurns: TOWER_MODE_FULL_REFRESH_TURNS,
            refreshOnUserMessage: 'after_assistant',
          });
          if (cadence.variant === 'full') return reminderResult(TOWER_MODE_FULL_REMINDER, 0);
          if (cadence.variant === 'sparse') {
            return reminderResult(TOWER_MODE_SPARSE_REMINDER, cadence.turnsSinceFull);
          }
          return undefined;
        },
      ),
    );
  }
}

function reminderResult(
  body: string,
  turnsSinceFull: number,
): ContextInjectionResult<TowerModeReminderDisclosure> {
  return {
    content: body,
    disclosure: { kind: TOWER_MODE_INJECTION_VARIANT, turnsSinceFull },
  };
}
