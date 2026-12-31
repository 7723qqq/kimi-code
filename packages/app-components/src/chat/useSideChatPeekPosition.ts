import { clampOverlayAxis } from '@moonshot-ai/app-client/lib';
import type { SideChatPeek } from '@moonshot-ai/app-client/panel';
import { nextTick, ref, watch, type CSSProperties, type Ref } from 'vue';

export function useSideChatPeekPosition(
  peek: Readonly<Ref<SideChatPeek | undefined>>,
  focusInput: () => void,
  popupOpen: () => boolean,
) {
  const root = ref<HTMLElement | null>(null);
  const style = ref<CSSProperties>();

  watch([root, peek], ([el, floating], previous, onCleanup) => {
    void previous;
    if (!el || !floating) {
      style.value = undefined;
      return;
    }
    const viewport = window.visualViewport;
    const { anchor } = floating;
    const place = () => {
      const width = viewport?.width ?? window.innerWidth;
      const height = viewport?.height ?? window.innerHeight;
      const left = viewport?.offsetLeft ?? 0;
      const top = viewport?.offsetTop ?? 0;
      const margin = 12;
      const maxWidth = Math.max(0, width - 2 * margin);
      const maxHeight = Math.max(0, height - 2 * margin);
      const w = Math.min(el.offsetWidth, maxWidth);
      const h = Math.min(el.offsetHeight, maxHeight);
      const x = anchor.px ?? anchor.x - w / 2;
      const below = anchor.bottom + 10;
      const above = anchor.y - h - 10;
      const fitsBelow = below + h <= top + height - margin;
      const roomierBelow = top + height - anchor.bottom >= anchor.y - top;
      const y = fitsBelow || (above < top + margin && roomierBelow) ? below : above;
      style.value = {
        maxWidth: `${maxWidth}px`,
        maxHeight: `${Math.min(540, height * 0.76, maxHeight)}px`,
        left: `${clampOverlayAxis(x, w, width, margin, left)}px`,
        top: `${clampOverlayAxis(y, h, height, margin, top)}px`,
      };
    };
    const onOutside = (event: PointerEvent) => {
      if (!event.composedPath().includes(el) && !popupOpen()) floating.close(false);
    };
    const observer = new ResizeObserver(place);
    observer.observe(el);
    window.addEventListener('resize', place);
    viewport?.addEventListener('resize', place);
    viewport?.addEventListener('scroll', place);
    document.addEventListener('pointerdown', onOutside, true);
    place();
    void nextTick(() => {
      if (peek.value === floating && el.isConnected) focusInput();
    });
    onCleanup(() => {
      observer.disconnect();
      window.removeEventListener('resize', place);
      viewport?.removeEventListener('resize', place);
      viewport?.removeEventListener('scroll', place);
      document.removeEventListener('pointerdown', onOutside, true);
    });
  }, { flush: 'post' });

  return { root, style };
}
