import type { Terminal } from '@moonshot-ai/pi-tui';

const ESC = '\u001B';
const BEL = '\u0007';

let originalBackground: string | undefined;
let appliedBackground: string | undefined;

function backgroundSequence(hex: string): string {
  const match = /^#([0-9a-fA-F]{2})([0-9a-fA-F]{2})([0-9a-fA-F]{2})$/.exec(hex);
  if (match === null) return '';
  const red = match[1];
  const green = match[2];
  const blue = match[3];
  if (red === undefined || green === undefined || blue === undefined) return '';
  const channel = (value: string): string => value.repeat(2).toLowerCase();
  return `${ESC}]11;rgb:${channel(red)}/${channel(green)}/${channel(blue)}${BEL}`;
}

export function rememberTerminalBackground(hex: string): void {
  originalBackground ??= hex;
}

export function applyTerminalBackground(
  terminal: Pick<Terminal, 'write'>,
  hex: string,
): void {
  if (originalBackground === undefined || appliedBackground === hex) return;
  const sequence = backgroundSequence(hex);
  if (sequence.length === 0) return;
  terminal.write(sequence);
  appliedBackground = hex;
}

export function restoreTerminalBackground(terminal: Pick<Terminal, 'write'>): void {
  const original = originalBackground;
  const applied = appliedBackground;
  resetTerminalBackgroundState();
  if (applied === undefined || original === undefined) return;
  const sequence = backgroundSequence(original);
  if (sequence.length > 0) terminal.write(sequence);
}

export function resetTerminalBackgroundState(): void {
  originalBackground = undefined;
  appliedBackground = undefined;
}
