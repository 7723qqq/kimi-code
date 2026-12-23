import { getEventListeners } from 'node:events';

import { describe, expect, it } from 'bun:test';

import { onAbort } from '#/utils/abort';
import { waitEvent } from '#/utils/wait';

describe('onAbort', () => {
  it('invokes immediately when the signal is already aborted', () => {
    const controller = new AbortController();
    controller.abort(new Error('already stopped'));
    let calls = 0;
    const listener = onAbort(controller.signal, () => {
      calls += 1;
    });
    expect(calls).toBe(1);
    listener[Symbol.dispose]();
    listener[Symbol.dispose]();
    expect(calls).toBe(1);
  });

  it('detaches the listener on dispose before abort fires', () => {
    const controller = new AbortController();
    let calls = 0;
    const listener = onAbort(controller.signal, () => {
      calls += 1;
    });
    expect(getEventListeners(controller.signal, 'abort')).toHaveLength(1);
    listener[Symbol.dispose]();
    expect(getEventListeners(controller.signal, 'abort')).toHaveLength(0);
    controller.abort();
    expect(calls).toBe(0);
  });

  it('supports using blocks for automatic listener disposal', () => {
    const controller = new AbortController();
    let calls = 0;
    {
      using _listener = onAbort(controller.signal, () => {
        calls += 1;
      });
      expect(calls).toBe(0);
    }
    controller.abort();
    expect(calls).toBe(0);
  });

  it('fires once when abort happens before disposal', () => {
    const controller = new AbortController();
    let calls = 0;
    const listener = onAbort(controller.signal, () => {
      calls += 1;
    });
    controller.abort();
    listener[Symbol.dispose]();
    expect(calls).toBe(1);
  });
});

describe('waitEvent abort listener cleanup', () => {
  it('detaches the abort listener after the event resolves', async () => {
    const controller = new AbortController();
    let emit!: (value: string) => void;
    let active = false;
    const pending = waitEvent<string>((handler) => {
      active = true;
      emit = handler;
      return () => {
        active = false;
      };
    }, { signal: controller.signal });
    expect(active).toBe(true);
    expect(getEventListeners(controller.signal, 'abort')).toHaveLength(1);

    emit('hello');
    expect(await pending).toBe('hello');
    expect(active).toBe(false);
    expect(getEventListeners(controller.signal, 'abort')).toHaveLength(0);
  });

  it('rejects immediately and skips subscribing when signal is already aborted', async () => {
    const controller = new AbortController();
    controller.abort(new Error('pre-aborted'));
    let subscribed = false;
    let caught: unknown;
    try {
      await waitEvent<string>(() => {
        subscribed = true;
        return () => {};
      }, { signal: controller.signal });
    } catch (error) {
      caught = error;
    }
    expect(subscribed).toBe(false);
    expect(caught).toBeInstanceOf(Error);
    expect((caught as Error).message).toBe('pre-aborted');
  });

  it('unsubscribes cleanly when abort fires synchronously inside waitEvent', async () => {
    const controller = new AbortController();
    let unsubscribed = false;
    let caught: unknown;
    try {
      await waitEvent<string>(() => {
        controller.abort(new Error('sync-abort'));
        return () => {
          unsubscribed = true;
        };
      }, { signal: controller.signal });
    } catch (error) {
      caught = error;
    }
    expect(unsubscribed).toBe(true);
    expect(caught).toBeInstanceOf(Error);
    expect((caught as Error).message).toBe('sync-abort');
  });

  it('detaches the abort listener when listen throws synchronously', async () => {
    const controller = new AbortController();
    let caught: unknown;
    try {
      await waitEvent<string>(() => {
        throw new Error('listen-boom');
      }, { signal: controller.signal });
    } catch (error) {
      caught = error;
    }
    expect(caught).toBeInstanceOf(Error);
    expect((caught as Error).message).toBe('listen-boom');
    expect(getEventListeners(controller.signal, 'abort')).toHaveLength(0);
  });
});
