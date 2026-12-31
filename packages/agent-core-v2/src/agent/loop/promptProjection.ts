import { createControlledPromise } from '@antfu/utils';

import type { IEventDispatcher } from '#/state/eventDispatcher';
import type { ContextMessage, PromptOrigin } from '#/agent/contextMemory/types';
import { stripBundledSkillBlocks } from '@moonshot-ai/core/llm/origin';
import { mergeSteerMessages } from '#/human/agent/origin';
import { markInTurnOrigin } from '#/agent/contextMemory/conversationTime';
import type { Message, UserMessage } from '@moonshot-ai/core/llm/message';
import { newMessageId } from '#/agent/contextMemory/messageId';
import { TurnSteer } from './turnOps';
import {
  PromptAborted,
  PromptCompleted,
  PromptQueued,
  PromptStarted,
  PromptSteered,
  PromptSubmitted,
} from '#/agent/prompt/promptEvents';
import type { LoopEmitted, TurnStartingEvent, TurnTrigger } from '@moonshot-ai/core/loop/index';
import type {
  PromptCompletion,
  PromptHandle,
  PromptSnapshot,
  PromptState,
  TerminalPromptState,
  Turn,
  TurnResult,
} from './loop';
import { onUnexpectedError } from '#/_base/errors/unexpectedError';

export interface PromptProjection {
  readonly origin: PromptOrigin;
  readonly message: ContextMessage;
  readonly userMessageId: string;
  readonly createdAt: string;
}

export interface ActivePrompt extends PromptProjection {
  readonly id: string;
  readonly promptId?: string;
}

export interface PendingTurn {
  readonly entry: UserMessage;
  readonly waiter?: PromptWaiter;
  readonly trigger: TurnTrigger;
  message: UserMessage;
}

export interface PromptWaiter {
  readonly id: string;
  readonly launched: ReturnType<typeof createControlledPromise<Turn | undefined>>;
  readonly completion: ReturnType<typeof createControlledPromise<PromptCompletion>>;
  submitted?: boolean;
  entry?: UserMessage;
  failedEntry?: UserMessage;
  launchedTurn?: Turn;
  settled?: boolean;
}

interface PromptTerminal {
  readonly state: TerminalPromptState;
  readonly result?: TurnResult;
}

export interface ActiveTurnPrompts {
  readonly prompt?: ActivePrompt;
  readonly steeredPromptIds: Set<string>;
}

const EMPTY_HANDLE_MESSAGE = { role: 'user', content: [] } as unknown as ContextMessage;

const MAX_RETAINED_WAITERS = 512;

function resolveLaunchedUndefined(waiter: PromptWaiter): void {
  const value: Turn | undefined = undefined;
  waiter.launched.resolve(value);
}

export class AgentPromptProjection {
  private readonly waiters = new Map<string, PromptWaiter>();
  private readonly steered = new Map<string, PromptProjection>();
  private readonly pendingSteers = new Map<
    string,
    {
      readonly content: readonly unknown[];
      readonly promptIds: readonly string[];
      readonly messageId: string;
      readonly origin: PromptOrigin;
      readonly message: UserMessage;
      readonly turnSteerSent?: boolean;
    }
  >();
  private readonly terminalStates = new Map<string, PromptTerminal>();
  private readonly pendingTurns = new Map<number, PendingTurn>();
  private readonly announcedTurns = new Set<number>();
  private readonly entriesByTurn = new Map<number, UserMessage>();
  private readonly materializedTurnIds = new Map<string, number>();
  private active: ActiveTurnPrompts | undefined;

  constructor(
    private readonly dispatcher: IEventDispatcher,
    private readonly agentId: string,
    private readonly queueLength: (includeCurrent: boolean) => number,
  ) {}

  admit(input: UserMessage, queued: boolean): { readonly id: string; readonly entry: UserMessage } {
    const attributes = input.attributes;
    const id = attributes?.promptId ?? newMessageId();
    const origin = (attributes?.origin as PromptOrigin | undefined) ?? { kind: 'user' };
    const entry: UserMessage = {
      role: 'user',
      content: [...input.content],
      attributes: {
        ...attributes,
        promptId: id,
        origin,
        createdAt: attributes?.createdAt ?? new Date().toISOString(),
        userMessageId: attributes?.userMessageId ?? id,
      },
    };
    const waiter = this.createWaiter(id);
    waiter.entry = entry;
    waiter.submitted = true;
    this.terminalStates.delete(id);
    this.steered.delete(id);
    const projection = projectionFromEntry(entry);
    this.publishSubmitted(projection, queued ? 'queued' : 'running');
    if (queued) this.publishQueued(projection, true);
    return { id, entry };
  }

  ensure(entry: UserMessage, queued: boolean): PromptWaiter {
    const id = entry.attributes?.promptId ?? newMessageId();
    const normalized: UserMessage = {
      ...entry,
      attributes: {
        ...entry.attributes,
        promptId: id,
        createdAt: entry.attributes?.createdAt ?? new Date().toISOString(),
        userMessageId: entry.attributes?.userMessageId ?? id,
      },
    };
    const waiter = this.ensureWaiter(id);
    waiter.entry = normalized;
    if (waiter.submitted !== true) {
      const projection = projectionFromEntry(normalized);
      this.publishSubmitted(projection, queued ? 'queued' : 'running');
      if (queued) this.publishQueued(projection, false);
      waiter.submitted = true;
    }
    return waiter;
  }

  handle(id: string): PromptHandle | undefined {
    const waiter = this.waiters.get(id);
    if (waiter === undefined) return undefined;
    const projection = this.projectionOf(id);
    const state = (): PromptState => this.stateOf(id);
    return {
      id,
      userMessageId: projection?.userMessageId ?? '',
      createdAt: projection?.createdAt ?? '',
      get state() {
        return state();
      },
      message: projection?.message ?? EMPTY_HANDLE_MESSAGE,
      launched: waiter.launched,
      completion: waiter.completion,
    };
  }

  snapshot(id: string): PromptSnapshot | undefined {
    const waiter = this.waiters.get(id);
    if (waiter === undefined) return undefined;
    const projection = this.projectionOf(id);
    const turnId = waiter.launchedTurn?.id;
    const result = this.terminalStates.get(id)?.result;
    return {
      id,
      userMessageId: projection?.userMessageId ?? '',
      createdAt: projection?.createdAt ?? '',
      state: this.stateOf(id),
      message: projection?.message ?? EMPTY_HANDLE_MESSAGE,
      ...(turnId === undefined ? {} : { turnId }),
      ...(result === undefined ? {} : { result }),
    };
  }

  launchedTurn(id: string): Turn | undefined {
    return this.waiters.get(id)?.launchedTurn;
  }

  completion(id: string): PromptCompletion | undefined {
    const terminal = this.terminalStates.get(id);
    if (terminal === undefined) return undefined;
    return { promptId: id, state: terminal.state, result: terminal.result };
  }

  private stateOf(id: string): PromptState {
    if (this.isActive(id)) return 'running';
    if (this.steered.has(id)) return 'steered';
    return this.terminalStates.get(id)?.state ?? 'pending';
  }

  isActive(id: string): boolean {
    return this.active?.prompt?.id === id || this.active?.steeredPromptIds.has(id) === true;
  }

  activePrompt(): ActivePrompt | undefined {
    return this.active?.prompt;
  }

  hasPendingSteer(): boolean {
    return this.pendingSteers.size > 0;
  }

  hasPendingTurns(): boolean {
    return this.pendingTurns.size > 0;
  }

  pendingEntries(): readonly UserMessage[] {
    return [...this.pendingTurns.values()].map((pending) => pending.entry);
  }

  pending(turnId: number): PendingTurn | undefined {
    return this.pendingTurns.get(turnId);
  }

  isAnnounced(turnId: number): boolean {
    return this.announcedTurns.has(turnId);
  }

  prepareTurn(event: TurnStartingEvent): PendingTurn | undefined {
    const normal = event.pending.find((item) => item.kind === 'normal');
    if (normal === undefined) return undefined;
    const entry = normal.message;
    const waiter = this.ensure(entry, false);
    const pending: PendingTurn = { entry, waiter, trigger: event.trigger, message: entry };
    this.pendingTurns.set(event.turnId, pending);
    return pending;
  }

  activatePending(turnId: number): PendingTurn | undefined {
    const pending = this.pendingTurns.get(turnId);
    this.pendingTurns.delete(turnId);
    return pending;
  }

  activatePromptOnly(event: Extract<LoopEmitted, { type: 'turn.started' }>): PendingTurn | undefined {
    const entry = event.message;
    if (entry === undefined) return undefined;
    const waiter = this.ensure(entry, false);
    const pending: PendingTurn = { entry, waiter, trigger: event.trigger, message: entry };
    this.pendingTurns.set(event.turnId, pending);
    return this.activatePending(event.turnId);
  }

  begin(waiter: PromptWaiter, entry: UserMessage): ActiveTurnPrompts {
    waiter.entry = entry;
    const projection = projectionFromEntry(entry);
    const prompt: ActivePrompt = {
      id: waiter.id,
      promptId: waiter.id,
      origin: projection.origin,
      message: projection.message,
      userMessageId: projection.userMessageId,
      createdAt: projection.createdAt,
    };
    const isPrompt = projection.origin.kind === 'user'
      || (entry.attributes as { readonly tracked?: boolean } | undefined)?.tracked === true;
    const active: ActiveTurnPrompts = {
      ...(isPrompt ? { prompt } : {}),
      steeredPromptIds: new Set(),
    };
    this.active = active;
    if (waiter.submitted !== true) {
      this.publishSubmitted(prompt, 'running');
      waiter.submitted = true;
    }
    return active;
  }

  beginWithoutPrompt(): ActiveTurnPrompts {
    const active: ActiveTurnPrompts = { steeredPromptIds: new Set() };
    this.active = active;
    return active;
  }

  launched(waiter: PromptWaiter, turn: Turn): void {
    if (waiter.launchedTurn !== undefined) return;
    waiter.launchedTurn = turn;
    waiter.launched.resolve(turn);
    this.publishStarted(waiter.id);
  }

  complete(turnId: number, result: TurnResult): void {
    for (const waiter of this.waiters.values()) {
      if (waiter.launchedTurn?.id === turnId) this.settleCompletion(waiter, result);
    }
  }

  materialized(turn: Turn): void {
    const active = this.active;
    if (active === undefined) return;
    const materializedIds = new Set<string>();
    for (const [id, turnId] of this.materializedTurnIds) {
      if (turnId !== turn.id) continue;
      active.steeredPromptIds.add(id);
      materializedIds.add(id);
      const waiter = this.waiters.get(id);
      if (waiter !== undefined) this.launched(waiter, turn);
      this.materializedTurnIds.delete(id);
    }
    for (const [messageId, pending] of this.pendingSteers) {
      if (!pending.promptIds.some((id) => materializedIds.has(id))) continue;
      this.pendingSteers.delete(messageId);
      if (pending.turnSteerSent !== true) {
        void this.dispatcher.dispatch(this.turnSteer(pending, turn.id)).catch(onUnexpectedError);
      }
    }
  }

  private turnSteer(
    pending: {
      readonly content: readonly unknown[];
      readonly promptIds: readonly string[];
      readonly messageId: string;
      readonly origin: PromptOrigin;
    },
    turnId: number | undefined,
  ): TurnSteer {
    return new TurnSteer({
      agentId: this.agentId,
      input: [...pending.content] as never,
      origin: pending.origin,
      messageId: pending.messageId,
      promptIds: [...pending.promptIds],
      turnId,
    } as never);
  }

  projectSteered(
    event: { readonly messages?: readonly UserMessage[]; readonly message?: UserMessage },
    turn?: Turn,
  ): boolean {
    const entries = event.messages ?? (event.message === undefined ? [] : [event.message]);
    if (entries.length === 0) return false;
    const promptIds = entries
      .map((entry) => entry.attributes?.promptId)
      .filter((id): id is string => id !== undefined);
    const resolveLaunched = (): void => {
      if (turn === undefined) return;
      for (const id of promptIds) {
        const waiter = this.waiters.get(id);
        if (waiter !== undefined) this.launched(waiter, turn);
      }
    };
    const pendingSteer = [...this.pendingSteers.values()].find((pending) => samePromptIds(pending.promptIds, promptIds));
    if (pendingSteer !== undefined) {
      resolveLaunched();
      return true;
    }
    const steered = this.steer(entries) !== undefined;
    if (steered && entries.some((entry) => (entry.attributes?.origin as { readonly kind?: string } | undefined)?.kind !== 'user')) {
      resolveLaunched();
    }
    return steered;
  }

  steer(messages: readonly UserMessage[], turnId?: number): UserMessage | undefined {
    const active = this.active;
    if (active === undefined) return undefined;
    const accepted: Array<{ readonly id: string; readonly projection: PromptProjection }> = [];
    for (const entry of messages) {
      const id = entry.attributes?.promptId;
      if (id === undefined) continue;
      this.ensure(entry, true);
      const projection = projectionFromEntry(entry);
      this.steered.set(id, projection);
      accepted.push({ id, projection });
    }
    if (accepted.length === 0) return undefined;
    const promptIds = accepted.map(({ id }) => id);
    const existing = [...this.pendingSteers.values()].find((pending) => samePromptIds(pending.promptIds, promptIds));
    if (existing !== undefined) {
      if (turnId !== undefined && existing.turnSteerSent !== true) {
        const pending = { ...existing, turnSteerSent: true };
        this.pendingSteers.set(pending.messageId, pending);
        void this.dispatcher.dispatch(this.turnSteer(pending, turnId)).catch(onUnexpectedError);
      }
      return existing.message;
    }
    const merged = mergeSteerMessages(
      accepted.map(({ projection }) => ({
        content: projection.message.content,
        origin: projection.origin,
      })),
    );
    const messageId = accepted.length === 1 ? accepted[0]!.id : newMessageId();
    const origin = accepted.length === 1 ? accepted[0]!.projection.origin : merged.origin;
    const inTurnOrigin = markInTurnOrigin(origin);
    const message = {
      role: 'user',
      content: merged.content,
      attributes: {
        promptId: messageId,
        origin: inTurnOrigin,
      },
    } as UserMessage;
    const pending = {
      content: merged.content,
      promptIds,
      messageId,
      origin: inTurnOrigin,
      message,
      turnSteerSent: turnId !== undefined,
    };
    this.pendingSteers.set(pending.messageId, pending);
    void this.dispatcher.dispatch(new PromptSteered({
      agentId: this.agentId,
      ...(active.prompt === undefined ? {} : { activePromptId: active.prompt.id }),
      promptIds,
      messageId,
      content: accepted.flatMap(({ projection }) =>
        stripBundledSkillBlocks(projection.message as never) as never[],
      ),
      steeredAt: new Date().toISOString(),
    } as never)).catch(onUnexpectedError);
    if (turnId !== undefined) void this.dispatcher.dispatch(this.turnSteer(pending, turnId)).catch(onUnexpectedError);
    return message;
  }

  appended(event: Extract<LoopEmitted, { type: 'message.appended' }>): void {
    if (event.source !== 'normal' && event.source !== 'notify') return;
    const entry = event.message as UserMessage;
    this.entriesByTurn.set(event.turnId, entry);
    const id = entry.attributes?.promptId;
    const pendingSteer = id === undefined ? undefined : this.pendingSteers.get(id);
    const mergedSteer = event.source === 'notify'
      && id !== undefined
      && pendingSteer !== undefined
      && pendingSteer.messageId === id
      && !pendingSteer.promptIds.includes(id);
    if (!mergedSteer) this.ensure(entry, false);
    if (event.source === 'notify' && id !== undefined) {
      if (!mergedSteer) this.materializedTurnIds.set(id, event.turnId);
      if (mergedSteer) {
        for (const promptId of pendingSteer.promptIds) this.materializedTurnIds.set(promptId, event.turnId);
      }
    }
  }

  entryForTurn(turnId: number): UserMessage | undefined {
    return this.entriesByTurn.get(turnId);
  }

  releaseTurn(turnId: number): void {
    this.entriesByTurn.delete(turnId);
    this.announcedTurns.delete(turnId);
  }

  gateRejected(turnId: number, state: 'blocked' | 'failed', promptIds?: readonly string[]): void {
    const pending = this.pendingTurns.get(turnId);
    this.pendingTurns.delete(turnId);
    const ids = promptIds !== undefined && promptIds.length > 0
      ? promptIds
      : pending?.waiter !== undefined
        ? [pending.waiter.id]
        : [];
    for (const id of ids) {
      const waiter = this.waiters.get(id);
      if (waiter === undefined || waiter.settled === true) continue;
      waiter.settled = true;
      if (state === 'failed') waiter.failedEntry = pending?.waiter === waiter ? pending.entry : waiter.entry;
      this.terminalStates.set(waiter.id, { state });
      this.steered.delete(waiter.id);
      resolveLaunchedUndefined(waiter);
      waiter.completion.resolve({ promptId: waiter.id, result: undefined, state });
      this.publishCompleted(waiter.id, state);
    }
  }

  project(event: LoopEmitted): void {
    if (event.type === 'turn.started' || event.type === 'turn.resumed') {
      this.announcedTurns.add(event.turnId);
      return;
    }
    if (event.type === 'turn.ended') {
      this.announcedTurns.delete(event.turnId);
      return;
    }
    if (event.type !== 'prompt.canceled' || !event.canceled) return;
    this.cancel(event.promptId);
  }

  cancel(id: string): boolean {
    const waiter = this.waiters.get(id);
    for (const [turnId, pending] of this.pendingTurns) {
      if (pending.entry.attributes?.promptId === id || (waiter !== undefined && pending.waiter === waiter)) {
        this.pendingTurns.delete(turnId);
      }
    }
    for (const [turnId, entry] of this.entriesByTurn) {
      if (entry.attributes?.promptId === id) this.entriesByTurn.delete(turnId);
    }
    this.materializedTurnIds.delete(id);
    if (waiter === undefined || waiter.settled === true) return false;
    waiter.settled = true;
    this.terminalStates.set(id, { state: 'cancelled' });
    this.steered.delete(id);
    resolveLaunchedUndefined(waiter);
    waiter.completion.resolve({ promptId: id, result: undefined, state: 'cancelled' });
    this.publishAborted(id);
    return true;
  }

  endActive(active: ActiveTurnPrompts): void {
    if (this.active === active) this.active = undefined;
  }

  failUnsettled(): void {
    for (const waiter of this.waiters.values()) {
      if (waiter.settled === true) continue;
      waiter.settled = true;
      this.terminalStates.set(waiter.id, { state: 'failed' });
      waiter.failedEntry = waiter.entry;
      resolveLaunchedUndefined(waiter);
      waiter.completion.resolve({ promptId: waiter.id, result: undefined, state: 'failed' });
      this.publishCompleted(waiter.id, 'failed');
    }
    this.pendingTurns.clear();
    this.announcedTurns.clear();
    this.entriesByTurn.clear();
  }

  close(): void {
    for (const waiter of this.waiters.values()) {
      if (waiter.settled === true) continue;
      waiter.settled = true;
      this.terminalStates.set(waiter.id, { state: 'cancelled' });
      resolveLaunchedUndefined(waiter);
      waiter.completion.resolve({ promptId: waiter.id, result: undefined, state: 'cancelled' });
    }
    this.pendingTurns.clear();
    this.announcedTurns.clear();
    this.entriesByTurn.clear();
    this.materializedTurnIds.clear();
    this.steered.clear();
    this.active = undefined;
  }

  private ensureWaiter(id: string): PromptWaiter {
    return this.waiters.get(id) ?? this.createWaiter(id);
  }

  private createWaiter(id: string): PromptWaiter {
    const waiter: PromptWaiter = {
      id,
      launched: createControlledPromise<Turn | undefined>(),
      completion: createControlledPromise<PromptCompletion>(),
    };
    this.waiters.set(id, waiter);
    this.pruneWaiters();
    return waiter;
  }

  private pruneWaiters(): void {
    if (this.waiters.size <= MAX_RETAINED_WAITERS) return;
    const pinned = new Set<PromptWaiter>();
    for (const pending of this.pendingTurns.values()) {
      if (pending.waiter !== undefined) pinned.add(pending.waiter);
    }
    for (const [id, waiter] of this.waiters) {
      if (this.waiters.size <= MAX_RETAINED_WAITERS) break;
      if (waiter.settled !== true || pinned.has(waiter)) continue;
      if (this.active?.prompt?.id === id || this.active?.steeredPromptIds.has(id) === true) continue;
      if (this.materializedTurnIds.has(id)) continue;
      this.waiters.delete(id);
      this.terminalStates.delete(id);
      this.steered.delete(id);
    }
  }

  private settleCompletion(waiter: PromptWaiter, result: TurnResult): void {
    if (waiter.settled === true) return;
    waiter.settled = true;
    const state = result.type === 'cancelled'
      ? 'cancelled'
      : result.type === 'failed' || result.type === 'blocked'
        ? result.type
        : 'completed';
    this.terminalStates.set(waiter.id, { state, result });
    this.steered.delete(waiter.id);
    waiter.completion.resolve({ promptId: waiter.id, result, state });
    if (state === 'cancelled') this.publishAborted(waiter.id);
    else this.publishCompleted(waiter.id, state);
  }

  private projectionOf(id: string): (PromptProjection & { readonly state?: PromptState }) | undefined {
    const failedEntry = this.waiters.get(id)?.failedEntry;
    if (failedEntry !== undefined) return projectionFromEntry(failedEntry);
    if (this.active?.prompt?.id === id || this.active?.steeredPromptIds.has(id) === true) {
      const active = this.active.prompt?.id === id ? this.active.prompt : this.steered.get(id);
      if (active !== undefined) return { ...active, state: 'running' };
    }
    const steered = this.steered.get(id);
    if (steered !== undefined) return { ...steered, state: 'steered' };
    const entry = this.waiters.get(id)?.entry;
    if (entry !== undefined) return { ...projectionFromEntry(entry), state: this.terminalStates.get(id)?.state };
    return undefined;
  }

  private publishSubmitted(projection: PromptProjection & { readonly id?: string }, status: 'running' | 'queued'): void {
    const promptId = projection.id ?? projection.message.id;
    if (promptId === undefined) return;
    void this.dispatcher.dispatch(new PromptSubmitted({
      agentId: this.agentId,
      promptId,
      userMessageId: projection.userMessageId,
      status,
      content: stripBundledSkillBlocks(projection.message as never),
      origin: projection.origin,
      clientMetadata: projection.origin.kind === 'user' ? projection.origin.clientMetadata : undefined,
      createdAt: projection.createdAt,
    } as never)).catch(onUnexpectedError);
  }

  private publishQueued(projection: PromptProjection & { readonly id?: string }, includeCurrent: boolean): void {
    const promptId = projection.id ?? projection.message.id;
    if (promptId === undefined) return;
    void this.dispatcher.dispatch(new PromptQueued({
      agentId: this.agentId,
      promptId,
      content: stripBundledSkillBlocks(projection.message as never),
      clientMetadata: projection.origin.kind === 'user' ? projection.origin.clientMetadata : undefined,
      queueLength: this.queueLength(includeCurrent),
    })).catch(onUnexpectedError);
  }

  private publishStarted(promptId: string): void {
    void this.dispatcher.dispatch(new PromptStarted({ agentId: this.agentId, promptId })).catch(onUnexpectedError);
  }

  private publishCompleted(promptId: string, reason: 'completed' | 'failed' | 'blocked'): void {
    void this.dispatcher.dispatch(new PromptCompleted({
      agentId: this.agentId,
      promptId,
      finishedAt: new Date().toISOString(),
      reason,
    })).catch(onUnexpectedError);
  }

  private publishAborted(promptId: string): void {
    void this.dispatcher.dispatch(new PromptAborted({
      agentId: this.agentId,
      promptId,
      abortedAt: new Date().toISOString(),
    })).catch(onUnexpectedError);
  }
}

function projectionFromEntry(entry: UserMessage): ActivePrompt {
  const origin = (entry.attributes?.origin as PromptOrigin | undefined) ?? { kind: 'user' };
  return {
    id: entry.attributes?.promptId ?? newMessageId(),
    promptId: entry.attributes?.promptId,
    origin,
    message: {
      role: 'user',
      content: [...entry.content],
      id: entry.attributes?.promptId,
      origin: entry.attributes?.origin as PromptOrigin | undefined,
    },
    userMessageId: entry.attributes?.userMessageId ?? entry.attributes?.promptId ?? '',
    createdAt: entry.attributes?.createdAt ?? new Date().toISOString(),
  } as never;
}

export function promptHistoryEntry(event: { readonly message: Message }): UserMessage | undefined {
  return event.message.role === 'user' ? event.message : undefined;
}

function samePromptIds(left: readonly string[], right: readonly string[]): boolean {
  return left.length === right.length && left.every((id, index) => id === right[index]);
}
