import {
  Container,
  Input,
  Key,
  matchesKey,
  truncateToWidth,
  visibleWidth,
  type Focusable,
  type TuiMouseDispatchResult,
  type TuiMouseEvent,
  type TuiMouseEventResult,
} from '@moonshot-ai/pi-tui';

import { t } from '#/i18n';
import { currentTheme } from '#/tui/theme';
import { DialogMouse, inputPressAt, mouseDispatch, type InputFrame } from '#/tui/utils/mouse';

export type ApiKeyInputResult =
  | { readonly kind: 'ok'; readonly value: string }
  | { readonly kind: 'cancel' };

function maskInputLine(raw: string): string {
  const prefix = '> ';
  if (!raw.startsWith(prefix)) return raw;

  // Strip trailing padding spaces so they stay as spaces.
  let end = raw.length;
  while (end > prefix.length && raw[end - 1] === ' ') {
    end--;
  }
  const padding = raw.slice(end);
  const content = raw.slice(prefix.length, end);

  // Protect ANSI escape sequences (reverse-video cursor, IME marker, etc.)
  // while masking every other visible character.
  const parts = content.split(/(\u001B(?:\[[0-9;]*m|_pi:c\u0007))/);
  const maskedContent = parts
    .map((part, index) => {
      if (index % 2 === 1) return part; // ANSI sequence
      return part.replaceAll(/./g, '•');
    })
    .join('');

  return prefix + maskedContent + padding;
}

export class ApiKeyInputDialogComponent extends Container implements Focusable {
  focused = false;

  private readonly input = new Input();
  private readonly onDone: (result: ApiKeyInputResult) => void;
  private readonly title: string;
  private readonly subtitleLines: readonly string[];
  private readonly mask: boolean;
  private readonly emptyHint: string;
  private readonly trimValue: boolean;
  private readonly validate?: (value: string) => string | undefined;
  private done = false;
  private validationHint: string | undefined;
  /** Where the last render put the input line, in the dialog's own frame. */
  private inputFrame: InputFrame = { row: -1, column: 0 };
  private readonly mouse = new DialogMouse(() => this.focused);

  constructor(
    platformName: string,
    subtitleLines: readonly string[],
    onDone: (result: ApiKeyInputResult) => void,
    options?: {
      title?: string;
      mask?: boolean;
      emptyHint?: string;
      trimValue?: boolean;
      initialValue?: string;
      validate?: (value: string) => string | undefined;
    },
  ) {
    super();
    this.onDone = onDone;
    this.title = options?.title ?? t('tui.dialogs.apiKeyInput.title', { platform: platformName });
    this.subtitleLines = subtitleLines;
    this.mask = options?.mask ?? true;
    this.emptyHint = options?.emptyHint ?? t('tui.dialogs.apiKeyInput.emptyHint');
    this.trimValue = options?.trimValue ?? true;
    this.validate = options?.validate;
    if (options?.initialValue !== undefined) {
      this.input.setValue(options.initialValue);
      this.input.setCursor(options.initialValue.length);
    }
    this.input.onSubmit = (value) => {
      this.submit(value);
    };
  }

  handleInput(data: string): void {
    if (this.done) return;
    if (
      matchesKey(data, Key.escape) ||
      matchesKey(data, Key.ctrl('c')) ||
      matchesKey(data, Key.ctrl('d'))
    ) {
      this.cancel();
      return;
    }
    this.validationHint = undefined;
    this.input.handleInput(data);
  }

  override handleMouse(event: TuiMouseEvent): TuiMouseDispatchResult | undefined {
    return mouseDispatch(this, event, this.mouseEvent(event));
  }

  private mouseEvent(event: TuiMouseEvent): TuiMouseEventResult | undefined {
    if (this.done) return undefined;
    const handoff = this.mouse.handoff(event);
    if (handoff !== undefined) return handoff;
    return inputPressAt(this.input, event, this.inputFrame);
  }

  override invalidate(): void {
    super.invalidate();
    this.input.invalidate();
  }

  override render(width: number): string[] {
    this.input.focused = this.focused && !this.done;

    const safeWidth = Math.max(0, width);
    if (safeWidth <= 0) return [''];
    const innerWidth = Math.max(1, safeWidth - 4);
    const pad = '  ';

    const border = (s: string): string => currentTheme.fg('primary', s);
    const titleStyled = currentTheme.boldFg('textStrong', this.title);
    const subtitleSource = this.validationHint ? [this.validationHint] : this.subtitleLines;
    const subtitleLines = subtitleSource.map((line) =>
      truncateToWidth(currentTheme.fg('textDim', line), innerWidth, '…'),
    );
    const footerStyled = currentTheme.fg('textDim', t('tui.dialogs.apiKeyInput.footer'));

    const titleLine = truncateToWidth(titleStyled, innerWidth, '…');
    const footerLine = truncateToWidth(footerStyled, innerWidth, '…');
    const rawInputLine = this.input.render(innerWidth)[0] ?? '> ';
    const inputLine =
      this.mask && this.input.getValue() !== '' ? maskInputLine(rawInputLine) : rawInputLine;

    const contentLines: string[] = [titleLine, '', ...subtitleLines, '', inputLine, '', footerLine];
    const inputIndex = contentLines.indexOf(inputLine);

    if (safeWidth < 4) {
      this.inputFrame = { row: 1 + inputIndex, column: 0 };
      return ['', ...contentLines.map((line) => truncateToWidth(line, safeWidth, '…'))];
    }
    this.inputFrame = { row: 3 + inputIndex, column: 3 };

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

  private submit(value: string): void {
    if (this.done) return;
    const trimmed = value.trim();
    this.validationHint = trimmed.length === 0 ? this.emptyHint : this.validate?.(trimmed);
    if (this.validationHint !== undefined) return;
    this.done = true;
    this.onDone({ kind: 'ok', value: this.trimValue ? trimmed : value });
  }

  private cancel(): void {
    if (this.done) return;
    this.done = true;
    this.onDone({ kind: 'cancel' });
  }
}
