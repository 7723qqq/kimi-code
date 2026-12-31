// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { createApp, ref } from 'vue';
import { usePanelTabs, useSidebarLayout } from '@moonshot-ai/app-client/composables';

const SIDEBAR = 300;

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('panel width bound', () => {
  it('initializes both sides of the desktop workbench before resolving their dependent limits', () => {
    vi.stubGlobal('innerWidth', 1440);
    const client = {
      turns: ref([]), activeAppTasks: ref([]), activeSessionId: ref('workbench-layout'),
      activeWorkspaceId: ref('workspace'), sideChatTargetsOfSession: () => [],
    };
    const app = createApp({
      setup() {
        const layout = useSidebarLayout({ previewOpen: () => panel.panelVisible.value });
        const panel: ReturnType<typeof usePanelTabs> = usePanelTabs({
          client: client as never, workbench: true, sideWidth: layout.sidebarOccupiedWidth, t: key => key,
        });
        expect(layout.sideWidth.value).toBe(271);
        expect(panel.previewDefaultWidth.value).toBe(403);
        expect(panel.previewMax.value).toBe(737);
        expect(panel.activeTab.value?.type).toBe('activity');
        return () => null;
      },
    });
    app.mount(document.createElement('div'));
    app.unmount();
  });

  it.each([
    ['open', false, SIDEBAR],
    ['collapsed', true, 0],
  ])('reserves only the rendered sidebar when it is %s', (_label, collapsed, reserved) => {
    const store = new Map([
      ['kimi-web.sidebar-width', String(SIDEBAR)],
      ['kimi-web.sidebar-collapsed', String(collapsed)],
    ]);
    vi.stubGlobal('localStorage', {
      getItem: (key: string) => store.get(key) ?? null,
      setItem: (key: string, value: string) => void store.set(key, value),
      removeItem: (key: string) => void store.delete(key),
    });
    const client = {
      turns: ref([]),
      activeAppTasks: ref([]),
      activeSessionId: ref(null),
      activeWorkspaceId: ref(null),
      sideChatTargetsOfSession: () => [],
    };
    let panel!: ReturnType<typeof usePanelTabs>;
    const app = createApp({
      setup() {
        const layout = useSidebarLayout();
        panel = usePanelTabs({ client: client as never, sideWidth: layout.sidebarOccupiedWidth, t: (key: string) => key });
        return () => null;
      },
    });
    app.mount(document.createElement('div'));

    expect(panel.previewMax.value).toBe(window.innerWidth - reserved - panel.PREVIEW_MIN);
    expect(panel.conversationWidth.value).toBe(window.innerWidth - reserved);
    panel.openFilesPanel();
    expect(panel.conversationWidth.value).toBe(window.innerWidth - reserved - panel.previewPanelWidth.value);
    panel.toggleExpanded();
    expect(panel.conversationWidth.value).toBe(window.innerWidth - reserved);
    panel.hidePanel();
    expect(panel.conversationWidth.value).toBe(window.innerWidth - reserved);
    app.unmount();
  });
});
