import {
  CLICK_GUARD_MS,
  DISABLE_TERMINAL_FOCUS_REPORTING,
  ENABLE_TERMINAL_FOCUS_REPORTING,
  TERMINAL_FOCUS_IN,
  TERMINAL_FOCUS_OUT,
} from '#/tui/constant/terminal';
import type { TUIState } from '#/tui/state';
import type { TerminalState } from '#/tui/utils/terminal-state';

export {
  DISABLE_TERMINAL_FOCUS_REPORTING,
  ENABLE_TERMINAL_FOCUS_REPORTING,
  TERMINAL_FOCUS_IN,
  TERMINAL_FOCUS_OUT,
} from '#/tui/constant/terminal';

export function installTerminalFocusTracking(state: TUIState, onFocusIn?: () => void): () => void {
  state.terminalState.focused = true;
  state.editor.terminalFocused = true;
  function updateFocus(data: string): { consume: true } | undefined {
    const wasFocused = state.terminalState.focused;
    const result = handleTerminalFocusInput(state.terminalState, data, state.editor);
    if (result === undefined) return;
    state.editor.terminalFocused = state.terminalState.focused;
    if (!wasFocused && state.terminalState.focused) onFocusIn?.();
    state.ui.recoverTerminalFocus = state.terminalState.focused ? undefined : () => {
      updateFocus(TERMINAL_FOCUS_IN);
      state.ui.terminal.write(ENABLE_TERMINAL_FOCUS_REPORTING);
    };
    state.ui.requestRender();
    return result;
  }
  const disposeInputListener = state.ui.addInputListener(updateFocus);
  state.terminal.write(ENABLE_TERMINAL_FOCUS_REPORTING);

  let disposed = false;
  return () => {
    if (disposed) return;
    disposed = true;
    disposeInputListener();
    state.ui.recoverTerminalFocus = undefined;
    state.terminal.write(DISABLE_TERMINAL_FOCUS_REPORTING);
    state.terminalState.focused = true;
    state.editor.terminalFocused = true;
  };
}

export function handleTerminalFocusInput(
  state: Pick<TerminalState, 'focused'>,
  data: string,
  editor?: { terminalFocused: boolean },
): { consume: true } | undefined {
  if (data === TERMINAL_FOCUS_IN) {
    state.focused = true;
    if (editor !== undefined) editor.terminalFocused = true;
    return { consume: true };
  }
  if (data === TERMINAL_FOCUS_OUT) {
    state.focused = false;
    if (editor !== undefined) editor.terminalFocused = false;
    return { consume: true };
  }
  return undefined;
}

/** Whether a click lands too soon after a prompt appeared to be deliberate. */
export function isSettlingClick(since: number, now = Date.now()): boolean {
  return now - since < CLICK_GUARD_MS;
}
