import {
  IAgentLoopService,
  IAgentTodoService,
  IEventBus,
  MAIN_AGENT_ID,
  onCoreLoopEvent,
  type Event2,
  type IAgentLifecycleService,
  type IAgentScopeHandle,
  type IDisposable,
} from '@moonshot-ai/agent-core-v2';

import type { GoalChange } from '@moonshot-ai/agent-core-v2/contract';

import type {
  AgentEventMessage,
  AgentFeedMessage,
  AgentState,
  GoalEventMessage,
  GoalJudgeState,
  GoalState,
  QueueEventMessage,
  TodoEventMessage,
  UsageEventMessage,
  UsageState,
} from '../../../protocol/ws-agent';
import {
  optionalService,
  readAgentState,
  readGoalState,
  readQueueItems,
  readTodoItems,
  readUsageState,
} from './agentState';

const USAGE_FRAME_INTERVAL_MS = 250;

const TURN_EVENT_TYPES = ['turn.started', 'step.started', 'turn.resumed', 'turn.ended'] as const;

const STATE_EVENT_TYPES = [
  'agent.status.updated',
  'goal.updated',
  'compaction.started',
  'compaction.blocked',
  'compaction.completed',
  'compaction.cancelled',
  'compaction.schedule_changed',
] as const;

export type AgentFeedSend = (agentId: string, message: AgentFeedMessage) => void;

export interface AgentFeedLogger {
  warn(obj: unknown, msg: string): void;
}

export class SessionAgentFeed implements IDisposable {
  private readonly watches = new Map<string, AgentWatch>();
  private readonly lifecycleWatches: readonly IDisposable[];

  constructor(
    private readonly sessionId: string,
    private readonly agents: IAgentLifecycleService,
    private readonly send: AgentFeedSend,
    private readonly usageIntervalMs = USAGE_FRAME_INTERVAL_MS,
    private readonly logger?: AgentFeedLogger,
  ) {
    for (const agent of agents.list()) this.watch(agent.agentId, false);
    this.lifecycleWatches = [
      agents.onDidCreate((agent) => {
        this.watch(agent.agentId, true);
      }),
      agents.onWillClose((agent) => {
        this.watches.get(agent.agentId)?.captureBeforeClose();
      }),
      agents.onDidClose((agent) => {
        this.close(agent.agentId);
      }),
    ];
  }

  agentIds(): readonly string[] {
    return [...this.watches.keys()];
  }

  snapshot(agentId: string): AgentFeedMessage[] {
    return this.watches.get(agentId)?.snapshot() ?? [];
  }

  refresh(): void {
    for (const watch of this.watches.values()) watch.refresh();
  }

  dispose(): void {
    for (const watch of this.lifecycleWatches) watch.dispose();
    for (const watch of this.watches.values()) watch.dispose();
    this.watches.clear();
  }

  private watch(agentId: string, announce: boolean): void {
    if (this.watches.has(agentId)) return;
    const handle = this.agents.handleOf(agentId);
    if (handle === undefined) return;
    this.watches.set(
      agentId,
      new AgentWatch(
        this.sessionId,
        agentId,
        handle,
        this.send,
        this.usageIntervalMs,
        announce,
        this.logger,
      ),
    );
  }

  private close(agentId: string): void {
    const watch = this.watches.get(agentId);
    if (watch === undefined) return;
    this.watches.delete(agentId);
    watch.close();
  }
}

class AgentWatch implements IDisposable {
  private running: boolean;
  private lastState: AgentState;
  private flushQueued = false;
  private disposed = false;
  private lastAgent?: string;
  private lastGoal?: string;
  private judge?: GoalJudgeState;
  private lastTodo?: string;
  private lastQueue?: string;
  private readonly canceledPromptIds = new Set<string>();
  private lastUsage?: string;
  private pendingUsage?: UsageState;
  private flushUsageImmediately = false;
  private usageTimer?: ReturnType<typeof setTimeout>;
  private readonly subscriptions: IDisposable[] = [];

  constructor(
    private readonly sessionId: string,
    private readonly agentId: string,
    private readonly handle: IAgentScopeHandle,
    private readonly send: AgentFeedSend,
    private readonly usageIntervalMs: number,
    announce: boolean,
    private readonly logger?: AgentFeedLogger,
  ) {
    this.running = loopRunning(handle);
    this.lastState = readAgentState(handle, this.running);
    const bus = optionalService(handle, IEventBus);
    if (bus !== undefined) {
      for (const type of TURN_EVENT_TYPES) {
        this.subscriptions.push(
          onCoreLoopEvent(bus, type, () => {
            this.running = loopRunning(this.handle);
            this.schedule();
          }),
        );
      }
      for (const type of STATE_EVENT_TYPES) {
        this.subscriptions.push(
          bus.subscribe(type, (event) => {
            this.onEvent(event);
          }),
        );
      }
      this.subscriptions.push(
        onCoreLoopEvent(bus, 'prompt.canceled', (event) => {
          if (event.canceled) {
            this.canceledPromptIds.add(event.promptId);
            this.schedule();
          }
          if (event.startingTurnId === undefined) return;
          const loop = optionalService(this.handle, IAgentLoopService)?.loop;
          if (loop === undefined) return;
          void loop.waitForIdle().then(
            () => { this.schedule(); return true; },
            () => { this.schedule(); return true; },
          );
        }),
      );
    }
    const todo = optionalService(handle, IAgentTodoService);
    if (todo !== undefined) {
      this.subscriptions.push(
        todo.onDidChange(() => {
          this.schedule();
        }),
      );
    }
    const loop = optionalService(handle, IAgentLoopService)?.loop;
    if (loop !== undefined && typeof loop.onDidChangeQueue === 'function') {
      this.subscriptions.push({
        dispose: loop.onDidChangeQueue(() => {
          this.schedule();
        }),
      });
    }
    if (announce) this.schedule();
    else this.prime();
  }

  snapshot(): AgentFeedMessage[] {
    const messages: AgentFeedMessage[] = [];
    try {
      messages.push(this.agentMessage());
      const usage = this.tryReadUsage('snapshot');
      if (usage !== undefined) messages.push(this.usageMessage(usage));
      if (this.agentId === MAIN_AGENT_ID) messages.push(this.goalMessage(readGoalState(this.handle)));
      messages.push(this.todoMessage());
      messages.push(this.queueMessage());
    } catch (error) {
      this.warnReadFailure('snapshot', error);
    }
    return messages;
  }

  dispose(): void {
    this.disposed = true;
    this.canceledPromptIds.clear();
    for (const subscription of this.subscriptions) subscription.dispose();
    this.subscriptions.length = 0;
    if (this.usageTimer !== undefined) clearTimeout(this.usageTimer);
    this.usageTimer = undefined;
  }

  refresh(): void {
    this.schedule();
  }

  captureBeforeClose(): void {
    if (this.disposed) return;
    try {
      this.lastState = readAgentState(this.handle, this.running);
    } catch {
      return;
    }
  }

  close(): void {
    if (this.disposed) return;
    const { pending_compaction: _pendingCompaction, ...state } = this.lastState;
    this.dispose();
    this.send(this.agentId, {
      type: 'agent',
      ...this.frameFields(),
      ...state,
      status: 'ended',
      compacting: false,
      compacting_started_at: undefined,
    });
  }

  private onEvent(event: Event2<unknown>): void {
    if (event.type === 'compaction.completed') {
      this.flushUsageImmediately = true;
      if (this.usageTimer !== undefined) clearTimeout(this.usageTimer);
      this.usageTimer = undefined;
      this.pendingUsage = undefined;
    }
    if (event.type === 'goal.updated') {
      const change = (event as { readonly change?: GoalChange }).change;
      if (change?.kind === 'judge' && change.judgePhase !== undefined && change.judgeMode !== undefined) {
        this.judge = {
          phase: change.judgePhase,
          mode: change.judgeMode,
          path: change.judgePath,
          ok: change.judgeOk,
          impossible: change.judgeImpossible,
          reason: change.reason,
          agent_id: change.judgeAgentId,
        };
      }
    }
    this.schedule();
  }

  private schedule(): void {
    if (this.flushQueued || this.disposed) return;
    this.flushQueued = true;
    queueMicrotask(() => {
      this.flushQueued = false;
      if (this.disposed) return;
      try {
        this.flush();
      } catch (error) {
        this.warnReadFailure('flush', error);
      }
    });
  }

  private prime(): void {
    try {
      this.lastAgent = agentKey(this.agentMessage());
      if (this.agentId === MAIN_AGENT_ID) this.lastGoal = goalKey(readGoalState(this.handle));
      this.lastTodo = todoKey(this.todoMessage());
      this.lastQueue = queueKey(this.queueMessage());
      const usage = this.tryReadUsage('prime');
      this.lastUsage = usage === undefined ? undefined : JSON.stringify(usage);
    } catch (error) {
      this.warnReadFailure('prime', error);
    }
  }

  private tryReadUsage(stage: 'prime' | 'snapshot' | 'flush'): UsageState | undefined {
    try {
      return readUsageState(this.handle);
    } catch (error) {
      this.lastUsage = undefined;
      this.warnReadFailure(stage, error);
      return undefined;
    }
  }

  private warnReadFailure(stage: 'prime' | 'snapshot' | 'flush', error: unknown): void {
    this.logger?.warn(
      { sessionId: this.sessionId, agentId: this.agentId, stage, err: error },
      `agent state ${stage} failed`,
    );
  }

  private flush(): void {
    const agent = this.agentMessage();
    const nextAgent = agentKey(agent);
    if (nextAgent !== this.lastAgent) {
      this.lastAgent = nextAgent;
      this.send(this.agentId, agent);
    }

    if (this.agentId === MAIN_AGENT_ID) {
      const goal = readGoalState(this.handle);
      const nextGoal = goalKey(goal);
      if (nextGoal !== this.lastGoal) {
        this.lastGoal = nextGoal;
        this.send(this.agentId, this.goalMessage(goal));
      }
    }

    const todo = this.todoMessage();
    const nextTodo = todoKey(todo);
    if (nextTodo !== this.lastTodo) {
      this.lastTodo = nextTodo;
      this.send(this.agentId, todo);
    }

    const queue = this.queueMessage();
    const nextQueue = queueKey(queue);
    if (nextQueue !== this.lastQueue || this.canceledPromptIds.size > 0) {
      this.lastQueue = nextQueue;
      const canceledPromptIds = [...this.canceledPromptIds];
      this.canceledPromptIds.clear();
      this.send(this.agentId, {
        ...queue,
        ...(canceledPromptIds.length > 0 ? { canceled_prompt_ids: canceledPromptIds } : {}),
      });
    }

    const usage = this.tryReadUsage('flush');
    if (usage === undefined) return;
    const nextUsage = JSON.stringify(usage);
    if (this.flushUsageImmediately) {
      this.flushUsageImmediately = false;
      this.lastUsage = nextUsage;
      this.send(this.agentId, this.usageMessage(usage));
      return;
    }
    if (nextUsage === this.lastUsage) return;
    this.lastUsage = nextUsage;
    this.pendingUsage = usage;
    if (this.usageTimer !== undefined) return;
    this.usageTimer = setTimeout(() => {
      this.usageTimer = undefined;
      const pending = this.pendingUsage;
      this.pendingUsage = undefined;
      if (pending !== undefined && !this.disposed)
        this.send(this.agentId, this.usageMessage(pending));
    }, this.usageIntervalMs);
    this.usageTimer.unref?.();
  }

  private agentMessage(): AgentEventMessage {
    return {
      type: 'agent',
      ...this.frameFields(),
      ...readAgentState(this.handle, this.running),
    };
  }

  private usageMessage(usage: UsageState): UsageEventMessage {
    return { type: 'usage', ...this.frameFields(), ...usage };
  }

  private goalMessage(goal: GoalState | undefined): GoalEventMessage {
    return { type: 'goal', ...this.frameFields(), goal, judge: this.judge };
  }

  private todoMessage(): TodoEventMessage {
    return { type: 'todo', ...this.frameFields(), items: readTodoItems(this.handle) };
  }

  private queueMessage(): QueueEventMessage {
    return { type: 'queue', ...this.frameFields(), inputs: readQueueItems(this.handle) };
  }

  private frameFields(): { session_id: string; agent_id: string; event_created_at: string } {
    return {
      session_id: this.sessionId,
      agent_id: this.agentId,
      event_created_at: new Date().toISOString(),
    };
  }
}

function agentKey(message: AgentEventMessage): string {
  return JSON.stringify({ ...message, event_created_at: undefined });
}

function goalKey(goal: GoalState | undefined, judge?: GoalJudgeState): string {
  const base = goal === undefined ? '' : JSON.stringify({ ...goal, wall_clock_ms: undefined });
  return judge === undefined ? base : `${base} ${JSON.stringify(judge)}`;
}

function todoKey(message: TodoEventMessage): string {
  return JSON.stringify(message.items);
}

function queueKey(message: QueueEventMessage): string {
  return JSON.stringify(message.inputs);
}

function loopRunning(handle: IAgentScopeHandle): boolean {
  return optionalService(handle, IAgentLoopService)?.snapshot().state === 'running';
}
