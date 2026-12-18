import { Disposable } from '#/_base/di/lifecycle';
import { userCancellationReason } from '#/_base/utils/abort';
import { ILogService } from '#/_base/log/log';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import { isUndoAnchor } from '#/agent/contextMemory/conversationTime';
import type { ContextMessage } from '#/agent/contextMemory/types';
import { isVacuousContentPart } from '#/agent/contextMemory/vacuousContent';
import { CoreLoopEvent } from '#/agent/loop/coreLoopEvent';
import { TurnCancel } from '#/agent/loop/turnOps';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { IAgentStateService } from '#/agent/state/agentState';
import type { Event2 } from '#/app/event/event2';
import { IEventBus } from '#/app/event/eventBus';
import { IAgentReminderService } from '#/features/reminder/reminderService';
import { IEventDispatcher } from '#/state/eventDispatcher';

import type { IAgentInterruptionReminderService } from './interruptionReminder';
import {
  INTERRUPTION_REMINDER_VARIANT,
  InterruptionCancellationRequested,
  InterruptionReminderRecorded,
  interruptionReminderKey,
} from './interruptionReminderOps';

const INTERRUPTION_REMINDER = [
  'The previous turn was interrupted by the user before completion;',
  'any partial output shown above is incomplete.',
  "The user's next message continues the conversation.",
].join(' ');

export class AgentInterruptionReminderService
  extends Disposable
  implements IAgentInterruptionReminderService
{

  declare readonly _serviceBrand: undefined;
  private readonly recordedTurns = new Set<number>();

  notifyUserCancellation(turnId: number, _reason?: unknown): void {
    if (!this.markRecorded(turnId)) return;
    const ownerPromptId = this.context.get().findLast(isUndoAnchor)?.id;
    this.dispatch(
      new InterruptionCancellationRequested({
        agentId: this.scope.agentId,
        turnId,
        ownerPromptId,
      }),
    );
    this.dispatch(
      new InterruptionReminderRecorded({
        agentId: this.scope.agentId,
        turnId,
      }),
    );
  }

  private markRecorded(turnId: number): boolean {
    if (this.recordedTurns.has(turnId)) return false;
    this.recordedTurns.add(turnId);
    return true;
  }

  constructor(
    @IEventBus eventBus: IEventBus,
    @IAgentContextMemoryService private readonly context: IAgentContextMemoryService,
    @IAgentReminderService private readonly reminder: IAgentReminderService,
    @IAgentStateService agentState: IAgentStateService,
    @IEventDispatcher private readonly dispatcher: IEventDispatcher,
    @IAgentScopeContext private readonly scope: IAgentScopeContext,
    @ILogService private readonly log: ILogService,
  ) {
    super();
    agentState.contributeState(interruptionReminderKey);
    this._register(this.dispatcher.onDidDispatch(TurnCancel, (event) => {
      if (event.target !== 'active' || event.reason !== 'user_cancelled') return;
      if (event.turnId === undefined) return;
      this.notifyUserCancellation(event.turnId, userCancellationReason());
    }));
    this._register(
      eventBus.subscribe(CoreLoopEvent, (envelope) => {
        if (envelope.event.type !== 'turn.ended' || envelope.committed === undefined) return;
        const event = envelope.committed;
        if (event.reason !== 'cancelled' || event.interruptReason !== 'user_cancelled') return;
        const history = this.context.get();
        const origin = lastComparableMessage(history)?.origin;
        if (origin?.kind === 'injection' && origin.variant === INTERRUPTION_REMINDER_VARIANT)
          return;
        const ownerPromptId = history.findLast(isUndoAnchor)?.id;
        const recorded = this.markRecorded(event.turnId);
        if (recorded) {
          this.dispatch(
            new InterruptionCancellationRequested({
              agentId: this.scope.agentId,
              turnId: event.turnId,
              ownerPromptId,
            }),
          );
        }
        this.reminder.notify(INTERRUPTION_REMINDER, {
          variant: INTERRUPTION_REMINDER_VARIANT,
          ownerPromptId,
        });
        if (recorded) {
          this.dispatch(
            new InterruptionReminderRecorded({
              agentId: this.scope.agentId,
              turnId: event.turnId,
            }),
          );
        }
      }),
    );
  }

  private dispatch(event: Event2<any>): void {
    void this.dispatcher.dispatch(event).catch((error: unknown) => {
      this.log.warn('interruptionReminder.dispatchFailed', { event: event.type, error });
    });
  }
}

function lastComparableMessage(messages: readonly ContextMessage[]): ContextMessage | undefined {
  for (let index = messages.length - 1; index >= 0; index--) {
    const message = messages[index]!;
    if (message.role === 'user' && message.content.length === 0) continue;
    if (
      message.role === 'assistant' &&
      message.partial === true &&
      message.toolCalls.length === 0 &&
      message.content.every(isVacuousContentPart)
    ) {
      continue;
    }
    return message;
  }
  return undefined;
}

