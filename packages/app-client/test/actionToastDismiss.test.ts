// @vitest-environment jsdom
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import type { KimiWebApi } from '@moonshot-ai/app-core/api';
import { resetKimiClientDeps, setKimiClientDeps } from '../src/client/deps';
import { setSessionLifecycleHandlers } from '../src/client/sessionLifecycle';
import type { ToastEvent } from '../src/client/toast';

beforeAll(async () => {
  vi.resetModules();
  await import('../src/client/useKimiWebClient');
});

const clientApiMock: Record<string, unknown> = {};
const destroyed = vi.fn();

beforeEach(() => {
  destroyed.mockReset();
  setKimiClientDeps({
    api: () => clientApiMock as unknown as KimiWebApi,
    t: (key) => key,
  });
  setSessionLifecycleHandlers({ onSessionDestroyed: destroyed });
  for (const key of Object.keys(clientApiMock)) delete clientApiMock[key];
  clientApiMock.connectEvents = vi.fn(() => ({
    subscribeConversation: vi.fn(),
    unsubscribeConversation: vi.fn(),
    health: () => ({ connected: true, open: true, stale: false }),
    reconnect: vi.fn(),
    close: vi.fn(),
  }));
  clientApiMock.listSessions = vi.fn(async () => ({ items: [], total: 0 }));
  vi.stubGlobal('WebSocket', class {});
  vi.stubGlobal('matchMedia', vi.fn(() => ({ matches: false })));
});

afterEach(() => {
  vi.unstubAllGlobals();
  resetKimiClientDeps();
  setSessionLifecycleHandlers(null);
});

async function freshFacade() {
  vi.resetModules();
  const { setSessionLifecycleHandlers: setFreshSessionLifecycleHandlers } = await import('../src/client/sessionLifecycle');
  setFreshSessionLifecycleHandlers({ onSessionDestroyed: destroyed });
  const { useKimiWebClient } = await import('../src/client/useKimiWebClient');
  const { dismissToastByKey, onToast } = await import('../src/client/toast');
  const events: ToastEvent[] = [];
  const off = onToast((event) => events.push(event));
  return { client: useKimiWebClient(), dismissToastByKey, events, off };
}

function archiveUndoButton(action: ToastEvent) {
  type Button = { children: string; props: { onClick: () => void } };
  const body = action.options?.body as unknown as () => Array<string | Button>;
  const undo = body().find(
    (node) => typeof node !== 'string' && node.children === 'sidebar.archiveToastUndo',
  );
  if (!undo || typeof undo === 'string') throw new Error('Missing undo button');
  return undo;
}

describe('action toast dismissal', () => {
  it('does not show batch undo feedback after its toast is dismissed', async () => {
    let finishRestore!: (value: {
      results: Array<{ id: string; ok: boolean }>;
      succeeded: number;
      failed: number;
    }) => void;
    clientApiMock.restoreSessions = vi.fn(() => new Promise((resolve) => { finishRestore = resolve; }));
    const { client, dismissToastByKey, events, off } = await freshFacade();

    client.showActionToast({
      kind: 'adminBatch',
      plan: { direction: 'archive', ids: ['s1'], succeeded: 1, failed: 0 },
    });
    const action = events.find((event) => event.type === 'show');
    const pending = action!.options!.actions![0]!.onClick({ dismiss: vi.fn() });
    dismissToastByKey(action!.key!);
    finishRestore({ results: [{ id: 's1', ok: true }], succeeded: 1, failed: 0 });
    await pending;
    off();

    expect(events.filter((event) => event.type === 'show')).toHaveLength(1);
  });

  it('does not show reopen undo feedback after its toast is dismissed', async () => {
    let finishArchive!: () => void;
    clientApiMock.archiveSession = vi.fn(() => new Promise<void>((resolve) => { finishArchive = resolve; }));
    const { client, dismissToastByKey, events, off } = await freshFacade();

    client.showActionToast({ kind: 'archive', id: 's1', reopen: true });
    const action = events.find((event) => event.type === 'show');
    archiveUndoButton(action!).props.onClick();
    dismissToastByKey(action!.key!);
    finishArchive();
    await vi.waitFor(() => expect(destroyed).toHaveBeenCalledWith('s1'));
    await Promise.resolve();
    off();

    expect(events.filter((event) => event.type === 'show')).toHaveLength(1);
  });
});
