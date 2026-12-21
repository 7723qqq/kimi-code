import { Service } from '#/_base/di/service';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import { IAgentStateService } from '#/agent/state/agentState';
import {
  resolveReminderCadence,
  type ReminderCadenceDisclosure,
} from '#/features/reminder/reminderCadence';
import type { IAgentReminderService } from '#/features/reminder/reminderService';
import { specRunKey } from '#/features/spec/run/specRunOps';
import { IAgentSpecService } from '#/features/spec/spec';
import { defineState } from '#/state/state';

import SPEC_MODE_EXIT_REMINDER from './spec-mode-exit-reminder.md?raw';
import SPEC_MODE_FULL_REMINDER from './spec-mode-full-reminder.md?raw';
import SPEC_MODE_REENTRY_REMINDER from './spec-mode-reentry-reminder.md?raw';
import SPEC_MODE_SPARSE_REMINDER from './spec-mode-sparse-reminder.md?raw';

const SPEC_MODE_DEDUP_MIN_TURNS = 2;
const SPEC_MODE_FULL_REFRESH_TURNS = 5;
const SPEC_MODE_INJECTION_VARIANT = 'spec_mode';

interface SpecModeReminderDisclosure extends ReminderCadenceDisclosure {
  readonly kind: typeof SPEC_MODE_INJECTION_VARIANT;
}

export const specWasActiveKey = defineState<boolean>('spec.wasActive', () => false);

export class SpecModeInjection extends Service {
  constructor(
    injector: IAgentReminderService,
    @IAgentSpecService private readonly spec: IAgentSpecService,
    @IAgentContextMemoryService private readonly context: IAgentContextMemoryService,
    @IAgentStateService private readonly states: IAgentStateService,
  ) {
    super();
    this.states.contributeState(specWasActiveKey);

    this._register(
      injector.register<SpecModeReminderDisclosure>(
        SPEC_MODE_INJECTION_VARIANT,
        async ({ lastInjectedAt, lastDisclosure }) => {
          const run = this.states.get(specRunKey);
          if (run.phase === 'implementing' || run.phase === 'verifying') return;
          const data = await this.spec.status();
          if (data === null) {
            if (!this.states.get(specWasActiveKey)) return;
            this.states.set(specWasActiveKey, false);
            if (run.phase === 'complete' || run.phase === 'blocked') return;
            return SPEC_MODE_EXIT_REMINDER;
          }
          const specDir = data.dir;
          if (!this.states.get(specWasActiveKey)) {
            this.states.set(specWasActiveKey, true);
            const hasContent = Object.values(data.files).some(
              (content) => content.trim().length > 0,
            );
            const body = hasContent ? SPEC_MODE_REENTRY_REMINDER : SPEC_MODE_FULL_REMINDER;
            return specModeReminder(body, specDir, 0);
          }
          const cadence = resolveReminderCadence({
            lastInjectedAt,
            history: this.context.get(),
            turnsSinceFull: lastDisclosure?.turnsSinceFull ?? 0,
            sparseAfterTurns: SPEC_MODE_DEDUP_MIN_TURNS,
            fullAfterTurns: SPEC_MODE_FULL_REFRESH_TURNS,
            refreshOnUserMessage: 'any',
          });
          if (cadence.variant === 'full') {
            return specModeReminder(SPEC_MODE_FULL_REMINDER, specDir, 0);
          }
          if (cadence.variant === 'sparse') {
            return specModeReminder(SPEC_MODE_SPARSE_REMINDER, specDir, cadence.turnsSinceFull);
          }
          return;
        },
      ),
    );
  }
}

function specModeReminder(body: string, specDir: string, turnsSinceFull: number) {
  return {
    content: withSpecDirFooter(body, specDir),
    disclosure: { kind: SPEC_MODE_INJECTION_VARIANT, turnsSinceFull } as const,
  };
}

function withSpecDirFooter(body: string, specDir: string): string {
  if (specDir.length === 0) return body;
  return `${body}\n\nSpec directory: ${specDir}`;
}
