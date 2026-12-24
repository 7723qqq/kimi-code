import { describe, expect, it, mock } from 'bun:test';

import { visibleWidth, type TUI, type TuiMouseEvent } from '@moonshot-ai/pi-tui';
import chalk from 'chalk';

import { ThinkingComponent } from '#/tui/components/messages/thinking';
import { STATUS_BULLET } from '#/tui/constant/symbols';
import { currentTheme, darkColors, lightColors } from '#/tui/theme';

function strip(text: string): string {
  return text.replaceAll(/\u001B\[[0-9;]*m/g, '');
}

function glyphColors(line: string): string[] {
  return [...line.matchAll(/\u001B\[38;2;(\d+);(\d+);(\d+)m([^\u001B]*)/g)].flatMap(
    ([, red, green, blue, text = '']) => {
      const color = `#${[red, green, blue]
        .map((channel) => Number(channel).toString(16).padStart(2, '0'))
        .join('')}`;
      return Array.from(text, () => color);
    },
  );
}

function fakeUi(): {
  requestRender: ReturnType<typeof mock>;
  runFrame(time: number): void;
  pendingFrames(): number;
} & TUI {
  const queue = new Map<number, (time: number) => void>();
  let nextHandle = 1;
  const requestRender = mock();
  const ui = {
    requestRender,
    requestAnimationFrame: (callback: (time: number) => void): number => {
      const handle = nextHandle++;
      queue.set(handle, callback);
      return handle;
    },
    cancelAnimationFrame: (handle: number): void => {
      queue.delete(handle);
    },
    runFrame: (time: number): void => {
      const pending = [...queue.values()];
      queue.clear();
      for (const callback of pending) callback(time);
    },
    pendingFrames: (): number => queue.size,
  };
  return ui as unknown as typeof ui & TUI;
}

const longThinking = ['line1', 'line2', 'line3', 'line4', 'line5', 'line6', 'line7'].join('\n');

describe('ThinkingComponent', () => {
  it('shows a highlighted live title before thinking content', () => {
    const component = new ThinkingComponent('working it out', true, 'live');
    const out = strip(component.render(80).join('\n'));

    expect(out).toContain(`${STATUS_BULLET.trimEnd()} Thinking`);
    expect(out).not.toContain('thinking…');
    expect(out).not.toContain(`${STATUS_BULLET}⠋`);
    expect(out).toContain('  working it out');
  });

  it('routes a click on the live header through its toggle button', () => {
    const component = new ThinkingComponent('working it out', true, 'live');
    const toggle = mock();
    component.setToggleHandler(toggle);
    component.render(80);

    expect(
      component.handleMouse({
        type: 'click',
        button: 'left',
        x: 1,
        y: 1,
        screenX: 1,
        screenY: 1,
        width: 80,
        height: 3,
        shift: false,
        alt: false,
        ctrl: false,
      } as TuiMouseEvent),
    ).toEqual({ handled: true });
    expect(toggle).toHaveBeenCalledTimes(1);
  });

  it('keeps live thinking height-limited to the tail', () => {
    const component = new ThinkingComponent(longThinking, true, 'live');
    const out = strip(component.render(80).join('\n'));

    expect(out).not.toContain('line1');
    expect(out).not.toContain('line4');
    expect(out).not.toContain('line5');
    expect(out).toContain('line6');
    expect(out).toContain('line7');
    expect(out).not.toContain('ctrl+o to expand');
  });

  it('reports hidden content while live so a click can reveal the full reasoning', () => {
    const component = new ThinkingComponent(longThinking, true, 'live');
    component.render(80);

    expect(component.hasHiddenContent()).toBe(true);

    component.setExpanded(true);
    const out = strip(component.render(80).join('\n'));
    expect(out).toContain('line1');
    expect(out).toContain('line7');
  });

  it('does not report hidden content while live when the tail is the whole content', () => {
    const component = new ThinkingComponent(['line1', 'line2'].join('\n'), true, 'live');
    component.render(80);

    expect(component.hasHiddenContent()).toBe(false);
  });

  it('takes a bare carriage return as a line break when it leaves out trailing blank lines', () => {
    const component = new ThinkingComponent('line1\nline2\r', true, 'live');
    const lines = component.render(80).map((line) => strip(line).trimEnd());

    expect(lines).toEqual(['', '● Thinking', '  line1', '  line2']);
  });

  it('expands live thinking when setExpanded(true) is called', () => {
    const component = new ThinkingComponent(longThinking, true, 'live');
    component.setExpanded(true);
    const out = strip(component.render(80).join('\n'));

    expect(out).toContain(`${STATUS_BULLET.trimEnd()} Thinking`);
    expect(out).toContain('line1');
    expect(out).toContain('line2');
    expect(out).toContain('line3');
    expect(out).toContain('line4');
    expect(out).toContain('line5');
    expect(out).toContain('line6');
    expect(out).toContain('line7');
  });

  it('animates the live title on shared frames and stops on finalize', () => {
    const ui = fakeUi();
    const component = new ThinkingComponent('step', true, 'live', ui);

    expect(strip(component.render(80).join('\n'))).toContain(`${STATUS_BULLET.trimEnd()} Thinking`);
    expect(ui.pendingFrames()).toBe(1);
    expect(ui.requestRender).not.toHaveBeenCalled();

    ui.runFrame(120);
    expect(ui.requestRender).toHaveBeenCalled();
    expect(ui.pendingFrames()).toBe(1);

    component.finalize({ known: true, ms: 3_000 });
    expect(ui.pendingFrames()).toBe(0);
    ui.requestRender.mockClear();
    ui.runFrame(240);
    expect(ui.requestRender).not.toHaveBeenCalled();
  });

  it('waits 600 ms, sweeps toward text, and rests between cycles', () => {
    const realNow = performance.now;
    const previousLevel = chalk.level;
    performance.now = () => 0;
    chalk.level = 3;
    try {
      const ui = fakeUi();
      const component = new ThinkingComponent('step', true, 'live', ui);
      const header = (): string => component.render(80)[1] ?? '';

      expect(new Set(glyphColors(header()))).toEqual(new Set([darkColors.textDim.toLowerCase()]));

      ui.runFrame(480);
      expect(new Set(glyphColors(header()))).toEqual(new Set([darkColors.textDim.toLowerCase()]));
      ui.runFrame(1_000);
      const swept = glyphColors(header());
      expect(swept.some((color) => color !== darkColors.textDim.toLowerCase())).toBe(true);
      expect(swept[0]).not.toBe(darkColors.textDim.toLowerCase());
      ui.runFrame(2_400);
      expect(new Set(glyphColors(header()))).toEqual(new Set([darkColors.textDim.toLowerCase()]));
      expect(strip(header())).toBe('● Thinking');

      component.finalize({ known: true, ms: 1_000 });
      expect(ui.pendingFrames()).toBe(0);
    } finally {
      performance.now = realNow;
      chalk.level = previousLevel;
    }
  });

  it('runs the light live title on the running gray between the background and text', () => {
    const realNow = performance.now;
    const previousLevel = chalk.level;
    const previousPalette = currentTheme.palette;
    const previousResolved = currentTheme.isLight ? 'light' : 'dark';
    performance.now = () => 0;
    chalk.level = 3;
    currentTheme.setPalette(lightColors, 'light');
    currentTheme.setTerminalBackground('#FFFFFF');
    try {
      const component = new ThinkingComponent('step', true, 'live', fakeUi());
      expect(new Set(glyphColors(component.render(80)[1] ?? ''))).toEqual(new Set(['#767676']));
      component.dispose();
    } finally {
      performance.now = realNow;
      chalk.level = previousLevel;
      currentTheme.setPalette(previousPalette, previousResolved);
      currentTheme.setTerminalBackground(undefined);
    }
  });

  it('finalizes in place into a collapsed preview', () => {    const component = new ThinkingComponent(longThinking, true, 'live');

    component.finalize();

    const out = strip(component.render(80).join('\n'));
    expect(out).toContain('line1');
    expect(out).toContain('line2');
    expect(out).not.toContain('line3');
    expect(out).not.toContain('line4');
    expect(out).toContain('… (5 more lines, ctrl+o to expand)');
  });

  it('keeps every line in place under the given title when an opened thought finishes', () => {
    const component = new ThinkingComponent(`${longThinking}\n\n`, true, 'live');
    component.setExpanded(true);
    const live = component.render(80);
    component.setFinishedForm({ kind: 'opened', title: 'Thought for 5s' });
    expect(component.render(80)).toEqual(live);

    component.finalize({ known: true, ms: 5_000 });
    const finished = component.render(80);
    expect(finished.map((line) => strip(line).trimEnd())).toEqual([
      '',
      '  Thought for 5s',
      '  line1',
      '  line2',
      '  line3',
      '  line4',
      '  line5',
      '  line6',
      '  line7',
    ]);
    expect(finished.slice(2)).toEqual(live.slice(2));
    component.setFinishedForm({ kind: 'opened', title: 'Thought for 5s' });
    expect(component.render(80)).toBe(finished);

    component.setFinishedForm({ kind: 'standalone' });
    component.setExpanded(false);
    expect(strip(component.render(80).join('\n'))).toContain('● line1');
    expect(strip(component.render(80).join('\n'))).toContain('ctrl+o to expand');
  });

  it('expands and collapses after finalization', () => {
    const component = new ThinkingComponent(longThinking, true, 'live');
    component.finalize();

    component.setExpanded(true);
    const expanded = strip(component.render(80).join('\n'));
    expect(expanded).toContain('line7');
    expect(expanded).not.toContain('ctrl+o to expand');

    component.setExpanded(false);
    const collapsed = strip(component.render(80).join('\n'));
    expect(collapsed).not.toContain('line7');
    expect(collapsed).toContain('ctrl+o to expand');
  });

  it('keeps the finalized truncation footer within the requested render width', () => {
    const component = new ThinkingComponent(longThinking, true, 'live');
    component.finalize();

    for (const line of component.render(37)) {
      expect(visibleWidth(line)).toBeLessThanOrEqual(37);
    }
  });

  it('shows a single overflow line instead of swapping it for a same-height hint', () => {
    const component = new ThinkingComponent(['line1', 'line2', 'line3'].join('\n'), true, 'live');
    component.finalize();

    const out = strip(component.render(80).join('\n'));
    expect(out).toContain('line1');
    expect(out).toContain('line2');
    expect(out).toContain('line3');
    expect(out).not.toContain('more lines');
    expect(component.hasHiddenContent()).toBe(false);
  });

  it('shows a thought with only blank text like an empty one, with nothing to expand', () => {
    const empty = new ThinkingComponent('', true, 'finalized');
    for (const text of ['   ', '\n\n\n\n\n']) {
      const blank = new ThinkingComponent(text, true, 'finalized');
      expect(blank.render(80)).toEqual(empty.render(80));
      expect(blank.renderRowDetail(80)).toEqual(empty.renderRowDetail(80));
      expect(blank.hasHiddenContent()).toBe(false);

      const updated = new ThinkingComponent('step', true, 'finalized');
      updated.setText(text);
      expect(updated.render(80)).toEqual(empty.render(80));
    }
  });

  it('collapses once folding saves at least one row', () => {
    const component = new ThinkingComponent(
      ['line1', 'line2', 'line3', 'line4'].join('\n'),
      true,
      'live',
    );
    component.finalize();

    const out = strip(component.render(80).join('\n'));
    expect(out).toContain('line1');
    expect(out).toContain('line2');
    expect(out).not.toContain('line3');
    expect(out).toContain('… (2 more lines, ctrl+o to expand)');
    expect(component.hasHiddenContent()).toBe(true);
  });

  it('renders Markdown formatting and LaTeX math in both live and finalized thinking', () => {
    const component = new ThinkingComponent(
      'Check **key step** and $\\mathbb{R}^n \\to \\mathbb{R}$ with `code`',
      true,
      'live',
    );
    const liveOut = strip(component.render(80).join('\n'));
    expect(liveOut).toContain('Check key step and ℝⁿ → ℝ with code');
    expect(liveOut).not.toContain('**');
    expect(liveOut).not.toContain('\\mathbb');

    component.finalize({ known: true, ms: 1_000 });
    const finalOut = strip(component.render(80).join('\n'));
    expect(finalOut).toContain('Check key step and ℝⁿ → ℝ with code');
    expect(finalOut).not.toContain('**');
  });

  it('renders Markdown and LaTeX in row details and expanded thinking', () => {
    const component = new ThinkingComponent(
      'Check **key step** and $\\mathbb{R}^n \\to \\mathbb{R}$ with `code`\nline2\nline3\nline4',
      true,
      'finalized',
    );
    component.finalize({ known: true, ms: 1_000 });

    const detailOut = strip(component.renderRowDetail(80).join('\n'));
    expect(detailOut).toContain('Check key step and ℝⁿ → ℝ with code');
    expect(detailOut).not.toContain('**');

    component.setExpanded(true);
    const expandedOut = strip(component.render(80).join('\n'));
    expect(expandedOut).toContain('Check key step and ℝⁿ → ℝ with code');
    expect(expandedOut).not.toContain('**');
  });

  it('handles 350KB streaming setText and live folded preview in constant time while preserving exact finalized and expanded output', () => {
    const multiLineChunk = '检查节点布局与平仄韵脚 CJK 👨‍👩‍👧‍👦 alpha_beta_gamma_0123456789\n';
    const baseMultiLine = multiLineChunk.repeat(Math.ceil(350_000 / multiLineChunk.length));
    const noNewlineChunk = '单段极长无换行思考文本宽度判定测试 alpha_beta_gamma_delta_0123456789 ';
    const baseNoNewline = noNewlineChunk.repeat(Math.ceil(350_000 / noNewlineChunk.length));

    const groupedFolded = new ThinkingComponent(baseMultiLine, true, 'live');
    const singleLineFolded = new ThinkingComponent(baseNoNewline, true, 'live');

    const started = performance.now();
    for (let step = 0; step < 20; step++) {
      groupedFolded.setText(`${baseMultiLine}tail line A ${String(step)}\ntail line B ${String(step)}\n\n`);
      singleLineFolded.setText(`${baseNoNewline}suffix_${String(step)}`);
      expect(groupedFolded.hasHiddenContent()).toBe(true);
      expect(singleLineFolded.hasHiddenContent()).toBe(true);
    }
    const liveLines = groupedFolded.render(80).map((line) => strip(line).trimEnd());
    expect(performance.now() - started).toBeLessThan(80);

    expect(liveLines).toEqual([
      '',
      '● Thinking',
      '  tail line A 19',
      '  tail line B 19',
    ]);

    groupedFolded.finalize({ known: true, ms: 4_000 });
    const finalizedOut = strip(groupedFolded.render(80).join('\n'));
    expect(finalizedOut).toContain('检查节点布局与平仄韵脚');
    expect(finalizedOut).toMatch(/… \(\d+ more lines, ctrl\+o to expand\)/);

    groupedFolded.setExpanded(true);
    const expandedOut = strip(groupedFolded.render(80).join('\n'));
    expect(expandedOut).toContain('检查节点布局与平仄韵脚');
    expect(expandedOut).toContain('tail line B 19');
  });
});
