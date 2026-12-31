// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createApp, h, nextTick, reactive, type App } from 'vue';
import { useContextInspector } from '@moonshot-ai/app-core';
import { panelApiKey, type PanelApi } from '@moonshot-ai/app-client/panel';
import { createKimiI18n } from '@moonshot-ai/app-i18n';
import { IconResolverKey } from '@moonshot-ai/app-ui';
import { getIcon, type IconName } from '@moonshot-ai/app-ui/icons';
import { noopProductTracker, setProductTracker } from '@moonshot-ai/app-client/contracts';
import type { SessionContextInfoState, SessionFolderInfoRow } from '@moonshot-ai/app-client/stores';

import SessionInfoContext from '../../src/renderer/components/chat/SessionInfoContext.vue';
import SessionInfoFolder from '../../src/renderer/components/chat/SessionInfoFolder.vue';
import SessionInfoPanel from '../../src/renderer/components/chat/SessionInfoPanel.vue';
import { ActivityNotice } from '@moonshot-ai/app-components';
import {
  ContextComposition,
  resolveCompactPhase,
  resolveContextUsageParts,
  resolveContextWindowCapacity,
} from '@moonshot-ai/app-components/support';
import sessionInfoFolderSource from '../../src/renderer/components/chat/SessionInfoFolder.vue?raw';
import sessionInfoPanelSource from '../../src/renderer/components/chat/SessionInfoPanel.vue?raw';
import sessionInfoTabsSource from '../../src/renderer/components/chat/SessionInfoTabs.vue?raw';
import conversationPaneSource from '../../src/renderer/components/chat/ConversationPane.vue?raw';
import appSource from '../../src/renderer/App.vue?raw';
import chatHeaderSource from '../../src/renderer/components/chat/ChatHeader.vue?raw';
import chatDockSource from '../../src/renderer/components/chat/ChatDock.vue?raw';
import chatPaneSource from '../../../../packages/app-components/src/chat/ChatPane.vue?raw';
import composerSource from '../../../../packages/app-components/src/composer/Composer.vue?raw';
import turnFoldSource from '../../../../packages/app-components/src/chat/TurnFold.vue?raw';
import { readFileSync as readMarkdownWideTableStyle } from 'node:fs';
import { dirname as markdownStyleDirname, resolve as resolveMarkdownStyle } from 'node:path';
import { fileURLToPath as markdownStyleFileUrl } from 'node:url';
const markdownWideTableStyle = readMarkdownWideTableStyle(
  resolveMarkdownStyle(
    markdownStyleDirname(markdownStyleFileUrl(import.meta.url)),
    '../../../../packages/app-components/src/chat/markdown-wide-table.css',
  ),
  'utf8',
);

const store = vi.hoisted(() => ({
  rows: vi.fn(),
  foldersForSession: vi.fn(),
  contextState: vi.fn<(_sessionId: string) => SessionContextInfoState | undefined>(),
  observe: vi.fn(),
  observeContext: vi.fn<(sessionId: string) => Promise<void>>(),
  refreshContext: vi.fn<(sessionId: string) => Promise<void>>(),
  unobserve: vi.fn(),
  unobserveContext: vi.fn<(sessionId: string) => void>(),
}));

vi.mock('@moonshot-ai/app-client/stores', () => ({
  sessionInfoStore: () => store,
  sessionsStore: () => ({ sessions: [] }),
}));

let app: App | undefined;
let host: HTMLDivElement | undefined;

beforeEach(() => {
  store.rows.mockReset();
  store.foldersForSession.mockReset();
  store.contextState.mockReset();
  store.observe.mockReset();
  store.observeContext.mockReset();
  store.refreshContext.mockReset();
  store.unobserve.mockReset();
  store.unobserveContext.mockReset();
  useContextInspector().setContextInspectorEnabled(false);
});

afterEach(() => {
  app?.unmount();
  host?.remove();
  app = undefined;
  host = undefined;
});

function readyRow(): SessionFolderInfoRow {
  return {
    path: '/repo/a',
    primary: true,
    state: {
      status: 'ready',
      value: {
        branch: 'feat/session-info',
        ahead: 2,
        behind: 1,
        entries: {},
        additions: 128,
        deletions: 42,
        pullRequest: { number: 1287, state: 'open', url: 'https://github.com/acme/repo/pull/1287' },
      },
    },
  };
}

function mount(component: unknown, props: Record<string, unknown>) {
  host = document.createElement('div');
  document.body.append(host);
  app = createApp(component as never, props);
  app.use(createKimiI18n({ locale: 'zh' }));
  app.provide(IconResolverKey, (name) => getIcon(name as IconName)?.component);
  app.mount(host);
  return host;
}

describe('SessionInfoFolder', () => {
  it('renders branch, sync, diff and PR independently and emits diff and PR clicks', async () => {
    const openPr = vi.fn();
    const openDiff = vi.fn();
    host = document.createElement('div');
    document.body.append(host);
    app = createApp({ render: () => h(SessionInfoFolder, { row: readyRow(), onOpenPr: openPr, onOpenDiff: openDiff }) });
    app.use(createKimiI18n({ locale: 'zh' }));
    app.mount(host);
    await nextTick();

    expect(host.textContent).toContain('feat/session-info');
    expect(host.textContent).toContain('↑2');
    expect(host.textContent).toContain('↓1');
    expect(host.textContent).toContain('+128');
    expect(host.textContent).toContain('-42');
    expect(host.textContent).toContain('PR #1287');
    expect(host.textContent).not.toContain('/repo/a');

    host.querySelector<HTMLButtonElement>('.sif-diff-button')!.click();
    expect(openDiff).toHaveBeenCalledOnce();
    const trackMock = vi.fn();
    setProductTracker({ track: trackMock });
    try {
      host.querySelector<HTMLButtonElement>('.sif-pr')!.click();
      expect(openPr).toHaveBeenCalledExactlyOnceWith('https://github.com/acme/repo/pull/1287');
      expect(trackMock).toHaveBeenCalledExactlyOnceWith('session_menu_action', { action: 'openPr' });
    } finally {
      setProductTracker(noopProductTracker);
    }
  });

  it('tracks worktree diff and PR clicks from the info panel without emitting overlapping menu events', async () => {
    const trackMock = vi.fn();
    setProductTracker({ track: trackMock });
    try {
      mount(SessionInfoFolder, { row: readyRow(), ownWorktree: true, onOpenPr: vi.fn(), onOpenDiff: vi.fn() });
      await nextTick();

      host!.querySelector<HTMLButtonElement>('.sif-diff-button')!.click();
      host!.querySelector<HTMLButtonElement>('.sif-pr')!.click();

      expect(trackMock.mock.calls).toEqual([
        ['worktree_artifact_opened', { target: 'changes', source: 'info_panel', outcome: 'ok' }],
        ['worktree_artifact_opened', { target: 'pr', source: 'info_panel', outcome: 'ok' }],
      ]);
      expect(JSON.stringify(trackMock.mock.calls)).not.toContain('github.com');
      expect(JSON.stringify(trackMock.mock.calls)).not.toContain('feat/session-info');
    } finally {
      setProductTracker(noopProductTracker);
    }
  });

  it('tracks diff and PR clicks on an additional folder of a worktree session as ordinary actions', async () => {
    mount(SessionInfoFolder, { row: { ...readyRow(), path: '/repo/b', primary: false }, ownWorktree: false, onOpenPr: vi.fn(), onOpenDiff: vi.fn() });
    await nextTick();
    host!.querySelector<HTMLButtonElement>('.sif-heading')!.click();
    await nextTick();
    const trackMock = vi.fn();
    setProductTracker({ track: trackMock });
    try {
      host!.querySelector<HTMLButtonElement>('.sif-diff-button')!.click();
      host!.querySelector<HTMLButtonElement>('.sif-pr')!.click();

      expect(trackMock.mock.calls).toEqual([['session_menu_action', { action: 'openPr' }]]);
    } finally {
      setProductTracker(noopProductTracker);
    }
  });

  it('shows a clickable no-changes state instead of zero diff counts', async () => {
    const openDiff = vi.fn();
    const row = readyRow();
    if (row.state.status !== 'ready') throw new Error('Expected a ready folder');
    row.state = { status: 'ready', value: { ...row.state.value, additions: 0, deletions: 0 } };
    mount(SessionInfoFolder, { row, onOpenDiff: openDiff });
    await nextTick();

    expect(host!.textContent).toContain('无变更');
    expect(host!.querySelector('.sif-diff')).toBeNull();
    host!.querySelector<HTMLButtonElement>('.sif-diff-button')!.click();
    expect(openDiff).toHaveBeenCalledOnce();
  });

  it('uses the app tooltip only when the branch is truncated', async () => {
    let callback!: ResizeObserverCallback;
    vi.stubGlobal('ResizeObserver', class {
      constructor(next: ResizeObserverCallback) { callback = next }
      observe = vi.fn();
      unobserve = vi.fn();
      disconnect = vi.fn();
    });
    try {
      mount(SessionInfoFolder, { row: readyRow() });
      await nextTick();
      const branch = host!.querySelector<HTMLElement>('.sif-branch')!;
      expect(branch.getAttribute('title')).toBeNull();
      expect(host!.querySelector('.sif-branch-line .ui-tip')).toBeNull();

      Object.defineProperties(branch, {
        scrollWidth: { value: 240, configurable: true },
        clientWidth: { value: 100, configurable: true },
      });
      callback([], {} as ResizeObserver);
      await nextTick();
      expect(host!.querySelector('.sif-branch-line .ui-tip')).not.toBeNull();
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it('rechecks the branch tooltip when the branch text changes', async () => {
    const row = reactive(readyRow());
    mount(SessionInfoFolder, { row });
    await nextTick();
    const branch = host!.querySelector<HTMLElement>('.sif-branch')!;
    Object.defineProperties(branch, {
      scrollWidth: { value: 240, configurable: true },
      clientWidth: { value: 100, configurable: true },
    });
    if (row.state.status !== 'ready') throw new Error('Expected ready Git state');

    row.state.value.branch = 'feat/a-very-long-branch-name-that-needs-a-tooltip';
    await nextTick();
    expect(host!.querySelector('.sif-branch-line .ui-tip')).not.toBeNull();
    row.state.value.branch = 'main';
    await nextTick();
    expect(host!.querySelector('.sif-branch-line .ui-tip')).toBeNull();
  });

  it('collapses additional folders by default and toggles their content', async () => {
    mount(SessionInfoFolder, { row: { ...readyRow(), path: '/repo/b', primary: false } });
    await nextTick();
    const heading = host!.querySelector<HTMLButtonElement>('.sif-heading')!;

    expect(heading.getAttribute('aria-expanded')).toBe('false');
    expect(host!.querySelector('.sif-git')).toBeNull();
    heading.click();
    await nextTick();
    expect(heading.getAttribute('aria-expanded')).toBe('true');
    expect(host!.querySelector('.sif-git')).not.toBeNull();
    expect(host!.textContent).not.toContain('/repo/b');
    heading.click();
    await nextTick();
    expect(heading.getAttribute('aria-expanded')).toBe('false');
    expect(host!.querySelector('.sif-git')).toBeNull();
  });

  it('shows skeleton rows and a loading status without fabricating Git data', async () => {
    mount(SessionInfoFolder, { row: { ...readyRow(), state: { status: 'loading' } } });
    await nextTick();

    expect(host!.querySelectorAll('.sif-loading .ui-skeleton')).toHaveLength(3);
    expect(host!.querySelector('.sif-loading')?.textContent).toBe('加载中');
    expect(host!.querySelector('.sif-branch')).toBeNull();
    expect(host!.querySelector('.sif-diff-button')).toBeNull();
    expect(host!.querySelector('.sif-pr')).toBeNull();
    const skeletonStyle = sessionInfoFolderSource.match(/\.sif-skeleton :deep\(\.ui-skeleton\)\s*\{([^}]*)\}/)?.[1];
    expect(skeletonStyle).toContain('background: var(--color-surface)');
  });

  it.each([
    [{ status: 'error' as const }, '信息加载失败'],
    [{ status: 'non-git' as const }, '非 Git 目录'],
  ])('renders the %s state without fabricating git data', async (state, label) => {
    mount(SessionInfoFolder, { row: { ...readyRow(), state } });
    await nextTick();
    expect(host!.textContent).toContain(label);
    expect(host!.querySelector('.sif-diff')).toBeNull();
    expect(host!.querySelector('.sif-pr')).toBeNull();
  });
});

describe('SessionInfoPanel', () => {
  it('observes folders while mounted, preserves row order and unobserves on unmount', async () => {
    const first = readyRow();
    const second = { ...readyRow(), path: '/repo/b', primary: false };
    store.rows.mockReturnValue([first, second]);
    const folders = [{ path: '/repo/a', primary: true }, { path: '/repo/b', primary: false }];
    store.foldersForSession.mockReturnValue(folders);

    const el = mount(SessionInfoPanel, { sessionId: 's1', mode: 'floating' });
    await nextTick();

    expect(store.foldersForSession).toHaveBeenCalledWith('s1');
    expect(store.observe).toHaveBeenCalledWith('s1', folders);
    expect(el.querySelector('.session-info')?.classList.contains('is-floating')).toBe(true);
    expect([...el.querySelectorAll<HTMLElement>('[data-folder]')].map(node => node.dataset.folder)).toEqual(['/repo/a', '/repo/b']);
    app!.unmount();
    expect(store.unobserve).toHaveBeenCalledWith('s1');
  });

  it('renders tab shortcuts below folders and forwards their actions', async () => {
    const activate = vi.fn();
    const open = vi.fn();
    const showTabs = vi.fn();
    store.rows.mockReturnValue([readyRow()]);
    store.foldersForSession.mockReturnValue([{ path: '/repo/a', primary: true }]);
    const el = mount(SessionInfoPanel, {
      sessionId: 's1',
      mode: 'sidebar',
      tabs: Array.from({ length: 7 }, (_, index) => ({ id: `tab-${index + 1}`, type: 'diff', title: '改动' })),
      available: [{ type: 'term', icon: 'terminal', label: '终端', keys: [], disabled: false }],
      onActivate: activate,
      onOpen: open,
      onShowTabs: showTabs,
    });
    await nextTick();

    expect(el.querySelector('.si-folders + .sit')).not.toBeNull();
    el.querySelector<HTMLButtonElement>('.sit-opened')!.click();
    el.querySelector<HTMLButtonElement>('.sit-available')!.click();
    el.querySelector<HTMLButtonElement>('.sit-more')!.click();
    expect(activate).toHaveBeenCalledExactlyOnceWith('tab-1');
    expect(open).toHaveBeenCalledExactlyOnceWith('term');
    expect(showTabs).toHaveBeenCalledOnce();
  });

  it('shows session attributes and distinct workspace actions without activating the tab on close', async () => {
    const onClose = vi.fn<() => void>();
    const onCloseTab = vi.fn<(id: string) => void>();
    const onProjectInfo = vi.fn<() => void>();
    const onActivate = vi.fn<(id: string) => void>();
    const onOpen = vi.fn<(type: string) => void>();
    store.rows.mockReturnValue([readyRow()]);
    store.foldersForSession.mockReturnValue([{ path: '/repo/a', primary: true }]);
    const el = mount(SessionInfoPanel, {
      sessionId: 's1', mode: 'floating',
      attributes: { permission: 'yolo', thinking: false, planMode: true, queued: 2, goal: '优化预览' },
      tabs: [{ id: 'files-1', type: 'files', title: '文件' }],
      available: [
        { type: 'files', icon: 'folder', label: '文件', keys: [], disabled: false },
        { type: 'term', icon: 'terminal', label: '终端', keys: [], disabled: true },
        { type: 'diff', icon: 'file-diff', label: '改动', keys: [], disabled: false },
      ],
      onClose, onCloseTab, onProjectInfo, onActivate, onOpen,
    });
    await nextTick();
    expect(el.querySelector('.sif-path code')?.textContent).toBe('/repo/a');
    expect([...el.querySelectorAll('.si-attributes .si-row')].map(row => row.textContent)).toEqual([
      '会话状态空闲', '权限模式必要时询问', '深度思考关闭', '计划模式开启', '队列消息2 条', 'Session IDs1', '会话目标优化预览',
    ]);
    expect([...el.querySelectorAll('.sit-available')].map(node => node.textContent)).toEqual(['终端', '改动']);
    expect(el.querySelector<HTMLButtonElement>('.sit-available')?.disabled).toBe(true);
    el.querySelector<HTMLButtonElement>('[aria-label="关闭标签页 · 文件"]')?.click();
    expect(onCloseTab).toHaveBeenCalledExactlyOnceWith('files-1');
    expect(onActivate).not.toHaveBeenCalled();
    const actions = [...el.querySelectorAll<HTMLButtonElement>('.si-action')];
    actions.find(button => button.textContent === '查看文件')?.click();
    actions.find(button => button.textContent === '项目信息')?.click();
    el.querySelector<HTMLButtonElement>('.si-head button')?.click();
    expect(onOpen).toHaveBeenCalledExactlyOnceWith('files');
    expect(onProjectInfo).toHaveBeenCalledOnce();
    expect(onClose).toHaveBeenCalledOnce();
  });

  it.each([1, 2])('hides %s non-git folder(s) but keeps opened and available tabs', async (count) => {
    const rows = Array.from({ length: count }, (_, index) => ({
      ...readyRow(),
      path: `/repo/${index}`,
      primary: index === 0,
      state: { status: 'non-git' as const },
    }));
    store.rows.mockReturnValue(rows);
    store.foldersForSession.mockReturnValue(rows.map(row => ({ path: row.path, primary: row.primary })));
    const el = mount(SessionInfoPanel, {
      sessionId: 's1',
      mode: 'sidebar',
      tabs: [{ id: 'tab-1', type: 'file', title: 'File 1.vue' }],
      available: [{ type: 'term', icon: 'terminal', label: '终端', keys: [], disabled: false }],
    });
    await nextTick();

    expect(el.querySelector('.si-folders')).toBeNull();
    expect(el.querySelector('.sit-opened')?.textContent).toBe('File 1.vue');
    expect(el.querySelector('.sit-available')?.textContent).toBe('终端');
  });

  it('skips loading placeholders for quickly resolved non-git folders', async () => {
    vi.useFakeTimers();
    try {
      const rows = reactive<SessionFolderInfoRow[]>([{ ...readyRow(), state: { status: 'loading' } }]);
      store.rows.mockReturnValue(rows);
      store.foldersForSession.mockReturnValue([{ path: '/repo/a', primary: true }]);
      const el = mount(SessionInfoPanel, {
        sessionId: 's1',
        mode: 'sidebar',
        available: [{ type: 'term', icon: 'terminal', label: '终端', keys: [], disabled: false }],
      });
      await nextTick();

      expect(el.querySelector('.si-folders')).toBeNull();
      expect(el.querySelector('.sit-available')?.textContent).toBe('终端');
      rows[0]!.state = { status: 'non-git' };
      await nextTick();
      await vi.advanceTimersByTimeAsync(150);
      expect(el.querySelector('.si-folders')).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it('shows the loading skeleton after a short delay', async () => {
    vi.useFakeTimers();
    try {
      store.rows.mockReturnValue([{ ...readyRow(), state: { status: 'loading' as const } }]);
      store.foldersForSession.mockReturnValue([{ path: '/repo/a', primary: true }]);
      const el = mount(SessionInfoPanel, { sessionId: 's1', mode: 'sidebar' });
      await nextTick();

      expect(el.querySelector('.si-folders')).toBeNull();
      await vi.advanceTimersByTimeAsync(149);
      expect(el.querySelector('.si-folders')).toBeNull();
      await vi.advanceTimersByTimeAsync(1);
      await nextTick();
      expect(el.querySelector('.si-folders')).not.toBeNull();
      expect(el.querySelectorAll('.sif-loading .ui-skeleton')).toHaveLength(3);
    } finally {
      vi.useRealTimers();
    }
  });

  it('shows every folder and the non-git state when Git and non-git folders are mixed', async () => {
    const nonGit = { ...readyRow(), path: '/repo/b', primary: false, state: { status: 'non-git' as const } };
    store.rows.mockReturnValue([readyRow(), nonGit]);
    store.foldersForSession.mockReturnValue([{ path: '/repo/a', primary: true }, { path: '/repo/b', primary: false }]);
    const el = mount(SessionInfoPanel, { sessionId: 's1', mode: 'sidebar' });
    await nextTick();

    expect([...el.querySelectorAll<HTMLElement>('[data-folder]')].map(node => node.dataset.folder)).toEqual(['/repo/a', '/repo/b']);
    el.querySelector<HTMLButtonElement>('[data-folder="/repo/b"] .sif-heading')!.click();
    await nextTick();
    expect(el.querySelector('[data-folder="/repo/b"]')?.textContent).toContain('非 Git 目录');
  });

  it('wires the overflow action to the right panel', () => {
    expect(conversationPaneSource).toContain('@show-tabs="emit(\'showTabs\')"');
    expect(conversationPaneSource).toContain('preserveDraft: true');
    expect(appSource).toContain('@show-tabs="panel.showPanel"');
    expect(appSource).not.toContain('commands.compactQueue.queued');
  });

  it('opens pull requests from the session info panel in the system browser', () => {
    expect(conversationPaneSource).toContain('@open-pr="(url) => emit(\'openPr\', url)"');
    expect(appSource).toContain('@open-pr="openPr"');
    const openPr = appSource.match(/function openPr\(url: string\): void \{([^}]*)\}/)?.[1] ?? '';
    expect(openPr).toContain("window.open(url, '_blank', 'noopener')");
    expect(openPr).not.toContain('openBrowserUrl');
  });

  it('bounds the 300px floating card independently of the docked sidebar', () => {
    const sidebarStyle = sessionInfoPanelSource.match(/\.session-info\.is-sidebar\s*\{([^}]*)\}/)?.[1];
    const floatingStyle = sessionInfoPanelSource.match(/\.session-info\.is-floating\s*\{([^}]*)\}/)?.[1];

    expect(sidebarStyle).toContain('width: 280px');
    expect(floatingStyle).toContain('width: 300px');
    expect(floatingStyle).toContain('max-width: calc(100% - var(--space-6))');
  });

  it('uses primary text for folder names and section labels, and tertiary text for overflow', () => {
    const headingStyle = sessionInfoFolderSource.match(/\.sif-heading\s*\{([^}]*)\}/)?.[1];
    const nameStyle = sessionInfoFolderSource.match(/^\.sif-name\s*\{([^}]*)\}/m)?.[1];
    const labelStyle = sessionInfoTabsSource.match(/\.sit-label\s*\{([^}]*)\}/)?.[1];
    const moreStyle = sessionInfoTabsSource.match(/\.sit-more\s*\{([^}]*)\}/)?.[1];

    expect(headingStyle).toContain('color: var(--color-text)');
    expect(nameStyle).toContain('font-size: var(--text-xs)');
    expect(nameStyle).toContain('font-weight: var(--weight-medium)');
    expect(labelStyle).toContain('color: var(--color-text)');
    expect(labelStyle).toContain('font-size: var(--text-xs)');
    expect(labelStyle).toContain('font-weight: var(--weight-regular)');
    expect(moreStyle).toContain('color: var(--color-text-faint)');
  });

  it('keeps the PR status beside its number with smaller text', () => {
    const stateStyle = sessionInfoFolderSource.match(/\.sif-pr-state\s*\{([^}]*)\}/)?.[1];

    expect(stateStyle).not.toContain('margin-left: auto');
    expect(stateStyle).toContain('font-size: 11px');
  });

  it.each([
    { state: 'open' as const, label: 'Open' },
    { state: 'closed' as const, label: 'Closed' },
    { state: 'merged' as const, label: 'Merged' },
    { state: 'draft' as const, label: 'Draft' },
  ])('shows the PR state $state in English under the zh locale', async ({ state, label }) => {
    const row = readyRow();
    if (row.state.status !== 'ready' || row.state.value.pullRequest === null) throw new Error('Expected a PR');
    row.state.value.pullRequest.state = state;
    store.rows.mockReturnValue([row]);
    store.foldersForSession.mockReturnValue([{ path: '/repo/a', primary: true }]);
    const el = mount(SessionInfoPanel, { sessionId: 's1', mode: 'sidebar' });
    await nextTick();

    expect(el.querySelector('.sif-pr-state')?.textContent).toBe(label);
  });

  it('uses different PR icons for open and merged states', async () => {
    const row = readyRow();
    store.rows.mockReturnValue([row]);
    store.foldersForSession.mockReturnValue([{ path: '/repo/a', primary: true }]);
    const openIcon = mount(SessionInfoPanel, { sessionId: 's1', mode: 'sidebar' }).querySelector('.sif-pr svg')?.outerHTML;
    app?.unmount();
    host?.remove();

    if (row.state.status !== 'ready' || row.state.value.pullRequest === null) throw new Error('Expected a PR');
    row.state.value.pullRequest.state = 'merged';
    const mergedIcon = mount(SessionInfoPanel, { sessionId: 's1', mode: 'sidebar' }).querySelector('.sif-pr svg')?.outerHTML;

    expect(openIcon).toBeDefined();
    expect(mergedIcon).toBeDefined();
    expect(mergedIcon).not.toBe(openIcon);
  });

  it('hides the primary label for a single folder', async () => {
    store.rows.mockReturnValue([readyRow()]);
    store.foldersForSession.mockReturnValue([{ path: '/repo/a', primary: true }]);
    const el = mount(SessionInfoPanel, { sessionId: 's1', mode: 'sidebar' });
    await nextTick();

    expect(el.querySelector('.sif-primary')).toBeNull();
  });

  it('places the primary label between the folder name and chevron for multiple folders', async () => {
    store.rows.mockReturnValue([readyRow(), { ...readyRow(), path: '/repo/b', primary: false }]);
    store.foldersForSession.mockReturnValue([{ path: '/repo/a', primary: true }, { path: '/repo/b', primary: false }]);
    const el = mount(SessionInfoPanel, { sessionId: 's1', mode: 'sidebar' });
    await nextTick();

    const name = el.querySelector('[data-folder="/repo/a"] .sif-name');
    const badge = el.querySelector('[data-folder="/repo/a"] .sif-primary');
    expect(badge?.textContent).toBe('主目录');
    expect(name?.nextElementSibling).toBe(badge);
    const badgeIndex = sessionInfoFolderSource.indexOf('<Badge v-if="row.primary && showPrimaryBadge"');
    const chevronIndex = sessionInfoFolderSource.indexOf('<Icon class="sif-chevron"');
    expect(badgeIndex).toBeGreaterThan(-1);
    expect(chevronIndex).toBeGreaterThan(badgeIndex);
    expect(el.querySelector('[data-folder="/repo/b"] .sif-primary')).toBeNull();
    const primaryStyle = sessionInfoFolderSource.match(/\.sif-primary\s*\{([^}]*)\}/)?.[1];
    expect(primaryStyle).not.toContain('margin-left: auto');
  });

  it('opens all details or a specific category and shows the selected and returned models', () => {
    const openContext = vi.fn<(role?: string) => void>();
    host = document.createElement('div');
    document.body.append(host);
    app = createApp(SessionInfoContext, {
      modelId: 'configured-alias',
      state: { status: 'ready', value: {
        session_id: 's1', agent_id: 'main', captured_at: 1000, model: 'old-alias',
        response_model: 'served-v2', tokens: { used: 500, max: 1000 },
        groups: [{ role: 'tool', count: 1, tokens: 500 }],
      } },
    });
    app.use(createKimiI18n({ locale: 'zh' }));
    app.provide(IconResolverKey, (name) => getIcon(name as IconName)?.component);
    app.provide<Pick<PanelApi, 'openContext'>>(panelApiKey, { openContext });
    app.mount(host);
    expect([...host.querySelectorAll('.ctx-models dd')].map(el => el.textContent)).toEqual(['configured-alias', 'served-v2']);
    host.querySelector<HTMLButtonElement>('.ctx-role-toggle')!.click();
    host.querySelector<HTMLButtonElement>('.ctx-composition-seg')!.click();
    host.querySelector<HTMLButtonElement>('.ctx-details')!.click();
    expect(openContext.mock.calls).toEqual([['tool'], ['tool'], [undefined]]);
  });

  it('renders context composition, toggles collapse, and offers only compact without a panel host', async () => {
    useContextInspector().setContextInspectorEnabled(true);
    const compact = vi.fn<() => void>();
    store.rows.mockReturnValue([readyRow()]);
    store.foldersForSession.mockReturnValue([{ path: '/repo/a', primary: true }]);
    store.contextState.mockReturnValue({
      status: 'ready',
      value: {
        session_id: 's1',
        agent_id: 'main',
        captured_at: 1000,
        tokens: { used: 640000, max: 1048576 },
        groups: [
          { role: 'system', count: 1, tokens: 128000 },
          { role: 'definition', count: 10, tokens: 192000 },
          { role: 'user', count: 4, tokens: 320000 },
        ],
      },
    });

    host = document.createElement('div');
    document.body.append(host);
    app = createApp(SessionInfoPanel, {
      sessionId: 's1',
      mode: 'sidebar',
      onCompact: compact,
    });
    app.use(createKimiI18n({ locale: 'zh' }));
    app.provide(IconResolverKey, (name) => getIcon(name as IconName)?.component);
    app.mount(host);
    await nextTick();

    expect(store.observeContext).toHaveBeenCalledWith('s1');
    const section = host.querySelector<HTMLElement>('.si-context')!;
    expect(section).not.toBeNull();
    expect(section.querySelector('.sic-title')?.textContent).toBe('上下文');
    expect(section.querySelector('.sic-usage')?.textContent).toBe('已用 62% · 共 1M');
    expect(section.querySelector('.ctx-usage')).toBeNull();
    expect(section.querySelector('.ctx-models dd:last-child')?.textContent).toBe('未提供');
    const segWidths = Array.from(section.querySelectorAll<HTMLElement>('.ctx-composition-seg'))
      .map((seg) => Number.parseFloat(seg.style.width));
    expect(segWidths).toHaveLength(3);
    expect(segWidths[0]).toBeCloseTo((128000 / 1048576) * 100, 5);
    expect(segWidths[1]).toBeCloseTo((192000 / 1048576) * 100, 5);
    expect(segWidths[2]).toBeCloseTo((320000 / 1048576) * 100, 5);
    const rowText = (selector: string) => [...section.querySelectorAll(selector)].map((el) => el.textContent);
    expect(rowText('.ctx-role-name')).toEqual(['系统提示词', '工具定义', '用户消息']);
    expect(rowText('.ctx-role-tokens')).toEqual(['~125k', '~188k', '~313k']);
    expect(rowText('.ctx-role-share')).toEqual(['12.2%', '18.3%', '30.5%']);
    expect(rowText('.ctx-capacity-name')).toEqual(['可用空间', '自动压缩缓冲']);
    expect(rowText('.ctx-capacity-tokens')).toEqual(['~245k', '~154k']);
    expect(rowText('.ctx-capacity-share')).toEqual(['24.0%', '15.0%']);
    const bufferSeg = section.querySelector<HTMLElement>('.ctx-composition-buffer');
    expect(bufferSeg).not.toBeNull();
    expect(Number.parseFloat(bufferSeg!.style.width)).toBeCloseTo((157286 / 1048576) * 100, 3);

    vi.useFakeTimers();
    try {
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab' }));
      section.querySelectorAll<HTMLElement>('.ctx-role-name')[1]?.focus();
      await vi.advanceTimersByTimeAsync(200);
      expect(document.querySelector('[role="tooltip"]')?.textContent?.trim()).toBe('10 个工具');
    } finally {
      vi.useRealTimers();
    }

    const actionButtons = section.querySelectorAll<HTMLButtonElement>('.ctx-summary-actions button');
    expect([...actionButtons].map((button) => button.textContent?.trim())).toEqual(['压缩上下文']);
    actionButtons[0]?.click();
    expect(compact).toHaveBeenCalledOnce();

    const heading = section.querySelector<HTMLButtonElement>('.sic-heading')!;
    heading.click();
    await nextTick();
    expect(heading.getAttribute('aria-expanded')).toBe('false');
    expect(section.querySelector('.ctx-summary')).toBeNull();
    expect(section.querySelector('.sic-usage')?.textContent).toBe('已用 62% · 共 1M');

    app.unmount();
    expect(store.unobserveContext).toHaveBeenCalledWith('s1');
  });

  it('refreshes the context section when the model changes while idle', async () => {
    useContextInspector().setContextInspectorEnabled(true);
    store.rows.mockReturnValue([readyRow()]);
    store.foldersForSession.mockReturnValue([{ path: '/repo/a', primary: true }]);
    const props = reactive({
      sessionId: 's1',
      mode: 'sidebar' as const,
      ctxUsed: 1000,
      ctxMax: 10000,
      modelId: 'model-a',
      running: false,
    });
    host = document.createElement('div');
    document.body.append(host);
    app = createApp({ render: () => h(SessionInfoPanel, props) });
    app.use(createKimiI18n({ locale: 'zh' }));
    app.provide(IconResolverKey, (name) => getIcon(name as IconName)?.component);
    app.mount(host);
    await nextTick();
    expect(store.refreshContext).not.toHaveBeenCalled();

    props.modelId = 'model-b';
    props.ctxMax = 20000;
    await nextTick();
    expect(store.refreshContext).toHaveBeenCalledExactlyOnceWith('s1');
  });

  it('skips the context section and its reads while the context inspector is off', async () => {
    store.rows.mockReturnValue([readyRow()]);
    store.foldersForSession.mockReturnValue([{ path: '/repo/a', primary: true }]);
    store.contextState.mockReturnValue({
      status: 'ready',
      value: {
        session_id: 's1',
        agent_id: 'main',
        captured_at: 1000,
        tokens: { used: 1000, max: 10000 },
        groups: [{ role: 'user', count: 1, tokens: 1000 }],
      },
    });
    const el = mount(SessionInfoPanel, {
      sessionId: 's1',
      mode: 'sidebar',
      available: [{ type: 'term', icon: 'terminal', label: '终端', keys: [], disabled: false }],
    });
    await nextTick();

    expect(el.querySelector('.si-context')).toBeNull();
    expect(el.querySelector('.si-folders + .sit')).not.toBeNull();
    expect(el.textContent).not.toContain('查看上下文');
    expect(store.observeContext).not.toHaveBeenCalled();

    useContextInspector().setContextInspectorEnabled(true);
    await nextTick();
    expect(el.querySelector('.si-folders + .si-context + .sit')).not.toBeNull();
    expect([...el.querySelectorAll('button')].filter(button => button.textContent?.trim() === '查看上下文')).toHaveLength(1);
    expect(store.observeContext).toHaveBeenCalledWith('s1');

    useContextInspector().setContextInspectorEnabled(false);
    await nextTick();
    expect(el.querySelector('.si-context')).toBeNull();
    expect(store.unobserveContext).toHaveBeenCalledWith('s1');
  });

  it('shows skeleton placeholders and disables compact while initial context summary is loading', async () => {
    const compact = vi.fn<() => void>();
    host = document.createElement('div');
    document.body.append(host);
    app = createApp(SessionInfoContext, {
      canCompact: true,
      ctxUsed: 76_400,
      ctxMax: 262_144,
      state: { status: 'loading' },
      onCompact: compact,
    });
    app.use(createKimiI18n({ locale: 'zh' }));
    app.provide(IconResolverKey, (name) => getIcon(name as IconName)?.component);
    app.mount(host);
    await nextTick();

    const loadingEl = host.querySelector('.ctx-summary-loading');
    expect(loadingEl).not.toBeNull();
    expect(loadingEl?.getAttribute('role')).toBe('status');
    expect(loadingEl?.querySelectorAll('.ui-skeleton').length).toBeGreaterThanOrEqual(4);
    expect(host.querySelector('.ui-spinner')).toBeNull();

    const buttons = host.querySelectorAll<HTMLButtonElement>('.ctx-summary-btn');
    expect(buttons).toHaveLength(1);
    expect(buttons[0]?.disabled).toBe(true);
    buttons[0]?.click();
    expect(compact).not.toHaveBeenCalled();
  });

  it('keeps showing the last summary without a stale notice after a refresh fails', async () => {
    mount(SessionInfoContext, {
      canCompact: true,
      state: {
        status: 'error',
        message: 'offline',
        value: {
          session_id: 's1',
          agent_id: 'main',
          captured_at: 1000,
          tokens: { used: 1000, max: 10000 },
          groups: [{ role: 'user', count: 1, tokens: 1000 }],
        },
      },
    });
    await nextTick();
    expect(host!.querySelectorAll('.ctx-role-row')).toHaveLength(1);
    expect(host!.querySelector('.ctx-summary-stale')).toBeNull();
    expect(host!.querySelector('.ctx-summary-error')).toBeNull();
  });

  it('limits the activity rows to the three largest groups without truncating the bar', () => {
    const el = mount(ContextComposition, {
      topGroups: 3,
      canOpenDetail: true,
      snapshot: {
        session_id: 's1', agent_id: 'main', captured_at: 1000,
        tokens: { used: 1000, max: 10000 },
        groups: [
          { role: 'user', count: 2, tokens: 100 },
          { role: 'system', count: 1, tokens: 300 },
          { role: 'tool', count: 1, tokens: 0 },
          { role: 'assistant', count: 3, tokens: 400 },
          { role: 'definition', count: 1, tokens: 200 },
        ],
      },
    });
    expect(el.querySelectorAll('.ctx-composition-seg')).toHaveLength(4);
    expect(Array.from(el.querySelectorAll<HTMLElement>('.ctx-role-row'), row => row.dataset['contextRole']))
      .toEqual(['assistant', 'system', 'definition']);
  });

  it('shows token counts without window shares when the context limit is unknown', async () => {
    mount(SessionInfoContext, {
      state: {
        status: 'ready',
        value: {
          session_id: 's1',
          agent_id: 'main',
          captured_at: 1000,
          tokens: { used: 3000 },
          groups: [
            { role: 'user', count: 2, tokens: 1000 },
            { role: 'tool', count: 1, tokens: 2000 },
          ],
        },
      },
    });
    await nextTick();
    expect(host!.querySelector('.sic-usage')?.textContent).toBe('已用 2.9k');
    expect(host!.querySelector('.ctx-usage')).toBeNull();
    expect([...host!.querySelectorAll('.ctx-role-tokens')].map((el) => el.textContent)).toEqual(['~1000', '~2k']);
    expect(host!.querySelector('.ctx-role-share')).toBeNull();
    expect(host!.querySelector('.ctx-capacity-list')).toBeNull();
    expect(host!.querySelector('.ctx-composition-buffer')).toBeNull();
    const widths = [...host!.querySelectorAll<HTMLElement>('.ctx-composition-seg')]
      .map((seg) => Number.parseFloat(seg.style.width));
    expect(widths[0]).toBeCloseTo(100 / 3, 5);
    expect(widths[1]).toBeCloseTo(200 / 3, 5);
  });

  it('keeps compact clickable while a turn is running and reflects queued and compacting phases', async () => {
    useContextInspector().setContextInspectorEnabled(true);
    const compact = vi.fn<() => void>();
    store.rows.mockReturnValue([readyRow()]);
    store.foldersForSession.mockReturnValue([{ path: '/repo/a', primary: true }]);
    store.contextState.mockReturnValue({
      status: 'ready',
      value: {
        session_id: 's1',
        agent_id: 'main',
        captured_at: 1000,
        tokens: { used: 120000, max: 1000000 },
        groups: [{ role: 'user', count: 2, tokens: 120000 }],
      },
    });
    const props = reactive({
      sessionId: 's1',
      mode: 'sidebar' as const,
      running: true,
      hasMessages: true,
      compactPhase: 'idle' as 'idle' | 'queued' | 'compacting',
    });
    host = document.createElement('div');
    document.body.append(host);
    app = createApp({ render: () => h(SessionInfoPanel, { ...props, onCompact: compact }) });
    app.use(createKimiI18n({ locale: 'zh' }));
    app.provide(IconResolverKey, (name) => getIcon(name as IconName)?.component);
    app.mount(host);
    await nextTick();

    const btn = () => host!.querySelector<HTMLButtonElement>('.ctx-summary-btn')!;
    expect(btn().disabled).toBe(false);
    expect(btn().textContent?.trim()).toBe('压缩上下文');
    btn().click();
    expect(compact).toHaveBeenCalledOnce();

    props.compactPhase = resolveCompactPhase(null, [{ kind: 'compact' }]);
    await nextTick();
    expect(btn().disabled).toBe(true);
    expect(btn().textContent?.trim()).toBe('等待压缩');

    props.compactPhase = resolveCompactPhase({ status: 'running' }, [{ kind: 'compact' }]);
    await nextTick();
    expect(btn().disabled).toBe(true);
    expect(btn().getAttribute('aria-busy')).toBe('true');
    expect(btn().textContent?.trim()).toBe('正在压缩…');

    props.running = false;
    props.compactPhase = 'idle';
    await nextTick();
    expect(store.refreshContext).toHaveBeenCalledWith('s1');

    props.hasMessages = false;
    await nextTick();
    expect(btn().disabled).toBe(true);
  });

  it('computes free space and autocompact buffer across reserved size, custom trigger ratio, and over-threshold usage', async () => {
    const cap256k = resolveContextWindowCapacity(
      {
        session_id: 's1',
        agent_id: 'main',
        captured_at: 1000,
        tokens: { used: 100000, max: 262144 },
        groups: [{ role: 'user', count: 1, tokens: 100000 }],
      },
      undefined,
      undefined,
    );
    expect(cap256k).toEqual({
      used: 100000,
      max: 262144,
      freeSpace: 112144,
      autoCompactBuffer: 50000,
    });

    const capCustom = resolveContextWindowCapacity(
      {
        session_id: 's1',
        agent_id: 'main',
        captured_at: 1000,
        tokens: { used: 200000, max: 1000000 },
        groups: [{ role: 'user', count: 1, tokens: 200000 }],
      },
      undefined,
      undefined,
      { compaction_trigger_ratio: 0.8, reserved_context_size: 40000 },
    );
    expect(capCustom).toEqual({
      used: 200000,
      max: 1000000,
      freeSpace: 600000,
      autoCompactBuffer: 200000,
    });
    expect(
      resolveContextUsageParts(
        {
          session_id: 's1',
          agent_id: 'main',
          captured_at: 1000,
          tokens: { used: 200000, max: 1000000 },
          groups: [{ role: 'user', count: 1, tokens: 200000 }],
        },
        undefined,
        undefined,
        { compaction_trigger_ratio: 0.8, reserved_context_size: 40000 },
        { used: (n) => `used ${n}`, usedShare: (pct) => `used ${pct}`, total: (n) => ` of ${n}` },
      ),
    ).toEqual({ used: 'used 20%', detail: ' of 977k' });

    const overThresholdEl = mount(ContextComposition, {
      snapshot: {
        session_id: 's1',
        agent_id: 'main',
        captured_at: 1000,
        tokens: { used: 920000, max: 1000000 },
        groups: [{ role: 'user', count: 10, tokens: 920000 }],
      },
    });
    await nextTick();
    expect(overThresholdEl.querySelector('.ctx-composition-free')).toBeNull();
    expect(overThresholdEl.querySelector('.ctx-composition-buffer.is-fill')).not.toBeNull();
    expect(
      [...overThresholdEl.querySelectorAll('.ctx-capacity-tokens')].map((el) => el.textContent),
    ).toEqual(['0', '~146k']);
  });

  it('shows all remaining tokens without a token trigger buffer in turn mode', async () => {
    const snapshot = {
      session_id: 's1', agent_id: 'main', captured_at: 1000,
      tokens: { used: 920000, max: 1000000 },
      groups: [{ role: 'user', count: 10, tokens: 920000 }],
    };
    const loopControl = { compaction_trigger_mode: 'turns', compaction_trigger_turns: 45 };
    expect(resolveContextWindowCapacity(snapshot, undefined, undefined, loopControl)).toEqual({
      used: 920000, max: 1000000, freeSpace: 80000, autoCompactBuffer: 0,
    });
    const el = mount(ContextComposition, { snapshot, loopControl });
    await nextTick();
    expect(el.querySelector('.ctx-composition-buffer')).toBeNull();
    expect(el.querySelector('[data-capacity-kind="buffer"]')).toBeNull();
    expect(el.querySelector('.ctx-composition-free')).not.toBeNull();
  });

  it('renders the composer context card behind the inspector flag', () => {
    expect(composerSource).toContain('v-if="contextInspectorEnabled"');
    expect(composerSource).toContain('<ContextSummaryBody');
    expect(composerSource).toContain("emit('command', { cmd: '/compact', attachments: [], preserveDraft: true })");
  });
});

describe('ActivityNotice compaction timer', () => {
  it('displays elapsed duration once a second passes', async () => {
    vi.useFakeTimers();
    try {
      mount(ActivityNotice, {});
      await nextTick();
      expect(host!.querySelector('.activity-notice')).toBeNull();

      await vi.advanceTimersByTimeAsync(1000);
      await nextTick();
      expect(host!.querySelector('.activity-notice')?.textContent).toBe('1 秒');

      await vi.advanceTimersByTimeAsync(2000);
      await nextTick();
      expect(host!.querySelector('.activity-notice')?.textContent).toBe('3 秒');
    } finally {
      vi.useRealTimers();
    }
  });

  it('counts from the provided start time immediately on mount', async () => {
    vi.useFakeTimers();
    try {
      const startedAt = Date.now() - 12_000;
      mount(ActivityNotice, { startedAt });
      await nextTick();
      expect(host!.querySelector('.activity-notice')?.textContent).toBe('12 秒');

      await vi.advanceTimersByTimeAsync(1000);
      await nextTick();
      expect(host!.querySelector('.activity-notice')?.textContent).toBe('13 秒');
    } finally {
      vi.useRealTimers();
    }
  });
});

describe('Wide table session info layout', () => {
  it('leaves session info under user control while a table is expanded', () => {
    const source = conversationPaneSource;
    expect(source).toContain('v-if="sessionInfoVisible"');
    expect(source).toContain(':session-info-enabled="sessionInfoVisible"');
    expect(source).not.toContain('wideTableActive');
    expect(source).not.toContain('session-info-disabled');
    expect(chatHeaderSource).not.toContain('sessionInfoDisabled');
  });

  it('sizes expanded tables against the transcript column instead of the whole conversation', () => {
    const source = conversationPaneSource;
    expect(source).toMatch(/\.panes\.is-transcript \{\s*container-type: inline-size;/);
    expect(source).toContain("'is-transcript': !isEmptyDraft");
  });

  it('keeps the conversation directory in place while a table is expanded', () => {
    expect(conversationPaneSource).not.toContain('table-expanded');
    expect(conversationPaneSource).not.toContain('useWideTableToc');
  });

  it('reserves a symmetric gutter beside the transcript and the composer for the conversation outline', () => {
    expect(conversationPaneSource).toContain('--transcript-gutter: var(--pad);');
    expect(conversationPaneSource).toMatch(/\.con:not\(\.mobile\) \.panes\.is-transcript \{\s*padding-inline: var\(--transcript-gutter\);/);
    expect(conversationPaneSource).toContain('--chat-inline: 0px;');
    expect(chatDockSource).toContain('--dock-inline-left: var(--transcript-gutter, 16px);');
    expect(chatDockSource).toContain('--dock-inline-right: var(--transcript-gutter, 16px);');
    expect(chatDockSource).toContain('max-width: calc(var(--read-max) + var(--panes-scrollbar-width, 0px) + 2 * var(--transcript-gutter, 0px));');
  });

  it.each([
    { name: 'ChatPane', source: chatPaneSource },
    { name: 'TurnFold', source: turnFoldSource },
  ])('keeps the expanded minimum width within its maximum in $name', ({ source }) => {
    expect(source).toContain('<style scoped src="./markdown-wide-table.css"></style>');
    expect(source).not.toContain('--chat-table-inline-reserve');
    expect(markdownWideTableStyle).toContain('min-width: min(100%, var(--md-table-wide-width));');
    expect(markdownWideTableStyle).not.toContain('--chat-table-inline-reserve');
  });

  it('lets expanded tables and their actions escape the open fold clip boundary', () => {
    expect(turnFoldSource).toContain('.tf-body.open:has(.md-table-wide)');
    expect(turnFoldSource).toContain('.tf-body-inner:has(.md-table-wide)');
    expect(turnFoldSource).toMatch(/\.tf-body-inner:has\(\.md-table-wide\)\s*\{\s*overflow: visible;/);
  });
});
