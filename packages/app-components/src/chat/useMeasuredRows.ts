import { HistoryHeights } from '@moonshot-ai/app-core/lib';
import { computed, nextTick, onUpdated, shallowRef } from 'vue';

interface MeasuredList<T> {
  items: readonly T[];
  itemKey: (item: T, index: number) => string;
  itemSize: number;
  overscan: number;
  measureKey?: string;
}

interface Viewport {
  top: number;
  height: number;
  bottom: boolean;
}

// Keep the browser's scroll surface below its layout limit even for millions of short lines.
const MAX_SURFACE = 16_000_000;

export function useMeasuredRows<T>(props: MeasuredList<T>) {
  let root: HTMLElement | null = null;
  let scroller: HTMLElement | null = null;
  let observer: ResizeObserver | null = null;
  let heights: HistoryHeights;
  let source: readonly T[] | undefined;
  let environment = '';
  let sampled = false;
  let pending = false;
  let jump: number | undefined;
  const viewport = shallowRef<Viewport>({ top: 0, height: 0, bottom: false });
  const selection = shallowRef<number[]>([]);

  function extent(height: number) {
    const total = heights.top(heights.length);
    const surface = Math.min(total, MAX_SURFACE);
    const scale = surface === total ? 1 : (surface - height) / (total - height);
    return { total, surface, scale };
  }

  const layout = computed(() => {
    const { top, height } = viewport.value;
    const entries: { index: number; key: string; space: number }[] = [];
    if (!heights?.length || source !== props.items) return { entries, spaceAfter: 0 };
    const { surface, scale } = extent(height);
    const padding = Math.max(400, height * props.overscan);
    const first = heights.at(top - Math.min(padding, Math.max(0, top * scale)));
    const spaceBelow = Math.max(0, surface - top * scale - height);
    const last = heights.at(top + height + Math.min(padding, spaceBelow));
    const chosen = new Set(selection.value);
    for (let i = first; i <= last; i++) chosen.add(i);
    let end = 0;
    for (const index of [...chosen].toSorted((a, b) => a - b)) {
      if (index >= heights.length) continue;
      const offset = heights.top(index);
      const physical = index < first || index > last ? offset * scale : offset - top * (1 - scale);
      const space = Math.max(0, physical - end);
      entries.push({ index, key: props.itemKey(props.items[index]!, index), space });
      end += space + heights.get(index);
    }
    return { entries, spaceAfter: Math.max(0, surface - end) };
  });

  function origin(): number {
    if (!root || !scroller) return 0;
    const rect = root.getBoundingClientRect();
    if (!rect.height) return 0;
    return scroller.scrollTop + rect.top - scroller.getBoundingClientRect().top - scroller.clientTop;
  }

  function readScroll(): void {
    if (!scroller || pending) return;
    const height = scroller.clientHeight;
    const { scale } = extent(height);
    const top = (scroller.scrollTop - origin()) / scale;
    const bottom = scroller.scrollHeight > height && scroller.scrollTop > 0 &&
      scroller.scrollHeight - scroller.scrollTop - height <= 1;
    const prev = viewport.value;
    if (top !== prev.top || height !== prev.height || bottom !== prev.bottom) {
      viewport.value = { top, height, bottom };
    }
  }

  function align(top: number, bottom: boolean): void {
    if (!scroller) return;
    const height = scroller.clientHeight;
    const { total } = extent(height);
    const limit = Math.max(0, total - height);
    if (jump !== undefined) {
      top = heights.top(jump) - Math.max(0, (height - heights.get(jump)) / 2);
      bottom = top >= limit && limit > 0;
    }
    viewport.value = { top: bottom ? limit : Math.min(top, limit), height, bottom };
    if (pending) return;
    pending = true;
    // Vue flushes any newly measured windows before this write, so a shrinking
    // spacer cannot clamp the old scrollTop and replace the logical anchor.
    void nextTick(() => {
      if (!scroller || !pending) return;
      pending = false;
      jump = undefined;
      const view = viewport.value;
      scroller.scrollTop = view.bottom ? scroller.scrollHeight : Math.max(0, origin() + view.top * extent(view.height).scale);
      readScroll();
    });
  }

  function scrollToIndex(index: number): void {
    if (!scroller || index < 0 || index >= props.items.length) return;
    jump = index;
    align(0, false);
  }

  function rows(): Element[] {
    return root ? [...root.children].filter(el => !el.classList.contains('virtual-space')) : [];
  }

  function preserveSelection(): void {
    const sel = root?.ownerDocument.getSelection();
    const pinned: number[] = [];
    if (root && sel && !sel.isCollapsed) {
      const children = rows();
      for (let node of [sel.anchorNode, sel.focusNode]) {
        while (node && node.parentNode !== root) node = node.parentNode;
        if (!(node instanceof Element)) continue;
        const entry = layout.value.entries[children.indexOf(node)];
        if (entry) pinned.push(entry.index);
      }
    }
    if (pinned.length !== selection.value.length || pinned.some((n, i) => n !== selection.value[i])) {
      selection.value = pinned;
    }
  }

  function measure(): void {
    if (!root || !scroller) return;
    const view = viewport.value;
    const index = heights.at(view.top);
    const inset = view.top - heights.top(index);
    const fresh = source !== props.items || heights.length !== props.items.length;
    const style = getComputedStyle(root);
    const key = [
      props.measureKey,
      scroller.clientWidth,
      style.fontFamily,
      style.fontSize,
      style.fontWeight,
      style.lineHeight,
      style.letterSpacing,
      root.querySelector('.virtual-probe')?.getBoundingClientRect().width,
    ].join(':');
    const samples = rows().map(el => el.getBoundingClientRect().height);
    const entries = layout.value.entries;
    if (fresh && selection.value.length) selection.value = [];
    let changed = fresh || environment !== key || (!sampled && samples.some(size => size > 0));
    if (changed) {
      source = props.items;
      const sizes = samples.filter(size => size > 0).toSorted((a, b) => a - b);
      const lineHeight = style.lineHeight.endsWith('px') ? Number.parseFloat(style.lineHeight) : props.itemSize;
      const typical = sizes[Math.floor(sizes.length / 2)] ?? lineHeight;
      const estimate = Math.min(typical, lineHeight * 8);
      heights.reset(Array<number>(props.items.length).fill(estimate));
      sampled = sizes.length > 0;
      environment = key;
    }
    for (const [i, size] of samples.entries()) {
      const entry = entries[i];
      if (!entry || !size || entry.index >= heights.length || heights.get(entry.index) === size) continue;
      heights.set(entry.index, size);
      changed = true;
    }
    if (changed || view.height !== scroller.clientHeight) {
      const offset = Math.min(inset, Math.max(0, heights.get(index) - 1));
      align(fresh ? -origin() : heights.top(index) + offset, !fresh && view.bottom);
    }
  }

  function onFontLoad(): void {
    environment = '';
    measure();
  }

  function bind(el: HTMLElement, scrollRoot: HTMLElement): void {
    root = el;
    scroller = scrollRoot;
    heights = new HistoryHeights();
    scroller.addEventListener('scroll', readScroll, { passive: true });
    root.ownerDocument.addEventListener('selectionchange', preserveSelection);
    root.ownerDocument.fonts?.addEventListener('loadingdone', onFontLoad);
    if (typeof ResizeObserver !== 'undefined') {
      observer = new ResizeObserver(measure);
      observer.observe(scroller);
      observer.observe(root);
      const probe = root.querySelector('.virtual-probe');
      if (probe) observer.observe(probe);
    }
    measure();
  }

  function unbind(): void {
    scroller?.removeEventListener('scroll', readScroll);
    root?.ownerDocument.removeEventListener('selectionchange', preserveSelection);
    root?.ownerDocument.fonts?.removeEventListener('loadingdone', onFontLoad);
    observer?.disconnect();
    observer = null;
    root = null;
    scroller = null;
    source = undefined;
    jump = undefined;
    pending = false;
    selection.value = [];
  }

  const firstIndex = computed(() => {
    const { top } = viewport.value;
    return heights?.at(top) ?? 0;
  });
  const renderedCount = computed(() => layout.value.entries.length);

  onUpdated(measure);
  return { layout, firstIndex, renderedCount, bind, unbind, scrollToIndex };
}
