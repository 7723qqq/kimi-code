/**
 * Theme class + global singleton.
 *
 * Components import `currentTheme` and call methods like
 * `currentTheme.fg('primary', text)` at render time.  When the user switches
 * themes we call `currentTheme.setPalette(newPalette, family)` — the same
 * singleton
 * instance stays alive, so every component (including already-rendered
 * transcript entries) sees the new colours on the next render frame.
 */

import chalk from 'chalk';

import { SGR_FAINT, SGR_NORMAL_INTENSITY, SGR_SEQUENCE } from '#/tui/constant/terminal';

import type { ColorPalette, ResolvedTheme } from './colors';
import { darkColors, lightColors } from './colors';
import { mixColors } from './color-mix';
import type { DiffStyle } from './diff-style';
import { deriveHoverBackground } from './hover-color';

export type ColorToken = keyof ColorPalette;

export type PointerLook = 'hovered' | 'pressed';

export const POINTER_TEXT_ALPHA: Readonly<Record<PointerLook, number>> = { hovered: 0.08, pressed: 0.14 };

export class Theme {
  private _palette: ColorPalette;
  private _resolved: ResolvedTheme;
  private _terminalBackground: string | undefined;
  private _diffStyle: DiffStyle = 'plain';

  constructor(palette: ColorPalette, resolved: ResolvedTheme = 'dark') {
    this._palette = palette;
    this._resolved = resolved;
  }

  get palette(): ColorPalette {
    return this._palette;
  }

  /** Whether the active palette belongs to the light built-in family. */
  get isLight(): boolean {
    return this._resolved === 'light';
  }

  get diffStyle(): DiffStyle {
    return this._diffStyle;
  }

  setDiffStyle(style: DiffStyle): void {
    this._diffStyle = style;
  }

  /**
   * Apply a palette together with the built-in family (`'dark' | 'light'`) it
   * was resolved from — the authoritative source for `isLight`.
   */
  setPalette(palette: ColorPalette, resolved?: ResolvedTheme): void {
    this._palette = palette;
    this._resolved =
      resolved ??
      (palette === darkColors ? 'dark' : palette === lightColors ? 'light' : this._resolved);
  }

  color(token: ColorToken): string {
    return this._palette[token];
  }

  /** The terminal's own background colour, once the OSC 11 query answered. */
  setTerminalBackground(background: string | undefined): void {
    this._terminalBackground = background;
  }

  /** The background colour to paint against: the reported one, else the palette family's. */
  terminalBackground(): string {
    return this._terminalBackground ?? (this.isLight ? '#FFFFFF' : '#000000');
  }

  /**
   * The background a hovered row is painted with: the terminal background
   * nudged until the foreground keeps its contrast. Until the terminal
   * answers OSC 11 the palette family's background is used, so hover stays
   * visible instead of disappearing entirely.
   */
  hoverBackground(): string | undefined {
    return this._terminalBackground === undefined
      ? mixColors(this.terminalBackground(), this.color('text'), POINTER_TEXT_ALPHA.hovered)
      : deriveHoverBackground(this._terminalBackground, this.color('textStrong'));
  }

  pointerBackground(look: PointerLook): string | undefined {
    return mixColors(this.terminalBackground(), this.color('text'), POINTER_TEXT_ALPHA[look]);
  }

  /* ── Foreground helpers ── */

  fg(token: ColorToken, text: string): string {
    return chalk.hex(this._palette[token])(text);
  }

  boldFg(token: ColorToken, text: string): string {
    return chalk.hex(this._palette[token]).bold(text);
  }

  dimFg(token: ColorToken, text: string): string {
    return chalk.hex(this._palette[token]).dim(text);
  }

  italicFg(token: ColorToken, text: string): string {
    return chalk.hex(this._palette[token]).italic(text);
  }

  underlineFg(token: ColorToken, text: string): string {
    return chalk.hex(this._palette[token]).underline(text);
  }

  strikethroughFg(token: ColorToken, text: string): string {
    return chalk.hex(this._palette[token]).strikethrough(text);
  }

  /* ── Background helpers ── */

  bg(token: ColorToken, text: string): string {
    return chalk.bgHex(this._palette[token])(text);
  }

  /* ── Standalone style helpers ── */

  bold(text: string): string {
    return chalk.bold(text);
  }

  dim(text: string): string {
    return chalk.dim(text);
  }

  italic(text: string): string {
    return chalk.italic(text);
  }

  underline(text: string): string {
    return chalk.underline(text);
  }

  strikethrough(text: string): string {
    return chalk.strikethrough(text);
  }

  /**
   * Fade an already styled line, keeping its hues: faint from start to end,
   * re-entered after every reset inside it that would end faint early.
   * Unlike `dim`, a bold segment inside cannot cut the fade short.
   */
  fade(text: string): string {
    if (chalk.level === 0 || text.length === 0) return text;
    const faded = text.replaceAll(SGR_SEQUENCE, (sequence: string, params: string) =>
      endsFaint(params) ? `${sequence}${SGR_FAINT}` : sequence,
    );
    return `${SGR_FAINT}${faded}${SGR_NORMAL_INTENSITY}`;
  }
}

/** Whether an SGR parameter list resets intensity; extended color arguments are skipped, not read as codes. */
function endsFaint(params: string): boolean {
  const codes = params.split(';');
  for (let index = 0; index < codes.length; index += 1) {
    const code = codes[index]!;
    if (code === '38' || code === '48' || code === '58') {
      const kind = codes[index + 1];
      index += kind === '5' ? 2 : kind === '2' ? 4 : 0;
      continue;
    }
    if (code === '' || code === '22' || Number(code) === 0) return true;
  }
  return false;
}

/** Global singleton.  Initialise with dark palette; switch via `setPalette`. */
export const currentTheme = new Theme(darkColors);
