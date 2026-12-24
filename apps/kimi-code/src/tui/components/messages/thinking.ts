/**
 * Renders thinking content in the transcript.
 * Supports live in-place updates while thinking streams, then finalizes
 * without replacing the component.
 * Supports expand/collapse via Ctrl+O (shared with tool output).
 */

import {
  Markdown as PiMarkdown,
  truncateToWidth,
  visibleWidth,
  type TUI,
  type TuiMouseEvent,
  type TuiMouseEventResult,
} from '@moonshot-ai/pi-tui';
import {
  AnsiComponentElement,
  Box,
  DOM_ELEMENT,
  type DomComponent,
  renderElementToAnsiLines,
  spansFromAnsi,
  TextBlock,
} from '@moonshot-ai/pi-tui/dom';

import { t } from '#/i18n';
import { ButtonComponent } from '#/tui/components/chrome/button';
import { renderHeaderContent } from '#/tui/components/messages/truncated-header-line';
import { MESSAGE_INDENT, THINKING_PREVIEW_LINES } from '#/tui/constant/rendering';
import { STATUS_BULLET } from '#/tui/constant/symbols';
import { currentTheme } from '#/tui/theme';
import { createMarkdownTheme } from '#/tui/theme/pi-tui-theme';
import type { Elapsed } from '#/tui/types';
import { createMarkdownOptions } from '#/tui/utils/markdown-options';
import { isWhitespaceCode, renderMessageLines, setBoxChildren } from '#/tui/utils/message-lines';
import { isRenderCacheEnabled, WidthRenderCache } from '#/tui/utils/render-cache';
import { elapsedSuffix, shownSeconds, TitleSweep } from './running-title';

const FINALIZED_FOLD_HINT_ROWS = 1;

export type ThinkingRenderMode = 'live' | 'finalized';

export type FinishedThinkingForm =
  | { readonly kind: 'standalone' }
  | { readonly kind: 'opened'; readonly title: string };

export class ThinkingComponent implements DomComponent {
  /** When this block started; group rows and the live title timer count from here. */
  readonly startedAtMs = Date.now();

  private text: string;
  private showMarker: boolean;
  private mode: ThinkingRenderMode;
  private finishedForm: FinishedThinkingForm = { kind: 'standalone' };
  private expanded = false;
  private shownWidth = 80;
  private readonly ui: TUI | undefined;
  private readonly sweep = new TitleSweep();
  private frameRequest: number | undefined;
  private disposed = false;
  private standaloneRendered = false;
  private elementRequested = false;
  private elementEverConnected = false;
  private shownAnimation: string | undefined;
  private elapsed: Elapsed | undefined;
  private projectionVersion = 0;
  private liveTitle = '';
  private onToggle: (() => void) | undefined;
  private readonly headerButton: ButtonComponent;

  private readonly element = new Box();
  private readonly fullBox = new Box();
  private readonly headerBox = new Box();
  private readonly bodyRow = new Box();
  private readonly markerBlock = new TextBlock();
  private readonly bodyBlock = new TextBlock();
  private readonly foldedBox = new Box();
  private styledBodySource: string | undefined;
  private styledBodyWidth = 0;
  private markerBulletShown: boolean | undefined;
  private bodyRestyle = true;
  private fullBoxDirty = true;

  private detailRoot: Box | undefined;
  private detailTextBlock: TextBlock | undefined;
  private detailEmptyRow: Box | undefined;
  private styledDetailSource: string | undefined;
  private styledDetailWidth = 0;
  private detailShownWidth = 80;
  private detailRestyle = false;

  private trimmedCache: { raw: string; trimmed: string } | undefined;
  private wrappedCache: { width: number; source: string; styled: boolean; lines: string[] } | undefined;
  private liveTailCache: { width: number; source: string; lines: string[] } | undefined;
  private readonly renderCache = new WidthRenderCache();
  private rowDetailCache: { width: number; lines: string[] } | undefined;

  constructor(
    text: string,
    showMarker: boolean = true,
    mode: ThinkingRenderMode = 'finalized',
    ui?: TUI,
  ) {
    this.text = blankAsEmpty(text);
    this.showMarker = showMarker;
    this.mode = mode;
    this.ui = ui;
    this.elapsed = mode === 'live' ? undefined : { known: false };
    this.headerButton = new ButtonComponent(
      () => this.liveTitle,
      () => this.onToggle?.(),
    );

    this.element.style.paddingTop = 1;
    this.headerBox.style.userSelect = 'none';
    this.headerBox.append(
      new AnsiComponentElement({
        render: (width) => [this.renderHeaderLine(width)],
        invalidate: () => {},
      }),
    );

    Object.assign(this.markerBlock.style, {
      width: MESSAGE_INDENT.length,
      flexShrink: 0,
      userSelect: 'none',
    });
    const content = new Box();
    Object.assign(content.style, { flexGrow: 1, flexBasis: 0 });
    content.append(this.bodyBlock);
    this.bodyRow.style.flexDirection = 'row';
    this.bodyRow.append(this.markerBlock, content);

    this.foldedBox.style.userSelect = 'none';
    this.foldedBox.append(
      new AnsiComponentElement({
        render: (width) => this.renderFoldedLines(width),
        invalidate: () => {},
      }),
    );

    if (mode === 'live') {
      this.sweep.start(performance.now(), true);
      this.scheduleFrame();
    }
  }

  setToggleHandler(handler: (() => void) | undefined): void {
    this.onToggle = handler;
  }

  handleMouse(event: TuiMouseEvent): TuiMouseEventResult | undefined {
    if (this.mode !== 'live' || this.onToggle === undefined) return undefined;
    if (event.y !== 1) return undefined;
    return this.headerButton.handleMouse({ ...event, y: 0, height: 1 });
  }

  private markRenderDirty(): void {
    this.renderCache.clear();
    this.rowDetailCache = undefined;
  }

  invalidate(): void {
    this.markRenderDirty();
    this.wrappedCache = undefined;
    this.liveTailCache = undefined;
    this.bodyRestyle = true;
    this.detailRestyle = true;
    this.fullBoxDirty = true;
    this.syncActiveViews();
  }

  setText(text: string): void {
    const shown = blankAsEmpty(text);
    if (this.text === shown) return;
    this.text = shown;
    this.markRenderDirty();
    this.wrappedCache = undefined;
    this.liveTailCache = undefined;
    this.fullBoxDirty = true;
    this.syncActiveViews();
  }

  finalize(elapsed: Elapsed = { known: false }): void {
    this.elapsed = elapsed;
    this.projectionVersion += 1;
    this.mode = 'finalized';
    this.markRenderDirty();
    this.wrappedCache = undefined;
    this.liveTailCache = undefined;
    this.fullBoxDirty = true;
    this.detailRestyle = true;
    if (hasMarkdownSyntax(this.text)) this.bodyRestyle = true;
    this.stopFrames();
    this.syncActiveViews();
  }

  get thinkingElapsed(): Elapsed | undefined {
    return this.elapsed;
  }

  get transcriptProjectionVersion(): number {
    return this.projectionVersion;
  }

  dispose(): void {
    this.disposed = true;
    this.stopFrames();
  }

  setExpanded(expanded: boolean): void {
    if (this.expanded === expanded) return;
    this.expanded = expanded;
    this.markRenderDirty();
    this.syncActiveViews();
  }

  setFinishedForm(form: FinishedThinkingForm): void {
    if (sameFinishedForm(this.finishedForm, form)) return;
    this.finishedForm = form;
    this.markRenderDirty();
    this.fullBoxDirty = true;
    this.syncActiveViews();
  }

  hasHiddenContent(): boolean {
    return this.hidesLinesAt(this.shownWidth);
  }

  isExpanded(): boolean {
    return this.expanded;
  }

  omitsExpandHint(): boolean {
    return true;
  }

  setLayoutWidth(width: number): void {
    const next = Math.max(1, width);
    if (next === this.shownWidth) return;
    this.shownWidth = next;
    if (this.isElementActive()) {
      this.syncTreeChildren();
    }
  }

  setDetailLayoutWidth(width: number): void {
    const next = Math.max(1, width);
    if (next === this.detailShownWidth) return;
    this.detailShownWidth = next;
    if (this.detailRoot !== undefined) this.syncDetailElement();
  }

  rowDetailElement(): Box {
    if (this.detailRoot === undefined) {
      this.detailRoot = new Box();
      this.detailTextBlock = new TextBlock();
      const empty = new Box();
      empty.style.height = 1;
      this.detailEmptyRow = empty;
    }
    this.syncDetailElement();
    return this.detailRoot;
  }

  [DOM_ELEMENT](): Box {
    this.elementRequested = true;
    if (this.element.isConnected) this.elementEverConnected = true;
    this.syncTreeChildren();
    if (this.mode === 'live') {
      this.scheduleFrame();
    }
    return this.element;
  }

  render(width: number): string[] {
    if (width > 0) this.shownWidth = width;
    if (this.mode === 'live') {
      this.standaloneRendered = true;
      this.scheduleFrame();
    }
    return this.renderCache.render(width, (safeWidth) => [
      '',
      ...renderMessageLines(this.formAt(safeWidth), safeWidth, MESSAGE_INDENT.length),
    ]);
  }

  renderRowDetail(width: number): string[] {
    if (isRenderCacheEnabled() && this.rowDetailCache?.width === width) {
      return this.rowDetailCache.lines;
    }
    const contentWidth = Math.max(1, width - MESSAGE_INDENT.length);
    const lines =
      this.text.length > 0 ? this.wrappedLinesAt(contentWidth, this.text) : [''];
    const rendered = lines.map((line) => MESSAGE_INDENT + line);
    this.rowDetailCache = { width, lines: rendered };
    return rendered;
  }

  private bodySource(): string {
    if (this.mode !== 'live' && this.finishedForm.kind !== 'opened') {
      return this.text;
    }
    if (this.trimmedCache?.raw === this.text) {
      return this.trimmedCache.trimmed;
    }
    const trimmed = trimTrailingBlankLines(this.text);
    this.trimmedCache = { raw: this.text, trimmed };
    return trimmed;
  }

  private isElementActive(): boolean {
    if (this.element.isConnected) this.elementEverConnected = true;
    return this.elementRequested && (this.element.isConnected || !this.elementEverConnected);
  }

  private syncActiveViews(): void {
    if (this.isElementActive()) {
      this.syncTreeChildren();
    }
    if (this.detailRoot !== undefined && (this.expanded || this.detailRoot.isConnected)) {
      this.syncDetailElement();
    }
  }

  private ensureFullBoxSynced(): Box {
    const showBullet =
      this.mode === 'finalized' && this.finishedForm.kind === 'standalone' && this.showMarker;
    if (this.bodyRestyle || this.markerBulletShown !== showBullet) {
      this.markerBulletShown = showBullet;
      this.markerBlock.replaceChildren(
        ...(showBullet ? spansFromAnsi(currentTheme.fg('textDim', STATUS_BULLET)) : [MESSAGE_INDENT]),
      );
    }

    const source = this.bodySource();
    const contentWidth = Math.max(1, this.shownWidth - MESSAGE_INDENT.length);
    if (
      this.bodyRestyle ||
      this.styledBodySource !== source ||
      (this.styledBodyWidth !== this.shownWidth && hasMarkdownSyntax(source))
    ) {
      this.styledBodySource = source;
      this.styledBodyWidth = this.shownWidth;
      const formatted = source.length > 0 ? this.formattedSource(contentWidth, source) : '';
      this.bodyBlock.replaceChildren(...(formatted.length > 0 ? spansFromAnsi(formatted) : []));
    }
    this.bodyRestyle = false;

    if (this.fullBoxDirty) {
      this.fullBoxDirty = false;
      const hasHeader = this.mode === 'live' || this.finishedForm.kind === 'opened';
      setBoxChildren(
        this.fullBox,
        hasHeader ? (source.length > 0 ? [this.headerBox, this.bodyRow] : [this.headerBox]) : [this.bodyRow],
      );
    }
    return this.fullBox;
  }

  private syncDetailElement(): void {
    const root = this.detailRoot;
    const block = this.detailTextBlock;
    const empty = this.detailEmptyRow;
    if (root === undefined || block === undefined || empty === undefined) return;
    if (
      !this.detailRestyle &&
      this.styledDetailSource === this.text &&
      this.styledDetailWidth === this.detailShownWidth
    ) {
      return;
    }
    this.detailRestyle = false;
    this.styledDetailSource = this.text;
    this.styledDetailWidth = this.detailShownWidth;
    if (this.text.length > 0) {
      const contentWidth = Math.max(1, this.detailShownWidth - MESSAGE_INDENT.length);
      const formatted = this.formattedSource(contentWidth, this.text);
      block.replaceChildren(...(formatted.length > 0 ? spansFromAnsi(formatted) : []));
      setBoxChildren(root, [block]);
    } else {
      block.replaceChildren();
      setBoxChildren(root, [empty]);
    }
  }

  private syncTreeChildren(): void {
    setBoxChildren(this.element, [this.formAt(this.shownWidth)]);
  }

  private formAt(width: number): Box {
    return !this.expanded && this.hidesLinesAt(width) ? this.foldedBox : this.ensureFullBoxSynced();
  }

  private hidesLinesAt(width: number): boolean {
    if (this.mode === 'finalized' && this.finishedForm.kind === 'opened') return false;
    const threshold =
      this.mode === 'live'
        ? THINKING_PREVIEW_LINES
        : THINKING_PREVIEW_LINES + FINALIZED_FOLD_HINT_ROWS;
    const source = this.bodySource();
    if (source.length === 0) return false;
    if (hasMoreHardLinesThan(source, threshold)) return true;
    const contentWidth = Math.max(1, width - MESSAGE_INDENT.length);
    const initialBudget = (threshold + 2) * contentWidth * 2;
    for (let limit = initialBudget; limit < source.length; limit *= 4) {
      const probe = sliceSafePrefix(source, limit);
      if (renderWrappedLines(contentWidth, probe, false).length >= threshold + 2) {
        return true;
      }
    }
    return this.wrappedLinesAt(contentWidth, source).length > threshold;
  }

  private wrappedLinesAt(contentWidth: number, source: string, styled = true): string[] {
    if (source.length === 0) return [];
    const cached = this.wrappedCache;
    if (
      cached !== undefined &&
      cached.width === contentWidth &&
      cached.source === source &&
      cached.styled === styled
    ) {
      return cached.lines;
    }
    const lines = renderWrappedLines(
      contentWidth,
      styled ? this.formattedSource(contentWidth, source) : source,
      styled,
    );
    this.wrappedCache = { width: contentWidth, source, styled, lines };
    return lines;
  }

  private liveTailWrappedLinesAt(contentWidth: number, source: string): string[] {
    if (source.length === 0) return [];
    const tailSource = tailHardLines(source, THINKING_PREVIEW_LINES);
    const cached = this.liveTailCache;
    if (cached !== undefined && cached.width === contentWidth && cached.source === tailSource) {
      return cached.lines;
    }
    const lines = renderWrappedLines(contentWidth, this.styled(tailSource), true);
    this.liveTailCache = { width: contentWidth, source: tailSource, lines };
    return lines;
  }

  private renderHeaderLine(width: number): string {
    if (this.mode === 'live') {
      this.scheduleFrame();
      this.liveTitle = this.buildLiveTitle();
      return this.headerButton.render(width)[0] ?? '';
    }
    if (this.finishedForm.kind === 'opened') {
      return openedTitle(this.finishedForm.title, width);
    }
    return '';
  }

  private renderFoldedLines(width: number): string[] {
    const contentWidth = Math.max(1, width - MESSAGE_INDENT.length);
    if (this.mode === 'live') {
      const streamed = this.liveTailWrappedLinesAt(contentWidth, this.bodySource());
      const visibleLines =
        streamed.length > THINKING_PREVIEW_LINES
          ? streamed.slice(streamed.length - THINKING_PREVIEW_LINES)
          : streamed;
      return [
        this.renderHeaderLine(width),
        ...visibleLines.map((line) => MESSAGE_INDENT + line),
      ];
    }

    const contentLines = this.text.length > 0 ? this.wrappedLinesAt(contentWidth, this.text) : [''];
    const truncated: string[] = [];
    const limit = Math.min(THINKING_PREVIEW_LINES, contentLines.length);
    for (let i = 0; i < limit; i++) {
      const prefix =
        i === 0 && this.showMarker ? currentTheme.fg('textDim', STATUS_BULLET) : MESSAGE_INDENT;
      truncated.push(prefix + contentLines[i]);
    }
    const remaining = contentLines.length - THINKING_PREVIEW_LINES;
    const hint = t('tui.messages.thinking.expandHint', { count: remaining });
    const indentWidth = Math.min(MESSAGE_INDENT.length, Math.max(0, width));
    const hintWidth = Math.max(0, width - indentWidth);
    truncated.push(
      ' '.repeat(indentWidth) + currentTheme.fg('textDim', truncateToWidth(hint, hintWidth, '…')),
    );
    return truncated;
  }

  private styled(text: string): string {
    return currentTheme.italic(currentTheme.fg('textDim', text));
  }

  private formattedSource(contentWidth: number, source: string): string {
    if (!hasMarkdownSyntax(source)) return this.styled(source);
    const markdown = new PiMarkdown(
      source,
      0,
      0,
      createMarkdownTheme({ transient: this.mode === 'live' }),
      { color: (value) => currentTheme.fg('textDim', value), italic: true },
      { ...createMarkdownOptions(), breaks: true },
    );
    const lines = markdown.render(contentWidth);
    return lines.length > 0 ? lines.join('\n') : '';
  }

  private buildLiveTitle(): string {
    const paint = this.sweep.painter();
    const label = t('tui.messages.thinking.liveTitle');
    return (
      paint(STATUS_BULLET, 0) +
      paint(label, visibleWidth(STATUS_BULLET)) +
      elapsedSuffix(this.startedAtMs, Date.now())
    );
  }

  private scheduleFrame(): void {
    if (this.disposed || this.mode !== 'live' || this.ui === undefined) return;
    this.frameRequest ??= this.ui.requestAnimationFrame(this.onFrame);
  }

  private readonly onFrame = (time: number): void => {
    this.frameRequest = undefined;
    if (this.disposed || this.mode !== 'live') return;
    if (!this.element.isConnected && !this.standaloneRendered) return;
    this.sweep.advance(
      time,
      visibleWidth(STATUS_BULLET) + visibleWidth(t('tui.messages.thinking.liveTitle')),
      true,
    );
    const shown = `${this.sweep.frameKey}|${String(shownSeconds(this.startedAtMs, Date.now()))}`;
    if (shown !== this.shownAnimation) {
      this.shownAnimation = shown;
      this.markRenderDirty();
      this.ui?.requestRender();
    }
    this.scheduleFrame();
  };

  private stopFrames(): void {
    if (this.frameRequest === undefined) return;
    this.ui?.cancelAnimationFrame(this.frameRequest);
    this.frameRequest = undefined;
  }
}

function renderWrappedLines(contentWidth: number, text: string, styled: boolean): string[] {
  const block = new TextBlock();
  block.append(...(styled ? spansFromAnsi(text) : [text]));
  return renderElementToAnsiLines(block, contentWidth);
}

function hasMoreHardLinesThan(text: string, threshold: number): boolean {
  let lines = 1;
  let searchFrom = 0;
  while (searchFrom < text.length) {
    const nl = text.indexOf('\n', searchFrom);
    if (nl < 0) return false;
    lines += 1;
    if (lines > threshold) return true;
    searchFrom = nl + 1;
  }
  return false;
}

function tailHardLines(source: string, maxHardLines: number): string {
  let pos = source.length;
  for (let count = 0; count < maxHardLines; count++) {
    if (pos <= 0) return source;
    const nl = source.lastIndexOf('\n', pos - 1);
    if (nl < 0) return source;
    pos = nl;
  }
  return source.slice(pos + 1);
}

function sliceSafePrefix(text: string, limit: number): string {
  if (limit >= text.length) return text;
  const lastCode = text.charCodeAt(limit - 1);
  const nextCode = text.charCodeAt(limit);
  const end =
    lastCode >= 0xd800 && lastCode <= 0xdbff && nextCode >= 0xdc00 && nextCode <= 0xdfff
      ? limit + 1
      : limit;
  return text.slice(0, end);
}

function blankAsEmpty(text: string): string {
  return /\S/.test(text) ? text : '';
}

function trimTrailingBlankLines(text: string): string {
  let lineBreakPos = text.length;
  let index = text.length - 1;
  while (index >= 0) {
    const code = text.charCodeAt(index);
    if (code === 10) {
      if (index > 0 && text.charCodeAt(index - 1) === 13) {
        lineBreakPos = index - 1;
        index -= 2;
      } else {
        lineBreakPos = index;
        index -= 1;
      }
      continue;
    }
    if (code === 13) {
      lineBreakPos = index;
      index -= 1;
      continue;
    }
    if (isWhitespaceCode(code)) {
      index -= 1;
      continue;
    }
    const trimmed = text.slice(0, lineBreakPos);
    return trimmed.indexOf('\r') >= 0 ? trimmed.replaceAll(/\r\n|\r/g, '\n') : trimmed;
  }
  return '';
}

function sameFinishedForm(left: FinishedThinkingForm, right: FinishedThinkingForm): boolean {
  if (left.kind === 'standalone' || right.kind === 'standalone') return left.kind === right.kind;
  return left.title === right.title;
}

function openedTitle(title: string, width: number): string {
  const dim = (text: string): string => currentTheme.fg('textDim', text);
  return renderHeaderContent({
    head: '  ',
    flex: { text: title, style: dim, keep: 'head' },
    tail: '',
  }, width);
}

const MARKDOWN_SYNTAX_RE =
  /`|\*\*|__|~~|\$(?!\s)[^$\n]+\$|\\\(|\\\[|\\begin\{|(?:^|\n)#{1,6}[ \t]|(?:^|\n)[ \t]{0,3}>[ \t]|(?:^|\n)[ \t]{0,3}(?:[-*+][ \t]|\d+\.[ \t])|(?:^|\n)[ \t]*(?:```|~~~)|(?:^|\n)[^\n]*\|[^\n]*\|/;

function hasMarkdownSyntax(source: string): boolean {
  return MARKDOWN_SYNTAX_RE.test(source);
}
