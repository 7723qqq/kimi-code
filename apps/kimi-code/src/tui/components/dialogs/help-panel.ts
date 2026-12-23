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
  type TuiMouseDispatchResult,
  type TuiMouseEvent,
  type TuiMouseEventResult,
  truncateToWidth,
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
import { mouseDispatch, ScrollMouseRouter } from '#/tui/utils/mouse';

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

/** Rows the wheel moves per notch. */
const WHEEL_LINES = 3;

const SUBMIT_DESCRIPTION_KEYS: Readonly<Record<FollowUpDelivery, TranslationKey>> = {
  default: 'tui.dialogs.helpPanel.shortcuts.enterQueue',
  'steer-draft': 'tui.dialogs.helpPanel.shortcuts.enterSteer',
  queue: 'tui.dialogs.helpPanel.shortcuts.enterQueue',
};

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
  private scrollTop = 0;
  /** How far the view may scroll; the render pass clamps the scroll to it. */
  private maxScrollTop = 0;
  private readonly mouse = new ScrollMouseRouter((direction) =>
    this.scrollBy(direction * WHEEL_LINES),
  );

  constructor(opts: HelpPanelOptions) {
    super();
    this.opts = opts;
  }

  /** Move the view by `lines` rows; false when it is already at the end. */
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

  handleMouse(event: TuiMouseEvent): TuiMouseDispatchResult | undefined {
    const result = mouseDispatch(this, event, this.mouse.handleMouse(event));
    this.updateElements();
    return result;
  }

  render(width: number): string[] {
    const accent = (text: string) => currentTheme.fg('primary', text);
    const dim = (text: string) => currentTheme.fg('textDim', text);
    const muted = (text: string) => currentTheme.fg('textMuted', text);
    const kbdColor = (text: string) => currentTheme.fg('warning', text);
    const slashColor = (text: string) => currentTheme.fg('primary', text);

    const shortcuts = this.shortcuts();
    const kbdWidth = Math.max(8, ...shortcuts.map((s) => s.keys.length));
    const sortedCmds = this.sortedCommands();
    const cmdLabels = sortedCmds.map(commandLabel);
    const cmdWidth = Math.max(12, ...cmdLabels.map((l) => l.length));
    const lines: string[] = [
      accent('─'.repeat(width)),
      currentTheme.boldFg('primary', t('tui.dialogs.helpPanel.title')) +
        muted(t('tui.dialogs.helpPanel.cancelHint')),
      '',
      // Greeting
      `  ${dim(t('tui.dialogs.helpPanel.greeting'))}`,
      '',
      // Section: keyboard shortcuts
      `  ${currentTheme.bold(t('tui.dialogs.helpPanel.keyboardShortcuts'))}`,
      ...shortcuts.map((s) => {
        if (s.enabled === false) {
          const reason = s.disabledReason === undefined ? '' : ` (${s.disabledReason})`;
          return `    ${muted(s.keys.padEnd(kbdWidth))}  ${muted(`${s.description}${reason}`)}`;
        }
        return `    ${kbdColor(s.keys.padEnd(kbdWidth))}  ${dim(s.description)}`;
      }),
      '',
      // Section: slash commands
      `  ${currentTheme.bold(t('tui.dialogs.helpPanel.slashCommands'))}`,
      ...sortedCmds.map((cmd, i) => {
        const label = cmdLabels[i] ?? `/${cmd.name}`;
        return `    ${slashColor(label.padEnd(cmdWidth))}  ${dim(cmd.description)}`;
      }),
      '',
      accent('─'.repeat(width)),
    ];

    // Apply scroll windowing — keep the borders visible.
    const content = lines.slice(1, lines.length - 1);
    const maxVisible = this.maxVisible();
    this.maxScrollTop = Math.max(0, content.length - maxVisible);
    if (content.length > maxVisible) {
      this.scrollTop = Math.max(0, Math.min(this.scrollTop, content.length - maxVisible));
      const slice = content.slice(this.scrollTop, this.scrollTop + maxVisible);
      const from = this.scrollTop + 1;
      const to = this.scrollTop + slice.length;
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
    const kbdWidth = Math.max(8, ...shortcuts.map((s) => s.keys.length));
    const cmdWidth = Math.max(12, ...labels.map((l) => l.length));
    const title = singleLine('');
    title.append(span('help', { color: themeColor('primary'), bold: true }), ' ', span(CLOSE_HINT, { color: themeColor('textMuted') }));
    const content = new ScrollView();
    content.style.scrollbarWidth = 'none';
    content.append(
      indented(1, title),
      blankRow(),
      indented(2, singleLine(GREETING, { color: themeColor('textDim') })),
      blankRow(),
      indented(2, singleLine('Keyboard shortcuts', { bold: true })),
      ...shortcuts.map((s) => entryRow(s.keys, kbdWidth, 'warning', s.description)),
      blankRow(),
      indented(2, singleLine('Slash commands', { bold: true })),
      ...commands.map((command, index) => entryRow(labels[index]!, cmdWidth, 'primary', command.description)),
      blankRow(),
    );
    const scrollNote = singleLine('', { color: themeColor('textMuted') });
    const elements: HelpElements = { root: ruledFrame(), content, scrollRow: indented(1, scrollNote), scrollNote };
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
    this.scrollTop = scrolls ? Math.max(0, Math.min(this.scrollTop, rows - maxVisible)) : 0;
    elements.content.style.height = scrolls ? maxVisible : undefined;
    elements.content.scrollTop = this.scrollTop;
    elements.scrollRow.hidden = !scrolls;
    showText(
      elements.scrollNote,
      scrolls ? `showing ${String(this.scrollTop + 1)}-${String(this.scrollTop + maxVisible)} of ${String(rows)}` : '',
    );
  }
}

function commandLabel(command: HelpPanelCommand): string {
  const aliases = command.aliases.length > 0 ? ` (${command.aliases.map((a) => '/' + a).join(', ')})` : '';
  return `/${command.name}${aliases}`;
}

function entryRow(label: string, labelWidth: number, tone: ColorToken, description: string): Box {
  const row = new Box();
  Object.assign(row.style, { flexDirection: 'row', gap: 2, paddingLeft: 4 });
  row.append(
    singleLine(label, { color: themeColor(tone), width: labelWidth, flexShrink: 0 }),
    singleLine(description, { color: themeColor('textDim') }),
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
