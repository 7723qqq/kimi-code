// @vitest-environment jsdom
import type { DockPillKey } from '@moonshot-ai/app-client/lib';
import { createApp, h, nextTick, ref, type App } from 'vue';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { createKimiI18n } from '@moonshot-ai/app-i18n';
import { IconResolverKey } from '@moonshot-ai/app-ui';

const cancelTask = vi.fn();

vi.mock('@moonshot-ai/app-client/client', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@moonshot-ai/app-client/client')>();
  return {
    ...actual,
    useKimiWebClient: () => ({
      goal: ref(null),
      activeSessionId: ref(undefined),
      activeSessionWorktree: ref(undefined),
      planMode: ref(false),
      planArmed: ref(false),
      status: ref({ cwd: '/workspace' }),
      controlGoal: vi.fn(),
      togglePlanMode: vi.fn(),
    }),
  };
});

vi.mock('@moonshot-ai/app-client/composables', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@moonshot-ai/app-client/composables')>();
  return {
    ...actual,
    useConfirmDialog: () => ({ confirm: vi.fn(), isConfirmOpen: ref(false) }),
    useAppDialogs: () => ({ anyOverlayOpen: ref(false) }),
    useTaskActions: () => ({ ...actual.useTaskActions(), cancelTask }),
  };
});

vi.mock('@moonshot-ai/app-core/composables', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@moonshot-ai/app-core/composables')>();
  return { ...actual, useAppearance: () => ({ fontScale: ref('medium') }) };
});

vi.mock('@moonshot-ai/app-components', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@moonshot-ai/app-components')>();
  return { ...actual, Composer: { render: () => null } };
});

vi.mock('@moonshot-ai/app-markdown', () => ({ Markdown: { render: () => null } }));

import { panelApiKey } from '@moonshot-ai/app-client/panel';
import type { TaskItem, TodoView } from '@moonshot-ai/app-core/client/types';
import ChatDock from '../../src/renderer/components/chat/ChatDock.vue';

let app: App | undefined;
let host: HTMLDivElement;

beforeEach(() => {
  cancelTask.mockClear();
  vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} unobserve() {} });
  vi.stubGlobal('matchMedia', () => ({ matches: false, addEventListener() {}, removeEventListener() {} }));
  host = document.createElement('div');
  document.body.append(host);
});

afterEach(() => {
  app?.unmount();
  app = undefined;
  host.remove();
  vi.unstubAllGlobals();
});

function mountDock(locale: 'en' | 'zh' = 'en') {
  const tasks = ref<TaskItem[]>([]);
  const agents = ref<TaskItem[]>([]);
  const todos = ref<TodoView[]>([]);
  const panel = ref<DockPillKey | null>(null);
  app = createApp({
    render: () => h(ChatDock, {
      dockPanel: panel.value,
      bashTasks: tasks.value,
      subagentTasks: agents.value,
      bashRunning: tasks.value.filter(task => task.state === 'run').length,
      subagentRunning: agents.value.filter(task => task.state === 'run').length,
      todoDoneCount: todos.value.filter(todo => todo.status === 'done').length,
      hasDockWork: tasks.value.length + agents.value.length + todos.value.length > 0,
      todos: todos.value,
      'onToggle-dock-panel': (key: DockPillKey) => {
        panel.value = panel.value === key ? null : key;
      },
    }, { queue: () => h('div', { class: 'test-queue' }) }),
  });
  app.use(createKimiI18n({ locale }));
  app.provide(IconResolverKey, name => ({ render: () => h('svg', { 'data-icon': name }) }));
  app.provide(panelApiKey, undefined);
  app.mount(host);
  return { tasks, agents, todos, panel };
}

function workPill(key: DockPillKey): HTMLButtonElement {
  const button = host.querySelector<HTMLButtonElement>(`button[data-pill="${key}"]`);
  if (!button) throw new Error(`Missing work pill: ${key}`);
  return button;
}

it('keeps the stopped task in the list and updates running, stopped and done counts', async () => {
  const { tasks } = mountDock();
  tasks.value = [
    { id: 'build', name: 'Release build', kind: 'bash', state: 'run', timing: '', meta: 'build command' },
    { id: 'watch', name: 'Watch logs', kind: 'bash', state: 'run', timing: '', meta: 'watch command' },
  ];
  await nextTick();

  const pill = host.querySelector<HTMLButtonElement>('button[aria-label="Bash 2 running"]')!;
  expect(pill).not.toBeNull();
  expect(pill.textContent).toMatch(/Bash\s*2/);
  pill.click();
  await nextTick();
  const row = (name: string) => {
    const open = host.querySelector(`button[aria-label="${name}"]`);
    expect(open, `task ${name} stays in the list`).not.toBeNull();
    return open!.parentElement!;
  };
  expect(row('Release build').querySelector('[role="img"][aria-label="running"]')).not.toBeNull();
  expect(row('Watch logs').querySelector('[role="img"][aria-label="running"]')).not.toBeNull();
  row('Watch logs').querySelector<HTMLButtonElement>('button[aria-label="stop"]')!.click();
  expect(cancelTask).toHaveBeenCalledExactlyOnceWith('watch');

  tasks.value = tasks.value.map(task => task.id === 'watch' ? { ...task, state: 'cancelled' } : task);
  await nextTick();
  expect(row('Watch logs').querySelector('[role="img"][aria-label="Stopped"]')).not.toBeNull();
  expect(row('Watch logs').querySelector('button[aria-label="stop"]')).toBeNull();
  expect(row('Release build').querySelector('[role="img"][aria-label="running"]')).not.toBeNull();
  expect(row('Release build').querySelector('button[aria-label="stop"]')).not.toBeNull();
  const updatedPill = host.querySelector('button[aria-label="Bash 1 running"]');
  expect(updatedPill).not.toBeNull();
  expect(updatedPill!.textContent).toMatch(/Bash\s*1/);
  expect(host.querySelector('button[aria-label="Bash 2 running"]')).toBeNull();

  tasks.value = tasks.value.map(task => task.id === 'build' ? { ...task, state: 'done' } : task);
  await nextTick();
  expect(row('Release build').querySelector('[role="img"][aria-label="Done"]')).not.toBeNull();
  expect(row('Release build').querySelector('button[aria-label="stop"]')).toBeNull();
  const idlePill = host.querySelector('button[aria-label="Bash"]');
  expect(idlePill).not.toBeNull();
  expect(idlePill?.getAttribute('aria-description')).toBe('1 done · 1 stopped');
  expect(idlePill?.querySelector('.kw-dot--running')).toBeNull();
  expect(idlePill?.querySelector('.kw-dot--ok')?.parentElement?.textContent?.trim()).toBe('1');
  expect(idlePill?.querySelector('.kw-dot--idle')?.parentElement?.textContent?.trim()).toBe('1');
  expect(host.querySelector('button[aria-label^="Bash "]')).toBeNull();
});

it('shows mixed task counts, exposes status text and keeps the queue ahead of the workbar', async () => {
  const { tasks, agents, panel } = mountDock();
  const task = { name: 'Build', kind: 'bash', timing: '' };
  tasks.value = [
    { ...task, id: 'a', state: 'run' },
    { ...task, id: 'b', state: 'fail' },
    { ...task, id: 'c', state: 'done' },
    { ...task, id: 'd', state: 'fail' },
  ];
  agents.value = [{ ...task, id: 'e', kind: 'subagent', state: 'fail' }];
  await nextTick();
  const bash = workPill('bash');
  expect(bash.title).toBe('Bash 1 running · 1 done · 2 failed');
  expect(bash.getAttribute('aria-description')).toBe('1 done · 2 failed');
  expect(bash.querySelector('.kw-dot--ok')?.parentElement?.textContent?.trim()).toBe('1');
  expect(bash.querySelector('.kw-dot--error')?.parentElement?.textContent?.trim()).toBe('2');
  expect(bash.querySelector('.kw-dot--running')?.parentElement?.textContent?.trim()).toBe('1');
  expect(bash.textContent).toMatch(/\s1$/);
  bash.click();
  await nextTick();
  expect(bash.getAttribute('aria-pressed')).toBe('true');
  expect(host.querySelector('.dock-work-panel + .test-queue + .dock-workbar')).not.toBeNull();
  const agent = workPill('subagent');
  expect(agent.title).toBe('Background Agent · 1 failed');
  expect(agent.querySelector('.kw-dot--error')).not.toBeNull();
  agent.click();
  await nextTick();
  expect(bash.getAttribute('aria-expanded')).toBe('false');
  expect(agent.getAttribute('aria-expanded')).toBe('true');
  expect(panel.value).toBe('subagent');
  agent.click();
  await nextTick();
  expect(panel.value).toBeNull();
});

it('tracks pending, active and completed todos and localizes mixed agent states', async () => {
  const { agents, todos } = mountDock('zh');
  agents.value = [
    { id: 'a', name: 'Audit', kind: 'subagent', state: 'done', timing: '' },
    { id: 'b', name: 'Lint', kind: 'subagent', state: 'run', timing: '' },
  ];
  todos.value = [{ title: 'Build', status: 'pending' }];
  await nextTick();
  const agent = workPill('subagent');
  expect(agent.title).toBe('后台子代理 1 项运行中 · 1 项已完成');
  expect(agent.querySelector('.kw-dot--ok')).not.toBeNull();
  expect(agent.querySelector('.kw-dot--running')).not.toBeNull();
  const todo = workPill('todos');
  expect(todo.title).toBe('待办 0/1 · 1 项待处理');
  expect(todo.querySelector('.kw-dot--idle')).not.toBeNull();
  todos.value = [{ title: 'Build', status: 'done' }, { title: 'Test', status: 'in_progress' }];
  await nextTick();
  expect(todo.getAttribute('aria-label')).toBe('待办 1/2');
  expect(todo.getAttribute('aria-description')).toBe('1 项已完成 · 1 项进行中');
  expect(todo.querySelector('.kw-dot--running')).not.toBeNull();
  for (const item of todos.value) item.status = 'done';
  await nextTick();
  expect(todo.textContent).toContain('2/2');
  expect(todo.querySelector('.kw-dot--ok')).not.toBeNull();
  expect(todo.querySelector('[data-icon="check-list"]')).not.toBeNull();
});

function mockWorkbarLayout(observed: WeakMap<Element, () => void>) {
  const bar = host.querySelector<HTMLElement>('.dock-workbar');
  if (!bar) throw new Error('Missing workbar');
  const resize = observed.get(bar);
  if (!resize) throw new Error('The newly mounted workbar must be observed');
  bar.style.padding = '4px';
  bar.style.columnGap = '8px';
  const buttons = [...bar.querySelectorAll<HTMLButtonElement>('button[data-pill]')];
  const collapsed = (button: HTMLButtonElement) => button.classList.contains('pill-collapsed');
  for (const button of buttons) {
    button.getBoundingClientRect = () => new window.DOMRect(0, 0, collapsed(button) ? 36 : 100, 28);
  }
  return async (width: number) => {
    bar.getBoundingClientRect = () => new window.DOMRect(0, 0, width, 36);
    resize();
    for (let i = 0; i <= buttons.length; i++) await nextTick();
    return buttons.filter(collapsed).map(button => button.dataset.pill);
  };
}

it('collapses by priority and restores labels as the workbar alone resizes', async () => {
  const observed = new WeakMap<Element, () => void>();
  vi.stubGlobal('ResizeObserver', class {
    callback: () => void;
    constructor(callback: () => void) { this.callback = callback; }
    observe(el: Element) { observed.set(el, this.callback); }
    unobserve(el: Element) { observed.delete(el); }
    disconnect() {}
  });
  const { tasks, agents, todos, panel } = mountDock();
  tasks.value = [{ id: 'a', name: 'Build', kind: 'tool', state: 'run', timing: '' }];
  agents.value = [{ id: 'b', name: 'Audit', kind: 'subagent', state: 'done', timing: '' }];
  todos.value = [{ title: 'Test', status: 'pending' }];
  await nextTick();
  const resizeBar = mockWorkbarLayout(observed);
  expect(await resizeBar(324)).toEqual([]);
  expect(await resizeBar(323.5)).toEqual(['todos']);
  expect(await resizeBar(200)).toEqual(['subagent', 'todos']);
  expect(await resizeBar(80)).toEqual(['bash', 'subagent', 'todos']);
  expect(workPill('bash').getAttribute('aria-label')).toBe('Background tasks 1 running');
  workPill('todos').click();
  await nextTick();
  expect(panel.value).toBe('todos');
  expect(await resizeBar(400)).toEqual([]);
});
