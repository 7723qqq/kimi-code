/**
 * Renders an assistant message using pi-tui Markdown.
 *
 * Displays a white bullet prefix with markdown content indented
 * to align after the bullet.
 */

import { Container, visibleWidth, type TuiMouseDispatchResult, type TuiMouseEvent } from '@moonshot-ai/pi-tui';
import { Box, DOM_ELEMENT, type DomComponent, spansFromAnsi, TextBlock } from '@moonshot-ai/pi-tui/dom';

import { Markdown } from '#/tui/components/markdown/markdown';
import { MESSAGE_INDENT } from '#/tui/constant/rendering';
import { STREAMING_MARKDOWN_TAIL_CHARS } from '#/tui/constant/streaming';
import { STATUS_BULLET } from '#/tui/constant/symbols';
import { currentTheme } from '#/tui/theme';
import { createMarkdownTheme } from '#/tui/theme/pi-tui-theme';
import { createMarkdownOptions } from '#/tui/utils/markdown-options';
import { renderMessageLines } from '#/tui/utils/message-lines';
import { markOsc133Zone } from '#/tui/utils/osc133';
import { WidthRenderCache } from '#/tui/utils/render-cache';

type AssistantMarkdownOptions = {
  transient?: boolean;
};

export class AssistantMessageComponent implements DomComponent {
  private contentContainer: Container;
  private markdown: Markdown | undefined;
  private markdownTransient = false;
  private lastText = '';
  private lastTransient = false;
  private showBullet: boolean;
  private projectionVersion = 0;
  private readonly element = new Box();
  private readonly marker = new TextBlock();
  private readonly content = new Box();

  private readonly renderCache = new WidthRenderCache();

  constructor(showBullet: boolean = true) {
    this.showBullet = showBullet;
    this.contentContainer = new Container();
    Object.assign(this.marker.style, { flexShrink: 0, userSelect: 'none' });
    Object.assign(this.content.style, { flexGrow: 1, flexBasis: 0 });
    Object.assign(this.element.style, { flexDirection: 'row', paddingTop: 1 });
    this.element.append(this.marker, this.content);
    this.element.hidden = true;
    this.styleMarker();
  }

  private markRenderDirty(): void {
    this.renderCache.clear();
  }

  private prefix(): string {
    return this.showBullet ? STATUS_BULLET : MESSAGE_INDENT;
  }

  private styleMarker(): void {
    this.marker.style.width = visibleWidth(this.prefix());
    this.marker.replaceChildren(
      ...(this.showBullet ? spansFromAnsi(currentTheme.fg('text', STATUS_BULLET)) : []),
    );
  }

  setShowBullet(show: boolean): void {
    if (this.showBullet === show) return;
    this.showBullet = show;
    this.markRenderDirty();
    this.styleMarker();
  }

  updateContent(text: string, opts?: AssistantMarkdownOptions): void {    const transient = opts?.transient === true;
    // While streaming (transient), render only a bounded tail so re-lexing +
    // re-wrapping the still-growing draft on the main thread stays O(tail)
    // per flush instead of O(full) — a large message otherwise blocks the
    // event loop (ESC/Ctrl+C and rendering both freeze). The final
    // non-transient pass renders the complete text.
    const displayText = (
      transient && text.length > STREAMING_MARKDOWN_TAIL_CHARS
        ? sliceStreamingTail(text, STREAMING_MARKDOWN_TAIL_CHARS)
        : text
    ).trim();

    if (displayText === this.lastText && transient === this.lastTransient) return;

    if ((this.lastText.length === 0) !== (displayText.length === 0)) {
      this.projectionVersion += 1;
    }
    this.lastText = displayText;
    this.lastTransient = transient;
    this.markRenderDirty();

    if (displayText.length === 0) {
      this.setMarkdown(undefined, false);
      return;
    }

    if (this.markdown === undefined) {
      this.setMarkdown(this.createMarkdown(displayText, transient), transient);
      return;
    }

    if (this.markdownTransient !== transient) {
      this.markdownTransient = transient;
      this.markdown.setTheme(createMarkdownTheme({ transient }));
    }
    this.markdown.setText(displayText);
  }

  private createMarkdown(text: string, transient: boolean): Markdown {
    return new Markdown(text, 0, 0, createMarkdownTheme({ transient }), undefined, {
      ...createMarkdownOptions(),
      copySource: true,
      onVisualStateChange: () => this.markRenderDirty(),
    });
  }

  private setMarkdown(markdown: Markdown | undefined, transient: boolean): void {
    this.markdown = markdown;
    this.markdownTransient = transient;
    this.contentContainer.clear();
    if (markdown !== undefined) this.contentContainer.addChild(markdown);
    this.content.replaceChildren(...(markdown === undefined ? [] : [markdown[DOM_ELEMENT]()]));
    this.element.hidden = markdown === undefined;
  }

  /** Bumped when the message appears or disappears, which changes how a projection treats it. */
  get transcriptProjectionVersion(): number {
    return this.projectionVersion;
  }

  /** Whether the message currently draws anything; an empty one stays transparent. */
  get hasVisibleContent(): boolean {
    return this.lastText.length > 0;
  }

  invalidate(): void {
    this.markRenderDirty();
    this.styleMarker();
    this.setMarkdown(
      this.lastText.length > 0 ? this.createMarkdown(this.lastText, this.lastTransient) : undefined,
      this.lastTransient,
    );
  }

  handleMouse(event: TuiMouseEvent): TuiMouseDispatchResult | undefined {
    if (this.element.isConnected || this.lastText.trim().length === 0) return undefined;

    const prefixWidth = visibleWidth(this.prefix());
    const contentWidth = Math.max(1, Math.max(0, event.width) - prefixWidth);
    const y = event.y - 1;
    if (y < 0) return undefined;

    const contentHeight = this.contentContainer.render(contentWidth).length;
    if (y >= contentHeight) return undefined;

    return this.contentContainer.handleMouse({
      ...event,
      x: event.x - prefixWidth,
      y,
      width: contentWidth,
      height: contentHeight,
    });
  }

  [DOM_ELEMENT](): Box {
    return this.element;
  }

  render(width: number): string[] {
    if (this.lastText.trim().length === 0) return [];
    return this.renderCache.render(width, (safeWidth) =>
      markOsc133Zone(renderMessageLines(this.element, safeWidth, visibleWidth(this.prefix()))),
    );
  }
}

function sliceStreamingTail(text: string, maxChars: number): string {
  let start = text.length - maxChars;
  if (start <= 0) return text;
  const code = text.charCodeAt(start);
  if (code >= 0xdc00 && code <= 0xdfff) start += 1;
  return text.slice(start);
}
