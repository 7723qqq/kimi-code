import { Service } from '#/_base/di/service';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import { IAgentStateService } from '#/agent/state/agentState';
import {
  resolveReminderCadence,
  type ReminderCadenceDisclosure,
} from '#/features/reminder/reminderCadence';
import type { IAgentReminderService } from '#/features/reminder/reminderService';
import { IAgentSpecService } from '#/features/spec/spec';

import RUN_FULL_REMINDER from './spec-run-full-reminder.md?raw';
import RUN_SPARSE_REMINDER from './spec-run-sparse-reminder.md?raw';
import { specRunKey } from './specRunOps';

const RUN_DEDUP_MIN_TURNS = 2;
const RUN_FULL_REFRESH_TURNS = 5;
const RUN_INJECTION_VARIANT = 'spec_run';

export class SpecRunInjection extends Service {
  constructor(
    injector: IAgentReminderService,
    @IAgentSpecService private readonly spec: IAgentSpecService,
    @IAgentContextMemoryService private readonly context: IAgentContextMemoryService,
    @IAgentStateService private readonly states: IAgentStateService,
  ) {
    super();
    this._register(
      injector.register<ReminderCadenceDisclosure>(
        RUN_INJECTION_VARIANT,
        async ({ lastInjectedAt, lastDisclosure }) => {
          const run = this.states.get(specRunKey);
          if (run.phase !== 'implementing' && run.phase !== 'verifying') return;
          const data = await this.spec.status();
          if (data === null) return;
          const cadence = resolveReminderCadence({
            lastInjectedAt,
            history: this.context.get(),
            turnsSinceFull: lastDisclosure?.turnsSinceFull ?? 0,
            sparseAfterTurns: RUN_DEDUP_MIN_TURNS,
            fullAfterTurns: RUN_FULL_REFRESH_TURNS,
            refreshOnUserMessage: 'any',
          });
          if (cadence.variant === null) return;
          const body = cadence.variant === 'full' ? RUN_FULL_REMINDER : RUN_SPARSE_REMINDER;
          return {
            content: `${body}\n\nSpec directory: ${data.dir}`,
            disclosure: { turnsSinceFull: cadence.turnsSinceFull },
          };
        },
      ),
    );
  }
}
