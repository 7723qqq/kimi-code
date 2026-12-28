import { afterEach, describe, expect, it, vi } from 'vitest';

import { DaemonKimiWebApi } from '../src/api/daemon/client';

class FakeWebSocket {
  static last: FakeWebSocket | undefined;
  static OPEN = 1;
  readyState = FakeWebSocket.OPEN;
  onopen: ((ev: unknown) => void) | null = null;
  onmessage: ((ev: unknown) => void) | null = null;
  onerror: ((ev: unknown) => void) | null = null;
  onclose: ((ev: unknown) => void) | null = null;
  sent: unknown[] = [];
  constructor() {
    FakeWebSocket.last = this;
  }
  send(data: string): void {
    this.sent.push(JSON.parse(data));
  }
  close(): void {
    this.readyState = 3;
  }
}

function envelope(data: unknown): Response {
  return new Response(JSON.stringify({ code: 0, msg: '', data }), {
    status: 200,
    headers: { 'content-type': 'application/json' },
  });
}

function createApi(): DaemonKimiWebApi {
  return new DaemonKimiWebApi({
    origin: 'http://daemon.test',
    identity: {
      clientId: 'web_test',
      clientName: 'test',
      clientVersion: '0.0.0',
      clientUiMode: 'test',
    },
  });
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('DaemonKimiWebApi prompt queue commands', () => {
  it('submits a prompt with a caller-chosen id through PUT and reports acceptance', async () => {
    const fetchMock = vi.fn<(...args: any[]) => any>().mockResolvedValue(
      envelope({
        prompt_id: 'p_1',
        user_message_id: 'u_1',
        status: 'queued',
        accepted_as: 'queue',
        submitted: true,
        content: [],
        created_at: '2026-01-01T00:00:00.000Z',
      }),
    );
    vi.stubGlobal('fetch', fetchMock);

    const result = await createApi().submitPrompt('sess/1', {
      promptId: 'p_1',
      delivery: 'queue',
      content: [{ type: 'text', text: 'hello' }],
    });

    const [url, init] = fetchMock.mock.calls[0] as [string, RequestInit];
    expect(url).toBe('http://daemon.test/api/v1/sessions/sess%2F1/prompts/p_1');
    expect(init.method).toBe('PUT');
    const body = JSON.parse(init.body as string) as Record<string, unknown>;
    expect(body).toMatchObject({
      delivery: 'queue',
      content: [{ type: 'text', text: 'hello' }],
    });
    expect(body).not.toHaveProperty('prompt_id');
    expect(result).toMatchObject({
      promptId: 'p_1',
      userMessageId: 'u_1',
      status: 'queued',
      acceptedAs: 'queue',
      submitted: true,
    });
  });

  it('steers through PUT delivery=steer when a prompt id is present', async () => {
    const fetchMock = vi.fn<(...args: any[]) => any>().mockResolvedValue(
      envelope({
        prompt_id: 'p_2',
        user_message_id: 'u_2',
        status: 'running',
        accepted_as: 'steer',
        submitted: true,
        content: [],
        created_at: '2026-01-01T00:00:00.000Z',
      }),
    );
    vi.stubGlobal('fetch', fetchMock);

    const result = await createApi().steerPrompt('sess/1', {
      promptId: 'p_2',
      content: [{ type: 'text', text: 'steer' }],
    });

    const [url, init] = fetchMock.mock.calls[0] as [string, RequestInit];
    expect(url).toBe('http://daemon.test/api/v1/sessions/sess%2F1/prompts/p_2');
    expect(init.method).toBe('PUT');
    expect(JSON.parse(init.body as string)).toMatchObject({ delivery: 'steer' });
    expect(result.acceptedAs).toBe('steer');
  });

  it('aborts and moves queued prompts and continues and compacts a session', async () => {
    const fetchMock = vi
      .fn<(...args: any[]) => any>()
      .mockResolvedValueOnce(envelope({ aborted: true }))
      .mockResolvedValueOnce(envelope({}))
      .mockResolvedValueOnce(envelope({ continued: true }))
      .mockResolvedValueOnce(envelope({ accepted_as: 'queue', prompt_id: 'p_compact' }));
    vi.stubGlobal('fetch', fetchMock);
    const api = createApi();

    await expect(api.abortQueuedPrompt('sess/1', 'main', 'p_1')).resolves.toEqual({ aborted: true });
    await api.moveQueuedPrompt('sess/1', 'main', 'p_2', 'p_1');
    await expect(api.continueSession('sess/1')).resolves.toEqual({ continued: true });
    await expect(api.compactSession('sess/1', 'keep plan')).resolves.toEqual({
      acceptedAs: 'queue',
      promptId: 'p_compact',
    });

    const calls = fetchMock.mock.calls as [string, RequestInit][];
    expect(calls[0]![0]).toBe('http://daemon.test/api/v1/sessions/sess%2F1/agents/main/queue/p_1:abort');
    expect(calls[1]![0]).toBe('http://daemon.test/api/v1/sessions/sess%2F1/agents/main/queue/p_2:move');
    expect(JSON.parse(calls[1]![1].body as string)).toEqual({ before_prompt_id: 'p_1' });
    expect(calls[2]![0]).toBe('http://daemon.test/api/v1/sessions/sess%2F1:continue');
    expect(calls[3]![0]).toBe('http://daemon.test/api/v1/sessions/sess%2F1:compact');
    expect(JSON.parse(calls[3]![1].body as string)).toEqual({ instruction: 'keep plan' });
  });

  it('maps queue frames and pending compaction from the event socket', () => {
    vi.stubGlobal('WebSocket', FakeWebSocket);
    const onAgentQueue = vi.fn<(...args: any[]) => any>();
    const onAgentState = vi.fn<(...args: any[]) => any>();
    const api = createApi();
    const connection = api.connectEvents({
      onWireEvent: () => {},
      onInteraction: () => {},
      onInteractionsReset: () => {},
      onConnectionChange: () => {},
      onError: () => {},
      onAgentQueue,
      onAgentState,
    });
    connection.subscribeConversation('s1', 'main');
    const ws = FakeWebSocket.last!;
    ws.onopen?.({});
    ws.onmessage?.({
      data: JSON.stringify({
        type: 'queue',
        session_id: 's1',
        agent_id: 'main',
        event_created_at: '2026-01-01T00:00:00.000Z',
        inputs: [
          {
            prompt_id: 'p_1',
            content: [{ type: 'text', text: 'queued' }],
            created_at: '2026-01-01T00:00:01.000Z',
          },
        ],
        canceled_prompt_ids: ['p_0'],
      }),
    });
    ws.onmessage?.({
      data: JSON.stringify({
        type: 'queue',
        session_id: 's1',
        agent_id: 'other',
        event_created_at: '2026-01-01T00:00:00.000Z',
        inputs: [],
      }),
    });
    ws.onmessage?.({
      data: JSON.stringify({
        type: 'agent',
        session_id: 's1',
        agent_id: 'main',
        event_created_at: '2026-01-01T00:00:00.000Z',
        status: 'idle',
        compacting: false,
        pending_compaction: { prompt_id: 'c1', instruction: 'focus' },
        plan_mode: false,
        swarm_mode: false,
        tower_mode: false,
        plan_mode_available: true,
        swarm_mode_available: false,
        tower_mode_available: false,
        goal_mode_available: false,
      }),
    });

    expect(onAgentQueue).toHaveBeenCalledOnce();
    expect(onAgentQueue).toHaveBeenCalledWith(
      's1',
      'main',
      [
        {
          promptId: 'p_1',
          content: [{ type: 'text', text: 'queued' }],
          createdAt: '2026-01-01T00:00:01.000Z',
        },
      ],
      ['p_0'],
    );
    expect(onAgentState).toHaveBeenCalledWith(
      's1',
      'main',
      expect.objectContaining({ pendingCompaction: { promptId: 'c1', instruction: 'focus' } }),
    );
    connection.close();
  });
});
