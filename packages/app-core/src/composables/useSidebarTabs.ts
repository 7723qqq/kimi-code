import { readonly, ref } from 'vue';
import type { ServerExperimentalFeature } from '../api/types';
import { STORAGE_KEYS, safeGetString } from '../lib/storage';

/** Default to tabs only when neither the user nor the server selected a mode. */
export function resolveSidebarTabs(
  feature?: Pick<ServerExperimentalFeature, 'enabled' | 'source' | 'configValue'>,
  legacyFlag?: boolean,
): boolean {
  if (feature && feature.source !== 'default') return feature.enabled;
  if (feature?.configValue !== undefined) return feature.configValue;
  if (!feature && legacyFlag !== undefined) return legacyFlag;
  const local = safeGetString(STORAGE_KEYS.sidebarMultiTab);
  return local !== '0' && local !== 'false';
}

const sidebarTabsState = ref(resolveSidebarTabs());

export function setSidebarTabs(on: boolean): void {
  sidebarTabsState.value = on;
}

export function useSidebarTabs() {
  return {
    sidebarTabs: readonly(sidebarTabsState),
    setSidebarTabs,
  };
}
