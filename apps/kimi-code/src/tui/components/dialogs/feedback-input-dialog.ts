import { parseFeedbackContact } from '@moonshot-ai/kap-server/protocol/feedback-contact';
import {
  Container,
  Editor,
  FAKE_CURSOR_END,
  FAKE_CURSOR_START,
  Input,
  isKeyRelease,
  Key,
  matchesKey,
  truncateToWidth,
  visibleWidth,
  type Focusable,
  type TUI,
  type TuiMouseDispatchResult,
  type TuiMouseEvent,
} from '@moonshot-ai/pi-tui';

import { t } from '#/i18n';
import { normalizeCapsLockedCtrl } from '#/tui/components/editor/custom-editor';
import { currentTheme } from '#/tui/theme';
import { createEditorTheme } from '#/tui/theme/pi-tui-theme';
import { mouseDispatch } from '#/tui/utils/mouse';
import { focusOnUnfocusedMouse } from '#/tui/utils/mouse-hit-test';

export type FeedbackInputDialogResult =
  | { readonly kind: 'ok'; readonly value: string; readonly contact?: string }
  | { readonly kind: 'cancel' };

type FeedbackDialogField = 'content' | 'contact';

interface FeedbackEditorInternals {
  isOnLastVisualLine(): boolean;
}

const MIN_FIELD_LINES = 3;
const BLOCK_CURSOR = /\u001B\[7m(.*?)\u001B\[0m/u;

class FeedbackField extends Editor {
  public onArrowDownAtLastLine?: () => void;

  override render(width: number): string[] {
    const lines = super.render(width);
    if (this.focused) return lines;
    return lines.map((line) =>
      line
        .replace(BLOCK_CURSOR, '$1')
        .replaceAll(FAKE_CURSOR_START, '')
        .replaceAll(FAKE_CURSOR_END, ''),
    );
  }

  protected override renderTopBorder(width: number, hiddenLineCount: number): string {
    return hiddenLineCount > 0 ? super.renderTopBorder(width, hiddenLineCount) : '';
  }

  protected override renderBottomBorder(width: number, hiddenLineCount: number): string {
    return hiddenLineCount > 0 ? super.renderBottomBorder(width, hiddenLineCount) : '';
  }

  override handleInput(data: string): void {
    const internals = this as unknown as FeedbackEditorInternals;
    if (matchesKey(data, Key.down) && internals.isOnLastVisualLine()) {
      this.onArrowDownAtLastLine?.();
      return;
    }
    super.handleInput(data);
  }
}

function getTitle(): string {
  return t('tui.dialogs.feedbackInput.title');
}
function getSubtitleDefault(): string {
  return t('tui.dialogs.feedbackInput.subtitleDefault');
}
function getSubtitleEmpty(): string {
  return t('tui.dialogs.feedbackInput.subtitleEmpty');
}
function getContactLabel(): string {
  return t('tui.dialogs.feedbackInput.contactLabel');
}
function getContactPlaceholder(): string {
  return t('tui.dialogs.feedbackInput.contactPlaceholder');
}
function getContactInvalid(): string {
  return t('tui.dialogs.feedbackInput.contactInvalid');
}
function getFooterContentPrimary(): string {
  return t('tui.dialogs.feedbackInput.footerContentPrimary');
}
function getFooterContactPrimary(): string {
  return t('tui.dialogs.feedbackInput.footerContactPrimary');
}
function getFooterSecondary(): string {
  return t('tui.dialogs.feedbackInput.footerSecondary');
}

export class FeedbackInputDialogComponent extends Container implements Focusable {
  focused = false;

  private readonly input: FeedbackField;
  private readonly contactInput: Input;
  private readonly onDone: (result: FeedbackInputDialogResult) => void;
  private activeField: FeedbackDialogField = 'content';
  private done = false;
  private emptyHinted = false;
  private contactError: string | undefined;
  private pendingContent = '';
  private inputFrame = { row: -1, endRow: -1, column: 3 };
  private contactFrame = { row: -1, endRow: -1, column: 3, width: 1 };

  constructor(tui: TUI, onDone: (result: FeedbackInputDialogResult) => void) {
    super();
    this.onDone = onDone;
    this.input = new FeedbackField(tui, createEditorTheme(), { paddingX: 1 });
    this.input.onSubmit = (value) => {
      this.advanceToContact(value);
    };
    this.input.onChange = () => {
      this.emptyHinted = false;
      this.pendingContent = this.input.getExpandedText().trim();
    };
    this.input.onArrowDownAtLastLine = () => {
      this.captureContentDraft();
      this.activeField = 'contact';
    };
    this.contactInput = new Input({
      prompt: '',
      placeholder: getContactPlaceholder(),
      placeholderStyle: (text) => currentTheme.fg('textMuted', text),
    });
    this.contactInput.onSubmit = () => {
      this.submit(this.pendingContent);
    };
  }

  private captureContentDraft(): void {
    this.pendingContent = this.input.getExpandedText().trim();
  }

  handleInput(data: string): void {
    const key = normalizeCapsLockedCtrl(data);
    if (this.done || isKeyRelease(key)) return;
    if (
      matchesKey(key, Key.escape) ||
      matchesKey(key, Key.ctrl('c')) ||
      matchesKey(key, Key.ctrl('d'))
    ) {
      this.cancel();
      return;
    }
    if (matchesKey(key, Key.tab) || matchesKey(key, Key.shift('tab'))) {
      if (this.activeField === 'content') this.captureContentDraft();
      this.activeField = this.activeField === 'content' ? 'contact' : 'content';
      return;
    }
    if (this.activeField === 'contact') {
      if (matchesKey(key, Key.up)) {
        this.activeField = 'content';
        return;
      }
      if (matchesKey(key, Key.enter)) {
        this.submit(this.pendingContent);
        return;
      }
      const before = this.contactInput.getValue();
      this.contactInput.handleInput(key);
      if (this.contactInput.getValue() !== before) {
        this.contactError = undefined;
      }
      return;
    }
    this.input.handleInput(key);
  }

  override handleMouse(event: TuiMouseEvent): TuiMouseDispatchResult | undefined {
    if (this.done) return undefined;
    if (event.type === 'wheel' || event.type === 'move') return undefined;
    if (event.button !== 'left') return undefined;
    if (this.contactFrame.row >= 0 && event.y >= this.contactFrame.row && event.y < this.contactFrame.endRow) {
      const switched = this.activeField !== 'contact';
      if (switched) this.captureContentDraft();
      const wasFocused = this.focused;
      this.focused = true;
      this.activeField = 'contact';
      this.input.focused = false;
      this.contactInput.focused = true;
      let positioned = false;
      if (event.y === this.contactFrame.row + 1) {
        positioned =
          this.contactInput.handleMouse({
            ...event,
            type: 'press',
            x: Math.max(0, event.x - this.contactFrame.column),
            y: 0,
            width: this.contactFrame.width,
            height: 1,
          }) !== undefined;
      }
      return mouseDispatch(this, event, {
        handled: true,
        focus: true,
        render: switched || !wasFocused || positioned,
      });
    }
    if (this.inputFrame.row >= 0 && event.y >= this.inputFrame.row && event.y < this.inputFrame.endRow) {
      const wasFocused = this.focused;
      const switched = this.activeField !== 'content';
      if (!switched && wasFocused && event.type === 'press') return undefined;
      this.focused = true;
      this.activeField = 'content';
      this.input.focused = true;
      this.contactInput.focused = false;
      const result = this.input.handleMouse({
        ...event,
        type: event.type === 'press' ? 'click' : event.type,
        x: Math.max(0, event.x - this.inputFrame.column),
        y: event.y - this.inputFrame.row + 1,
      });
      if (result === undefined && event.type !== 'press' && event.type !== 'click') return undefined;
      return mouseDispatch(this, event, {
        handled: true,
        focus: true,
        render: switched || !wasFocused || result !== undefined,
        ...result,
      });
    }
    if (this.focused) return undefined;
    const result = focusOnUnfocusedMouse(event);
    if (result?.focus === true) this.focused = true;
    return mouseDispatch(this, event, result);
  }

  override invalidate(): void {
    super.invalidate();
    this.input.invalidate();
    this.contactInput.invalidate();
  }

  override render(width: number): string[] {
    const contentFocused = this.focused && !this.done && this.activeField === 'content';
    const contactFocused = this.focused && !this.done && this.activeField === 'contact';
    this.input.focused = contentFocused;
    this.contactInput.focused = contactFocused;

    const safeWidth = Math.max(0, width);
    if (safeWidth <= 0) return [''];
    const innerWidth = Math.max(1, safeWidth - 4);
    const pad = '  ';

    const border = (s: string): string => currentTheme.fg('primary', s);
    const titleStyled = currentTheme.boldFg('textStrong', getTitle());
    const subtitleText = this.emptyHinted ? getSubtitleEmpty() : getSubtitleDefault();
    const subtitleColor = this.emptyHinted ? 'error' : 'textDim';
    const subtitleStyled = currentTheme.fg(subtitleColor, subtitleText);
    const footerPrimary =
      this.activeField === 'contact' ? getFooterContactPrimary() : getFooterContentPrimary();
    const footerSecondary = getFooterSecondary();
    const footerJoined = `${footerPrimary} · ${footerSecondary}`;
    const footerLines =
      visibleWidth(footerJoined) <= innerWidth
        ? [truncateToWidth(currentTheme.fg('textDim', footerJoined), innerWidth, '…')]
        : [
            truncateToWidth(currentTheme.fg('textDim', footerPrimary), innerWidth, '…'),
            truncateToWidth(currentTheme.fg('textDim', footerSecondary), innerWidth, '…'),
          ];

    const titleLine = truncateToWidth(titleStyled, innerWidth, '…');
    const subtitleLine = truncateToWidth(subtitleStyled, innerWidth, '…');

    const rendered = this.input.render(Math.max(1, innerWidth - 2));
    const hasBorders = rendered.length >= 2;
    const body = hasBorders ? rendered.slice(1, -1) : [...rendered];
    while (body.length < MIN_FIELD_LINES) body.push('');
    const bodyLines = body.map((line) => truncateToWidth(line, innerWidth, '…'));

    const contactHeader = truncateToWidth(
      this.activeField === 'contact'
        ? currentTheme.boldFg('primary', getContactLabel())
        : currentTheme.fg('textDim', getContactLabel()),
      innerWidth,
      '…',
    );
    const contactLines = this.contactInput
      .render(Math.max(1, innerWidth))
      .map((line) => truncateToWidth(line, innerWidth, '…'));
    const contactErrorLine =
      this.contactError === undefined
        ? []
        : [truncateToWidth(currentTheme.fg('error', this.contactError), innerWidth, '…')];

    const bodyIndex = 4;
    const contactIndex = bodyIndex + bodyLines.length + 1;
    const contactEndIndex = contactIndex + 1 + contactLines.length + contactErrorLine.length;
    const contentLines: string[] = [
      titleLine,
      '',
      subtitleLine,
      '',
      ...bodyLines,
      '',
      contactHeader,
      ...contactLines,
      ...contactErrorLine,
      '',
      ...footerLines,
    ];

    if (safeWidth < 4) {
      this.inputFrame = { row: 1 + bodyIndex, endRow: 1 + bodyIndex + bodyLines.length, column: 0 };
      this.contactFrame = { row: 1 + contactIndex, endRow: 1 + contactEndIndex, column: 0, width: safeWidth };
      return ['', ...contentLines.map((line) => truncateToWidth(line, safeWidth, '…'))];
    }
    this.inputFrame = { row: 3 + bodyIndex, endRow: 3 + bodyIndex + bodyLines.length, column: 3 };
    this.contactFrame = { row: 3 + contactIndex, endRow: 3 + contactEndIndex, column: 3, width: innerWidth };

    const lines: string[] = [
      '',
      border('╭' + '─'.repeat(safeWidth - 2) + '╮'),
      border('│') + ' '.repeat(safeWidth - 2) + border('│'),
    ];

    for (const content of contentLines) {
      const vis = visibleWidth(content);
      const rightPad = Math.max(0, innerWidth - vis);
      lines.push(border('│') + pad + content + ' '.repeat(rightPad) + border('│'));
    }

    lines.push(border('│') + ' '.repeat(safeWidth - 2) + border('│'));
    lines.push(border('╰' + '─'.repeat(safeWidth - 2) + '╯'));
    lines.push('');

    return lines.map((line) => truncateToWidth(line, safeWidth, '…'));
  }

  private advanceToContact(value: string): void {
    if (this.done) return;
    this.input.setText(value);
    const trimmed = value.trim();
    if (trimmed.length === 0) {
      this.emptyHinted = true;
      this.activeField = 'content';
      return;
    }
    const parsedContact = parseFeedbackContact(this.contactInput.getValue());
    this.emptyHinted = false;
    this.pendingContent = trimmed;
    this.contactError = parsedContact.ok ? undefined : getContactInvalid();
    this.activeField = 'contact';
  }

  private submit(value: string): void {
    if (this.done) return;
    const trimmed = value.trim();
    if (trimmed.length === 0) {
      this.emptyHinted = true;
      this.activeField = 'content';
      return;
    }
    const parsedContact = parseFeedbackContact(this.contactInput.getValue());
    if (!parsedContact.ok) {
      this.contactError = getContactInvalid();
      this.activeField = 'contact';
      return;
    }
    this.done = true;
    this.onDone(
      parsedContact.value === undefined
        ? { kind: 'ok', value: trimmed }
        : { kind: 'ok', value: trimmed, contact: parsedContact.value },
    );
  }

  private cancel(): void {
    if (this.done) return;
    this.done = true;
    this.onDone({ kind: 'cancel' });
  }
}
