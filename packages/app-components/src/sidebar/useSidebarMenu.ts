import { focusMenuContainerItem, isImeKeyEvent } from '@moonshot-ai/app-ui';

/** Give anchored and context menus the same focus and dismissal behavior. */
export function useSidebarMenu(close: () => void) {
  let anchor: HTMLElement | null = null;

  function focusMenu(menu: HTMLElement | undefined, trigger: HTMLElement | null): void {
    anchor = trigger;
    focusMenuContainerItem(menu, 'Home');
  }

  function onMenuKeydown(event: KeyboardEvent): void {
    if (isImeKeyEvent(event) || !(event.currentTarget instanceof HTMLElement)) return;
    if (event.key === 'Escape' || event.key === 'Tab') {
      close();
      anchor?.focus({ preventScroll: true });
      if (event.key === 'Tab') return;
    } else if (!focusMenuContainerItem(event.currentTarget, event.key)) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
  }

  return { focusMenu, onMenuKeydown };
}
