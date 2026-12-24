import type { TuiMouseEvent, TuiMouseEventResult } from '@moonshot-ai/pi-tui';
import { Box, Span, themeColor } from '@moonshot-ai/pi-tui/dom';

import {
  blankRow,
  choiceLine,
  ElementDialog,
  indented,
  indentedLine,
  PointerPressTracker,
  ruledFrame,
  showChoice,
  showSpinner,
  showText,
  singleLine,
  span,
  spinnerLine,
  type ChoiceLine,
  type SpinnerLine,
} from '#/tui/components/dialogs/dialog-elements';
import { focusOnUnfocusedMouse } from '#/tui/utils/mouse-hit-test';
import {
  resolveMigrationScope,
  runMigration as realRunMigration,
  type AnyChoice,
  type MigrationPlan,
  type MigrationPromptResult,
  type MigrationReport,
  type MigrationScope,
  type Prompt1Choice,
  type Prompt2Choice,
  type RunMigrationInput,
} from '@moonshot-ai/migration-legacy';
/**
 * MigrationScreenComponent — native pi-tui first-launch migration experience.
 *
 * A single mounted Container & Focusable that runs a 3-phase state machine:
 *   ask (2-step choice wizard) -> progress -> result
 *
 * Pure decision mapping (choices -> MigrationScope) is delegated to the
 * package's `resolveMigrationScope`. Rendering follows the `ChoicePicker`
 * conventions in `apps/kimi-code/src/tui/components/dialogs/choice-picker.ts`.
 *
 * This file implements the ask, progress, and result phases. `beginMigration`
 * drives the real runMigration flow (injectable for tests).
 */
import { matchesKey, Key, truncateToWidth } from '@moonshot-ai/pi-tui';
import chalk from 'chalk';

import { t } from '#/i18n';
import { currentTheme, type ColorToken } from '#/tui/theme';
import type { ColorPalette } from '#/tui/theme/colors';
import {
  SYSTEM_RENDER_CLOCK,
  type RenderClock,
  type RenderTimerHandle,
} from '#/utils/render-clock';

type Phase = 'ask1' | 'ask2' | 'progress' | 'result';

const SPINNER_FRAMES = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'] as const;

/** Spinner frame cadence — one full braille cycle every ~800ms. */
const SPINNER_INTERVAL_MS = 80;

function stepLabels(): ReadonlyArray<readonly [string, string]> {
  return [
    ['config', t('tui.migration.stepLabelConfig')],
    ['mcp', t('tui.migration.stepLabelMcp')],
    ['user-history', t('tui.migration.stepLabelReplHistory')],
    ['sessions', t('tui.migration.stepLabelSessions')],
  ];
}

export interface MigrationScreenOptions {
  readonly plan: MigrationPlan;
  readonly sourceHome: string;
  readonly targetHome: string;
  readonly colors?: ColorPalette;
  /** Called once the screen is finished; the host then restores the editor. */
  readonly onComplete: (result: MigrationScreenResult) => void;
  /** Triggers a re-render; the host wires this to `ui.requestRender()`. */
  readonly requestRender?: () => void;
  /** Injectable for tests; defaults to the package's runMigration. */
  readonly runMigration?: (input: RunMigrationInput) => Promise<MigrationReport>;
  /**
   * When true, the screen starts at the scope question and skips the
   * now/later/never gate — used by the explicit `kimi migrate` command, where
   * invoking the command is itself the decision to migrate.
   */
  readonly skipDecisionStep?: boolean;
  /** Timer source for the progress spinner; defaults to the system clock. */
  readonly clock?: Pick<RenderClock, 'setInterval' | 'clearInterval'>;
}

/** What the screen reports back to the host when finished. */
export interface MigrationScreenResult {
  readonly decision: 'now' | 'later' | 'never';
  /** Resolved migration scope; present only when decision === 'now'. */
  readonly scope?: MigrationScope;
  // present only when decision === 'now' and migration ran
  readonly migrated?: boolean;
}

interface StepDef {
  readonly title: string;
  readonly options: ReadonlyArray<{ readonly label: string; readonly value: AnyChoice }>;
}

type ScreenRow = { readonly text: string; readonly tone: ColorToken; readonly bold?: boolean } | undefined;

interface AskElements {
  readonly kind: 'ask';
  readonly options: readonly ChoiceLine[];
}

interface ProgressElements {
  readonly kind: 'progress';
  readonly counterRows: Box;
  readonly counter: SpinnerLine;
  readonly marks: ReadonlyMap<string, Span>;
}

interface ScreenElements {
  readonly root: Box;
  phase: Phase | undefined;
  body: AskElements | ProgressElements | undefined;
}

export class MigrationScreenComponent extends ElementDialog<ScreenElements> {
  private readonly opts: MigrationScreenOptions;
  private phase: Phase = 'ask1';
  private selectedIndex = 0;
  private readonly choices: AnyChoice[] = [];
  private progressDone = 0;
  private progressTotal = 0;
  private readonly stepStatus = new Map<string, 'pending' | 'done'>([
    ['config', 'pending'],
    ['mcp', 'pending'],
    ['user-history', 'pending'],
    ['sessions', 'pending'],
  ]);
  private spinnerFrame = 0;
  private spinnerTimer: RenderTimerHandle | undefined;
  private report: MigrationReport | undefined;
  private migrationFailed = false;
  private migrationFailureReason: string | undefined;
  private readonly shownAt = Date.now();
  private readonly press = new PointerPressTracker();

  constructor(opts: MigrationScreenOptions) {
    super();
    this.opts = opts;
    if (opts.skipDecisionStep === true) {
      // Explicit `kimi migrate`: the now/later/never gate is meaningless, so
      // start at the scope question with the decision already fixed to 'now'.
      this.phase = 'ask2';
      this.choices.push('now');
    }
  }

  /** Host calls this once runMigration resolves. */
  showResult(report: MigrationReport): void {
    this.report = report;
    this.phase = 'result';
    this.stopSpinner();
    this.rebuildElements();
  }

  /** Host calls this if runMigration threw. */
  showFailure(error?: unknown): void {
    this.migrationFailed = true;
    this.migrationFailureReason = formatMigrationFailureReason(error);
    this.phase = 'result';
    this.stopSpinner();
    this.rebuildElements();
  }

  /** Host calls this when migration starts. */
  enterProgress(): void {
    this.phase = 'progress';
    this.updateElements();
  }

  /** Host wires this to runMigration's onProgress (step-level messages). */
  reportStep(msg: string): void {
    // msg is like 'config done', 'mcp done', 'sessions done'
    const key = msg.replace(/ done$/, '');
    if (this.stepStatus.has(key)) this.stepStatus.set(key, 'done');
    this.updateElements();
  }

  /** Host wires this to runMigration's onSessionProgress. */
  reportSessionProgress(done: number, total: number): void {
    this.progressDone = done;
    this.progressTotal = total;
    this.updateElements();
  }

  // The braille spinner advances on its own timer so the progress screen stays
  // visibly alive even while a single step (e.g. session translation) runs for
  // a while without emitting progress events. Runs only for the progress
  // phase: started on entering it, stopped the moment it ends.
  private startSpinner(): void {
    this.stopSpinner();
    const clock = this.opts.clock ?? SYSTEM_RENDER_CLOCK;
    this.spinnerTimer = clock.setInterval(() => {
      this.spinnerFrame = (this.spinnerFrame + 1) % SPINNER_FRAMES.length;
      this.updateElements();
      this.opts.requestRender?.();
    }, SPINNER_INTERVAL_MS);
    // A decorative timer must never keep the process alive on its own.
    this.spinnerTimer.unref?.();
  }

  private stopSpinner(): void {
    if (this.spinnerTimer !== undefined) {
      (this.opts.clock ?? SYSTEM_RENDER_CLOCK).clearInterval(this.spinnerTimer);
      this.spinnerTimer = undefined;
    }
  }

  // test hooks (thin aliases so tests don't depend on host wiring)
  _testEnterProgress(): void {
    this.enterProgress();
  }
  _testUpdateStep(msg: string): void {
    this.reportStep(msg);
  }
  _testUpdateSessionProgress(done: number, total: number): void {
    this.reportSessionProgress(done, total);
  }
  _testShowResult(report: MigrationReport): void {
    this.showResult(report);
  }

  handleMouse(event: TuiMouseEvent): TuiMouseEventResult | undefined {
    if (this.elements?.root.isConnected === true && !this.focused) {
      return focusOnUnfocusedMouse(event);
    }
    return undefined;
  }

  protected applyInput(data: string): void {
    if (this.phase === 'ask1' || this.phase === 'ask2') {
      this.handleAskInput(data);
      return;
    }
    if (this.phase === 'result') {
      if (matchesKey(data, Key.enter)) {
        this.opts.onComplete({ decision: 'now', migrated: !this.migrationFailed });
      }
      return;
    }
    // progress phase: ignore input
  }

  private currentStep(): StepDef {
    return stepFor(this.phase, this.opts.plan);
  }

  private handleAskInput(data: string): void {
    const step = this.currentStep();
    if (matchesKey(data, Key.up)) {
      this.selectedIndex = Math.max(0, this.selectedIndex - 1);
      return;
    }
    if (matchesKey(data, Key.down)) {
      this.selectedIndex = Math.min(step.options.length - 1, this.selectedIndex + 1);
      return;
    }
    if (matchesKey(data, Key.escape)) {
      // Esc anywhere in ask == "later"
      this.opts.onComplete({ decision: 'later' });
      return;
    }
    if (matchesKey(data, Key.enter)) {
      const chosen = step.options[this.selectedIndex];
      if (chosen === undefined) return;
      this.advance(chosen.value);
      return;
    }
  }

  /** Apply a chosen value and move the state machine forward. */
  private advance(value: AnyChoice): void {
    this.choices.push(value);
    this.selectedIndex = 0;

    const result: MigrationPromptResult = resolveMigrationScope(this.choices);
    if (this.phase === 'ask1') {
      if (value === 'now') {
        this.phase = 'ask2';
        return;
      }
      // 'later' | 'never'
      this.opts.onComplete({ decision: value as 'later' | 'never' });
      return;
    }
    // ask2 — either choice resolves the full scope; run migration immediately.
    this.beginMigration(result);
  }

  /** Enter the progress phase and run the migration to completion. */
  private beginMigration(result: MigrationPromptResult): void {
    if (result.decision !== 'now' || result.scope === undefined) {
      this.opts.onComplete({ decision: 'later' });
      return;
    }
    this.enterProgress();
    this.startSpinner();
    this.opts.requestRender?.();
    const run = this.opts.runMigration ?? realRunMigration;
    void run({
      plan: this.opts.plan,
      scope: result.scope,
      source: this.opts.sourceHome,
      target: this.opts.targetHome,
      onProgress: (msg) => {
        this.reportStep(msg);
        this.opts.requestRender?.();
      },
      onSessionProgress: (done, total) => {
        this.reportSessionProgress(done, total);
        this.opts.requestRender?.();
      },
    }).then(
      (report) => {
        this.showResult(report);
        this.opts.requestRender?.();
      },
      (error) => {
        this.showFailure(error);
        this.opts.requestRender?.();
      },
    );
  }

  render(width: number): string[] {
    if (this.phase === 'ask1' || this.phase === 'ask2') {
      return this.renderAsk(width);
    }
    if (this.phase === 'progress') return this.renderProgress(width);
    return this.renderResult(width);
  }

  private renderResult(width: number): string[] {
    const colors = this.opts.colors ?? currentTheme.palette;
    const rule = chalk.hex(colors.primary)('─'.repeat(width));
    return [rule, ...this.resultRows().map((row) => paintRow(row, colors)), rule].map((l) =>
      truncateToWidth(l, width),
    );
  }

  private resultRows(): ScreenRow[] {
    if (this.migrationFailed) {
      return [
        { text: t('tui.migration.failed'), tone: 'error', bold: true },
        ...(this.migrationFailureReason === undefined
          ? []
          : [
              undefined,
              {
                text: t('tui.migration.reason', { reason: this.migrationFailureReason }),
                tone: 'text',
              } as const,
            ]),
        undefined,
        { text: t('tui.migration.retryHint'), tone: 'text' },
        undefined,
        { text: t('tui.migration.continueHint'), tone: 'textMuted' },
      ];
    }
    const r = this.report;
    const lines: ScreenRow[] = [
      { text: t('tui.migration.complete'), tone: 'primary', bold: true },
      undefined,
    ];
    if (r !== undefined) {
      const sum = r.summary;
      if (sum.sessions.sessionsMigrated > 0) {
        lines.push({
          text: t('tui.migration.sessionsMigrated', { count: String(sum.sessions.sessionsMigrated) }),
          tone: 'success',
        });
      }
      if (sum.plans.copied > 0) {
        lines.push({
          text: t('tui.migration.plansMigrated', { count: String(sum.plans.copied) }),
          tone: 'success',
        });
      }
      // Only claim a data class was migrated when the summary says it was —
      // a skipped/failed step (e.g. malformed config.toml) must not show ✓.
      const migratedKinds: string[] = [];
      if (sum.config.migrated) migratedKinds.push('config');
      if (sum.config.migratedHooks > 0) migratedKinds.push('hooks');
      if (sum.mcp.mergedServers.length > 0) migratedKinds.push('MCP');
      if (sum.userHistory.copied > 0) migratedKinds.push(t('tui.migration.stepLabelReplHistory'));
      if (sum.skills.copied > 0) migratedKinds.push('skills');
      if (migratedKinds.length > 0) {
        lines.push({
          text: t('tui.migration.kindsMigrated', { kinds: migratedKinds.join(' · ') }),
          tone: 'success',
        });
      }
      if (
        sum.sessions.sessionsMigrated === 0 &&
        sum.plans.copied === 0 &&
        migratedKinds.length === 0
      ) {
        lines.push({ text: t('tui.migration.skipped'), tone: 'textMuted' });
      }
      if (r.notices.detectedPlugins.length > 0) {
        lines.push({
          text: t('tui.migration.pluginsNotSupported', {
            count: String(r.notices.detectedPlugins.length),
          }),
          tone: 'warning',
        });
      }
      const notices = r.notices as MigrationReport['notices'] & {
        readonly plansCopiedNotice?: string | null;
      };
      if (notices.plansCopied !== null && notices.plansCopied !== undefined) {
        const { count, directory } = notices.plansCopied;
        lines.push({
          text: t(count === 1 ? 'tui.migration.plansCopied_one' : 'tui.migration.plansCopied_other', {
            count: String(count),
            path: directory,
          }),
          tone: 'textMuted',
        });
      } else if (
        typeof notices.plansCopiedNotice === 'string' &&
        notices.plansCopiedNotice.length > 0
      ) {
        lines.push({
          text: `  ⓘ ${notices.plansCopiedNotice}`,
          tone: 'textMuted',
        });
      }
      if (sum.config.droppedHooks > 0) {
        lines.push({
          text: t('tui.migration.hooksDropped', { count: String(sum.config.droppedHooks) }),
          tone: 'warning',
        });
      }
      if (sum.config.configConflicts.length > 0) {
        lines.push({
          text: t('tui.migration.configConflicts', {
            count: String(sum.config.configConflicts.length),
            keys: sum.config.configConflicts.join(' · '),
          }),
          tone: 'warning',
        });
      }
      if (sum.config.wroteSiblingDueToConflict) {
        lines.push({ text: t('tui.migration.configParseError'), tone: 'warning' });
        const sc = sum.config.siblingContents;
        const items: string[] = [];
        if (sc.providers.length > 0) {
          items.push(
            t(
              sc.providers.length === 1
                ? 'tui.migration.containsProviders_one'
                : 'tui.migration.containsProviders_other',
              { count: String(sc.providers.length) },
            ),
          );
        }
        if (sc.models.length > 0) {
          items.push(
            t(
              sc.models.length === 1
                ? 'tui.migration.containsModels_one'
                : 'tui.migration.containsModels_other',
              { count: String(sc.models.length) },
            ),
          );
        }
        if (sc.hooks > 0) {
          items.push(
            t(
              sc.hooks === 1
                ? 'tui.migration.containsHooks_one'
                : 'tui.migration.containsHooks_other',
              { count: String(sc.hooks) },
            ),
          );
        }
        if (items.length > 0) {
          lines.push({
            text: t('tui.migration.contains', {
              items: items.join(t('tui.migration.listSeparator')),
            }),
            tone: 'warning',
          });
        }
      }
      if (sum.config.wroteTuiSibling) {
        lines.push({ text: t('tui.migration.tuiConflict'), tone: 'warning' });
      }
      if (sum.mcp.wroteSiblingDueToConflict) {
        lines.push({ text: t('tui.migration.mcpUnreadable'), tone: 'warning' });
      }
      if (r.notices.mcpOauthServersRequiringReauth.length > 0) {
        lines.push({
          text: t('tui.migration.mcpNeedsAuth', {
            count: String(r.notices.mcpOauthServersRequiringReauth.length),
          }),
          tone: 'warning',
        });
      }
      if (sum.sessions.sessionsFailed.length > 0) {
        lines.push({
          text: t('tui.migration.sessionsFailed', {
            count: String(sum.sessions.sessionsFailed.length),
          }),
          tone: 'warning',
        });
      }
      if (sum.sessions.sessionsConflicts.length > 0) {
        lines.push({
          text: t('tui.migration.sessionsSkipped', {
            count: String(sum.sessions.sessionsConflicts.length),
          }),
          tone: 'warning',
        });
      }
      // Empty / user-cleared sessions carry no conversation — neutral info,
      // not a failure, so it is shown muted rather than as a ⚠ warning.
      if (sum.sessions.sessionsSkippedEmpty > 0) {
        lines.push({
          text: t('tui.migration.emptySessionsSkipped', {
            count: String(sum.sessions.sessionsSkippedEmpty),
          }),
          tone: 'textMuted',
        });
      }
      lines.push(undefined, {
        text: t('tui.migration.oldDataKept', { path: this.opts.sourceHome }),
        tone: 'textMuted',
      });
    }
    lines.push(undefined, { text: t('tui.migration.continueHint'), tone: 'textMuted' });
    return lines;
  }

  private renderProgress(width: number): string[] {
    const colors = this.opts.colors ?? currentTheme.palette;
    const spinner = SPINNER_FRAMES[this.spinnerFrame] ?? SPINNER_FRAMES[0];
    const lines: string[] = [
      chalk.hex(colors.primary)('─'.repeat(width)),
      chalk.hex(colors.primary).bold(t('tui.migration.progressTitle')),
      '',
    ];
    if (this.progressTotal > 0) {
      lines.push(
        chalk.hex(colors.accent)(`  ${spinner}  `) +
          chalk.hex(colors.text)(
            t('tui.migration.progressTranslating', {
              done: String(this.progressDone),
              total: String(this.progressTotal),
            }),
          ),
      );
      lines.push('');
    }
    for (const [key, label] of stepLabels()) {
      const status = this.stepStatus.get(key) ?? 'pending';
      const mark =
        status === 'done' ? chalk.hex(colors.success)('✓') : chalk.hex(colors.textDim)('◐');
      lines.push(`  ${mark} ${chalk.hex(colors.text)(label)}`);
    }
    lines.push('');
    lines.push(chalk.hex(colors.primary)('─'.repeat(width)));
    return lines.map((l) => truncateToWidth(l, width));
  }

  private renderAsk(width: number): string[] {
    const colors = this.opts.colors ?? currentTheme.palette;
    const step = this.currentStep();
    const lines: string[] = [
      chalk.hex(colors.primary)('─'.repeat(width)),
      chalk.hex(colors.primary).bold(t('tui.migration.title')),
      '',
    ];
    if (this.phase === 'ask1') {
      lines.push(chalk.hex(colors.text)(t('tui.migration.foundExisting')));
      lines.push(chalk.hex(colors.textMuted)(`   ${summarizePlan(this.opts.plan)}`));
      lines.push('');
    }
    lines.push(chalk.hex(colors.text)(` ${step.title}`));
    lines.push('');
    for (let i = 0; i < step.options.length; i++) {
      const opt = step.options[i]!;
      const isSel = i === this.selectedIndex;
      const pointer = isSel ? '❯' : ' ';
      const labelStyle = isSel ? chalk.hex(colors.primary).bold : chalk.hex(colors.text);
      lines.push(
        chalk.hex(isSel ? colors.primary : colors.textDim)(`  ${pointer} `) + labelStyle(opt.label),
      );
    }
    lines.push('');
    lines.push(chalk.hex(colors.textMuted)(` ${this.askHint()}`));
    lines.push(chalk.hex(colors.primary)('─'.repeat(width)));
    return lines.map((l) => truncateToWidth(l, width));
  }

  private askHint(): string {
    return t('tui.migration.navHintAsk', {
      action: this.opts.skipDecisionStep === true ? 'cancel' : 'later',
    }).trimStart();
  }

  protected createElements(): ScreenElements {
    const root = ruledFrame();
    this.press.watch(root);
    return { root, phase: undefined, body: undefined };
  }

  private rebuildElements(): void {
    if (this.elements !== undefined) this.elements.phase = undefined;
    this.updateElements();
  }

  protected syncElements(elements: ScreenElements): void {
    if (elements.phase !== this.phase) {
      elements.phase = this.phase;
      elements.body = this.buildPhase(elements.root);
    }
    const body = elements.body;
    if (body?.kind === 'ask') {
      body.options.forEach(({ pointer, label }, index) => {
        showChoice(pointer, label, index === this.selectedIndex);
      });
    } else if (body?.kind === 'progress') {
      body.counterRows.hidden = this.progressTotal <= 0;
      showSpinner(
        body.counter,
        SPINNER_FRAMES[this.spinnerFrame] ?? SPINNER_FRAMES[0],
        t('tui.migration.progressTranslating', {
          done: String(this.progressDone),
          total: String(this.progressTotal),
        }),
      );
      for (const [key, mark] of body.marks) {
        const done = this.stepStatus.get(key) === 'done';
        showText(mark, done ? '✓ ' : '◐ ');
        mark.style.color = themeColor(done ? 'success' : 'textDim');
      }
    }
  }

  private buildPhase(root: Box): AskElements | ProgressElements | undefined {
    if (this.phase === 'ask1' || this.phase === 'ask2') {
      const step = this.currentStep();
      const options = step.options.map((option, index) => {
        const row = choiceLine(option.label);
        this.press.bind(row.line, {
          active: () => this.focused && (this.phase === 'ask1' || this.phase === 'ask2'),
          shownAt: this.shownAt,
          select: () => {
            if (this.selectedIndex !== index) {
              this.selectedIndex = index;
              this.updateElements();
              this.opts.requestRender?.();
            }
          },
          activate: () => {
            const chosen = this.currentStep().options[index];
            if (chosen !== undefined) {
              this.advance(chosen.value);
              this.updateElements();
              this.opts.requestRender?.();
            }
          },
        });
        return row;
      });
      root.replaceChildren(
        titleRow(t('tui.migration.title').trimStart(), 'primary'),
        blankRow(),
        ...(this.phase === 'ask1'
          ? [
              indented(1, singleLine(t('tui.migration.foundExisting').trimStart(), { color: themeColor('text') })),
              indented(3, singleLine(summarizePlan(this.opts.plan), { color: themeColor('textMuted') })),
              blankRow(),
            ]
          : []),
        indented(1, singleLine(step.title, { color: themeColor('text') })),
        blankRow(),
        ...options.map((option) => option.line),
        blankRow(),
        indented(1, singleLine(this.askHint(), { color: themeColor('textMuted') })),
      );
      return { kind: 'ask', options };
    }
    if (this.phase === 'progress') {
      const counter = spinnerLine();
      const counterRows = new Box();
      counterRows.append(counter.line, blankRow());
      const marks = new Map<string, Span>();
      const steps = stepLabels().map(([key, label]) => {
        const mark = span('', { userSelect: 'none' });
        marks.set(key, mark);
        const line = singleLine('');
        line.append(mark, span(label, { color: themeColor('text') }));
        return indented(2, line);
      });
      root.replaceChildren(titleRow(t('tui.migration.progressTitle').trimStart(), 'primary'), blankRow(), counterRows, ...steps, blankRow());
      return { kind: 'progress', counterRows, counter, marks };
    }
    root.replaceChildren(
      ...this.resultRows().map((row) =>
        row === undefined
          ? blankRow()
          : indentedLine(row.text, { color: themeColor(row.tone), bold: row.bold === true }),
      ),
    );
    return undefined;
  }
}

function titleRow(text: string, tone: ColorToken): Box {
  return indented(1, singleLine(text, { color: themeColor(tone), bold: true }));
}

function paintRow(row: ScreenRow, colors: ColorPalette): string {
  if (row === undefined) return '';
  const style = chalk.hex(colors[row.tone]);
  return row.bold === true ? style.bold(row.text) : style(row.text);
}

function formatMigrationFailureReason(error: unknown): string | undefined {
  let reason: string | undefined;
  if (error instanceof Error) {
    reason = error.message !== '' ? error.message : error.name;
  } else if (typeof error === 'string') {
    reason = error;
  } else if (typeof error === 'object' && error !== null) {
    const maybeMessage = (error as { readonly message?: unknown }).message;
    if (typeof maybeMessage === 'string' && maybeMessage !== '') {
      reason = maybeMessage;
    }
  }
  if (reason === undefined) {
    switch (typeof error) {
      case 'number':
      case 'boolean':
      case 'bigint':
        reason = `${error}`;
        break;
      case 'symbol':
        reason =
          error.description !== undefined
            ? `Symbol(${error.description})`
            : t('tui.migration.reasonSymbolRejection');
        break;
      case 'function':
        reason =
          error.name !== '' ? `Function ${error.name}` : t('tui.migration.reasonFunctionRejection');
        break;
      case 'object':
        if (error !== null) reason = t('tui.migration.reasonObjectRejection');
        break;
      case 'undefined':
        break;
      case 'string':
        break;
    }
  }
  const trimmed = reason?.trim();
  return trimmed === undefined || trimmed === '' ? undefined : trimmed;
}

function summarizePlan(plan: MigrationPlan): string {
  const parts: string[] = [];
  if (plan.totalSessions > 0) parts.push(`${plan.totalSessions} sessions`);
  if (plan.hasConfig) parts.push('config');
  if (plan.hasMcp) parts.push('mcp.json');
  if (plan.hasUserHistory) parts.push(t('tui.migration.stepLabelReplHistory'));
  if (plan.hasSkills) parts.push('skills');
  const scanFailures = plan.sessionScanFailures?.length ?? 0;
  if (scanFailures > 0) parts.push(`${scanFailures} unreadable`);
  return parts.join(' · ');
}

function stepFor(phase: Phase, plan: MigrationPlan): StepDef {
  if (phase === 'ask1') {
    return {
      title: t('tui.migration.ask1Title'),
      options: [
        { label: t('tui.migration.migrateNow'), value: 'now' satisfies Prompt1Choice },
        { label: t('tui.migration.askLater'), value: 'later' satisfies Prompt1Choice },
        { label: t('tui.migration.neverAgain'), value: 'never' satisfies Prompt1Choice },
      ],
    };
  }
  // ask2 — the second option carries the actual session count so users can see
  // the cost they are signing up for. Falls back to the singular "sessions"
  // word only (no count) when no sessions were detected.
  const sessionsLabel =
    plan.totalSessions > 0
      ? t('tui.migration.configPlusSessions', { count: String(plan.totalSessions) })
      : t('tui.migration.configPlusAllSessions');
  return {
    title: t('tui.migration.ask2Title'),
    options: [
      { label: t('tui.migration.configOnly'), value: 'config-only' satisfies Prompt2Choice },
      { label: sessionsLabel, value: 'all-sessions' satisfies Prompt2Choice },
    ],
  };
}
