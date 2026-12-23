import type { ThinkingEffort } from '@moonshot-ai/kimi-code-sdk';
import {
  Container,
  Key,
  matchesKey,
  visibleWidth,
  type TuiMouseDispatchResult,
  type TuiMouseEvent,
  type TuiMouseEventResult,
} from '@moonshot-ai/pi-tui';
import { Box, Span, TextBlock, themeColor } from '@moonshot-ai/pi-tui/dom';

import { t } from '#/i18n';
import { warningLines } from '#/tui/components/chrome/dock-section';
import { currentTheme } from '#/tui/theme';
import {
  DialogMouse,
  finishDialogLines,
  handleSegmentedMouse,
  mouseDispatch,
  type ListRowRegion,
} from '#/tui/utils/mouse';
import { focusOnUnfocusedMouse } from '#/tui/utils/mouse-hit-test';
import { isSettlingClick } from '#/tui/utils/terminal-focus';

import {
  blankRow,
  ElementDialog,
  fadeUnlessFocused,
  indented,
  PointerPressTracker,
  ruledFrame,
  showText,
  singleLine,
  span,
  wrappedText,
} from './dialog-elements';
import { effortLabel } from './model-selector';

export interface EffortSelectorOptions {
  readonly title?: string;
  readonly efforts: readonly ThinkingEffort[];
  readonly currentValue: ThinkingEffort;
  readonly onSelect: (effort: ThinkingEffort) => void;
  readonly onSessionOnlySelect?: (effort: ThinkingEffort) => void;
  readonly onCancel: () => void;
  readonly warning?: string;
  readonly descriptions?: Readonly<Record<string, string>>;
}

interface Segment {
  readonly whole: Span;
  readonly open: Span;
  readonly close: Span;
}

interface EffortElements {
  readonly root: Box;
  readonly row: TextBlock;
  readonly segments: readonly Segment[];
  readonly description: TextBlock | undefined;
}

export class EffortSelectorComponent extends ElementDialog<EffortElements> {
  private readonly opts: EffortSelectorOptions;
  private activeIndex: number;
  /** Columns each segment occupied in the last render, for pointer hits. */
  private readonly segmentRegions: ListRowRegion[] = [];
  private readonly mouse = new DialogMouse(() => this.focused);
  private readonly shownAt = Date.now();
  private readonly press = new PointerPressTracker();

  constructor(opts: EffortSelectorOptions) {
    super();
    this.opts = opts;
    const idx = opts.efforts.indexOf(opts.currentValue);
    this.activeIndex = Math.max(idx, 0);
  }

  protected applyInput(data: string): void {
    if (matchesKey(data, Key.escape)) {
      this.opts.onCancel();
      return;
    }
    if (matchesKey(data, Key.left)) {
      this.activeIndex = Math.max(0, this.activeIndex - 1);
      return;
    }
    if (matchesKey(data, Key.right)) {
      this.activeIndex = Math.min(this.opts.efforts.length - 1, this.activeIndex + 1);
      return;
    }
    if (matchesKey(data, Key.alt('s')) && this.opts.onSessionOnlySelect !== undefined) {
      this.opts.onSessionOnlySelect(this.opts.efforts[this.activeIndex]!);
      return;
    }
    if (matchesKey(data, Key.enter)) {
      this.opts.onSelect(this.opts.efforts[this.activeIndex]!);
      return;
    }
  }

  handleMouse(event: TuiMouseEvent): TuiMouseDispatchResult | undefined {
    if (this.elements?.root.isConnected === true) {
      if (this.focused) return undefined;
      const focusResult = focusOnUnfocusedMouse(event);
      return focusResult === undefined ? undefined : mouseDispatch(this, event, focusResult);
    }
    const result = mouseDispatch(this, event, this.mouseEvent(event));
    this.updateElements();
    return result;
  }

  private mouseEvent(event: TuiMouseEvent): TuiMouseEventResult | undefined {
    if (event.type === 'wheel') {
      const handoff = this.mouse.handoff(event);
      if (handoff !== undefined) return handoff;
      const direction = this.mouse.wheel(event);
      if (direction === 0) return { handled: true };
      const next = Math.max(
        0,
        Math.min(this.opts.efforts.length - 1, this.activeIndex + direction),
      );
      if (next === this.activeIndex) return { handled: true };
      this.activeIndex = next;
      return { handled: true, render: true };
    }

    return handleSegmentedMouse({
      event,
      mouse: this.mouse,
      regions: this.segmentRegions,
      selectOnHover: true,
      select: (index) => {
        const changed = this.activeIndex !== index;
        this.activeIndex = index;
        return changed;
      },
      activate: (index, clickEvent) => {
        const effort = this.opts.efforts[index]!;
        if (clickEvent.alt && this.opts.onSessionOnlySelect !== undefined) {
          this.opts.onSessionOnlySelect(effort);
          return;
        }
        this.opts.onSelect(effort);
      },
    });
  }

  private activateEffort(index: number, altKey: boolean): void {
    const effort = this.opts.efforts[index];
    if (effort === undefined) return;
    if (altKey && this.opts.onSessionOnlySelect !== undefined) {
      this.opts.onSessionOnlySelect(effort);
      return;
    }
    this.opts.onSelect(effort);
  }

  render(width: number): string[] {
    const lines: string[] = [
      currentTheme.fg('primary', '─'.repeat(width)),
      currentTheme.boldFg('primary', ` ${this.title()}`),
      currentTheme.fg('textMuted', ` ${this.hint()}`),
      ...warningLines(this.opts.warning, width),
      '',
    ];

    const segments = this.opts.efforts.map((effort, index) => {
      const label = effortLabel(effort);
      return index === this.activeIndex
        ? currentTheme.boldFg('primary', `[ ${label} ]`)
        : currentTheme.fg('text', `  ${label}  `);
    });
    const row = lines.length;
    this.segmentRegions.length = 0;
    let column = 2;
    for (let i = 0; i < segments.length; i++) {
      const segmentWidth = visibleWidth(segments[i]!);
      this.segmentRegions.push({
        start: row,
        end: row + 1,
        columnStart: column,
        columnEnd: column + segmentWidth,
        index: i,
      });
      column += segmentWidth + 2;
    }
    lines.push(`  ${segments.join('  ')}`);
    if (this.hasDescriptions()) {
      const description = this.description();
      lines.push(description.length > 0 ? currentTheme.fg('textMuted', ` ${description}`) : '');
    }

    lines.push('');
    lines.push(currentTheme.fg('primary', '─'.repeat(width)));
    return finishDialogLines(lines, width, this.focused);
  }

  private title(): string {
    return this.opts.title ?? t('tui.dialogs.effortSelector.title');
  }

  private hint(): string {
    const hintParts = [
      t('tui.dialogs.effortSelector.hintSwitch'),
      t('tui.dialogs.effortSelector.hintSelect'),
    ];
    if (this.opts.onSessionOnlySelect !== undefined)
      hintParts.push(t('tui.dialogs.effortSelector.hintSessionOnly'));
    hintParts.push(t('tui.dialogs.effortSelector.hintCancel'));
    return hintParts.join(' · ');
  }

  private hasDescriptions(): boolean {
    return this.opts.descriptions !== undefined && Object.keys(this.opts.descriptions).length > 0;
  }

  private description(): string {
    return this.opts.descriptions?.[this.opts.efforts[this.activeIndex]!] ?? '';
  }

  protected createElements(): EffortElements {
    const segments = this.opts.efforts.map((effort) => {
      const open = span('', { userSelect: 'none' });
      const close = span('', { userSelect: 'none' });
      const whole = new Span();
      whole.append(open, effortLabel(effort), close);
      return { whole, open, close };
    });
    const row = singleLine('');
    segments.forEach((segment, index) => {
      if (index > 0) row.append('  ');
      row.append(segment.whole);
    });
    const description = this.hasDescriptions()
      ? singleLine('', { color: themeColor('textMuted'), height: 1 })
      : undefined;
    const root = ruledFrame();
    this.press.watch(root);
    row.addEventListener('pointermove', (event) => {
      if (event.buttons !== 0 || !this.focused) return;
      const index = segmentAt(segments, event.x);
      if (index !== undefined && this.activeIndex !== index) {
        this.activeIndex = index;
        this.updateElements();
      }
    });
    row.addEventListener('click', (event) => {
      if (!this.focused || !this.press.isPlainClick(event)) return;
      const index = segmentAt(segments, this.press.pressedX() ?? event.x);
      if (index === undefined) return;
      event.preventDefault();
      if (isSettlingClick(this.shownAt)) return;
      this.activeIndex = index;
      this.activateEffort(index, event.altKey);
      this.updateElements();
    });
    root.append(
      indented(1, singleLine(this.title(), { color: themeColor('primary'), bold: true })),
      indented(1, singleLine(this.hint(), { color: themeColor('textMuted') })),
      ...wrappedText(1, this.opts.warning ?? '', 'warning'),
      blankRow(),
      indented(2, row),
      ...(description === undefined ? [] : [indented(1, description)]),
      blankRow(),
    );
    return { root, row, segments, description };
  }

  protected syncElements(elements: EffortElements): void {
    elements.segments.forEach((segment, index) => {
      const active = index === this.activeIndex;
      showText(segment.open, active ? '[ ' : '  ');
      showText(segment.close, active ? ' ]' : '  ');
      Object.assign(segment.whole.style, { color: themeColor(active ? 'primary' : 'text'), bold: active });
    });
    if (elements.description !== undefined) showText(elements.description, this.description());
    fadeUnlessFocused(elements.root, this.focused);
  }
}

function segmentAt(segments: readonly Segment[], x: number): number | undefined {
  const index = segments.findIndex(({ whole }) => {
    const rect = whole.getBoundingClientRect();
    return x >= rect.x && x < rect.x + rect.width;
  });
  return index >= 0 ? index : undefined;
}
