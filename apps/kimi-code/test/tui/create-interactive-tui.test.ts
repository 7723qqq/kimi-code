import { describe, expect, it, mock } from 'bun:test';

import { TuiAltScreen, TuiMainScreen } from '@moonshot-ai/pi-tui';

import { createInteractiveTui, TuiRendererSession, type ActiveTuiRenderer } from '#/tui/tui-renderer';
import { waitForAssertion } from '#test/helpers/waitFor';
import { VirtualTerminal } from '../../../../packages/pi-tui/test/virtual-terminal';

const getClipboardText = mock(async (): Promise<string> => 'pasted');
void mock.module('#/utils/clipboard/clipboard-native', () => ({
  clipboard: { getText: getClipboardText },
}));

function createHost(mode: 'regular' | 'fullscreen' = 'fullscreen'): ActiveTuiRenderer {
  const host: ActiveTuiRenderer = createInteractiveTui({
    mode,
    terminal: new VirtualTerminal(80, 24),
    copyOnSelect: false,
    wheelScrollLines: 'auto',
    getUi: () => host,
  });
  return host;
}

function rightClickPaste(host: ActiveTuiRenderer): (() => void) | undefined {
  return (host as unknown as { onRightClickPaste?: () => void }).onRightClickPaste;
}

describe('createInteractiveTui', () => {
  it('ignores stale focus when a right-click paste is pending', async () => {
    const host = createHost();
    const paste = rightClickPaste(host);
    const editor = { render: () => [], invalidate: () => {}, handleInput: mock() };
    const recover = mock();
    host.recoverTerminalFocus = recover;
    host.setFocus(editor);
    paste?.();
    host.setFocus(null);
    await Promise.resolve();
    expect(editor.handleInput).not.toHaveBeenCalled();

    host.setFocus(editor);
    paste?.();
    host.recoverTerminalFocus = mock();
    await waitForAssertion(() => {
      expect(editor.handleInput).toHaveBeenCalledTimes(1);
    });
    expect(recover).not.toHaveBeenCalled();
    expect(host.recoverTerminalFocus).not.toHaveBeenCalled();
  });

  it('recovers focus and pastes the clipboard text on right click', async () => {
    const host = createHost();
    const paste = rightClickPaste(host);
    const pasted: string[] = [];
    const editor = {
      render: () => [],
      invalidate: () => {},
      handleInput: (data: string) => pasted.push(data),
    };
    const recover = mock();
    host.setFocus(editor);
    host.recoverTerminalFocus = recover;
    paste?.();
    await waitForAssertion(() => {
      expect(pasted).toEqual(['\u001B[200~pasted\u001B[201~']);
    });
    expect(recover).toHaveBeenCalledTimes(1);
  });

  it('creates the main screen for regular mode', () => {
    expect(createHost('regular')).toBeInstanceOf(TuiMainScreen);
  });

  it('creates the alt screen for fullscreen mode', () => {
    expect(createHost('fullscreen')).toBeInstanceOf(TuiAltScreen);
  });
});

describe('TuiRendererSession focus recovery', () => {
  it('moves the recovery callback to the next renderer when switching modes', () => {
    const session = new TuiRendererSession({
      terminal: new VirtualTerminal(80, 24),
      initialMode: 'regular',
      copyOnSelect: true,
    });
    expect(session.ui).toBeInstanceOf(TuiMainScreen);
    const recover = mock();
    session.ui.recoverTerminalFocus = recover;

    expect(
      session.switchMode('fullscreen', {
        copyOnSelect: true,
        onBeforeStart: () => {},
      }),
    ).toEqual({
      status: 'switched',
      from: 'regular',
      to: 'fullscreen',
    });
    expect(session.ui).toBeInstanceOf(TuiAltScreen);
    expect(session.ui.recoverTerminalFocus).toBe(recover);
    session.ui.stop();
  });
});