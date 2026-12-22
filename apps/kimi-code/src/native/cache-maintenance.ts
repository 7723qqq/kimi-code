import { cleanupStaleNativeCacheForCurrent } from './native-assets';
import { cleanupStaleWebCacheForCurrent } from './web-assets';

let staleAssetCacheCleanupScheduled = false;

export function scheduleStaleAssetCacheCleanup(): void {
  if (staleAssetCacheCleanupScheduled) return;
  staleAssetCacheCleanupScheduled = true;

  queueMicrotask(() => {
    try {
      cleanupStaleNativeCacheForCurrent();
    } catch {}
    try {
      cleanupStaleWebCacheForCurrent();
    } catch {}
  });
}
