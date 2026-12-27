import {
  CoreLoopEvent,
  IAgentLifecycleService,
  IAgentLoopService,
  IEventBus,
  interactions,
  PromptAborted,
  PromptQueued,
  PromptSteered,
  PromptSubmitted,
  type IDisposable,
  type ISessionScopeHandle,
  type LoopSnapshot,
  type PromptState,
} from '@moonshot-ai/agent-core-v2';
import type { LoopEmitted } from '@moonshot-ai/core/loop/index';

import { MAIN_AGENT_ID } from '../../transport/mainAgent';
import { listPendingInteractions } from '../../protocol/interaction-wire';
import { promptIntake } from '../promptIntake/promptIntake';

export interface SessionStopPoint extends IDisposable {
  reached(): boolean;
}

export function watchSessionStopPoint(
  session: ISessionScopeHandle,
  sessionId: string,
  onReached: () => void,
): SessionStopPoint {
  const work = new MainAgentWork();
  const subscriptions: IDisposable[] = [];
  let disposed = false;
  const reached = (): boolean =>
    listPendingInteractions(sessionId).length > 0
    || (work.idle() && promptIntake.inFlight(sessionId, MAIN_AGENT_ID).length === 0);
  const check = (): void => {
    if (!disposed && reached()) onReached();
  };
  const main = session.accessor.get(IAgentLifecycleService).handleOf(MAIN_AGENT_ID);
  if (main !== undefined) {
    const loop = main.accessor.get(IAgentLoopService);
    work.seed(loop.snapshot());
    work.observeInFlight(promptIntake.inFlight(sessionId, MAIN_AGENT_ID));
    const bus = main.accessor.get(IEventBus);
    subscriptions.push(
      promptIntake.onDidChange((changedSessionId) => {
        if (changedSessionId !== sessionId) return;
        for (const promptId of work.untracked()) {
          const snapshot = loop.promptSnapshot(promptId);
          if (snapshot !== undefined && !isTerminal(snapshot.state)) work.receive(promptId);
        }
        work.observeInFlight(promptIntake.inFlight(sessionId, MAIN_AGENT_ID));
        check();
      }),
      bus.subscribe(PromptSubmitted, (event) => {
        work.receive(event.promptId);
        check();
      }),
      bus.subscribe(PromptQueued, (event) => {
        work.receive(event.promptId);
        check();
      }),
      bus.subscribe(PromptSteered, (event) => {
        work.attachToActiveTurn(event.promptIds);
        check();
      }),
      bus.subscribe(PromptAborted, (event) => {
        work.settle(event.promptId);
        check();
      }),
      bus.subscribe(CoreLoopEvent, (envelope) => {
        work.project(envelope.event);
        check();
      }),
    );
  }
  if (main === undefined) subscriptions.push(promptIntake.onDidChange((changedSessionId) => {
    if (changedSessionId === sessionId) check();
  }));
  subscriptions.push({ dispose: interactions.onDidChangePending(check) });
  return {
    reached,
    dispose() {
      disposed = true;
      for (const subscription of subscriptions.splice(0)) subscription.dispose();
    },
  };
}

class MainAgentWork {
  private readonly received = new Set<string>();
  private readonly turnPromptIds = new Map<number, Set<string>>();
  private activeTurnId: number | undefined;
  private turnActive = false;

  private inFlight: readonly string[] = [];

  seed(snapshot: LoopSnapshot): void {
    this.turnActive = snapshot.state === 'running';
    this.activeTurnId = snapshot.activeTurnId;
    if (snapshot.activePromptId !== undefined) this.received.add(snapshot.activePromptId);
    for (const entry of snapshot.queue) {
      const promptId = entry.attributes?.promptId;
      if (promptId !== undefined) this.received.add(promptId);
    }
  }

  observeInFlight(promptIds: readonly string[]): void {
    this.inFlight = promptIds;
  }

  untracked(): readonly string[] {
    return this.inFlight.filter((promptId) => !this.received.has(promptId));
  }

  idle(): boolean {
    return !this.turnActive && this.received.size === 0;
  }

  receive(promptId: string): void {
    this.received.add(promptId);
  }

  settle(promptId: string): void {
    this.received.delete(promptId);
  }

  attachToActiveTurn(promptIds: readonly string[]): void {
    if (this.activeTurnId === undefined) return;
    for (const promptId of promptIds) this.attach(this.activeTurnId, promptId);
  }

  project(event: LoopEmitted): void {
    if (event.type === 'prompt.submitted' || event.type === 'prompt.notified' || event.type === 'prompt.reminded') {
      const promptId = promptIdOfMessage(event.message);
      if (promptId !== undefined) this.receive(promptId);
      return;
    }
    if (event.type === 'prompt.steered') {
      for (const promptId of event.promptIds) {
        this.receive(promptId);
        this.attachToActiveTurn([promptId]);
      }
      return;
    }
    if (event.type === 'turn.started' || event.type === 'turn.resumed') {
      this.turnActive = true;
      this.activeTurnId = event.turnId;
      const promptIds = new Set<string>(event.promptIds);
      if (event.promptId !== undefined) promptIds.add(event.promptId);
      const messagePromptId =
        event.type === 'turn.started' ? promptIdOfMessage(event.message) : undefined;
      if (messagePromptId !== undefined) promptIds.add(messagePromptId);
      for (const promptId of promptIds) this.attach(event.turnId, promptId);
      return;
    }
    if (event.type === 'message.appended') {
      const promptId = promptIdOfMessage(event.message) ?? event.promptId;
      if (promptId !== undefined) this.attach(event.turnId, promptId);
      return;
    }
    if (event.type === 'turn.ended') {
      const promptIds = new Set<string>(event.promptIds);
      if (event.promptId !== undefined) promptIds.add(event.promptId);
      for (const promptId of this.turnPromptIds.get(event.turnId) ?? []) promptIds.add(promptId);
      for (const promptId of promptIds) this.received.delete(promptId);
      this.turnPromptIds.delete(event.turnId);
      if (this.activeTurnId === event.turnId) this.activeTurnId = undefined;
      this.turnActive = event.continuation === 'turn';
      return;
    }
    if (event.type === 'prompt.canceled' && event.canceled) this.received.delete(event.promptId);
  }

  private attach(turnId: number, promptId: string): void {
    let promptIds = this.turnPromptIds.get(turnId);
    if (promptIds === undefined) {
      promptIds = new Set();
      this.turnPromptIds.set(turnId, promptIds);
    }
    promptIds.add(promptId);
  }
}

function promptIdOfMessage(message: unknown): string | undefined {
  if (typeof message !== 'object' || message === null) return undefined;
  const attributes = (message as { readonly attributes?: Record<string, unknown> }).attributes;
  const promptId = attributes?.['promptId'];
  return typeof promptId === 'string' && promptId.length > 0 ? promptId : undefined;
}

function isTerminal(state: PromptState): boolean {
  return state === 'completed' || state === 'failed' || state === 'cancelled' || state === 'blocked';
}
