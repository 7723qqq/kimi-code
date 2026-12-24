import { getKimiWebApi } from '@moonshot-ai/app-client/client';
import { onBeforeUnmount, onMounted, ref, watch, type Ref } from 'vue';

export type ResolvedMediaStatus = 'idle' | 'loading' | 'ready' | 'error';

export interface ResolvedMediaSource {
  url: string;
  fileId?: string;
  sessionId?: string;
}

export interface UseResolvedMediaResult {
  resolvedUrl: Ref<string>;
  status: Ref<ResolvedMediaStatus>;
  markLoaded: () => void;
  markError: () => void;
  retry: () => void;
}

export function useResolvedMedia(
  source: () => ResolvedMediaSource,
  element: Ref<HTMLElement | null>,
): UseResolvedMediaResult {
  const initial = source();
  const resolvedUrl = ref<string>(initial.fileId ? '' : initial.url);
  const status = ref<ResolvedMediaStatus>(initial.fileId ? 'idle' : initial.url ? 'loading' : 'error');
  const visible = ref(!initial.fileId);
  const retryTick = ref(0);

  let objectUrl: string | null = null;
  let requestSeq = 0;
  let disposed = false;
  let observer: IntersectionObserver | null = null;

  function revoke(): void {
    if (objectUrl !== null) {
      URL.revokeObjectURL(objectUrl);
      objectUrl = null;
    }
  }

  function disconnectObserver(): void {
    observer?.disconnect();
    observer = null;
  }

  function markLoaded(): void {
    if (status.value === 'error' && !resolvedUrl.value) return;
    status.value = 'ready';
  }

  function markError(): void {
    if (!resolvedUrl.value && status.value === 'idle') return;
    status.value = 'error';
  }

  function retry(): void {
    visible.value = true;
    retryTick.value += 1;
  }

  async function resolve(): Promise<void> {
    const seq = ++requestSeq;
    const { url, fileId, sessionId } = source();
    revoke();
    if (!fileId) {
      resolvedUrl.value = url;
      status.value = url ? 'loading' : 'error';
      return;
    }
    resolvedUrl.value = '';
    if (!visible.value) {
      status.value = 'idle';
      return;
    }
    status.value = 'loading';
    try {
      const api = getKimiWebApi();
      const blob = sessionId
        ? await api.getSessionMediaBlob(sessionId, fileId)
        : await api.getFileBlob(fileId);
      const nextUrl = URL.createObjectURL(blob);
      if (disposed || seq !== requestSeq) {
        URL.revokeObjectURL(nextUrl);
        return;
      }
      objectUrl = nextUrl;
      resolvedUrl.value = nextUrl;
    } catch {
      if (disposed || seq !== requestSeq) return;
      resolvedUrl.value = '';
      status.value = 'error';
    }
  }

  watch(
    () => {
      const s = source();
      return [s.fileId, s.sessionId, s.url, visible.value, retryTick.value] as const;
    },
    () => {
      void resolve();
    },
    { immediate: true },
  );

  onMounted(() => {
    if (visible.value) return;
    if (typeof IntersectionObserver === 'function' && element.value) {
      observer = new IntersectionObserver(
        (entries) => {
          if (entries.some((entry) => entry.isIntersecting)) {
            visible.value = true;
            disconnectObserver();
          }
        },
        { rootMargin: '200px' },
      );
      observer.observe(element.value);
    } else {
      visible.value = true;
    }
  });

  onBeforeUnmount(() => {
    disposed = true;
    requestSeq += 1;
    disconnectObserver();
    revoke();
  });

  return { resolvedUrl, status, markLoaded, markError, retry };
}
