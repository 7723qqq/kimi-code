import { truncateToWidth, type Component } from '@moonshot-ai/pi-tui';

import { t } from '#/i18n';
import { Markdown } from '#/tui/components/markdown/markdown';
import { currentTheme } from '#/tui/theme';
import { createMarkdownTheme } from '#/tui/theme/pi-tui-theme';
import { createMarkdownOptions } from '#/tui/utils/markdown-options';

export function isMarkdownFilePath(path: string | undefined): boolean {
  return path !== undefined && /\.(md|markdown)$/i.test(path);
}

export function stripReadLineNumbers(output: string): string {
  return output
    .split('\n')
    .map((line) => {
      const match = /^\d+\t(.*)$/.exec(line);
      return match?.[1] ?? line;
    })
    .join('\n');
}

export class CappedMarkdownComponent implements Component {
  private readonly markdown: Markdown;
  private readonly maxLines: number;

  constructor(text: string, maxLines: number) {
    this.maxLines = maxLines;
    this.markdown = new Markdown(text, 2, 0, createMarkdownTheme(), undefined, createMarkdownOptions());
  }

  invalidate(): void {
    this.markdown.invalidate?.();
  }

  render(width: number): string[] {
    const lines = this.markdown.render(width);
    if (lines.length <= this.maxLines) return [...lines];
    const remaining = lines.length - this.maxLines;
    const hint = `  ${t('tui.statusMessages.truncatedMoreLinesExpandable', {
      remaining: String(remaining),
    })}`;
    return [
      ...lines.slice(0, this.maxLines),
      truncateToWidth(currentTheme.dim(hint), Math.max(1, width), '…'),
    ];
  }
}
