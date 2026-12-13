import { Service } from '#/_base/di/service';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import {
  resolveReminderCadence,
  type ReminderCadenceDisclosure,
} from '#/features/reminder/reminderCadence';
import type { IAgentReminderService } from '#/features/reminder/reminderService';
import type { ContextInjectionResult } from '#/features/reminder/types';

import SUPERAGENT_MODE_EXIT_REMINDER from './superagent-mode-exit-reminder.md?raw';
import SUPERAGENT_MODE_FULL_REMINDER from './superagent-mode-full-reminder.md?raw';
import SUPERAGENT_MODE_SPARSE_REMINDER from './superagent-mode-sparse-reminder.md?raw';
import { IAgentSuperAgentModeService } from './superAgentMode';
import {
  renderSuperAgentStateDelta,
  superAgentStateSnapshot,
  type SuperAgentStateCounts,
  type SuperAgentStateSnapshot,
  type SuperAgentStateSpaceView,
  type SuperAgentStateTicketView,
} from './superAgentStateBlock';

const SUPERAGENT_MODE_DEDUP_MIN_TURNS = 2;
const SUPERAGENT_MODE_FULL_REFRESH_TURNS = 5;
const SUPERAGENT_MODE_INJECTION_VARIANT = 'superagent_mode';
const SUPERAGENT_STATE_INJECTION_VARIANT = 'superagent_state';
const SUPERAGENT_MODE_EXIT_DISCLOSURE = 'exit';

interface SuperAgentModeReminderDisclosure extends ReminderCadenceDisclosure {
  readonly kind: typeof SUPERAGENT_MODE_INJECTION_VARIANT;
}

export interface SuperAgentModeState {
  readonly counts: SuperAgentStateCounts;
  readonly views: readonly SuperAgentStateTicketView[];
  readonly spaces: readonly SuperAgentStateSpaceView[];
}

export class SuperAgentModeInjection extends Service {
  private lastState: SuperAgentStateSnapshot | undefined;

  constructor(
    injector: IAgentReminderService,
    @IAgentSuperAgentModeService private readonly mode: IAgentSuperAgentModeService,
    @IAgentContextMemoryService private readonly context: IAgentContextMemoryService,
    private readonly readState: () => SuperAgentModeState | undefined,
  ) {
    super();
    this._register(
      injector.register<SuperAgentModeReminderDisclosure | typeof SUPERAGENT_MODE_EXIT_DISCLOSURE>(
        SUPERAGENT_MODE_INJECTION_VARIANT,
        ({ injectedPositions, lastInjectedAt, lastDisclosure }) => {
          if (!this.mode.isActive) {
            if (
              injectedPositions.length === 0 ||
              lastDisclosure === SUPERAGENT_MODE_EXIT_DISCLOSURE
            ) {
              return;
            }
            return {
              content: SUPERAGENT_MODE_EXIT_REMINDER,
              disclosure: SUPERAGENT_MODE_EXIT_DISCLOSURE,
            };
          }
          if (
            injectedPositions.length === 0 ||
            lastDisclosure === SUPERAGENT_MODE_EXIT_DISCLOSURE
          ) {
            return reminderResult(SUPERAGENT_MODE_FULL_REMINDER, 0);
          }
          const cadence = resolveReminderCadence({
            lastInjectedAt,
            history: this.context.get(),
            turnsSinceFull:
              typeof lastDisclosure === 'object' && lastDisclosure !== null
                ? lastDisclosure.turnsSinceFull
                : 0,
            sparseAfterTurns: SUPERAGENT_MODE_DEDUP_MIN_TURNS,
            fullAfterTurns: SUPERAGENT_MODE_FULL_REFRESH_TURNS,
            refreshOnUserMessage: 'after_assistant',
          });
          if (cadence.variant === 'full') return reminderResult(SUPERAGENT_MODE_FULL_REMINDER, 0);
          if (cadence.variant === 'sparse') {
            return reminderResult(SUPERAGENT_MODE_SPARSE_REMINDER, cadence.turnsSinceFull);
          }
          return;
        },
      ),
    );
    this._register(
      injector.register(SUPERAGENT_STATE_INJECTION_VARIANT, ({ injectedPositions }) => {
        if (!this.mode.isActive) {
          this.lastState = undefined;
          return;
        }
        const current = this.readState();
        if (current === undefined) return;
        const snapshot = superAgentStateSnapshot(current.counts, current.views, current.spaces);
        const previous = injectedPositions.length === 0 ? undefined : this.lastState;
        const content = renderSuperAgentStateDelta(previous, snapshot);
        if (content !== undefined) this.lastState = snapshot;
        return content;
      }),
    );
  }

  reset(): void {
    this.lastState = undefined;
  }
}

function reminderResult(
  body: string,
  turnsSinceFull: number,
): ContextInjectionResult<SuperAgentModeReminderDisclosure> {
  return {
    content: body,
    disclosure: { kind: SUPERAGENT_MODE_INJECTION_VARIANT, turnsSinceFull },
  };
}
