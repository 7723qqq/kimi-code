/**
 * HelpPanel — modal `/help` display. Lists keyboard shortcuts, slash
 * commands (with aliases + descriptions) in colour-coded sections.
 *
 * Mirrors the container-replacement pattern used by SessionPicker /
 * ApprovalPanel: host mounts the panel into `editorContainer`, picks
 * it as the focused component, and tears it down on the `onClose`
 * callback (fired on Esc / Enter / q).
 */

import {
  matchesKey,
  Key,
  decodeKittyPrintable,
  type TuiMode,
  type TuiMouseEvent,
  type TuiMouseEventResult,
  truncateToWidth,
  visibleWidth,
} from '@moonshot-ai/pi-tui';
import { Box, ScrollView, TextBlock, themeColor } from '@moonshot-ai/pi-tui/dom';

import { t, type TranslationKey } from '#/i18n';
import {
  DEFAULT_FOLLOW_UP_BEHAVIOR,
  FOLLOW_UP_KEYMAP,
  type FollowUpBehavior,
  type FollowUpDelivery,
} from '#/tui/config';
import { currentTheme, type ColorToken } from '#/tui/theme';

import {
  blankRow,
  ElementDialog,
  indented,
  ruledFrame,
  showText,
  singleLine,
  span,
} from './dialog-elements';

export interface KeyboardShortcut {
  readonly keys: string;
  readonly description: string;
  /**
   * False when the shortcut is bound but its feature is switched off. The panel
   * renders the row dimmed with the reason, so the key is not advertised as
   * working when pressing it only produces an error.
   */
  readonly enabled?: boolean;
  readonly disabledReason?: string;
}

export interface HelpPanelCommand {
  readonly name: string;
  readonly aliases: readonly string[];
  readonly description: string;
}

const SUBMIT_DESCRIPTION_KEYS: Readonly<Record<FollowUpDelivery, TranslationKey>> = {
  default: 'tui.dialogs.helpPanel.shortcuts.enterQueue',
  'steer-draft': 'tui.dialogs.helpPanel.shortcuts.enterSteer',
  queue: 'tui.dialogs.helpPanel.shortcuts.enterQueue',
};

export function keyboardShortcuts(
  followUpBehavior: FollowUpBehavior,
  ctrlEnterRecognized: boolean,
  tuiMode: TuiMode = 'regular',
): readonly KeyboardShortcut[] {
  const submit = FOLLOW_UP_KEYMAP[followUpBehavior];
  return [
    { keys: 'Shift-Tab', description: t('tui.dialogs.helpPanel.shortcuts.shiftTab') },
    ...(tuiMode === 'fullscreen'
      ? [{ keys: 'Ctrl-F', description: t('tui.dialogs.helpPanel.shortcuts.ctrlF') }]
      : []),
    { keys: 'Ctrl-G', description: t('tui.dialogs.helpPanel.shortcuts.ctrlG') },
    { keys: 'Ctrl-O', description: t('tui.dialogs.helpPanel.shortcuts.ctrlO') },
    { keys: 'Ctrl-S', description: t('tui.dialogs.helpPanel.shortcuts.ctrlS') },
    { keys: 'Shift-Enter / Ctrl-J', description: t('tui.dialogs.helpPanel.shortcuts.shiftEnter') },
    { keys: 'Ctrl-C', description: t('tui.dialogs.helpPanel.shortcuts.ctrlC') },
    { keys: 'Ctrl-D', description: t('tui.dialogs.helpPanel.shortcuts.ctrlD') },
    { keys: 'Esc', description: t('tui.dialogs.helpPanel.shortcuts.esc') },
    { keys: '↑ / ↓', description: t('tui.dialogs.helpPanel.shortcuts.arrowUpDown') },
    { keys: 'Enter', description: t(SUBMIT_DESCRIPTION_KEYS[submit.enter]) },
    ...(ctrlEnterRecognized
      ? [
          {
            keys: 'Ctrl-Enter',
            description: t(SUBMIT_DESCRIPTION_KEYS[submit['mod-enter']]),
          },
        ]
      : []),
    { keys: 'Ctrl-Q', description: t(SUBMIT_DESCRIPTION_KEYS[submit['ctrl-q']]) },
  ];
}

/** Static list — keep in sync with the global editor bindings. */
export function getDefaultKeyboardShortcuts(options?: {
  readonly promptOptimizerEnabled?: boolean;
  readonly followUpBehavior?: FollowUpBehavior;
  readonly ctrlEnterRecognized?: boolean;
  readonly tuiMode?: TuiMode;
}): readonly KeyboardShortcut[] {
  const optimizerEnabled = options?.promptOptimizerEnabled !== false;
  const submit =
    FOLLOW_UP_KEYMAP[options?.followUpBehavior ?? DEFAULT_FOLLOW_UP_BEHAVIOR];
  return [
    { keys: 'Shift-Tab', description: t('tui.dialogs.helpPanel.shortcuts.shiftTab') },
    ...(options?.tuiMode === 'fullscreen'
      ? [{ keys: 'Ctrl-F', description: t('tui.dialogs.helpPanel.shortcuts.ctrlF') }]
      : []),
    { keys: 'Ctrl-G', description: t('tui.dialogs.helpPanel.shortcuts.ctrlG') },
    { keys: 'Ctrl-O', description: t('tui.dialogs.helpPanel.shortcuts.ctrlO') },
    { keys: 'Ctrl-T', description: t('tui.dialogs.helpPanel.shortcuts.ctrlT') },
    { keys: 'Ctrl-S', description: t('tui.dialogs.helpPanel.shortcuts.ctrlS') },
    {
      keys: 'Ctrl-P',
      description: t('tui.dialogs.helpPanel.shortcuts.ctrlP'),
      enabled: optimizerEnabled,
      disabledReason: optimizerEnabled
        ? undefined
        : t('tui.dialogs.helpPanel.shortcuts.ctrlPDisabled'),
    },
    { keys: 'Shift-Enter / Ctrl-J', description: t('tui.dialogs.helpPanel.shortcuts.shiftEnter') },
    { keys: 'Ctrl-C', description: t('tui.dialogs.helpPanel.shortcuts.ctrlC') },
    { keys: 'Ctrl-D', description: t('tui.dialogs.helpPanel.shortcuts.ctrlD') },
    { keys: 'Esc', description: t('tui.dialogs.helpPanel.shortcuts.esc') },
    { keys: '↑ / ↓', description: t('tui.dialogs.helpPanel.shortcuts.arrowUpDown') },
    { keys: 'Enter', description: t(SUBMIT_DESCRIPTION_KEYS[submit.enter]) },
    ...(options?.ctrlEnterRecognized === true
      ? [
          {
            keys: 'Ctrl-Enter',
            description: t(SUBMIT_DESCRIPTION_KEYS[submit['mod-enter']]),
          },
        ]
      : []),
    {
      keys: 'Ctrl-Q',
      description: t(SUBMIT_DESCRIPTION_KEYS[submit['ctrl-q']]),
    },
  ];
}

export interface HelpPanelOptions {
  readonly commands: readonly HelpPanelCommand[];
  readonly shortcuts?: readonly KeyboardShortcut[];
  readonly onClose: () => void;
  /** Terminal height — used to decide whether to show the hint tail. */
  readonly maxVisible?: number;
}

interface HelpElements {
  readonly root: Box;
  readonly content: ScrollView;
  readonly scrollRow: Box;
  readonly scrollNote: TextBlock;
}

export class HelpPanelComponent extends ElementDialog<HelpElements> {
  // The panel scrolls itself with PageUp/PageDown over its own rendered view.
  readonly ownsViewportKeys = true;
  readonly ownsViewportSearchKey = true;
  private readonly opts: HelpPanelOptions;
  declare handleMouse: (event: TuiMouseEvent) => TuiMouseEventResult | undefined;
  private scrollTop = 0;
  /** How far the view may scroll; the render pass clamps the scroll to it. */
  private maxScrollTop = 0;

  constructor(opts: HelpPanelOptions) {
    super();
    this.opts = opts;
    if (opts.shortcuts !== undefined && opts.shortcuts.length === 0) {
      this.handleMouse = (event) => {
        if (event.type !== 'wheel' || event.wheelDelta === undefined) return;
        if (event.wheelDelta === 0) return;
        return {
          handled: true,
          render: this.scrollBy((event.wheelDelta < 0 ? -1 : 1) * 3),
        };
      };
    }
  }

  private scrollBy(lines: number): boolean {
    const next = Math.max(0, Math.min(this.maxScrollTop, this.scrollTop + lines));
    if (next === this.scrollTop) return false;
    this.scrollTop = next;
    return true;
  }

  protected applyInput(data: string): void {
    const printable = decodeKittyPrintable(data) ?? data;
    if (
      matchesKey(data, Key.escape) ||
      matchesKey(data, Key.enter) ||
      printable === 'q' ||
      printable === 'Q'
    ) {
      this.opts.onClose();
      return;
    }
    if (matchesKey(data, Key.up)) {
      this.scrollTop = Math.max(0, this.scrollTop - 1);
      return;
    }
    if (matchesKey(data, Key.down)) {
      this.scrollTop += 1; // render clamps
      return;
    }
    if (matchesKey(data, Key.pageUp)) {
      this.scrollTop = Math.max(0, this.scrollTop - 10);
      return;
    }
    if (matchesKey(data, Key.pageDown)) {
      this.scrollTop += 10;
    }
  }

  render(width: number): string[] {
    const accent = (text: string) => currentTheme.fg('primary', text);
    const dim = (text: string) => currentTheme.fg('textDim', text);
    const muted = (text: string) => currentTheme.fg('textMuted', text);
    const kbdColor = (text: string) => currentTheme.fg('warning', text);
    const slashColor = (text: string) => currentTheme.fg('primary', text);

    const shortcuts = this.shortcuts();
    const kbdWidth = Math.max(8, ...shortcuts.map((s) => visibleWidth(s.keys)));
    const sortedCmds = this.sortedCommands();
    const cmdLabels = sortedCmds.map(commandLabel);
    const cmdWidth = Math.max(12, ...cmdLabels.map((l) => visibleWidth(l)));
    const headings = new Set<number>();
    const lines: string[] = [
      accent('─'.repeat(width)),
      currentTheme.boldFg('primary', ` ${t('tui.dialogs.helpPanel.title')} `) +
        muted(t('tui.dialogs.helpPanel.cancelHint')),
      '',
      // Greeting
      `  ${dim(t('tui.dialogs.helpPanel.greeting'))}`,
      '',
    ];
    headings.add(lines.length - 1);
    lines.push(`  ${currentTheme.bold(t('tui.dialogs.helpPanel.keyboardShortcuts'))}`);
    lines.push(
      ...shortcuts.map((s) => {
        const padded = padToWidth(s.keys, kbdWidth);
        if (s.enabled === false) {
          const reason = s.disabledReason === undefined ? '' : ` (${s.disabledReason})`;
          return `    ${muted(padded)}  ${muted(`${s.description}${reason}`)}`;
        }
        return `    ${kbdColor(padded)}  ${dim(s.description)}`;
      }),
    );
    lines.push('');
    headings.add(lines.length - 1);
    lines.push(`  ${currentTheme.bold(t('tui.dialogs.helpPanel.slashCommands'))}`);
    lines.push(
      ...sortedCmds.map((cmd, i) => {
        const label = padToWidth(cmdLabels[i] ?? `/${cmd.name}`, cmdWidth);
        return `    ${slashColor(label)}  ${dim(cmd.description)}`;
      }),
    );
    lines.push('');
    lines.push(accent('─'.repeat(width)));

    // Apply scroll windowing — keep the borders visible and never leave a
    // section heading alone on the last visible row.
    const content = lines.slice(1, lines.length - 1);
    const maxVisible = this.maxVisible();
    this.maxScrollTop = Math.max(0, content.length - maxVisible);
    if (content.length > maxVisible) {
      let top = Math.max(0, Math.min(this.scrollTop, content.length - maxVisible));
      const lastIndex = top + maxVisible - 1;
      if (headings.has(lastIndex) && lastIndex + 1 < content.length) {
        top = Math.min(content.length - maxVisible, top + 1);
      }
      this.scrollTop = top;
      const slice = content.slice(top, top + maxVisible);
      const from = top + 1;
      const to = top + slice.length;
      const scrollInfo = muted(
        t('tui.dialogs.helpPanel.showing', { from, to, total: content.length }),
      );
      return [lines[0] ?? '', ...slice, scrollInfo, lines.at(-1) ?? ''].map((line) =>
        truncateToWidth(line, width),
      );
    }
    this.scrollTop = 0;
    return lines.map((line) => truncateToWidth(line, width));
  }

  private shortcuts(): readonly KeyboardShortcut[] {
    return this.opts.shortcuts ?? getDefaultKeyboardShortcuts();
  }

  private sortedCommands(): HelpPanelCommand[] {
    return [...this.opts.commands].toSorted(compareSlashCommandsForDisplay);
  }

  private maxVisible(): number {
    return Math.max(5, this.opts.maxVisible ?? 24);
  }

  private contentRows(): number {
    return 8 + this.shortcuts().length + this.opts.commands.length;
  }

  private scrolls(): boolean {
    return this.contentRows() > this.maxVisible();
  }

  protected createElements(): HelpElements {
    const shortcuts = this.shortcuts();
    const commands = this.sortedCommands();
    const labels = commands.map(commandLabel);
    const kbdWidth = Math.max(8, ...shortcuts.map((s) => visibleWidth(s.keys)));
    const cmdWidth = Math.max(12, ...labels.map((l) => visibleWidth(l)));
    const title = singleLine('');
    title.append(
      span(`${t('tui.dialogs.helpPanel.title')} `, { color: themeColor('primary'), bold: true }),
      span(t('tui.dialogs.helpPanel.cancelHint'), { color: themeColor('textMuted') }),
    );
    const content = new ScrollView();
    content.style.scrollbarWidth = 'none';
    content.append(
      indented(1, title),
      blankRow(),
      indented(2, singleLine(t('tui.dialogs.helpPanel.greeting'), { color: themeColor('textDim') })),
      blankRow(),
      indented(2, singleLine(t('tui.dialogs.helpPanel.keyboardShortcuts'), { bold: true })),
      ...shortcuts.map((s) => {
        const disabled = s.enabled === false;
        const reason = disabled && s.disabledReason !== undefined ? ` (${s.disabledReason})` : '';
        return disabled
          ? entryRow(s.keys, kbdWidth, 'textMuted', `${s.description}${reason}`, 'textMuted')
          : entryRow(s.keys, kbdWidth, 'warning', s.description, 'textDim');
      }),
      blankRow(),
      indented(2, singleLine(t('tui.dialogs.helpPanel.slashCommands'), { bold: true })),
      ...commands.map((command, index) =>
        entryRow(
          labels[index]!,
          cmdWidth,
          'primary',
          command.description,
          'textDim',
        ),
      ),
      blankRow(),
    );
    const scrollNote = singleLine('', { color: themeColor('textMuted') });
    const elements: HelpElements = { root: ruledFrame(), content, scrollRow: indented(0, scrollNote), scrollNote };
    elements.root.addEventListener('wheel', (event) => {
      if (!this.scrolls()) return;
      event.preventDefault();
      if (event.deltaY === 0) return;
      this.scrollTop += event.deltaY;
      this.updateElements();
    });
    elements.root.append(content, elements.scrollRow);
    return elements;
  }

  protected syncElements(elements: HelpElements): void {
    const rows = this.contentRows();
    const maxVisible = this.maxVisible();
    const scrolls = this.scrolls();
    this.maxScrollTop = Math.max(0, rows - maxVisible);
    let top = Math.max(0, Math.min(this.scrollTop, this.maxScrollTop));
    const lastIndex = top + maxVisible - 1;
    const headings = new Set<number>([4, 6 + this.shortcuts().length]);
    if (scrolls && headings.has(lastIndex) && lastIndex + 1 < rows) {
      top = Math.min(this.maxScrollTop, top + 1);
    }
    this.scrollTop = scrolls ? top : 0;
    elements.content.style.height = scrolls ? maxVisible : undefined;
    elements.content.scrollTop = this.scrollTop;
    elements.scrollRow.hidden = !scrolls;
    showText(
      elements.scrollNote,
      scrolls ? t('tui.dialogs.helpPanel.showing', { from: String(this.scrollTop + 1), to: String(this.scrollTop + maxVisible), total: String(rows) }) : '',
    );
  }
}

function commandLabel(command: HelpPanelCommand): string {
  const aliases = command.aliases.length > 0 ? ` (${command.aliases.map((a) => '/' + a).join(', ')})` : '';
  return `/${command.name}${aliases}`;
}

function padToWidth(text: string, width: number): string {
  return text + ' '.repeat(Math.max(0, width - visibleWidth(text)));
}

function entryRow(
  label: string,
  labelWidth: number,
  tone: ColorToken,
  description: string,
  descriptionTone: ColorToken = 'textDim',
): Box {
  const row = new Box();
  Object.assign(row.style, { flexDirection: 'row', gap: 2, paddingLeft: 4 });
  row.append(
    singleLine(label, { color: themeColor(tone), width: labelWidth, flexShrink: 0 }),
    singleLine(description, { color: themeColor(descriptionTone) }),
  );
  return row;
}

function compareSlashCommandsForDisplay(a: HelpPanelCommand, b: HelpPanelCommand): number {
  return (
    getSlashCommandDisplayGroup(a.name) - getSlashCommandDisplayGroup(b.name) ||
    a.name.localeCompare(b.name)
  );
}

function getSlashCommandDisplayGroup(name: string): number {
  return name.startsWith('skill:') ? 1 : 0;
}
