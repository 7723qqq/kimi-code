import { createUserMessage } from '@moonshot-ai/core/llm/message';

import { Disposable } from '#/_base/di/lifecycle';
import { ILogService } from '#/_base/log/log';
import { userCancellationReason } from '#/_base/utils/abort';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import { isUndoAnchor } from '#/agent/contextMemory/conversationTime';
import type { ContextMessage, PromptOrigin } from '#/agent/contextMemory/types';
import { isVacuousContentPart } from '#/agent/contextMemory/vacuousContent';
import { IAgentLoopService } from '#/agent/loop/loop';
import { TurnCancel } from '#/agent/loop/turnOps';
import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { IAgentStateService } from '#/agent/state/agentState';
import { wrapSystemReminder } from '#/features/reminder/systemReminder';
import type { Event2 } from '#/app/event/event2';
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
    const history = this.context.get();
    const last = lastComparableMessage(history)?.origin;
    if (last?.kind === 'injection' && last.variant === INTERRUPTION_REMINDER_VARIANT) return;
    if (!this.markRecorded(turnId)) return;
    const ownerPromptId = history.findLast(isUndoAnchor)?.id;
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
    this.loop.remind(
      createUserMessage(wrapSystemReminder(INTERRUPTION_REMINDER), {
        origin: {
          kind: 'injection',
          variant: INTERRUPTION_REMINDER_VARIANT,
          ...(ownerPromptId === undefined ? {} : { ownerPromptId }),
        } as PromptOrigin,
      }),
    );
  }

  private markRecorded(turnId: number): boolean {
    if (this.recordedTurns.has(turnId)) return false;
    this.recordedTurns.add(turnId);
    return true;
  }

  constructor(
    @IAgentLoopService private readonly loop: IAgentLoopService,
    @IAgentContextMemoryService private readonly context: IAgentContextMemoryService,
    @IAgentStateService agentState: IAgentStateService,
    @IEventDispatcher private readonly dispatcher: IEventDispatcher,
    @IAgentScopeContext private readonly scope: IAgentScopeContext,
    @ILogService private readonly log: ILogService,
  ) {
    super();
    agentState.contributeState(interruptionReminderKey);
    this._register(this.dispatcher.onDidDispatch(TurnCancel, (event) => {
      if (event.target !== 'active' || event.reason !== 'user_cancelled') return;
      const turnId = event.turnId ?? this.loop.snapshot().activeTurnId;
      if (turnId === undefined) return;
      this.notifyUserCancellation(turnId, userCancellationReason());
    }));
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
