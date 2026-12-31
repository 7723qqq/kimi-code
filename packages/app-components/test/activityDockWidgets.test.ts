// @vitest-environment jsdom
import { createApp, h, nextTick, type App } from 'vue';
import { afterEach, describe, expect, it } from 'vitest';
import { createKimiI18n } from '@moonshot-ai/app-i18n';
import { IconResolverKey } from '@moonshot-ai/app-ui';
import type { TaskItem } from '@moonshot-ai/app-core/client/types';
import ActivityJobCard from '../src/chat/dock/ActivityJobCard.vue';
import ActivityFeed from '../src/chat/dock/ActivityFeed.vue';
import activitySource from '../src/chat/dock/ActivityFeed.vue?raw';
import { compileStyle, parse } from 'vue/compiler-sfc';

let app: App | undefined;
let host: HTMLDivElement | undefined;

function task(overrides: Partial<TaskItem> & { id: string }): TaskItem {
  return {
    agentId: overrides.id,
    name: 'explorer-1',
    kind: 'subagent',
    state: 'run',
    timing: 'Running · 0:12',
    ...overrides,
  };
}

async function mount(component: unknown, props: Record<string, unknown>): Promise<void> {
  host = document.createElement('div');
  document.body.append(host);
  app = createApp({
    render: () => h(component as never, props),
  });
  app.use(createKimiI18n({ locale: 'en' }));
  app.provide(IconResolverKey, (name: string) => ({ render: () => h('svg', { 'data-icon': name }) }));
  app.mount(host);
  await nextTick();
  await nextTick();
}

afterEach(() => {
  app?.unmount();
  host?.remove();
  app = undefined;
  host = undefined;
  document.body.innerHTML = '';
});

describe('ActivityJobCard', () => {
  it('reports measured steps, current work, elapsed time and the exact selected task', async () => {
    const opened: TaskItem[] = [];
    const item = task({
      id: 'run-1', agentId: 'child', meta: 'Original request',
      progress: { done: 1, total: 4, current: 'Review results' },
    });
    await mount(ActivityJobCard, {
      task: item, duration: '12s', onOpen: (selected: TaskItem) => opened.push(selected),
    });
    const card = document.querySelector<HTMLButtonElement>('.job');
    const bar = card?.querySelector('[role="progressbar"]');
    expect(bar?.getAttribute('aria-valuenow')).toBe('1');
    expect(bar?.getAttribute('aria-valuemax')).toBe('4');
    expect(bar?.querySelector('i')?.style.transform).toBe('scaleX(0.25)');
    expect(card?.querySelector('.cut')?.textContent).toBe('Review results');
    expect(card?.querySelector('.steps')?.textContent).toBe('1/4');
    expect(card?.querySelector('time')?.textContent).toBe('12s');
    expect(card?.getAttribute('aria-description')).toContain('1/4 steps completed');
    card?.click();
    expect(opened).toEqual([item]);
  });

  it.each([[0, 'teal'], [1, ''], [2, 'amber'], [3, 'teal']] as const)(
    'keeps the agent color tied to serial %i when rendered alone',
    async (swarmIndex, tone) => {
      await mount(ActivityJobCard, { task: task({ id: 'agent', swarmIndex }) });
      expect(document.querySelector('.badge')?.className.trim()).toBe(`badge ${tone}`.trim());
    },
  );

  it('shows measured zero progress without inferring any completed steps', async () => {
    await mount(ActivityJobCard, {
      task: task({ id: 'run-2', progress: { done: 0, total: 3 } }),
    });
    expect(document.querySelector('.steps')?.textContent).toBe('0/3');
    expect(document.querySelector<HTMLElement>('.track i')?.style.transform).toBe('scaleX(0)');
    expect(document.querySelector('.track.indeterminate')).toBeNull();
  });

  it('treats invalid progress as indeterminate and never rounds failure up to completion', async () => {
    await mount(ActivityJobCard, {
      task: task({ id: 'unknown', progress: { done: 0, total: 0 } }),
    });
    expect(document.querySelector('.track.indeterminate')).not.toBeNull();
    expect(document.querySelector('.steps')).toBeNull();
    app?.unmount();
    host?.remove();
    await mount(ActivityJobCard, {
      task: task({ id: 'failed', state: 'fail', progress: { done: 2, total: 4 } }),
    });
    expect(document.querySelector('.state')?.textContent).toContain('Failed');
    expect(document.querySelector('.steps')?.textContent).toBe('2/4');
    expect(document.querySelector<HTMLElement>('.track i')?.style.transform).toBe('scaleX(0.5)');
    expect(document.querySelector('.job-stop')).toBeNull();
  });

  it('keeps the measured ratio and marks a suspended agent as paused', async () => {
    await mount(ActivityJobCard, {
      task: task({ id: 'suspended', suspended: true, progress: { done: 1, total: 2 } }),
    });
    expect(document.querySelector('.state')?.textContent).toContain('Paused');
    expect(document.querySelector('.track.paused')?.getAttribute('aria-valuenow')).toBe('1');
    expect(document.querySelector('.steps')?.textContent).toBe('1/2');
  });

  it('shows a stop key and an indeterminate track for live tasks with no total', async () => {
    const stopped: string[] = [];
    await mount(ActivityJobCard, {
      task: task({ id: 'run-1' }),
      onStop: (item: TaskItem) => stopped.push(item.id),
      onOpen: () => {},
    });
    const row = document.querySelector<HTMLElement>('.job-row');
    expect(row?.classList.contains('stopped')).toBe(false);
    expect(document.querySelector('.job')?.classList.contains('live')).toBe(true);
    const track = document.querySelector('.track.indeterminate');
    expect(track?.getAttribute('aria-label')).toBe('Step count unknown');
    expect(track?.hasAttribute('aria-valuenow')).toBe(false);
    expect(track?.querySelector('i')).toBeNull();
    const stop = document.querySelector<HTMLButtonElement>('.job-stop');
    expect(stop).not.toBeNull();
    stop?.click();
    await nextTick();
    expect(stopped).toEqual(['run-1']);
  });

  it('hides the stop key and marks a finished task with the check state', async () => {
    await mount(ActivityJobCard, { task: task({ id: 'done-1', state: 'done', timing: 'Done · 2s' }), onOpen: () => {} });
    expect(document.querySelector('.job-stop')).toBeNull();
    expect(document.querySelector('.job')?.classList.contains('live')).toBe(false);
    expect(document.querySelector('.state .ok')).not.toBeNull();
  });

  it('marks failed and stopped rows and disables non-openable cards', async () => {
    await mount(ActivityJobCard, { task: task({ id: 'fail-1', state: 'fail' }), onOpen: () => {} });
    expect(document.querySelector('.job-row')?.classList.contains('is-fail')).toBe(true);
    expect(document.querySelector('.state .tp-fail')).not.toBeNull();

    app?.unmount();
    host?.remove();
    await mount(ActivityJobCard, {
      task: task({ id: 'stop-1', state: 'cancelled' }),
      clickable: false,
      onOpen: () => {},
    });
    expect(document.querySelector('.job-row')?.classList.contains('stopped')).toBe(true);
    expect(document.querySelector<HTMLButtonElement>('.job')?.disabled).toBe(true);
  });
});

describe('ActivityFeed', () => {
  function setMotion(motion: string | undefined): void {
    const { dataset } = document.documentElement;
    if (motion === undefined) delete dataset['motion'];
    else dataset['motion'] = motion;
  }

  it('scopes reduced motion transforms to the signal bars after Vue compiles the stylesheet', () => {
    const filename = 'ActivityFeed.vue';
    const style = parse(activitySource, { filename }).descriptor.styles[0]!;
    const { code, errors } = compileStyle({ filename, id: 'data-v-feed', source: style.content, scoped: style.scoped });
    expect(errors).toEqual([]);
    const sheet = document.createElement('style');
    const root = document.documentElement;
    const previous = root.dataset['motion'];
    setMotion('off');
    sheet.textContent = code;
    document.head.append(sheet);
    try {
      const rules = Array.from(sheet.sheet!.cssRules)
        .filter((rule) => rule instanceof CSSStyleRule)
        .filter((rule) => rule.style.transform === 'scaleY(0.35)');
      expect(rules).toHaveLength(1);
      expect(root.matches(rules[0]!.selectorText)).toBe(false);
      const signal = document.createElement('span');
      signal.className = 'signal';
      signal.innerHTML = '<i data-v-feed></i>';
      document.body.append(signal);
      try {
        expect(signal.firstElementChild!.matches(rules[0]!.selectorText)).toBe(true);
        setMotion('full');
        expect(signal.firstElementChild!.matches(rules[0]!.selectorText)).toBe(false);
      } finally {
        signal.remove();
      }
    } finally {
      sheet.remove();
      setMotion(previous);
    }
  });

  it('renders the timeline, signal bars and follow toggle', async () => {
    const toggles: boolean[] = [];
    await mount(ActivityFeed, {
      events: [
        { id: 'e2', text: 'Read file', time: '10:00:02' },
        { id: 'e1', text: 'Search repo', time: '10:00:01' },
      ],
      live: true,
      following: true,
      pending: 0,
      emptyLabel: 'none',
      'onUpdate:following': (value: boolean) => toggles.push(value),
    });
    expect(document.querySelectorAll('[data-testid="jobSignal"] i')).toHaveLength(11);
    const rows = Array.from(document.querySelectorAll('[data-testid="feed"] .event'));
    expect(rows.map((row) => row.querySelector('.cut')?.textContent)).toEqual(['Read file', 'Search repo']);
    const follow = document.querySelector<HTMLButtonElement>('[data-testid="follow"]');
    expect(follow?.textContent?.trim()).toBe('Pause following');
    follow?.click();
    await nextTick();
    expect(toggles).toEqual([false]);
  });

  it('reports pending records while paused and shows the empty state without events', async () => {
    await mount(ActivityFeed, {
      events: [{ id: 'e1', text: 'Read file', time: '10:00:01' }],
      live: true,
      following: false,
      pending: 3,
      emptyLabel: 'none',
      'onUpdate:following': () => {},
    });
    expect(document.querySelector('[data-testid="follow"]')?.textContent?.trim()).toBe('3 new · back to latest');

    app?.unmount();
    host?.remove();
    await mount(ActivityFeed, {
      events: [],
      live: false,
      following: true,
      pending: 0,
      emptyLabel: 'Activity appears once a run starts',
      'onUpdate:following': () => {},
    });
    expect(document.querySelector('[data-testid="feed"]')).toBeNull();
    expect(document.querySelector('[data-testid="idleFeed"]')?.textContent?.trim()).toBe(
      'Activity appears once a run starts',
    );
  });
});
