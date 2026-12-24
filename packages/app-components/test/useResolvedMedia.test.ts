// @vitest-environment jsdom
import { createApp, defineComponent, h, nextTick, ref, type App } from 'vue';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const api = vi.hoisted(() => ({
  getFileBlob: vi.fn(),
  getSessionMediaBlob: vi.fn(),
}));

vi.mock('@moonshot-ai/app-client/client', async (importOriginal) => ({
  ...(await importOriginal<Record<string, unknown>>()),
  getKimiWebApi: () => api,
}));

import { useResolvedMedia } from '../src/chat/useResolvedMedia';

const originalCreateObjectURL = URL.createObjectURL.bind(URL);
const originalRevokeObjectURL = URL.revokeObjectURL.bind(URL);

let createdUrls: string[] = [];
let revokedUrls: string[] = [];
let app: App | null = null;
let host: HTMLDivElement;

beforeEach(() => {
  api.getFileBlob.mockReset();
  api.getSessionMediaBlob.mockReset();
  createdUrls = [];
  revokedUrls = [];
  URL.createObjectURL = vi.fn(() => {
    const url = `blob:mock-${createdUrls.length}`;
    createdUrls.push(url);
    return url;
  }) as typeof URL.createObjectURL;
  URL.revokeObjectURL = vi.fn((url: string) => {
    revokedUrls.push(url);
  }) as typeof URL.revokeObjectURL;
  host = document.createElement('div');
  document.body.append(host);
});

afterEach(() => {
  app?.unmount();
  app = null;
  host.remove();
  URL.createObjectURL = originalCreateObjectURL;
  URL.revokeObjectURL = originalRevokeObjectURL;
  vi.unstubAllGlobals();
});

async function settle(): Promise<void> {
  for (let i = 0; i < 6; i++) {
    await Promise.resolve();
    await nextTick();
  }
}

describe('useResolvedMedia', () => {
  it('revokes stale blob URLs when a request resolves after source changes or unmount', async () => {
    let resolveFirst!: (blob: Blob) => void;
    let resolveSecond!: (blob: Blob) => void;
    api.getFileBlob
      .mockImplementationOnce(() => new Promise<Blob>((r) => { resolveFirst = r; }))
      .mockImplementationOnce(() => new Promise<Blob>((r) => { resolveSecond = r; }));

    const fileId = ref('f1');
    let state!: ReturnType<typeof useResolvedMedia>;
    app = createApp(defineComponent({
      setup() {
        const el = ref<HTMLElement | null>(null);
        state = useResolvedMedia(() => ({ url: '/api/v1/files/x', fileId: fileId.value }), el);
        return () => h('img', { ref: el });
      },
    }));
    app.mount(host);
    await settle();
    expect(state.status.value).toBe('loading');

    fileId.value = 'f2';
    await settle();

    resolveFirst(new Blob(['old']));
    await settle();
    expect(revokedUrls).toEqual(['blob:mock-0']);
    expect(state.resolvedUrl.value).toBe('');

    resolveSecond(new Blob(['new']));
    await settle();
    expect(state.resolvedUrl.value).toBe('blob:mock-1');

    app.unmount();
    app = null;
    expect(revokedUrls).toEqual(['blob:mock-0', 'blob:mock-1']);
  });

  it('transitions to error on failure and recovers on retry()', async () => {
    api.getSessionMediaBlob
      .mockRejectedValueOnce(new Error('boom'))
      .mockResolvedValueOnce(new Blob(['ok']));

    let state!: ReturnType<typeof useResolvedMedia>;
    app = createApp(defineComponent({
      setup() {
        const el = ref<HTMLElement | null>(null);
        state = useResolvedMedia(
          () => ({ url: '/api/v1/files/y', fileId: 'f9', sessionId: 's9' }),
          el,
        );
        return () => h('img', { ref: el });
      },
    }));
    app.mount(host);
    await settle();

    expect(state.status.value).toBe('error');
    expect(state.resolvedUrl.value).toBe('');

    state.retry();
    await settle();
    expect(state.resolvedUrl.value).toBe('blob:mock-0');
    expect(api.getSessionMediaBlob).toHaveBeenCalledTimes(2);
  });

  it('waits for IntersectionObserver before fetching authenticated media', async () => {
    let fire!: (entries: Array<{ isIntersecting: boolean }>) => void;
    vi.stubGlobal('IntersectionObserver', class {
      constructor(cb: (entries: Array<{ isIntersecting: boolean }>) => void) {
        fire = cb;
      }
      observe() {}
      disconnect() {}
    });
    api.getFileBlob.mockResolvedValueOnce(new Blob(['lazy']));

    let state!: ReturnType<typeof useResolvedMedia>;
    app = createApp(defineComponent({
      setup() {
        const el = ref<HTMLElement | null>(null);
        state = useResolvedMedia(() => ({ url: '/api/v1/files/z', fileId: 'fz' }), el);
        return () => h('img', { ref: el });
      },
    }));
    app.mount(host);
    await settle();

    expect(state.status.value).toBe('idle');
    expect(api.getFileBlob).not.toHaveBeenCalled();

    fire([{ isIntersecting: true }]);
    await settle();

    expect(api.getFileBlob).toHaveBeenCalledTimes(1);
    expect(state.resolvedUrl.value).toBe('blob:mock-0');
  });
});
