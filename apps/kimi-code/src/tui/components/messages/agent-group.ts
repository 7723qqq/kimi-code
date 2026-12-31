/**
 * AgentGroupComponent renders 2+ Agent tool calls from the same step as one group.
 *
 * Design:
 * - State container: each child Agent keeps its real state in its
 *   `ToolCallComponent` (subagent meta, phase, sub-tool calls, tokens, text).
 *   AgentGroup only stores references and does not copy state. Event handlers
 *   still route through `state.pendingToolComponents.get(parent_tool_call_id)`.
 * - Subscription: `attach` registers a snapshot listener on each child so the
 *   group can refresh when child state changes.
 * - Throttling: normal changes are coalesced into one render every 200ms.
 *   Phase transitions (spawning -> running -> done/failed) flush immediately.
 * - Mounting: `KimiTUI` attaches the group to the transcript at the
 *   right time; the group handles `invalidate` plus `ui.requestRender`.
 * - Ungrouping is not implemented. Once formed, a group stays grouped.
 */

import { Container, Spacer, Text, visibleWidth, type TUI } from '@moonshot-ai/pi-tui';
import {
  Box,
  DOM_ELEMENT,
  Span,
  TextBlock,
  themeColor,
  type DomComponent,
  type Element,
  type SpanStyle,
} from '@moonshot-ai/pi-tui/dom';

import { t } from '#/i18n';
import { BRAILLE_SPINNER_FRAMES, BRAILLE_SPINNER_INTERVAL_MS } from '#/tui/constant/rendering';
import { STATUS_BULLET, STATUS_DOT } from '#/tui/constant/symbols';
import { currentTheme } from '#/tui/theme';
import type { ColorPalette } from '#/tui/theme/colors';
import { sanitizeShellOutput } from '#/tui/utils/shell-output';
import {
  SYSTEM_RENDER_CLOCK,
  type RenderClock,
  type RenderTimerHandle,
} from '#/utils/render-clock';

import type { ToolCallComponent, ToolCallSubagentSnapshot } from './tool-call';
import { buildTreeBranchRow, createToolCardFrame } from './tool-renderers/types';

const THROTTLE_MS = 200;

interface AgentEntry {
  readonly toolCallId: string;
  readonly tc: ToolCallComponent;
}

interface PhaseCounts {
  readonly done: number;
  readonly failed: number;
  readonly backgrounded: number;
  readonly running: number;
  readonly waiting: number;
  readonly starting: number;
  readonly terminal: number;
}

function styledSpan(text: string, style: SpanStyle): Span {
  const node = new Span(text);
  Object.assign(node.style, style);
  return node;
}

export class AgentGroupComponent extends Container implements DomComponent {
  private readonly entries: AgentEntry[] = [];
  private readonly headerText: Text;
  private readonly bodyContainer: Container;
  private domElement: Box | undefined;
  private domBulletBlock: TextBlock | undefined;
  private domHeaderBlock: TextBlock | undefined;
  private domBodyBox: Box | undefined;
  private throttleTimer: RenderTimerHandle | null = null;
  private lastFlushPhases = new Map<string, ToolCallSubagentSnapshot['phase']>();
  private _invalidating = false;
  private disposed = false;
  private projectionVersion = 0;

  constructor(
    private readonly ui: TUI | undefined,
    private readonly clock: RenderClock = SYSTEM_RENDER_CLOCK,
  ) {
    super();
    this.addChild(new Spacer(1));
    this.headerText = new Text('', 0, 0);
    this.addChild(this.headerText);
    this.bodyContainer = new Container();
    this.addChild(this.bodyContainer);
  }

  size(): number {
    return this.entries.length;
  }

  /**
   * Exposes the borrowed tool call components so external code (e.g.
   * routing background task terminal events back to the corresponding
   * Agent card) can reach them — the group renders the tcs' snapshots
   * but never mounts the tcs as Container children, so a plain tree
   * walk of `transcriptContainer` cannot discover them.
   */
  getToolComponents(): readonly ToolCallComponent[] {
    return this.entries.map((entry) => entry.tc);
  }

  /** Changes whenever the borrowed cards change what a transcript projection draws. */
  get transcriptProjectionVersion(): number {
    return this.projectionVersion + this.entries.reduce(
      (version, entry) => version + entry.tc.transcriptProjectionVersion,
      0,
    );
  }

  /**
   * Borrows a standalone `ToolCallComponent` into the group as a hidden state
   * container. Snapshot changes trigger throttled refreshes. Re-attaching the
   * same toolCallId is a no-op.
   */
  attach(toolCallId: string, tc: ToolCallComponent): void {
    if (this.entries.some((e) => e.toolCallId === toolCallId)) return;
    this.entries.push({ toolCallId, tc });
    this.projectionVersion += 1;
    tc.setSnapshotListener(() => {
      this.scheduleRender();
    });
    this.flushRender();
  }

  /**
   * Schedules a repaint. Real phase transitions force an immediate refresh;
   * other changes such as latestActivity, tokens, or toolCount are throttled.
   */
  private scheduleRender(): void {
    if (this.detectPhaseTransition()) {
      this.flushRender();
      return;
    }
    if (this.throttleTimer !== null) return;
    this.throttleTimer = this.clock.setTimeout(() => {
      this.throttleTimer = null;
      this.flushRender();
    }, THROTTLE_MS);
  }

  /**
   * Compares each child's current phase with the phase captured at the last
   * flush. Any change is treated as a phase transition.
   */
  private detectPhaseTransition(): boolean {
    let changed = false;
    for (const e of this.entries) {
      // Phase-only read: this runs on *every* card snapshot notification
      // (before the 200ms throttle below ever applies), so building a full
      // snapshot per card here made every card's tick cost a full sweep of
      // all the others.
      const phase = e.tc.getSubagentPhase();
      if (this.lastFlushPhases.get(e.toolCallId) !== phase) {
        changed = true;
        break;
      }
    }
    return changed;
  }

  private flushRender(): void {
    if (this.throttleTimer !== null) {
      this.clock.clearTimeout(this.throttleTimer);
      this.throttleTimer = null;
    }

    const snapshots = this.entries.map((e) => e.tc.getSubagentSnapshot());
    const nowMs = this.clock.now();
    this.headerText.setText(this.buildHeader(snapshots));
    this.bodyContainer.clear();
    snapshots.forEach((snap, idx) => {
      const isLast = idx === snapshots.length - 1;
      this.appendLines(snap, isLast, nowMs);
    });
    if (this.shouldShowDetachHint(snapshots)) {
      this.bodyContainer.addChild(
        new Text(currentTheme.dim(t('tui.messages.agentGroup.detachHint')), 2, 0),
      );
    }

    this.lastFlushPhases.clear();
    this.entries.forEach((entry, i) => {
      const snap = snapshots[i];
      if (snap !== undefined) this.lastFlushPhases.set(entry.toolCallId, snap.phase);
    });

    this.syncDomElements(snapshots);
    // Invalidate the container's caches directly: calling the `invalidate()`
    // override here would re-enter `flushRender()` and rebuild the whole body
    // (plus request a second render) on every throttle tick.
    super.invalidate();
    this.ui?.requestRender();
  }

  [DOM_ELEMENT](): Box {
    if (this.domElement === undefined) {
      const bulletBlock = new TextBlock(STATUS_BULLET);
      Object.assign(bulletBlock.style, {
        width: visibleWidth(STATUS_BULLET),
        flexShrink: 0,
        userSelect: 'none',
      });
      const headerBlock = new TextBlock();
      Object.assign(headerBlock.style, { flexGrow: 1, flexBasis: 0 });
      const { root, headerRow, bodyBox } = createToolCardFrame(bulletBlock, headerBlock);
      headerRow.style.flexDirection = 'row';
      this.domElement = root;
      this.domBulletBlock = bulletBlock;
      this.domHeaderBlock = headerBlock;
      this.domBodyBox = bodyBox;
      this.syncDomElements(this.entries.map((e) => e.tc.getSubagentSnapshot()));
    }
    return this.domElement;
  }

  private syncDomElements(snapshots: readonly ToolCallSubagentSnapshot[]): void {
    if (this.domElement === undefined) return;
    const total = snapshots.length;
    const counts = countPhases(snapshots);
    const allDone = total > 0 && counts.terminal === total;
    const elapsedSeconds = maxElapsedSeconds(snapshots);

    this.domBulletBlock!.style.color = themeColor(allDone ? 'success' : 'primary');
    const headerLabel = computeHeaderLabel(snapshots, counts, allDone);
    const headerTailPlain = formatHeaderTailPlain(
      allDone
        ? {
            toolCount: snapshots.reduce((acc, s) => acc + s.toolCount, 0),
            tokens: snapshots.reduce((acc, s) => acc + s.tokens, 0),
            elapsedSeconds,
          }
        : { toolCount: 0, tokens: 0, elapsedSeconds },
    );
    this.domHeaderBlock!.replaceChildren(
      styledSpan(headerLabel, { bold: true, color: themeColor('primary') }),
      ...(headerTailPlain.length > 0 ? [styledSpan(headerTailPlain, { dim: true })] : []),
    );

    const bodyChildren: Element[] = [];
    const frame = spinnerFrame(this.clock.now());
    snapshots.forEach((snap, idx) => {
      const isLast = idx === snapshots.length - 1;
      bodyChildren.push(...buildAgentDomRows(snap, isLast, frame));
    });
    if (this.shouldShowDetachHint(snapshots)) {
      const hintBox = new Box();
      Object.assign(hintBox.style, { paddingLeft: 2, paddingRight: 2, userSelect: 'none' });
      const hintBlock = new TextBlock(t('tui.messages.agentGroup.detachHint'));
      hintBlock.style.dim = true;
      hintBox.append(hintBlock);
      bodyChildren.push(hintBox);
    }
    this.domBodyBox!.replaceChildren(...bodyChildren);
  }

  private buildHeader(snapshots: readonly ToolCallSubagentSnapshot[]): string {
    const total = snapshots.length;
    const counts = countPhases(snapshots);
    const allDone = counts.terminal === total;
    const bullet = allDone
      ? currentTheme.fg('success', STATUS_BULLET)
      : currentTheme.fg('primary', STATUS_BULLET);
    const elapsedSeconds = maxElapsedSeconds(snapshots);

    if (allDone) {
      const types = new Set(snapshots.map((s) => s.agentName).filter((n) => n !== undefined));
      const doneLabel =
        types.size === 1
          ? t('tui.messages.agentGroup.finishedWithType', {
              count: total,
              type: [...types][0] ?? '',
            })
          : t('tui.messages.agentGroup.finished', { count: total });
      const totalTools = snapshots.reduce((acc, s) => acc + s.toolCount, 0);
      const totalTokens = snapshots.reduce((acc, s) => acc + s.tokens, 0);
      const tail = formatHeaderTail({ toolCount: totalTools, tokens: totalTokens, elapsedSeconds });
      return `${bullet}${currentTheme.boldFg('primary', doneLabel)}${tail}`;
    }

    const parts = formatBreakdownParts(counts);
    const runningLabel =
      parts.length > 0
        ? t('tui.messages.agentGroup.runningWithBreakdown', {
            count: total,
            breakdown: parts.join(', '),
          })
        : t('tui.messages.agentGroup.running', { count: total });
    const tail = formatHeaderTail({ toolCount: 0, tokens: 0, elapsedSeconds });
    return `${bullet}${currentTheme.boldFg('primary', runningLabel)}${tail}`;
  }

  private appendLines(snap: ToolCallSubagentSnapshot, isLast: boolean, nowMs: number): void {
    const dim = (text: string) => currentTheme.fg('textDim', text);
    const glyph = statusGlyphFor(snap, spinnerFrame(nowMs));

    // First-level branch line.
    const branch1 = isLast ? '└─' : '├─';
    const agentType = sanitizeShellOutput(snap.agentName ?? t('tui.messages.agentGroup.agentDefault'));
    const desc = sanitizeShellOutput(snap.toolCallDescription || t('tui.messages.agentGroup.noDescription'));
    const tail = formatLineTail(snap);
    const namePart =
      snap.phase === 'queued'
        ? currentTheme.fg('textDim', agentType)
        : currentTheme.boldFg('primary', agentType);
    const descPart = dim(`· ${desc}`);
    const stats = currentTheme.fg('textMuted', formatStatsPlain(snap));
    const glyphPart = currentTheme.fg(glyph.token, `${glyph.text} `);
    const line1 = `  ${currentTheme.fg('textMuted', branch1)} ${glyphPart}${namePart} ${descPart}${stats}${tail}`;
    this.bodyContainer.addChild(new Text(line1, 0, 0));

    // Second-level line: latest activity, or Error for failures.
    const branch2 = isLast ? '   ' : '│  ';
    const branch2Part = currentTheme.fg('textMuted', branch2);
    if (snap.phase === 'failed') {
      // Show one error line; error messages can be long.
      const errLine = sanitizeShellOutput(
        (snap.errorText ?? t('tui.messages.agentGroup.failed')).split('\n').at(0) ??
          t('tui.messages.agentGroup.failed'),
      );
      const errStr = currentTheme.fg(
        'error',
        t('tui.messages.agentGroup.errorPrefix', { error: errLine }),
      );
      this.bodyContainer.addChild(new Text(`  ${branch2Part}    ${errStr}`, 0, 0));
      return;
    }
    if (snap.phase === 'done' || snap.phase === 'backgrounded') {
      // Terminal states omit the second line.
      return;
    }
    // Running or not-yet-started agents show latest activity, with a fallback.
    const activity = sanitizeShellOutput(snap.latestActivity ?? fallbackActivityForPhase(snap.phase));
    this.bodyContainer.addChild(new Text(`  ${branch2Part}    ${dim(activity)}`, 0, 0));
  }

  /**
   * Show the Ctrl+B hint while at least one agent in the group is still
   * running in the foreground (i.e. can be detached). Hide it once every
   * agent is done, failed, or already backgrounded.
   */
  private shouldShowDetachHint(snapshots: readonly ToolCallSubagentSnapshot[]): boolean {
    return snapshots.some(
      (s) =>
        s.foregroundTaskRunning &&
        (s.phase === 'running' ||
          s.phase === 'queued' ||
          s.phase === 'spawning' ||
          s.phase === undefined),
    );
  }

  /** Releases throttle timers so destroyed components cannot refresh later. */
  override invalidate(): void {
    if (this._invalidating) {
      super.invalidate();
      return;
    }
    this._invalidating = true;
    this.flushRender();
    this._invalidating = false;
  }

  /**
   * Releases throttle timers so destroyed components cannot refresh later.
   * Disposing also cascades into the borrowed cards: a running Agent card
   * drives its own elapsed-spinner interval (80ms) and would otherwise keep
   * calling `requestRender()` after `/clear`, a session switch, or a
   * transcript fold. `stopTimers()` and `dispose()` are both idempotent, so a
   * second `dispose()` is harmless.
   */
  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    if (this.throttleTimer !== null) {
      this.clock.clearTimeout(this.throttleTimer);
      this.throttleTimer = null;
    }
    for (const e of this.entries) {
      e.tc.setSnapshotListener(undefined);
      e.tc.stopTimers();
      e.tc.dispose();
    }
  }
}

function computeHeaderLabel(
  snapshots: readonly ToolCallSubagentSnapshot[],
  counts: PhaseCounts,
  allDone: boolean,
): string {
  const total = snapshots.length;
  if (allDone) {
    const types = new Set(snapshots.map((s) => s.agentName).filter((n) => n !== undefined));
    return types.size === 1
      ? t('tui.messages.agentGroup.finishedWithType', {
          count: total,
          type: [...types][0] ?? '',
        })
      : t('tui.messages.agentGroup.finished', { count: total });
  }
  const parts = formatBreakdownParts(counts);
  return parts.length > 0
    ? t('tui.messages.agentGroup.runningWithBreakdown', {
        count: total,
        breakdown: parts.join(', '),
      })
    : t('tui.messages.agentGroup.running', { count: total });
}

function buildAgentDomRows(
  snap: ToolCallSubagentSnapshot,
  isLast: boolean,
  frame: string,
): Box[] {
  const agentType = sanitizeShellOutput(snap.agentName ?? t('tui.messages.agentGroup.agentDefault'));
  const desc = sanitizeShellOutput(snap.toolCallDescription || t('tui.messages.agentGroup.noDescription'));
  const glyph = statusGlyphFor(snap, frame);
  const row1 = buildTreeBranchRow(isLast ? '└─ ' : '├─ ', 3, [
    styledSpan(`${glyph.text} `, { color: themeColor(glyph.token), userSelect: 'none' }),
    styledSpan(agentType, {
      color: themeColor(snap.phase === 'queued' ? 'textDim' : 'primary'),
      bold: snap.phase !== 'queued',
    }),
    ' ',
    styledSpan(`· ${desc}`, { color: themeColor('textDim') }),
    styledSpan(formatStatsPlain(snap), { color: themeColor('textMuted') }),
    styledSpan(' · ', { color: themeColor('textMuted') }),
    ...formatLineTailSpans(snap),
  ]);
  if (snap.phase === 'done' || snap.phase === 'backgrounded') return [row1];

  const secondNodes =
    snap.phase === 'failed'
      ? [
          styledSpan(
            t('tui.messages.agentGroup.errorPrefix', {
              error: sanitizeShellOutput(
                (snap.errorText ?? t('tui.messages.agentGroup.failed')).split('\n').at(0) ??
                  t('tui.messages.agentGroup.failed'),
              ),
            }),
            { color: themeColor('error') },
          ),
        ]
      : [styledSpan(sanitizeShellOutput(snap.latestActivity ?? fallbackActivityForPhase(snap.phase)), { dim: true })];
  return [row1, buildTreeBranchRow(isLast ? '       ' : '│      ', 7, secondNodes)];
}

function formatLineTailSpans(snap: ToolCallSubagentSnapshot): Span[] {
  switch (snap.phase) {
    case 'done':
      return [
        styledSpan('✓ ', { color: themeColor('success'), userSelect: 'none' }),
        styledSpan(t('tui.messages.agentGroup.completed'), { color: themeColor('success') }),
      ];
    case 'failed':
      return [
        styledSpan('✗ ', { color: themeColor('error'), userSelect: 'none' }),
        styledSpan(t('tui.messages.agentGroup.failed'), { color: themeColor('error') }),
      ];
    case 'backgrounded':
      return [
        styledSpan('◐ ', { dim: true, userSelect: 'none' }),
        styledSpan(t('tui.messages.agentGroup.backgrounded'), { dim: true }),
      ];
    case 'queued':
      return [styledSpan(t('tui.messages.agentGroup.waiting'), { color: themeColor('primary') })];
    case 'running':
      return [styledSpan(t('tui.messages.agentGroup.runningLabel'), { color: themeColor('primary') })];
    case 'spawning':
    case undefined:
      return [styledSpan(t('tui.messages.agentGroup.starting'), { color: themeColor('primary') })];
  }
}

function spinnerFrame(nowMs: number): string {
  const index =
    Math.floor(nowMs / BRAILLE_SPINNER_INTERVAL_MS) % BRAILLE_SPINNER_FRAMES.length;
  return BRAILLE_SPINNER_FRAMES[index] ?? BRAILLE_SPINNER_FRAMES[0] ?? '';
}

function statusGlyphFor(
  snap: ToolCallSubagentSnapshot,
  frame: string,
): { readonly text: string; readonly token: keyof ColorPalette } {
  switch (snap.phase) {
    case 'done':
      return { text: '●', token: 'success' };
    case 'failed':
      return { text: '●', token: 'error' };
    case 'backgrounded':
      return { text: '◐', token: 'textDim' };
    case 'queued':
      return { text: STATUS_DOT, token: 'textMuted' };
    case 'running':
    case 'spawning':
    case undefined:
      return { text: frame, token: 'primary' };
  }
}

function countPhases(snapshots: readonly ToolCallSubagentSnapshot[]): PhaseCounts {
  let done = 0;
  let failed = 0;
  let backgrounded = 0;
  let running = 0;
  let waiting = 0;
  let starting = 0;

  for (const snap of snapshots) {
    switch (snap.phase) {
      case 'done':
        done += 1;
        break;
      case 'failed':
        failed += 1;
        break;
      case 'backgrounded':
        backgrounded += 1;
        break;
      case 'queued':
        waiting += 1;
        break;
      case 'running':
        running += 1;
        break;
      case 'spawning':
      case undefined:
        starting += 1;
        break;
    }
  }

  return {
    done,
    failed,
    backgrounded,
    running,
    waiting,
    starting,
    // `backgrounded` members are still running remotely, so they count as
    // active: only done/failed members make the "finished" header truthful.
    terminal: done + failed,
  };
}

function formatBreakdownParts(counts: PhaseCounts): string[] {
  const parts: string[] = [];
  if (counts.done > 0) parts.push(t('tui.messages.agentGroup.breakdown.done', { n: counts.done }));
  if (counts.failed > 0)
    parts.push(t('tui.messages.agentGroup.breakdown.failed', { n: counts.failed }));
  if (counts.backgrounded > 0)
    parts.push(t('tui.messages.agentGroup.breakdown.backgrounded', { n: counts.backgrounded }));
  if (counts.running > 0)
    parts.push(t('tui.messages.agentGroup.breakdown.running', { n: counts.running }));
  if (counts.waiting > 0)
    parts.push(t('tui.messages.agentGroup.breakdown.waiting', { n: counts.waiting }));
  if (counts.starting > 0)
    parts.push(t('tui.messages.agentGroup.breakdown.starting', { n: counts.starting }));
  return parts;
}

function formatStatsPlain(snap: ToolCallSubagentSnapshot): string {
  const parts: string[] = [];
  if (snap.model !== undefined) parts.push(snap.model);
  if (snap.effort !== undefined) parts.push(snap.effort);
  parts.push(
    snap.toolCount === 1
      ? t('tui.messages.agentGroup.tool_one', { count: snap.toolCount })
      : t('tui.messages.agentGroup.tool_other', { count: snap.toolCount }),
  );
  if (snap.elapsedSeconds !== undefined) parts.push(formatElapsed(snap.elapsedSeconds));
  if (snap.tokens > 0) parts.push(formatTokens(snap.tokens));
  return ` · ${parts.join(' · ')}`;
}

function formatLineTail(snap: ToolCallSubagentSnapshot): string {
  const separator = currentTheme.dim(' · ');
  switch (snap.phase) {
    case 'done':
      return separator + currentTheme.fg('success', `✓ ${t('tui.messages.agentGroup.completed')}`);
    case 'failed':
      return separator + currentTheme.fg('error', `✗ ${t('tui.messages.agentGroup.failed')}`);
    case 'backgrounded':
      return separator + currentTheme.dim(`◐ ${t('tui.messages.agentGroup.backgrounded')}`);
    case 'queued':
      return separator + currentTheme.fg('primary', t('tui.messages.agentGroup.waiting'));
    case 'running':
      return separator + currentTheme.fg('primary', t('tui.messages.agentGroup.runningLabel'));
    case 'spawning':
    case undefined:
      return separator + currentTheme.fg('primary', t('tui.messages.agentGroup.starting'));
  }
}

function fallbackActivityForPhase(phase: ToolCallSubagentSnapshot['phase']): string {
  switch (phase) {
    case 'queued':
      return t('tui.messages.agentGroup.fallbackWaiting');
    case 'running':
      return t('tui.messages.agentGroup.fallbackRunning');
    case 'spawning':
    case undefined:
      return t('tui.messages.agentGroup.fallbackStarting');
    case 'done':
    case 'failed':
    case 'backgrounded':
      return '';
  }
}

function formatHeaderTailPlain(args: {
  readonly toolCount: number;
  readonly tokens: number;
  readonly elapsedSeconds: number | undefined;
}): string {
  const parts: string[] = [];
  if (args.toolCount > 0) {
    parts.push(
      args.toolCount === 1
        ? t('tui.messages.agentGroup.tool_one', { count: args.toolCount })
        : t('tui.messages.agentGroup.tool_other', { count: args.toolCount }),
    );
  }
  if (args.tokens > 0) parts.push(formatTokens(args.tokens));
  if (args.elapsedSeconds !== undefined) parts.push(formatElapsed(args.elapsedSeconds));
  return parts.length > 0 ? ` · ${parts.join(' · ')}` : '';
}

function formatHeaderTail(args: {
  readonly toolCount: number;
  readonly tokens: number;
  readonly elapsedSeconds: number | undefined;
}): string {
  const plain = formatHeaderTailPlain(args);
  return plain.length > 0 ? currentTheme.dim(plain) : '';
}

function maxElapsedSeconds(snapshots: readonly ToolCallSubagentSnapshot[]): number | undefined {
  let max: number | undefined;
  for (const snap of snapshots) {
    const elapsed = snap.elapsedSeconds;
    if (elapsed === undefined) continue;
    max = max === undefined ? elapsed : Math.max(max, elapsed);
  }
  return max;
}

function formatElapsed(seconds: number): string {
  if (seconds < 60) return t('tui.messages.agentGroup.elapsedSeconds', { count: seconds });
  const minutes = Math.floor(seconds / 60);
  const remainder = seconds % 60;
  return t('tui.messages.agentGroup.elapsedMinutes', { minutes, seconds: remainder });
}

function formatTokens(n: number): string {
  if (!Number.isFinite(n) || n < 0) return t('tui.messages.agentGroup.tokens', { count: 0 });
  if (n >= 1024 * 1024) {
    const m = n / (1024 * 1024);
    const count = m >= 100 ? Math.round(m) : Number(trimTokenDecimal(m));
    return t('tui.messages.agentGroup.tokensM', { count });
  }
  if (n >= 1024) {
    const k = n / 1024;
    const count = k >= 100 ? Math.round(k) : Number(trimTokenDecimal(k));
    return t('tui.messages.agentGroup.tokensK', { count });
  }
  return t('tui.messages.agentGroup.tokens', { count: n });
}

function trimTokenDecimal(v: number): string {
  const s = v.toFixed(1);
  return s.endsWith('.0') ? s.slice(0, -2) : s;
}
