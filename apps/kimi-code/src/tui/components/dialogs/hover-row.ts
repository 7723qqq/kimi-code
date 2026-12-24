import { truncateToWidth, visibleWidth } from '@moonshot-ai/pi-tui';
import chalk from 'chalk';

import { SGR_SEQUENCE } from '#/tui/constant/terminal';

function bgReset(params: string): boolean {
  const codes = params.split(';');
  for (let i = 0; i < codes.length; i += 1) {
    const code = codes[i]!;
    if (code === '38' || code === '48' || code === '58') {
      const kind = codes[i + 1];
      i += kind === '5' ? 2 : kind === '2' ? 4 : 0;
      continue;
    }
    if (code === '' || code === '49' || Number(code) === 0) return true;
  }
  return false;
}

export function paintHoverRow(line: string, width: number, background: string): string {
  const clipped = truncateToWidth(line, width);
  const padding = ' '.repeat(Math.max(0, width - visibleWidth(clipped)));
  if (chalk.level === 0) return clipped + padding;
  const openBg = chalk.bgHex(background)('');
  const bgPrefix = /^\x1b\[[0-9;]*m/.exec(openBg)?.[0] ?? '';
  if (bgPrefix.length === 0) return chalk.bgHex(background)(clipped + padding);
  const painted = (clipped + padding).replaceAll(SGR_SEQUENCE, (seq: string, params: string) =>
    bgReset(params) ? `${seq}${bgPrefix}` : seq,
  );
  return `${bgPrefix}${painted}\x1b[49m`;
}
