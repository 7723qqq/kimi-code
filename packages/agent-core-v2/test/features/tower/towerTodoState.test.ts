import { afterEach, beforeEach, describe, expect, it, spyOn, type Mock } from 'bun:test';

import { SyncDescriptor } from '#/_base/di/descriptors';
import { DisposableStore } from '#/_base/di/lifecycle';
import { TestInstantiationService } from '#/_base/di/test';
import { ILogService } from '#/_base/log/log';
import { IAgentLoopService } from '#/agent/loop/loop';
import { IAgentProfileService } from '#/agent/profile/profile';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import { IAgentToolApprovalService } from '#/agent/toolApproval/toolApproval';
import { IAgentToolExecutorService } from '#/agent/toolExecutor/toolExecutor';
import { IAgentToolPolicyService } from '#/agent/toolPolicy/toolPolicy';
import { IAgentToolRegistryService } from '#/agent/toolRegistry/toolRegistry';
import { AgentToolRegistryService } from '#/agent/toolRegistry/toolRegistryService';
import { Event } from '#/_base/event';
import { IConfigService } from '#/app/config/config';
import { IEventBus, ISessionEventBus } from '#/app/event/eventBus';
import { EventBusService } from '#/app/event/eventBusService';
import { IFeatureManager } from '#/app/feature/featureManager';
import { IFlagService } from '#/app/flag/flag';
import { ISessionManager } from '#/app/sessionManager/sessionManager';
import { ITelemetryService } from '#/app/telemetry/telemetry';
import { IBashParserService } from '#/app/bashParser/bashParser';
import { BashParserService } from '#/app/bashParser/bashParserService';
import { IAgentReminderService } from '#/features/reminder/reminderService';
import { AgentTodoService, IAgentTodoService } from '#/features/todo/todoService';
import type { ToolsUpdateStore } from '#/features/todo/todoOps';
import type { TodoItem, TodoStatus } from '#/features/todo/todoItem';
import { ContextUndone } from '#/agent/undo/undoService';
import { IAgentTowerService, TOWER_FLAG_ID } from '#/features/tower/tower';
import { _setTowerFeatureAssembledForTests, TOWER_TOOL_CONTRIBUTIONS } from '#/features/tower/towerFeature';
import { AgentTowerService } from '#/features/tower/towerService';
import { InMemoryStorageService } from '#/persistence/backends/memory/inMemoryStorageService';
import { IAppendLogStore } from '#/persistence/interface/appendLogStore';
import { IFileSystemStorageService } from '#/persistence/interface/storage';
import { ISessionContext } from '#/session/sessionContext/sessionContext';
import { ISessionPermissionModeCoordinator } from '#/session/permissionMode/sessionPermissionModeCoordinator';
import { SessionPermissionModeCoordinator } from '#/session/permissionMode/sessionPermissionModeCoordinatorService';
import type { IEventDispatcher } from '#/state/eventDispatcher';
import { AGENT_WIRE_RECORD_KEY, type WireRecord } from '#/wire/record';

import { stubConfigService } from '../../app/config/stubs';
import { stubFlag } from '../../app/flag/stubs';
import { stubLog } from '../../_base/log/stubs';
import { stubToolExecutorEvents } from '../../agent/toolExecutor/stubs';
import { registerAppendLogStore } from '../../persistence/appendLog';
import { createReminderStub } from '../reminder/stubs';
import { stubLoopWithHooks } from '../../agent/loop/stubs';
import {
  registerTestAgentWire,
  registerTestEventDispatcher,
  restoreTestEventDispatcher,
  testWireScope,
} from '../../wire/stubs';

const SESSION_ID = 'session-tower-todo';

function todoItem(id: string, title: string, status: TodoStatus): TodoItem {
  return { id, parentId: null, kind: 'task', title, status };
}

interface Env {
  readonly ix: TestInstantiationService;
  readonly dispatcher: IEventDispatcher;
  readonly log: IAppendLogStore;
  readonly scope: string;
  readonly todo: AgentTodoService;
  readonly executor: ReturnType<typeof stubToolExecutorEvents>;
  readonly tower: IAgentTowerService;
}

describe('tower todo state cleanup', () => {
  let disposables: DisposableStore;

  beforeEach(() => {
    disposables = new DisposableStore();
  });

  afterEach(() => {
    disposables.dispose();
    _setTowerFeatureAssembledForTests(undefined);
  });

  function setupEnv(label: string, towerFlag = true, towerFirst = false, agentId = 'main'): Env {
    _setTowerFeatureAssembledForTests(true);
    const ix = disposables.add(new TestInstantiationService());
    const scope = testWireScope('wire', label);
    ix.stub(IFileSystemStorageService, new InMemoryStorageService());
    registerAppendLogStore(ix);
    ix.set(IEventBus, new SyncDescriptor(EventBusService));
    const executor = stubToolExecutorEvents();
    ix.stub(IAgentToolExecutorService, executor.executor);
    ix.stub(IAgentToolApprovalService, { formatDenyMessage: (message: string) => message });
    ix.stub(ITelemetryService, { track2: () => {} });
    ix.stub(IFlagService, stubFlag((id) => towerFlag && id === TOWER_FLAG_ID));
    ix.stub(ISessionManager, { get: () => undefined } as unknown as ISessionManager);
    ix.stub(IFeatureManager, {
      onDidChangeUnits: () => ({ dispose: () => {} }),
    } as unknown as IFeatureManager);
    ix.stub(IAgentToolPolicyService, {
      isToolActive: () => true,
      isToolActiveForProfile: () => true,
    } as unknown as IAgentToolPolicyService);
    ix.stub(IAgentLoopService, {
      ...stubLoopWithHooks(),
      get: () => [],
      getActiveToolNames: () => [],
      history: () => [],
      settledTools: () => undefined,
      loop: { state: { profile: { tools: [] } }, seedProfile: () => {} },
      data: () => ({ profileName: 'agent' }),
    } as unknown as IAgentLoopService);
    ix.stub(IAgentProfileService, {
      data: () => ({ profileName: 'agent' }),
    } as unknown as IAgentProfileService);
    ix.stub(IAgentContextMemoryService, {
      get: () => [],
    } as unknown as IAgentContextMemoryService);
    for (const tool of TOWER_TOOL_CONTRIBUTIONS) {
      ix.set(tool.id, new SyncDescriptor(tool.ctor));
    }
    ix.set(IAgentToolRegistryService, new SyncDescriptor(AgentToolRegistryService));
    ix.stub(IAgentReminderService, createReminderStub());
    ix.stub(ILogService, stubLog());
    ix.stub(ISessionContext, { cwd: '/nonexistent-tower-repo', sessionId: SESSION_ID } as unknown as ISessionContext);
    const bus = ix.get(IEventBus) as ISessionEventBus;
    if (typeof bus.activateAgent === 'function') {
      ix.set(ISessionEventBus, bus);
    }
    registerTestAgentWire(ix, scope, {
      log: ix.get(IAppendLogStore),
      eventBus: ix.get(IEventBus),
      agentId,
    });
    ix.set(ISessionPermissionModeCoordinator, new SyncDescriptor(SessionPermissionModeCoordinator));
    ix.set(IBashParserService, new SyncDescriptor(BashParserService));
    ix.stub(IConfigService, {
      ...stubConfigService(),
      onDidChangeConfiguration: Event.None,
    } as unknown as IConfigService);

    const dispatcher = registerTestEventDispatcher(ix);
    ix.set(IAgentTodoService, new SyncDescriptor(AgentTodoService));
    ix.set(IAgentTowerService, new SyncDescriptor(AgentTowerService));
    let todo: AgentTodoService;
    let tower: IAgentTowerService;
    if (towerFirst) {
      tower = ix.get(IAgentTowerService);
      todo = ix.get(IAgentTodoService) as AgentTodoService;
    } else {
      todo = ix.get(IAgentTodoService) as AgentTodoService;
      tower = ix.get(IAgentTowerService);
    }
    disposables.add({ dispose: () => { todo.dispose(); } });
    return { ix, dispatcher, log: ix.get(IAppendLogStore), scope, todo, executor, tower };
  }

  async function readRecords(log: IAppendLogStore, scope: string): Promise<WireRecord[]> {
    const records: WireRecord[] = [];
    for await (const record of log.read<WireRecord>(scope, AGENT_WIRE_RECORD_KEY)) {
      records.push(record);
    }
    return records;
  }

  it('clears existing todos on enter, notifies listeners, and does not resurrect on exit', async () => {
    const env = setupEnv('enter-clear');
    await restoreTestEventDispatcher(env.dispatcher, env.log, env.scope, []);

    const observed: (readonly TodoItem[])[] = [];
    env.todo.onDidChange((items) => observed.push(items));
    const items = [
      todoItem('t1', 'pre-tower in progress', 'in_progress'),
      todoItem('t2', 'pre-tower pending', 'pending'),
    ];
    await env.todo.replace(items);
    expect(env.todo.get().map((item) => ({ title: item.title, status: item.status }))).toEqual(
      items.map((item) => ({ title: item.title, status: item.status })),
    );

    expect(await env.tower.enter()).toEqual({ entered: true });
    expect(env.tower.isActive).toBe(true);
    expect(env.todo.get()).toEqual([]);
    expect(observed.at(-1)).toEqual([]);

    const decision = await env.executor.fireBeforeExecute({
      turnId: 1,
      signal: new AbortController().signal,
      toolCall: { type: 'function', id: 'todo-veto', name: 'TodoList', arguments: '{}' },
      toolCalls: [],
      args: {},
      execution: { approvalRule: 'TodoList', execute: () => Promise.resolve({ output: '' }) },
    });
    expect(decision?.veto).toMatchObject({ isError: true });
    expect(env.todo.get()).toEqual([]);

    await env.tower.exit();
    expect(env.todo.get()).toEqual([]);
    await env.todo.replace([todoItem('t3', 'after tower', 'pending')]);
    expect(env.todo.get().map((item) => ({ title: item.title, status: item.status }))).toEqual([
      { title: 'after tower', status: 'pending' },
    ]);
  });

  it('does not write a redundant todo clear record when todos are already empty on enter', async () => {
    const env = setupEnv('enter-empty');
    await restoreTestEventDispatcher(env.dispatcher, env.log, env.scope, []);
    const clearSpy: Mock<() => Promise<void>> = spyOn(env.todo, 'clear');

    expect(await env.tower.enter()).toEqual({ entered: true });

    expect(clearSpy).not.toHaveBeenCalled();
    const records = await readRecords(env.log, env.scope);
    expect(records.some((record) => record.type === 'tools.update_store')).toBe(false);
  });

  it('clears leftover todos persisted by an older version when restoring an active tower', async () => {
    for (const towerFirst of [true, false]) {
      const first = setupEnv(`legacy-source-${String(towerFirst)}`);
      await restoreTestEventDispatcher(first.dispatcher, first.log, first.scope, []);
      await first.todo.replace([todoItem('t4', 'leftover from old tower', 'in_progress')]);
      const records = await readRecords(first.log, first.scope);
      records.push({
        type: 'tower_mode.enter',
        agentId: 'main',
        sessionId: SESSION_ID,
        time: Date.now(),
      } as WireRecord);

      const second = setupEnv(`legacy-restore-${String(towerFirst)}`, true, towerFirst);
      await restoreTestEventDispatcher(second.dispatcher, second.log, second.scope, records);

      expect(second.tower.isActive).toBe(true);
      expect(second.todo.get()).toEqual([]);
      await second.dispatcher.flush();
      const afterRestoreRecords = await readRecords(second.log, second.scope);
      const todoRecords = afterRestoreRecords.filter(
        (record) => record.type === 'tools.update_store',
      );
      const lastTodoRecord = todoRecords.at(-1) as unknown as ToolsUpdateStore;
      expect(lastTodoRecord.value).toEqual([]);
    }
  });

  it('clears todos rolled back by an undo that crosses tower entry while keeping tower active', async () => {
    const env = setupEnv('undo-active');
    await restoreTestEventDispatcher(env.dispatcher, env.log, env.scope, []);
    const items = [todoItem('t5', 'from before tower', 'in_progress')];
    await env.todo.replace(items);
    expect(await env.tower.enter()).toEqual({ entered: true });
    expect(env.todo.get()).toEqual([]);

    const observed: (readonly TodoItem[])[] = [];
    env.todo.onDidChange((next) => observed.push(next));
    await env.todo.replace(items);
    await env.dispatcher.dispatch(new ContextUndone({ agentId: 'main', turns: 1 }));
    await env.dispatcher.flush();

    expect(env.tower.isActive).toBe(true);
    expect(env.todo.get()).toEqual([]);
    expect(observed.at(-1)).toEqual([]);
    const records = await readRecords(env.log, env.scope);
    const lastTodoRecord = records.findLast((record) => record.type === 'tools.update_store');
    expect((lastTodoRecord as unknown as ToolsUpdateStore).value).toEqual([]);
  });

  it('leaves todos untouched when tower is inactive and on non-main agents', async () => {
    const env = setupEnv('inactive');
    await restoreTestEventDispatcher(env.dispatcher, env.log, env.scope, []);
    const items = [todoItem('t6', 'normal todo', 'pending')];
    const clearSpy = spyOn(env.todo, 'clear');
    await env.todo.replace(items);

    await env.dispatcher.dispatch(new ContextUndone({ agentId: 'main', turns: 1 }));
    await env.dispatcher.flush();
    expect(clearSpy).not.toHaveBeenCalled();
    expect(env.todo.get().map((item) => ({ title: item.title, status: item.status }))).toEqual(
      items.map((item) => ({ title: item.title, status: item.status })),
    );

    const worker = setupEnv('non-main', true, false, 'worker-1');
    await restoreTestEventDispatcher(worker.dispatcher, worker.log, worker.scope, []);
    await worker.todo.replace([todoItem('t7', 'worker own todo', 'in_progress')]);
    expect(await worker.tower.enter()).toEqual({ entered: false, reason: 'not-main-agent' });
    expect(
      worker.todo.get().map((item) => ({ title: item.title, status: item.status })),
    ).toEqual([{ title: 'worker own todo', status: 'in_progress' }]);
  });
});
