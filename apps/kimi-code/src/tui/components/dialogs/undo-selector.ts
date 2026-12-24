import {
  Key,
  matchesKey,
  truncateToWidth,
  visibleWidth,
  type Focusable,
  type TuiMouseEvent,
  type TuiMouseEventResult,
} from '@moonshot-ai/pi-tui';
import { Box, themeColor } from '@moonshot-ai/pi-tui/dom';

import { t } from '#/i18n';
import { DockSection, type DockLayout, type DockPart } from '#/tui/components/chrome/dock-section';
import { SELECT_POINTER } from '#/tui/constant/symbols';
import { currentTheme } from '#/tui/theme';
import {
  DialogMouse,
  finishDialogLines,
  ListMouseRouter,
  searchableListCursor,
  type ListRowRegion,
} from '#/tui/utils/mouse';
import { SearchableList } from '#/tui/utils/searchable-list';
import type { InlineSkillActivation } from '../../types';

import {
  blankRow,
  choiceLine,
  fadeUnlessFocused,
  indented,
  PointerPressTracker,
  ruledFoot,
  ruledHead,
  showChoice,
  showText,
  singleLine,
  type ChoiceLine,
} from './dialog-elements';

const MAX_VISIBLE_CHOICES = 5;
const PREFERRED_SELECTED_OFFSET = 2;

export interface UndoChoice {
  readonly id: string;
  readonly count: number;
  readonly input: string;
  readonly inlineSkillActivations?: readonly InlineSkillActivation[];
  readonly label: string;
}

export interface UndoSelectorOptions {
  readonly choices: readonly UndoChoice[];
  /** Docked layout (fullscreen): the list scrolls instead of windowing. */
  readonly layout?: DockLayout;
  readonly onSelect: (choice: UndoChoice) => void;
  readonly onCancel: () => void;
}

interface BodyRow extends ChoiceLine {
  index: number;
}

interface BodyElements {
  readonly box: Box;
  readonly empty: Box;
  readonly rows: BodyRow[];
  mode: 'none' | 'empty' | 'rows';
  shownCount: number;
}

export class UndoSelectorComponent extends DockSection implements Focusable {
  private readonly opts: UndoSelectorOptions;
  private readonly list: SearchableList<UndoChoice>;
  private readonly mouse: ListMouseRouter<UndoChoice>;
  private readonly panelMouse = new DialogMouse(() => this.focused);
  private readonly shownAt = Date.now();
  private readonly press = new PointerPressTracker();
  private submitted = false;
  private isFocused = false;
  private readonly parts = new Map<DockPart, Box>();
  private body: BodyElements | undefined;

  constructor(opts: UndoSelectorOptions) {
    super(opts.layout);
    this.opts = opts;
    this.list = new SearchableList({
      items: opts.choices,
      toSearchText: (choice) => choice.label,
      searchable: true,
      initialIndex: Math.max(0, opts.choices.length - 1),
    });
    this.mouse = new ListMouseRouter(
      searchableListCursor(() => this.list),
      (choice) => this.submit(choice),
      { isFocused: () => this.focused, selectOnHover: true },
    );
    this.ensureBodyVisible(this.list.view().selectedIndex, this.list.view().selectedIndex + 1);
  }

  private submit(choice: UndoChoice): void {
    if (this.submitted) return;
    this.submitted = true;
    this.opts.onSelect(choice);
  }

  get focused(): boolean {
    return this.isFocused;
  }

  set focused(focused: boolean) {
    this.isFocused = focused;
    for (const part of this.parts.values()) fadeUnlessFocused(part, focused);
  }

  handleInput(data: string): void {
    this.press.clearWheelSync();
    if (this.submitted) return;

    if (matchesKey(data, Key.escape)) {
      this.opts.onCancel();
      return;
    }

    if (this.list.handleKey(data)) {
      const selectedIdx = this.list.view().selectedIndex;
      this.syncBody();
      const row =
        this.body?.box.isConnected === true
          ? this.body.rows.slice(0, this.body.shownCount).find((item) => item.index === selectedIdx)
          : undefined;
      if (row !== undefined) {
        this.ensureBodyElementVisible(row.line);
      } else {
        this.ensureBodyVisible(selectedIdx, selectedIdx + 1);
      }
      return;
    }

    if (matchesKey(data, Key.enter)) {
      const selected = this.list.selected();
      if (selected !== undefined) {
        this.submit(selected);
      }
    }
  }

  protected override handlePartMouse(
    part: DockPart,
    event: TuiMouseEvent,
  ): TuiMouseEventResult | undefined {
    if (!this.focused) return this.panelMouse.handoff(event);
    if (this.body?.box.isConnected === true) return undefined;
    if (this.submitted) return { handled: true };

    if (this.layout === undefined && event.type === 'wheel') {
      const direction = this.panelMouse.wheel(event);
      if (direction === 0) return { handled: true };
      const view = this.list.view();
      const next = Math.max(0, Math.min(view.items.length - 1, view.selectedIndex + direction));
      const changed = next !== view.selectedIndex;
      this.list.moveTo(next);
      this.ensureBodyVisible(next, next + 1);
      return { handled: true, render: changed };
    }

    if (part !== 'body') return undefined;
    // Docked, the body scroll view is above this view and owns the wheel.
    if (this.layout !== undefined && event.type === 'wheel') return undefined;
    return this.mouse.handleMouse(event);
  }

  protected renderPart(part: DockPart, width: number): string[] {
    switch (part) {
      case 'head': {
        const lines = [
          currentTheme.fg('primary', '─'.repeat(width)),
          currentTheme.boldFg('primary', t('tui.dialogs.undoSelector.title')),
          currentTheme.fg('textMuted', ' ' + t('tui.dialogs.undoSelector.navHint')),
          '',
        ];
        return finishDialogLines(lines, width, this.focused);
      }
      case 'body':
        return finishDialogLines(this.renderBody(width), width, this.focused);
      case 'foot':
        return finishDialogLines(
          ['', currentTheme.fg('primary', '─'.repeat(width))],
          width,
          this.focused,
        );
    }
  }

  protected override partElement(part: DockPart): (() => Box) | undefined {
    return () => {
      const box =
        part === 'head' ? headElement() : part === 'body' ? this.bodyElement() : footElement();
      box.addEventListener('wheel', (event) => {
        if (this.layout !== undefined || !this.focused || this.submitted) return;
        event.preventDefault();
        if (event.deltaY === 0) return;
        const view = this.list.view();
        const next = Math.max(
          0,
          Math.min(view.items.length - 1, view.selectedIndex + (event.deltaY < 0 ? -1 : 1)),
        );
        if (next !== view.selectedIndex) {
          this.list.moveTo(next);
          this.syncBody();
        }
      });
      this.parts.set(part, box);
      fadeUnlessFocused(box, this.isFocused);
      return box;
    };
  }

  private bodyElement(): Box {
    const box = new Box();
    this.press.watch(box);
    this.body = {
      box,
      empty: indented(3, singleLine(t('tui.dialogs.undoSelector.noMessages').trimStart(), { color: themeColor('textMuted') })),
      rows: [],
      mode: 'none',
      shownCount: 0,
    };
    this.syncBody();
    return box;
  }

  private syncBody(): void {
    const { body } = this;
    if (body === undefined) return;
    const view = this.list.view();
    if (view.items.length === 0) {
      if (body.mode !== 'empty') {
        body.mode = 'empty';
        body.shownCount = 0;
        body.box.replaceChildren(body.empty);
      }
      return;
    }

    const { start, end } = this.visibleRange(view.items.length, view.selectedIndex);
    const count = end - start;
    while (body.rows.length < count) {
      const created: BodyRow = { ...choiceLine(''), index: 0 };
      this.press.bind(created.line, {
        active: () => this.focused && !this.submitted,
        shownAt: this.shownAt,
        select: () => {
          if (this.list.view().selectedIndex !== created.index) {
            this.list.moveTo(created.index);
            this.syncBody();
          }
        },
        activate: () => {
          const selected = this.list.view().items[created.index];
          if (selected !== undefined) {
            this.submitted = true;
            this.opts.onSelect(selected);
          }
        },
      });
      body.rows.push(created);
    }
    for (let offset = 0; offset < count; offset++) {
      const index = start + offset;
      const choice = view.items[index]!;
      const row = body.rows[offset]!;
      row.index = index;
      showText(row.label, choice.label);
      showChoice(
        row.pointer,
        row.label,
        index === view.selectedIndex,
        index > view.selectedIndex ? 'textDim' : 'text',
      );
    }
    if (body.mode !== 'rows' || body.shownCount !== count) {
      body.mode = 'rows';
      body.shownCount = count;
      body.box.replaceChildren(...body.rows.slice(0, count).map((row) => row.line));
    }
  }

  private renderBody(width: number): string[] {
    const view = this.list.view();
    if (view.items.length === 0) {
      this.mouse.setRegions([]);
      return [currentTheme.fg('textMuted', t('tui.dialogs.undoSelector.noMessages'))];
    }

    const { start, end } = this.visibleRange(view.items.length, view.selectedIndex);
    const lines: string[] = [];
    const regions: ListRowRegion[] = [];
    for (let i = start; i < end; i++) {
      const choice = view.items[i];
      if (choice === undefined) continue;
      const row = lines.length;
      lines.push(
        this.renderChoiceLine(choice, i === view.selectedIndex, i > view.selectedIndex, width),
      );
      regions.push({ start: row, end: lines.length, index: i });
    }
    this.mouse.setRegions(regions);
    return lines;
  }

  private visibleRange(total: number, selectedIndex: number): { readonly start: number; readonly end: number } {
    if (this.layout !== undefined) return { start: 0, end: total };
    const visibleCount = Math.min(MAX_VISIBLE_CHOICES, total);
    const maxStart = total - visibleCount;
    const start = Math.min(Math.max(0, selectedIndex - PREFERRED_SELECTED_OFFSET), maxStart);
    return { start, end: start + visibleCount };
  }

  private renderChoiceLine(
    choice: UndoChoice,
    isSelected: boolean,
    inUndoRange: boolean,
    width: number,
  ): string {
    const pointer = isSelected ? SELECT_POINTER : ' ';
    const prefix = `  ${pointer} `;
    const labelBudget = Math.max(8, width - visibleWidth(prefix));
    const label = truncateToWidth(choice.label, labelBudget, '…');
    const token = isSelected ? 'primary' : inUndoRange ? 'textDim' : 'text';
    let line = currentTheme.fg(isSelected ? 'primary' : 'textDim', prefix);
    line += isSelected ? currentTheme.boldFg(token, label) : currentTheme.fg(token, label);
    return line;
  }
}

function headElement(): Box {
  const head = ruledHead();
  head.append(
    indented(1, singleLine(t('tui.dialogs.undoSelector.title').trimStart(), { color: themeColor('primary'), bold: true })),
    indented(1, singleLine(t('tui.dialogs.undoSelector.navHint'), { color: themeColor('textMuted') })),
    blankRow(),
  );
  return head;
}

function footElement(): Box {
  const foot = ruledFoot();
  foot.append(blankRow());
  return foot;
}
