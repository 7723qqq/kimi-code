// @vitest-environment jsdom
import { createApp, defineComponent, h, nextTick, reactive, ref, type App } from 'vue';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import VirtualList from '../src/chat/VirtualList.vue';

const VIEWPORT = 200;
const SIZE = 36;
const GAP = 4;

const state = reactive({ count: 200, start: 0, enabled: true });
let app: App | null = null;
let rawTop = 0;
let scroller: HTMLElement;
const listRef = ref<{ reveal: (key: string) => Promise<void>; release: () => void } | null>(null);

function list(): HTMLElement {
  return scroller.querySelector<HTMLElement>('.virtual-list')!;
}

function elementHeight(el: Element): number {
  if (el.classList.contains('virtual-probe')) return 0;
  if (el.classList.contains('virtual-space')) return parseFloat((el as HTMLElement).style.height);
  return el.classList.contains('tall') ? 3 * SIZE : SIZE;
}

function offsetInList(el: Element): number {
  let top = 0;
  let previous: Element | null = null;
  for (const child of list().children) {
    if (child.classList.contains('row') && previous?.classList.contains('row')) top += GAP;
    if (child === el) return top;
    top += elementHeight(child);
    previous = child;
  }
  return top;
}

function listHeight(): number {
  const last = list().lastElementChild;
  return last ? offsetInList(last) + elementHeight(last) : 0;
}

function rect(top: number, height: number): DOMRect {
  return { top, bottom: top + height, left: 0, right: 200, width: 200, height, x: 0, y: top, toJSON: () => ({}) } as DOMRect;
}

function rectOf(el: Element): DOMRect {
  if (el === scroller) return rect(0, VIEWPORT);
  if (el === list()) return rect(-rawTop, listHeight());
  if (el.parentElement === list()) return rect(-rawTop + offsetInList(el), elementHeight(el));
  return rect(0, 0);
}

function rows(): string[] {
  return [...scroller.querySelectorAll<HTMLElement>('.row')].map(el => el.dataset.key!);
}

function row(key: string): HTMLElement | null {
  return scroller.querySelector<HTMLElement>(`.row[data-key="${key}"]`);
}

async function scrollTo(top: number): Promise<void> {
  rawTop = top;
  scroller.dispatchEvent(new Event('scroll'));
  await nextTick();
}

beforeEach(async () => {
  rawTop = 0;
  state.count = 200;
  state.start = 0;
  state.enabled = true;
  vi.stubGlobal('ResizeObserver', class { observe(): void {} disconnect(): void {} });
  vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
    return rectOf(this);
  });
  scroller = document.createElement('div');
  scroller.className = 'scroll-root';
  Object.defineProperties(scroller, {
    clientHeight: { configurable: true, get: () => VIEWPORT },
    scrollTop: { configurable: true, get: () => rawTop, set: (value: number) => { rawTop = value; } },
  });
  document.body.append(scroller);
  await mount();
});

async function mount(): Promise<void> {
  app = createApp(defineComponent(() => () => h(VirtualList<number>, {
    ref: listRef,
    items: Array.from({ length: state.count }, (_, i) => state.start + i),
    itemKey: (item: number) => `k${item}`,
    itemSize: SIZE,
    gap: GAP,
    enabled: state.enabled,
    scrollRoot: '.scroll-root',
  }, {
    default: ({ item }: { item: number }) => h('button', { class: 'row', 'data-key': `k${item}` }, String(item)),
  })));
  app.mount(scroller);
  await nextTick();
}

afterEach(() => {
  app?.unmount();
  app = null;
  scroller.remove();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe('VirtualList', () => {
  it('renders only the rows around the viewport with exact spacers', async () => {
    const stride = SIZE + GAP;
    const total = 199 * stride + SIZE;
    expect(rows().length).toBeLessThan(40);
    expect(rows()[0]).toBe('k0');
    expect(listHeight()).toBe(total);

    await scrollTo(100 * stride);
    expect(rows()).toContain('k100');
    expect(rows()).not.toContain('k0');
    expect(listHeight()).toBe(total);
    expect(rectOf(row('k100')!).top).toBe(0);
    expect(rectOf(row('k104')!).top).toBe(4 * stride);
  });

  it('reveals a distant row without scrolling and drops it after release', async () => {
    const stride = SIZE + GAP;
    await listRef.value!.reveal('k180');
    expect(rawTop).toBe(0);
    expect(row('k180')).not.toBeNull();
    expect(rectOf(row('k180')!).top).toBe(180 * stride);
    expect(listHeight()).toBe(199 * stride + SIZE);

    listRef.value!.release();
    await nextTick();
    expect(row('k180')).toBeNull();
  });

  it('keeps the focused row mounted after it scrolls out of range', async () => {
    row('k2')!.focus();
    row('k2')!.dispatchEvent(new FocusEvent('focusin', { bubbles: true }));
    await Promise.resolve();
    await scrollTo(150 * (SIZE + GAP));
    expect(row('k2')).not.toBeNull();
    expect(document.activeElement).toBe(row('k2'));
  });

  it('keeps the first visible row in place when rows are prepended', async () => {
    const stride = SIZE + GAP;
    await scrollTo(100 * stride);
    state.start = -20;
    state.count = 220;
    await nextTick();
    await nextTick();
    expect(rawTop).toBe(120 * stride);
    expect(rectOf(row('k100')!).top).toBe(0);
  });

  it('starts virtualizing when it becomes enabled after mount', async () => {
    app!.unmount();
    state.enabled = false;
    await mount();
    state.enabled = true;
    await nextTick();
    await nextTick();
    expect(rows()[0]).toBe('k0');
    expect(rows().length).toBeLessThan(40);
    await scrollTo(100 * (SIZE + GAP));
    expect(rows()).toContain('k100');
  });

  it('measures uneven rows, retains offscreen heights, and anchors when wrapping changes', async () => {
    app?.unmount();
    const items = Array.from({ length: 30000 }, (_, i) => i);
    const wrapped = ref(false);
    const measured = ref<{ scrollToIndex(index: number): void }>();
    app = createApp({
      render: () => h(VirtualList<number>, {
        ref: measured,
        items,
        itemKey: (n: number) => String(n),
        itemSize: SIZE,
        measureKey: wrapped.value ? 'wrap' : 'plain',
        scrollRoot: '.scroll-root',
      }, {
        default: ({ index }: { index: number }) => h('div', {
          class: { measured: true, tall: wrapped.value && index % 4 === 0 },
          'data-index': index,
        }),
      }),
    });
    app.mount(scroller);
    const at = (index: number) => {
      const el = scroller.querySelector(`[data-index="${index}"]`);
      if (!el) throw new Error(`Row ${index} not mounted`);
      return rectOf(el);
    };
    const settle = async () => {
      await nextTick();
      await nextTick();
    };
    await settle();
    await scrollTo(8000 * SIZE + 9);
    expect(at(8000).top).toBe(-9);
    wrapped.value = true;
    await settle();
    expect(at(8000).top).toBe(-9);
    expect(at(8001).top).toBe(3 * SIZE - 9);
    expect(at(8002).top).toBe(4 * SIZE - 9);
    expect(scroller.querySelectorAll('.measured').length).toBeLessThan(60);
    const anchored = rawTop;
    expect(anchored).toBeGreaterThan(8000 * SIZE + 9);
    measured.value?.scrollToIndex(24001);
    await settle();
    expect(at(24001).top).toBe((VIEWPORT - SIZE) / 2);
    expect(scroller.querySelector('[data-index="8000"]')).toBeNull();
    await scrollTo(anchored);
    await settle();
    expect(at(8000).top).toBe(-9);
    wrapped.value = false;
    await settle();
    expect(rawTop).toBe(8000 * SIZE + 9);
    expect(listHeight()).toBe(items.length * SIZE);
  });

  it('renders every row without spacers when disabled', async () => {
    state.count = 30;
    state.enabled = false;
    await nextTick();
    expect(rows()).toHaveLength(30);
    expect(scroller.querySelector('.virtual-list, .virtual-space')).toBeNull();
  });
});
