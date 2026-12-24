/**
 * ReadGroupComponent renders 2+ Read tool calls from the same step as one group.
 *
 * It follows the same structure as `AgentGroupComponent`, with a smaller
 * surface:
 * - one summary header and a tree body listing each file path and status;
 * - permanently grouped; the body is shown only while expanded (ctrl+o),
 *   the collapsed group is the header line alone;
 * - 200ms throttling, matching AgentGroup;
 * - state stays in each `ToolCallComponent`; the group only reads snapshots.
 *
 * Header forms:
 *   pending > 0: Reading {N} files
 *   all done:    Read {N} files · {L} lines
 *   some failed: append · {F} failed
 *   all failed:  Read {N} files · failed
 *
 * Body lines follow AgentGroup's branch style:
 *   src/main.ts · 51 lines
 *   src/cli.ts · reading
 *   src/missing.ts · failed
 */

import type { TUI } from '@moonshot-ai/pi-tui';
import { Container, Spacer, Text } from '@moonshot-ai/pi-tui';
import {
  Box,
  DOM_ELEMENT,
  Span,
  themeColor,
  type DomComponent,
} from '@moonshot-ai/pi-tui/dom';

import { t } from '#/i18n';
import { STATUS_BULLET } from '#/tui/constant/symbols';
import { currentTheme } from '#/tui/theme';
import type { PointerLook } from '#/tui/theme/theme';

import type { ToolCallComponent, ToolCallReadSnapshot } from './tool-call';
import { buildTreeBranchRow, createToolCardFrame } from './tool-renderers/types';
import {
  bindPointerLook,
  TruncatedHeaderLine,
  type HeaderContent,
} from './truncated-header-line';

const THROTTLE_MS = 200;
// One shared reference: the header line compares segment styles by identity
// to keep its render cache across rebuilds; the palette is read at call time.
const dimHeaderStyle = (text: string): string => currentTheme.dim(text);

interface ReadEntry {
  readonly toolCallId: string;
  readonly tc: ToolCallComponent;
}

export class ReadGroupComponent extends Container implements DomComponent {
  private readonly entries: ReadEntry[] = [];
  private readonly headerText: TruncatedHeaderLine;
  private readonly bodyContainer: Container;
  private domElement: Box | undefined;
  private domBodyBox: Box | undefined;
  private layoutWidth = 76;
  private headerLook: PointerLook | undefined;
  private throttleTimer: ReturnType<typeof setTimeout> | null = null;
  private lastFlushPhases = new Map<string, ToolCallReadSnapshot['phase']>();
  private _invalidating = false;
  private disposed = false;
  private expanded = false;
  private projectionVersion = 0;

  constructor(private readonly ui: TUI | undefined) {
    super();
    this.addChild(new Spacer(1));
    this.headerText = new TruncatedHeaderLine('');
    this.addChild(this.headerText);
    this.bodyContainer = new Container();
    this.addChild(this.bodyContainer);
  }

  size(): number {
    return this.entries.length;
  }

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

  /** Global ctrl+o toggle: the per-file body is only rendered while expanded. */
  setExpanded(expanded: boolean): void {
    if (this.expanded === expanded) return;
    this.expanded = expanded;
    this.flushRender();
  }

  /** The per-file bodies only render while expanded, so any attached Read is hidden content. */
  hasHiddenContent(): boolean {
    return this.entries.length > 0;
  }

  isExpanded(): boolean {
    return this.expanded;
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
   * The pending -> done/failed transition is the important visible change, so
   * it refreshes immediately. Other changes are throttled. The transition
   * check and the rebuild it triggers share one snapshot pass.
   */
  private scheduleRender(): void {
    const snapshots = this.entries.map((e) => e.tc.getReadSnapshot());
    if (this.detectPhaseTransition(snapshots)) {
      this.flushRender(snapshots);
      return;
    }
    if (this.throttleTimer !== null) return;
    this.throttleTimer = setTimeout(() => {
      this.throttleTimer = null;
      this.flushRender();
    }, THROTTLE_MS);
  }

  private detectPhaseTransition(snapshots: readonly ToolCallReadSnapshot[]): boolean {
    for (let index = 0; index < snapshots.length; index += 1) {
      const entry = this.entries[index];
      const phase = snapshots[index]?.phase;
      if (
        entry !== undefined &&
        phase !== undefined &&
        this.lastFlushPhases.get(entry.toolCallId) !== phase
      ) {
        return true;
      }
    }
    return false;
  }

  /**
   * Rebuilds the header and body from one snapshot pass; callers that already
   * read the snapshots (the transition check in `scheduleRender`) pass them in
   * so a card is never re-read for the same flush.
   */
  private flushRender(
    snapshots: readonly ToolCallReadSnapshot[] = this.entries.map((e) => e.tc.getReadSnapshot()),
  ): void {
    if (this.throttleTimer !== null) {
      clearTimeout(this.throttleTimer);
      this.throttleTimer = null;
    }

    let pending = 0;
    let failed = 0;
    let totalLines = 0;
    for (const snap of snapshots) {
      if (snap.phase === 'pending') pending += 1;
      else if (snap.phase === 'failed') failed += 1;
      else totalLines += snap.lines;
    }
    this.headerText.setText(this.buildHeader(snapshots.length, pending, failed, totalLines));
    this.headerText.setPointerLook(this.hasHiddenContent() ? this.headerLook : undefined);

    this.bodyContainer.clear();
    if (this.expanded) {
      const visibleSnapshots = snapshots.filter(
        (snap) => snap.filePath !== undefined && snap.filePath.length > 0,
      );
      visibleSnapshots.forEach((snap, idx) => {
        const isLast = idx === visibleSnapshots.length - 1;
        this.bodyContainer.addChild(new Text(this.buildBodyLine(snap, isLast), 0, 0));
      });
    }
    this.lastFlushPhases.clear();
    this.entries.forEach((entry, i) => {
      const snap = snapshots[i];
      if (snap !== undefined) this.lastFlushPhases.set(entry.toolCallId, snap.phase);
    });

    this.syncDomBody(snapshots);
    // Invalidate the container's caches directly: calling the `invalidate()`
    // override here would re-enter `flushRender()` and rebuild the whole body
    // (plus request a second render) on every throttle tick.
    super.invalidate();
    this.ui?.requestRender();
  }

  setLayoutWidth(width: number): void {
    const next = Math.max(1, width);
    if (next === this.layoutWidth) return;
    this.layoutWidth = next;
    this.headerText.setLayoutWidth(next);
  }

  [DOM_ELEMENT](): Box {
    if (this.domElement === undefined) {
      const { root, headerRow, bodyBox } = createToolCardFrame(this.headerText[DOM_ELEMENT]());
      bindPointerLook(headerRow, (look) => {
        this.headerLook = look;
        this.headerText.setPointerLook(this.hasHiddenContent() ? look : undefined);
      });
      this.domElement = root;
      this.domBodyBox = bodyBox;
      this.syncDomBody(this.entries.map((e) => e.tc.getReadSnapshot()));
    }
    return this.domElement;
  }

  private syncDomBody(snapshots: readonly ToolCallReadSnapshot[]): void {
    const bodyBox = this.domBodyBox;
    if (bodyBox === undefined) return;
    if (!this.expanded) {
      bodyBox.hidden = true;
      bodyBox.replaceChildren();
      return;
    }
    bodyBox.hidden = false;
    const visibleSnapshots = snapshots.filter(
      (snap) => snap.filePath !== undefined && snap.filePath.length > 0,
    );
    bodyBox.replaceChildren(
      ...visibleSnapshots.map((snap, idx) =>
        this.buildBodyRowElement(snap, idx === visibleSnapshots.length - 1),
      ),
    );
  }

  private buildBodyRowElement(snap: ToolCallReadSnapshot, isLast: boolean): Box {
    const pathSpan = new Span(snap.filePath ?? '');
    pathSpan.style.color = themeColor('text');
    const tailSpan = new Span();
    if (snap.phase === 'pending') {
      tailSpan.textContent = ` · ${t('tui.messages.readGroup.reading')}`;
      tailSpan.style.dim = true;
    } else if (snap.phase === 'failed') {
      tailSpan.textContent = ` · ${t('tui.messages.readGroup.failed')}`;
      tailSpan.style.color = themeColor('error');
    } else {
      tailSpan.textContent = ` · ${t(
        snap.lines === 1 ? 'tui.messages.readGroup.line_one' : 'tui.messages.readGroup.line_other',
        { count: snap.lines },
      )}`;
      tailSpan.style.dim = true;
    }
    return buildTreeBranchRow(isLast ? '└─ ' : '├─ ', 3, [pathSpan, tailSpan]);
  }

  private buildHeader(
    total: number,
    pending: number,
    failed: number,
    totalLines: number,
  ): HeaderContent {
    if (pending > 0) {
      const bullet = currentTheme.fg('text', STATUS_BULLET);
      const label = currentTheme.boldFg(
        'primary',
        t('tui.messages.readGroup.readingFiles', { count: total }),
      );
      return {
        marker: bullet,
        head: label,
        flex: { text: '', keep: 'head' },
        tail: '',
      };
    }

    // All reads have finished, either successfully or with failures.
    if (failed === total) {
      const bullet = currentTheme.fg('error', '✗ ');
      const label = currentTheme.boldFg(
        'error',
        t('tui.messages.readGroup.readFiles', { count: total }),
      );
      return {
        marker: bullet,
        head: `${label}${currentTheme.fg('error', ` · ${t('tui.messages.readGroup.failed')}`)}`,
        flex: { text: '', keep: 'head' },
        tail: '',
      };
    }

    // Three segments so a narrow row drops the line count before the failure
    // count: with the per-file body hidden while collapsed, that tail is the
    // only sign that some of the reads failed.
    const bullet = currentTheme.fg('success', STATUS_BULLET);
    const label = currentTheme.boldFg(
      'primary',
      t('tui.messages.readGroup.readFiles', { count: total }),
    );
    return {
      marker: bullet,
      head: label,
      flex: {
        text: ` · ${t(
          totalLines === 1
            ? 'tui.messages.readGroup.line_one'
            : 'tui.messages.readGroup.line_other',
          { count: totalLines },
        )}`,
        style: dimHeaderStyle,
        keep: 'head',
      },
      tail:
        failed > 0
          ? currentTheme.fg('error', ` · ${String(failed)} ${t('tui.messages.readGroup.failed')}`)
          : '',
    };
  }

  private buildBodyLine(snap: ToolCallReadSnapshot, isLast: boolean): string {
    const dim = (text: string): string => currentTheme.fg('textDim', text);
    const branch = isLast ? '└─' : '├─';
    const path = snap.filePath ?? '';
    const pathPart = currentTheme.fg('text', path);

    let tail: string;
    if (snap.phase === 'pending') {
      tail = dim(` · ${t('tui.messages.readGroup.reading')}`);
    } else if (snap.phase === 'failed') {
      tail = currentTheme.fg('error', ` · ${t('tui.messages.readGroup.failed')}`);
    } else {
      tail = dim(
        ` · ${t(
          snap.lines === 1
            ? 'tui.messages.readGroup.line_one'
            : 'tui.messages.readGroup.line_other',
          { count: snap.lines },
        )}`,
      );
    }
    return `  ${branch} ${pathPart}${tail}`;
  }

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
   * Disposing also cascades into the borrowed cards: a still-streaming Read
   * card drives its own progress interval and would otherwise keep calling
   * `requestRender()` after `/clear`, a session switch, or a transcript fold.
   * `stopTimers()` and `dispose()` are both idempotent, so a second
   * `dispose()` is harmless.
   */
  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    if (this.throttleTimer !== null) {
      clearTimeout(this.throttleTimer);
      this.throttleTimer = null;
    }
    for (const e of this.entries) {
      e.tc.setSnapshotListener(undefined);
      e.tc.stopTimers();
      e.tc.dispose();
    }
  }
}
