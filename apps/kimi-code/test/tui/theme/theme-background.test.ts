import { describe, expect, it, onTestFinished } from 'bun:test';

import type { Terminal } from '@moonshot-ai/pi-tui';

import { KimiTUI, type KimiTUIStartupInput } from '#/tui/kimi-tui';
import { currentTheme, darkColors } from '#/tui/theme';

import { VirtualTerminal } from '../../../../../packages/pi-tui/test/virtual-terminal';

function startupInput(): KimiTUIStartupInput {
  return {
    cliOptions: {
      session: undefined,
      continue: false,
      yolo: false,
      auto: false,
      plan: false,
      model: undefined,
      outputFormat: undefined,
      prompt: undefined,
      skillsDirs: [],
      agent: undefined,
      agentFiles: [],
      environment: undefined,
    },
    tuiConfig: {
      theme: 'dark',
      disablePasteBurst: false,
      copyOnSelect: true,
      wheelScrollLines: undefined,
      locale: 'en',
      editorCommand: null,
      notifications: { enabled: true, condition: 'unfocused' },
      upgrade: { autoInstall: true },
      transcript: { toolCallDensity: 'compact', thinking: 'grouped' },
      tuiMode: 'fullscreen',
    },
    version: '0.0.0-test',
    workDir: '/tmp/kimi-test',
  };
}

describe('theme screen background', () => {
  it('repaints the terminal background when switching between dark and light themes', async () => {
    currentTheme.setPalette(darkColors, 'dark');
    const tui = new KimiTUI(
      {
        onConfigSectionChanged: () => () => {},
        onConfigDiagnosticsChanged: () => () => {},
        track: () => {},
      } as never,
      startupInput(),
    );
    expect(currentTheme.diffStyle).toBe('tinted');
    const vt = new VirtualTerminal(24, 4);
    (tui.state.ui as { terminal: Terminal }).terminal = vt;
    tui.state.ui.start();
    onTestFinished(() => {
      tui.state.ui.stop();
      currentTheme.setPalette(darkColors, 'dark');
      currentTheme.setDiffStyle('plain');
    });
    await vt.waitForRender();
    expect(vt.getCell(0, 0)).toMatchObject({ bgMode: 3, bg: 0x0b0e14 });

    await tui.applyTheme('light');
    await vt.waitForRender();
    expect(vt.getCell(0, 0)).toMatchObject({ bgMode: 3, bg: 0xffffff });
    expect(vt.getCell(23, 3)).toMatchObject({ bgMode: 3, bg: 0xffffff });
    expect(vt.getCell(0, 0).fgMode).toBe(3);

    await tui.applyTheme('dark');
    await vt.waitForRender();
    expect(vt.getCell(0, 0)).toMatchObject({ bgMode: 3, bg: 0x0b0e14 });
  });
});
