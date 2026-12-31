import { beforeEach, describe, expect, it } from 'bun:test';

import {
  applyTerminalBackground,
  rememberTerminalBackground,
  resetTerminalBackgroundState,
  restoreTerminalBackground,
} from '#/tui/utils/terminal-background-color';

function recordingTerminal(): { writes: string[]; write: (data: string) => void } {
  const writes: string[] = [];
  return { writes, write: (data: string) => writes.push(data) };
}

describe('terminal background color', () => {
  beforeEach(() => {
    resetTerminalBackgroundState();
  });

  it('applies the theme background once the terminal background is known', () => {
    const terminal = recordingTerminal();
    applyTerminalBackground(terminal, '#0B0E14');
    expect(terminal.writes).toEqual([]);

    rememberTerminalBackground('#1E1E1E');
    applyTerminalBackground(terminal, '#0B0E14');
    applyTerminalBackground(terminal, '#0B0E14');
    expect(terminal.writes).toEqual(['\u001B]11;rgb:0b0b/0e0e/1414\u0007']);
  });

  it('restores the original terminal background and forgets the remembered color', () => {
    const terminal = recordingTerminal();
    rememberTerminalBackground('#FFFFFF');
    applyTerminalBackground(terminal, '#F7F8FA');
    restoreTerminalBackground(terminal);
    expect(terminal.writes).toEqual([
      '\u001B]11;rgb:f7f7/f8f8/fafa\u0007',
      '\u001B]11;rgb:ffff/ffff/ffff\u0007',
    ]);

    applyTerminalBackground(terminal, '#0B0E14');
    expect(terminal.writes).toHaveLength(2);
  });

  it('does not write a restore sequence when nothing was applied', () => {
    const terminal = recordingTerminal();
    rememberTerminalBackground('#1E1E1E');
    restoreTerminalBackground(terminal);
    expect(terminal.writes).toEqual([]);
  });

  it('keeps the first remembered original background', () => {
    const terminal = recordingTerminal();
    rememberTerminalBackground('#FFFFFF');
    rememberTerminalBackground('#000000');
    applyTerminalBackground(terminal, '#F7F8FA');
    restoreTerminalBackground(terminal);
    expect(terminal.writes.at(-1)).toBe('\u001B]11;rgb:ffff/ffff/ffff\u0007');
  });
});
