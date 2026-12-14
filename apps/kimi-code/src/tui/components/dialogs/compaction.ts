import { Container, Text, Spacer, type Component } from '@moonshot-ai/pi-tui';
import type { TUI } from '@moonshot-ai/pi-tui';

import { t } from '#/i18n';
import { Markdown } from '#/tui/components/markdown/markdown';
import { STATUS_BULLET } from '#/tui/constant/symbols';
import { currentTheme } from '#/tui/theme';
import { createMarkdownTheme } from '#/tui/theme/pi-tui-theme';
import { createMarkdownOptions, shouldRenderToolResultsAsMarkdown } from '#/tui/utils/markdown-options';

const BLINK_INTERVAL = 500;

export class CompactionComponent extends Container {
  private readonly ui: TUI | undefined;
  private readonly headerText: Text;
  private instructionText: Text | undefined;
  private readonly instruction: string | undefined;
  private readonly tip: string | undefined;
  private blinkOn = true;
  private blinkTimer: ReturnType<typeof setInterval> | null = null;
  private done = false;
  private canceled = false;
  private tokensBefore: number | undefined;
  private tokensAfter: number | undefined;
  private summary: string | undefined;
  private summaryText: Component | undefined;
  private expanded = false;

  constructor(ui?: TUI, instruction?: string, tip?: string) {
    super();
    this.ui = ui;
    this.instruction = instruction;
    this.tip = tip;

    this.addChild(new Spacer(1));
    this.headerText = new Text(this.buildHeader(), 0, 0);
    this.addChild(this.headerText);
    this.addInstructionChild();

    this.startBlink();
  }

  private addInstructionChild(): void {
    if (this.instruction !== undefined) {
      this.instructionText = new Text(currentTheme.dim(`  ${this.instruction}`), 0, 0);
      this.addChild(this.instructionText);
    }
  }

  private removeInstructionChild(): void {
    if (this.instructionText === undefined) return;
    const index = this.children.indexOf(this.instructionText);
    if (index !== -1) {
      this.children.splice(index, 1);
    }
    this.instructionText = undefined;
  }

  override invalidate(): void {
    this.headerText.setText(this.buildHeader());
    const expanded = this.expanded;
    this.removeInstructionChild();
    if (expanded) {
      this.removeSummaryChild();
    }
    this.addInstructionChild();
    if (expanded) {
      this.addSummaryChild();
    }
    super.invalidate();
  }

  markDone(tokensBefore?: number, tokensAfter?: number, summary?: string): void {
    if (this.done || this.canceled) return;
    this.done = true;
    this.tokensBefore = tokensBefore;
    this.tokensAfter = tokensAfter;
    this.summary = summary;
    this.stopBlink();
    this.headerText.setText(this.buildHeader());
    if (this.expanded) {
      this.addSummaryChild();
    }
    this.ui?.requestRender();
  }

  markCanceled(): void {
    if (this.done || this.canceled) return;
    this.canceled = true;
    this.stopBlink();
    this.headerText.setText(this.buildHeader());
    this.ui?.requestRender();
  }

  setExpanded(expanded: boolean): void {
    if (this.expanded === expanded) return;
    this.expanded = expanded;
    if (expanded) {
      this.addSummaryChild();
    } else {
      this.removeSummaryChild();
    }
    this.headerText.setText(this.buildHeader());
    this.ui?.requestRender();
  }

  hasHiddenContent(): boolean {
    return this.summary !== undefined && this.summary.length > 0;
  }

  isExpanded(): boolean {
    return this.expanded;
  }

  omitsExpandHint(): boolean {
    return true;
  }

  private addSummaryChild(): void {
    if (this.summaryText !== undefined || this.summary === undefined || this.summary.length === 0) {
      return;
    }
    if (shouldRenderToolResultsAsMarkdown()) {
      this.summaryText = new Markdown(
        this.summary,
        2,
        0,
        createMarkdownTheme(),
        undefined,
        createMarkdownOptions(),
      );
    } else {
      const indentedSummary = this.summary
        .split('\n')
        .map((line) => `  ${line}`)
        .join('\n');
      this.summaryText = new Text(currentTheme.dim(indentedSummary), 0, 0);
    }
    this.addChild(this.summaryText);
  }

  private removeSummaryChild(): void {
    if (this.summaryText === undefined) return;
    const index = this.children.indexOf(this.summaryText);
    if (index !== -1) {
      this.children.splice(index, 1);
    }
    this.summaryText = undefined;
  }

  dispose(): void {
    this.stopBlink();
  }

  private buildHeader(): string {
    if (this.done) {
      const bullet = currentTheme.fg('success', STATUS_BULLET);
      const label = currentTheme.boldFg('success', t('tui.dialogs.compaction.complete'));
      const detail =
        this.tokensBefore !== undefined && this.tokensAfter !== undefined
          ? currentTheme.dim(
              ` ${t('tui.dialogs.compaction.detailTokens', { before: this.tokensBefore, after: this.tokensAfter })}`,
            )
          : '';
      const shortcutHint =
        this.summary !== undefined && this.summary.length > 0
          ? currentTheme.dim(
              ` ${t('tui.dialogs.compaction.shortcutHint', { action: this.expanded ? t('tui.dialogs.compaction.hide') : t('tui.dialogs.compaction.show') })}`,
            )
          : '';
      return `${bullet}${label}${detail}${shortcutHint}`;
    }
    if (this.canceled) {
      const bullet = currentTheme.fg('warning', STATUS_BULLET);
      const label = currentTheme.boldFg('warning', t('tui.dialogs.compaction.cancelled'));
      return `${bullet}${label}`;
    }
    const bullet = this.blinkOn ? currentTheme.fg('text', STATUS_BULLET) : '  ';
    const label = currentTheme.boldFg('primary', t('tui.dialogs.compaction.compacting'));
    const tip = this.tip
      ? currentTheme.fg('textDim', t('tui.dialogs.compaction.tipPrefix', { tip: this.tip }))
      : '';
    return `${bullet}${label}${tip}`;
  }

  private startBlink(): void {
    this.blinkTimer = setInterval(() => {
      this.blinkOn = !this.blinkOn;
      this.headerText.setText(this.buildHeader());
      this.ui?.requestRender();
    }, BLINK_INTERVAL);
  }

  private stopBlink(): void {
    if (this.blinkTimer !== null) {
      clearInterval(this.blinkTimer);
      this.blinkTimer = null;
    }
  }
}
