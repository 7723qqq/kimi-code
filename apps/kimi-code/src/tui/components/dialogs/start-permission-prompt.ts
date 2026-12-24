import {
  Key,
  matchesKey,
  truncateToWidth,
  type Focusable,
  type TuiMouseEvent,
  type TuiMouseEventResult,
} from '@moonshot-ai/pi-tui';
import { AnsiComponentElement, Box, TextBlock, themeColor, type Span } from '@moonshot-ai/pi-tui/dom';

import { t } from '#/i18n';
import { SELECT_POINTER } from '#/tui/constant/symbols';
import { currentTheme } from '#/tui/theme';
import { isSettlingClick } from '#/tui/utils/terminal-focus';
import { wrapText as wrapPlain } from '#/tui/utils/wrap-text';

import {
  blankRow,
  indented,
  PointerPressTracker,
  pointerSpan,
  ruledFoot,
  ruledHead,
  showPointer,
  singleLine,
  span,
} from './dialog-elements';
import { paintHoverRow } from './hover-row';
import { DockSection, type DockLayout, type DockPart } from '#/tui/components/chrome/dock-section';

function navigationHintText(): string {
  return t('tui.dialogs.startPermissionPrompt.navHint');
}

function localizedModeNames(): readonly string[] {
  return [
    t('tui.permissionMode.manual'),
    t('tui.permissionMode.yolo'),
    t('tui.permissionMode.auto'),
  ];
}
function modeNamesPattern(): RegExp {
  const special = '\\^$.*+?()[]|{}';
  const escaped = localizedModeNames().map((value) =>
    Array.from(value).map((ch) => (special.includes(ch) ? '\\' + ch : ch)).join(''),
  );
  return new RegExp('(' + escaped.join('|') + ')');
}
function isModeName(text: string): boolean {
  return localizedModeNames().includes(text);
}

interface OptionElements {
  readonly row: TextBlock;
  readonly pointer: Span;
  readonly words: readonly { readonly span: Span; readonly modeName: boolean }[];
}

interface FootElements {
  readonly box: Box;
  readonly options: readonly OptionElements[];
  readonly hint: TextBlock;
}

export type StartPermissionChoice = 'auto' | 'yolo' | 'manual' | 'cancel';

export interface StartPermissionOption<
  TChoice extends StartPermissionChoice = StartPermissionChoice,
> {
  readonly value: TChoice;
  readonly label: string;
  readonly description: string;
}

export interface StartPermissionPromptOptions<
  TChoice extends StartPermissionChoice = StartPermissionChoice,
> {
  readonly title: string;
  readonly noticeLines: readonly string[];
  readonly options: readonly StartPermissionOption<TChoice>[];
  /**
   * Choice highlighted when the prompt opens. Defaults to the first option;
   * callers that are about to widen permissions pass the CURRENT mode, so
   * Enter means "keep what I have" (the same shape as
   * `ChoicePickerComponent`'s `initialValue`).
   */
  readonly initialValue?: TChoice;
  readonly layout?: DockLayout;
  readonly onSelect: (choice: TChoice) => void;
  readonly onCancel: () => void;
}

export class StartPermissionPromptComponent<
  TChoice extends StartPermissionChoice = StartPermissionChoice,
> extends DockSection implements Focusable {
  private choiceRows: readonly number[] = [];
  focused = false;
  private selectedIndex: number;
  private hoverIndex: number | undefined;
  private readonly shownAt = Date.now();
  private readonly press = new PointerPressTracker();
  private foot: FootElements | undefined;

  constructor(private readonly opts: StartPermissionPromptOptions<TChoice>) {
    super(opts.layout);
    const initialIndex =
      opts.initialValue === undefined
        ? -1
        : opts.options.findIndex((option) => option.value === opts.initialValue);
    this.selectedIndex = initialIndex >= 0 ? initialIndex : 0;
  }

  override invalidate(): void {}

  handleInput(data: string): void {
    this.applyInput(data);
    this.showSelected();
  }

  private applyInput(data: string): void {
    this.hoverIndex = undefined;
    if (matchesKey(data, Key.escape)) {
      this.opts.onCancel();
      return;
    }
    if (this.layout !== undefined && (matchesKey(data, 'shift+up') || matchesKey(data, 'shift+down'))) {
      this.scrollBody(matchesKey(data, 'shift+up') ? -1 : 1);
      return;
    }
    if (matchesKey(data, Key.up)) {
      this.selectedIndex = Math.max(0, this.selectedIndex - 1);
      return;
    }
    if (matchesKey(data, Key.down)) {
      this.selectedIndex = Math.min(this.opts.options.length - 1, this.selectedIndex + 1);
      return;
    }
    if (matchesKey(data, Key.enter) || matchesKey(data, Key.space)) {
      this.opts.onSelect(this.opts.options[this.selectedIndex]!.value);
    }
  }

  override consumeOverflowChange(): boolean {
    const changed = super.consumeOverflowChange();
    const foot = this.foot;
    if (changed && foot?.box.isConnected === true) {
      foot.hint.textContent = footHint(this.bodyOverflows(foot.box.getBoundingClientRect().width));
    }
    return changed;
  }

  protected override renderPart(part: DockPart, width: number): string[] {
    switch (part) {
      case 'head': {
        const lines = [
          currentTheme.fg('primary', '─'.repeat(width)),
          currentTheme.boldFg('primary', ` ${this.opts.title}`),
        ];
        if (this.layout === undefined) {
          lines.push(currentTheme.fg('textMuted', ` ${navigationHintText()}`));
        }
        lines.push('');
        return lines.map((line) => truncateToWidth(line, width));
      }
      case 'body': {
        const lines: string[] = [];
        const textWidth = Math.max(20, width - 2);
        for (const paragraph of this.opts.noticeLines) {
          for (const line of wrapPlain(paragraph, textWidth)) {
            lines.push(` ${styleModeNames(line, 'textMuted')}`);
          }
          lines.push('');
        }
        return lines.map((line) => truncateToWidth(line, width));
      }
      case 'foot':
        return this.renderFoot(width);
    }
  }

  private renderFoot(width: number): string[] {
    const docked = this.layout !== undefined;
    const hoverBackground = this.focused ? currentTheme.hoverBackground() : undefined;
    const hovered = hoverBackground === undefined ? undefined : this.hoverIndex;
    const lines: string[] = [];
    const choiceRows: number[] = [];
    for (let i = 0; i < this.opts.options.length; i += 1) {
      const option = this.opts.options[i]!;
      const selected = i === this.selectedIndex;
      const pointer = selected ? SELECT_POINTER : ' ';
      const label = styleLabel(option.label, selected);
      choiceRows.push(lines.length);
      const line =
        currentTheme.fg(selected ? 'primary' : 'textDim', `  ${pointer} `) + label;
      lines.push(
        i === hovered && hoverBackground !== undefined
          ? paintHoverRow(line, width, hoverBackground)
          : line,
      );
      if (!docked) {
        for (const line of wrapPlain(option.description, Math.max(20, width - 4))) {
          lines.push(`    ${styleModeNames(line, 'textMuted')}`);
        }
        lines.push('');
      }
    }
    this.choiceRows = choiceRows;

    if (docked) {
      const area = this.descriptionArea(width - 4, hovered ?? this.selectedIndex);
      if (area.length > 0) {
        lines.push('');
        lines.push(...area.map((text) => `    ${text}`));
      }
      lines.push('');
      lines.push(currentTheme.fg('textMuted', ` ${footHint(this.bodyOverflows(width))}`));
    }

    lines.push(currentTheme.fg('primary', '─'.repeat(width)));
    return lines.map((line) => truncateToWidth(line, width));
  }

  private descriptionArea(width: number, shown: number): string[] {
    const descriptions = this.opts.options.map((option) => wrapPlain(option.description, Math.max(20, width)));
    const areaHeight = Math.min(3, Math.max(0, ...descriptions.map((rows) => rows.length)));
    const rows = descriptions[shown] ?? [];
    return Array.from({ length: areaHeight }, (_, row) => {
      const cut = row === areaHeight - 1 && rows.length > areaHeight;
      const text = cut ? `${truncateToWidth(rows[row]!, Math.max(1, width - 1), '')}…` : (rows[row] ?? '');
      return styleModeNames(text, 'textMuted');
    });
  }

  protected override partElement(part: DockPart): (() => Box) | undefined {
    if (this.layout === undefined) return undefined;
    if (part === 'head') return () => this.headElement();
    if (part === 'body') return () => this.bodyElement();
    return () => this.footElement();
  }

  private headElement(): Box {
    const head = ruledHead();
    head.append(indented(1, singleLine(this.opts.title, { color: themeColor('primary'), bold: true })), blankRow());
    return head;
  }

  private bodyElement(): Box {
    const body = new Box();
    Object.assign(body.style, { paddingLeft: 1, paddingRight: 1 });
    for (const paragraph of this.opts.noticeLines) {
      const block = new TextBlock('');
      for (const part of paragraph.split(modeNamesPattern())) {
        if (part.length === 0) continue;
        block.append(
          isModeName(part)
            ? span(part, { color: themeColor('textStrong'), bold: true })
            : span(part, { color: themeColor('textMuted') }),
        );
      }
      body.append(block, blankRow());
    }
    return body;
  }

  private footElement(): Box {
    const options = this.opts.options.map((option) => optionElements(option.label));
    const area = new Box();
    area.style.paddingLeft = 4;
    area.append(
      new AnsiComponentElement({
        render: (width) => this.descriptionArea(width, this.selectedIndex).map((line) => truncateToWidth(line, width)),
        invalidate: () => {},
      }),
    );
    const hint = singleLine(footHint(false), { color: themeColor('textMuted') });
    const hasArea = this.opts.options.some((option) => option.description.trim() !== '');
    const box = ruledFoot();
    this.press.watch(box);
    options.forEach((option, index) => {
      this.press.bind(option.row, {
        active: () => this.focused,
        clickActive: () => true,
        shownAt: this.shownAt,
        select: () => {
          if (this.selectedIndex !== index) {
            this.selectedIndex = index;
            this.showSelected();
          }
        },
        activate: () => {
          this.opts.onSelect(this.opts.options[index]!.value);
        },
      });
    });
    box.append(...options.map((option) => option.row), ...(hasArea ? [blankRow(), area] : []), blankRow(), indented(1, hint));
    this.foot = { box, options, hint };
    this.showSelected();
    return box;
  }

  private showSelected(): void {
    this.foot?.options.forEach((option, index) => {
      const selected = index === this.selectedIndex;
      showPointer(option.pointer, selected);
      for (const { span: word, modeName } of option.words) {
        Object.assign(word.style, {
          color: themeColor(selected ? 'primary' : modeName ? 'textStrong' : 'text'),
          bold: selected || modeName,
        });
      }
    });
  }

  protected override handlePartMouse(
    part: DockPart,
    event: TuiMouseEvent,
  ): TuiMouseEventResult | undefined {
    if (this.foot?.box.isConnected === true) return undefined;
    const index = part === 'foot' ? this.choiceRows.indexOf(event.y) : -1;
    if (event.type === 'move') {
      const hovered = index === -1 ? undefined : index;
      if (hovered === this.hoverIndex) return index === -1 ? undefined : { handled: true };
      this.hoverIndex = hovered;
      return { handled: true, render: true };
    }
    if (index === -1 || event.button !== 'left') return undefined;
    if (event.type === 'click' && !isSettlingClick(this.shownAt)) {
      this.opts.onSelect(this.opts.options[index]!.value);
    }
    return { handled: true };
  }
}

function footHint(bodyOverflows: boolean): string {
  return bodyOverflows
    ? `${navigationHintText()}${t('tui.dialogs.choicePicker.scrollHint')}`
    : navigationHintText();
}

function optionElements(label: string): OptionElements {
  const pointer = pointerSpan();
  const words = label
    .split(modeNamesPattern())
    .filter((text) => text.length > 0)
    .map((text) => ({ span: span(text, {}), modeName: isModeName(text) }));
  const row = singleLine('');
  row.append(pointer, ...words.map((word) => word.span));
  return { row, pointer, words };
}

function styleLabel(label: string, selected: boolean): string {
  if (selected) return currentTheme.boldFg('primary', label);
  return styleModeNames(label, 'text');
}

function styleModeNames(text: string, baseToken: 'text' | 'textMuted'): string {
  const modeNames = localizedModeNames();
  const escaped = modeNames.map((name) => name.replaceAll(/[.*+?^${}()|[\]\\]/g, '\\$&'));
  const pattern = new RegExp(`(${escaped.join('|')})`, 'g');
  return text
    .split(pattern)
    .map((part) =>
      modeNames.includes(part)
        ? currentTheme.boldFg('textStrong', part)
        : currentTheme.fg(baseToken, part),
    )
    .join('');
}
