import type {
  AppSession,
  KimiEventConnection,
  KimiEventHandlers,
  KimiWebApi,
} from '@moonshot-ai/app-core/api';
import type { ConversationTurn } from '@moonshot-ai/app-core/conversation';
import { afterEach, describe, expect, it, vi } from 'vitest';

const session = 'browser-session';
const other = 'different-session';

const usage = {
  inputTokens: 0,
  outputTokens: 0,
  cacheReadTokens: 0,
  cacheCreationTokens: 0,
  totalCostUsd: 0,
  contextTokens: 0,
  contextLimit: 0,
  turnCount: 0,
};

function makeSession(id: string): AppSession {
  return {
    id,
    title: id,
    createdAt: '2026-01-01T00:00:00.000Z',
    updatedAt: '2026-01-01T00:00:00.000Z',
    busy: false,
    mainTurnActive: false,
    pendingInteraction: 'none',
    archived: false,
    cwd: '/workspace',
    model: 'model-1',
    usage: { ...usage },
    messageCount: 0,
    workspaceId: 'workspace-1',
  };
}

function turn(number: number, status: 'running' | 'ended'): ConversationTurn {
  return {
    turn_id: `kap-${number}`,
    turn_number: number,
    ordinal: number,
    kind: 'agent',
    status,
    started_at: '2026-12-18T08:19:28.134Z',
    items: [],
    steps: [],
  };
}

function makeConnection(): KimiEventConnection {
  return {
    subscribeConversation: vi.fn(),
    unsubscribeConversation: vi.fn(),
    health: () => ({ connected: true, open: true, stale: false }),
    reconnect: vi.fn(),
    close: vi.fn(),
  };
}

let cleanup: (() => void)[] = [];

async function setup() {
  vi.stubGlobal('WebSocket', class {});
  vi.resetModules();
  const { resetKimiClientDeps, setKimiClientDeps } = await import('../src/client/deps');
  const { agentStatesStore } = await import('../src/stores/agentStates');
  const { connectionStore } = await import('../src/stores/connection');
  const { promptStore } = await import('../src/stores/prompt');
  const { sessionsStore } = await import('../src/stores/sessions');

  const connection = makeConnection();
  const handlersRef: { handlers?: KimiEventHandlers } = {};
  const api: Partial<KimiWebApi> = {
    getAuth: vi.fn(async () => ({ modelsReady: true, providersCount: 1, managedProvider: null })),
    getHealth: vi.fn(async () => ({ status: 'ok', uptimeSec: 1 })),
    getMeta: vi.fn(async () => ({
      serverVersion: '0.0.0',
      serverId: 'server-1',
      startedAt: '2026-01-01T00:00:00.000Z',
      capabilities: {},
      openInApps: [],
      dangerousBypassAuth: false,
      backend: 'v2',
    })),
    getConfig: vi.fn(async () => ({ providers: {}, defaultModel: 'model-1' })),
    listModels: vi.fn(async () => []),
    listProviders: vi.fn(async () => []),
    listWorkspaces: vi.fn(async () => [
      { id: 'workspace-1', root: '/workspace', name: 'Workspace', sessionCount: 2 },
    ]),
    getFsHome: vi.fn(async () => ({ home: '/home/test', recentRoots: [] })),
    listSessions: vi.fn(async () => ({ items: [], hasMore: false, nextPageToken: null, total: 0 })),
    listSessionGroups: vi.fn(async () => ({
      groups: [
        {
          workspaceId: 'workspace-1',
          sessions: [makeSession(session), makeSession(other)],
          total: 2,
        },
      ],
      hasMore: false,
      nextPageToken: null,
      total: 2,
    })),
    getSession: vi.fn(async (id: string) => makeSession(id)),
    getSessionGoal: vi.fn(async () => null),
    getSessionWarnings: vi.fn(async () => []),
    getGitStatus: vi.fn(async () => ({
      branch: '',
      ahead: 0,
      behind: 0,
      entries: {},
      additions: 0,
      deletions: 0,
      pullRequest: null,
    })),
    listSkills: vi.fn(async () => []),
    listSkillsForWorkspace: vi.fn(async () => []),
    getFileUrl: (fileId) => `file:${fileId}`,
    connectEvents: vi.fn((nextHandlers: KimiEventHandlers) => {
      handlersRef.handlers = nextHandlers;
      return connection;
    }),
  };
  setKimiClientDeps({ api: () => api as unknown as KimiWebApi, t: (key) => key });
  const { useKimiWebClient } = await import('../src/client/useKimiWebClient');
  const client = useKimiWebClient();
  await client.load();
  connectionStore().markConnected();
  const releaseSession = client.retainSessionExecution(session);
  handlersRef.handlers?.onConversation?.(session, 'main', {
    type: 'turns',
    turns: [turn(0, 'ended')],
    has_more: false,
  });
  await releaseSession.ready;
  vi.useFakeTimers();

  cleanup.push(() => {
    releaseSession();
    promptStore().setInFlight(session, false);
    sessionsStore().setActiveSessionId(undefined);
    agentStatesStore().forgetSession(session);
    connectionStore().markDisconnected();
    resetKimiClientDeps();
  });

  return {
    prompts: promptStore(),
    sessions: sessionsStore(),
    agentStates: agentStatesStore(),
    read: (expected: number) => client.getSessionExecutionState(session, expected),
    wait: (expected: number, signal?: AbortSignal) =>
      client.awaitSessionExecutionState(session, 3000, expected, signal),
    loadOther: (latest: ConversationTurn) => {
      const releaseOther = client.retainSessionExecution(other);
      handlersRef.handlers?.onConversation?.(other, 'main', {
        type: 'turns',
        turns: [latest],
        has_more: false,
      });
      cleanup.push(releaseOther);
    },
    start: (number: number) =>
      handlersRef.handlers?.onConversation?.(session, 'main', {
        type: 'turn.started',
        turn: turn(number, 'running'),
      }),
    end: (number: number) =>
      handlersRef.handlers?.onConversation?.(session, 'main', {
        type: 'turn.ended',
        turn: turn(number, 'ended'),
      }),
  };
}

afterEach(() => {
  for (const fn of cleanup.splice(0).reverse()) fn();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe('browser turn identity', () => {
  for (const order of ['before', 'during'] as const) {
    it(`keeps waiting when the submit acknowledgment arrives ${order} the browser request`, async () => {
      const ui = await setup();
      ui.prompts.setInFlight(session, true);
      if (order === 'before') ui.prompts.setInFlight(session, false);
      const wait = ui.wait(1);
      ui.prompts.setInFlight(session, false);
      await vi.advanceTimersByTimeAsync(75);
      ui.start(1);
      await vi.advanceTimersByTimeAsync(60);
      await expect(wait).resolves.toEqual({ status: 'running', turnId: 'kap-1' });
    });
  }

  it('does not borrow the previous turn ID when the agent becomes busy before its conversation arrives', async () => {
    const ui = await setup();
    ui.agentStates.setState(session, 'main', {
      status: 'running',
      compacting: false,
      planMode: false,
      swarmMode: false,
      towerMode: false,
    });
    expect(ui.read(1).status).not.toBe('running');
    const wait = ui.wait(1);
    ui.start(1);
    await vi.advanceTimersByTimeAsync(60);
    await expect(wait).resolves.toEqual({ status: 'running', turnId: 'kap-1' });
  });

  it('rejects the previous request when a newer turn is already running', async () => {
    const ui = await setup();
    ui.start(2);
    expect(ui.read(1).status).not.toBe('running');
    expect(ui.read(2)).toEqual({ status: 'running', turnId: 'kap-2' });
  });

  it('never takes the displayed session as evidence about another one', async () => {
    const ui = await setup();
    ui.loadOther(turn(1, 'running'));
    ui.sessions.setActiveSessionId(other);
    const wait = ui.wait(1);
    await vi.advanceTimersByTimeAsync(3000);
    expect((await wait).status).not.toBe('running');
    expect(vi.getTimerCount()).toBe(0);
  });

  it('tears down the pending wait when the request is cancelled and ignores late frames', async () => {
    const ui = await setup();
    const stop = new AbortController();
    const wait = ui.wait(1, stop.signal);
    stop.abort();
    await expect(wait).rejects.toThrow('cancelled');
    expect(vi.getTimerCount()).toBe(0);
    ui.start(1);
    await expect(ui.wait(1, stop.signal)).rejects.toThrow('cancelled');
  });

  it('refuses a turn which ended even if its agent still reports running', async () => {
    const ui = await setup();
    ui.start(1);
    ui.agentStates.setState(session, 'main', {
      status: 'running',
      compacting: false,
      planMode: false,
      swarmMode: false,
      towerMode: false,
    });
    ui.end(1);
    expect(ui.read(1).status).not.toBe('running');
  });
});
