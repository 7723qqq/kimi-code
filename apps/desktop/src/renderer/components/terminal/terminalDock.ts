import { computed, inject, onScopeDispose, provide, ref, watch, type InjectionKey } from 'vue';
import type { usePanelTabs } from '@moonshot-ai/app-client/composables';
import type { TermTabPayload } from '@moonshot-ai/app-client/panel';
import { useTerminalArea } from '../../composables/terminalStartup';
import { restartProfile, useNativeTerminal, type TerminalProfile } from '../../composables/useNativeTerminal';

interface TerminalDockOptions {
  panel: ReturnType<typeof usePanelTabs>;
  root: () => HTMLElement | null | undefined;
  moving: () => boolean;
  mobile: () => boolean;
  rightVisible: () => boolean;
  openSettings: () => void;
  openRight: (profile?: TerminalProfile) => Promise<unknown> | void;
}

const dockKey: InjectionKey<TerminalDockOptions> = Symbol('terminal-dock');
export const RIGHT_TOOLBAR_HEIGHT = 80;

export function useTerminalDockHost(): TerminalDockOptions | null {
  return inject(dockKey, null);
}

/** Bind once in App setup. The panel body exists before the first terminal tab does. */
export function useTerminalDock(options: TerminalDockOptions): void {
  const { panel, root, moving, mobile, openRight } = options;
  const store = useNativeTerminal();
  provide(dockKey, options);
  const body = computed(() => root()?.querySelector<HTMLElement>('.pt-body') ?? null);
  const inset = ref(RIGHT_TOOLBAR_HEIGHT);
  watch(body, (element, previous, cleanup) => {
    void previous;
    const footer = element?.parentElement?.querySelector<HTMLElement>('.pfc-host');
    const measure = (): void => { inset.value = RIGHT_TOOLBAR_HEIGHT + (footer?.offsetHeight ?? 0); };
    measure();
    if (!footer || typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(measure);
    observer.observe(footer);
    cleanup(() => {
      observer.disconnect();
    });
  }, { immediate: true, flush: 'post' });
  useTerminalArea('panelTabs', body, moving, inset);
  let opening = false;
  onScopeDispose(store.bindDockToggle(() => {
    const active = panel.activeTab.value;
    const visibleRight = options.rightVisible() && active?.type === 'term';
    if (store.open.value && !mobile()) return false;
    if (visibleRight) {
      panel.hidePanel();
      return true;
    }
    const existing = panel.panelTabs.value.filter(tab => tab.type === 'term');
    if (
      !mobile() && store.preferences.value.dock !== 'right' &&
      (existing.length === 0 || store.tabs.value.length > 0)
    ) {
      if (panel.panelExpanded.value) panel.toggleExpanded();
      return false;
    }
    const target = active?.type === 'term' ? active : existing.at(-1);
    if (target) panel.activateTab(target.id);
    else if (!opening) {
      opening = true;
      if (mobile()) panel.showPanel();
      void Promise.resolve(openRight()).finally(() => { opening = false; });
    }
    return true;
  }));
}

/** Replace a side-panel PTY only while its original panel tab is still present. */
export async function restartPanelTerminal(panel: TerminalDockOptions['panel'], id: string): Promise<string | null> {
  const store = useNativeTerminal();
  const current = store.panelTabOf(id);
  const tab = panel.panelTabs.value.find(item => item.type === 'term' && (item.payload as TermTabPayload | undefined)?.ptyId === id);
  if (!current || current.status !== 'exited' || !tab) return null;
  const stillValid = (): boolean => panel.panelTabs.value.some(item => item.id === tab.id &&
    (item.payload as TermTabPayload | undefined)?.ptyId === id) && store.panelTabOf(id) === current;
  const result = await store.newPanelTab(current.cwd, undefined, {
    profile: restartProfile(current), restartOf: current, stillValid,
  });
  if (!result.tab) return result.error;
  if (!stillValid()) {
    store.closePanelTab(result.tab.id);
    return null;
  }
  panel.updateTabPayload(tab.id, {
    ptyId: result.tab.id, title: result.tab.shell, cwd: result.tab.cwd,
  } satisfies TermTabPayload);
  store.closePanelTab(id);
  return null;
}
