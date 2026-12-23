import type { ExperimentalFeatureState } from '@moonshot-ai/kimi-code-sdk/lite';
import {
  Key,
  matchesKey,
  truncateToWidth,
  type TuiMouseDispatchResult,
  type TuiMouseEvent,
} from '@moonshot-ai/pi-tui';
import { Box, Span, TextBlock, themeColor } from '@moonshot-ai/pi-tui/dom';

import { t } from '#/i18n';
import { SELECT_POINTER } from '#/tui/constant/symbols';
import { currentTheme } from '#/tui/theme';
import {
  mouseDispatch,
  ListMouseRouter,
  type ListRowRegion,
  searchableListCursor,
} from '#/tui/utils/mouse';
import { focusOnUnfocusedMouse } from '#/tui/utils/mouse-hit-test';
import { centeredWindowByLines } from '#/tui/utils/paging';
import { printableChar } from '#/tui/utils/printable-key';
import { SearchableList } from '#/tui/utils/searchable-list';
import { wrapText } from '#/tui/utils/wrap-text';

import {
  blankRow,
  choiceLine,
  ElementDialog,
  indented,
  PointerPressTracker,
  ruledFrame,
  showChoice,
  singleLine,
  span,
  wrapped,
} from './dialog-elements';
import { ElementButtons } from './element-button';

const ELLIPSIS = '…';

export interface ExperimentalFeatureDraftChange {
  readonly id: ExperimentalFeatureState['id'];
  readonly enabled: boolean;
}

export interface ExperimentsSelectorOptions {
  readonly features: readonly ExperimentalFeatureState[];
  readonly onApply: (changes: readonly ExperimentalFeatureDraftChange[]) => void;
  readonly onCancel: () => void;
  /**
   * Terminal height, when the host can supply it. Each feature renders
   * several lines (title + detail + wrapped description), so paging by item
   * count can still overflow a short terminal and push the Apply button
   * off-screen; with a height the visible window is line-budgeted around
   * the selection instead. Absent → the item-count page slice.
   */
  readonly terminalRows?: () => number;
}

export class ExperimentsSelectorComponent extends ElementDialog<LabElements> {
  private readonly opts: ExperimentsSelectorOptions;
  private readonly list: SearchableList<ExperimentalFeatureState>;
  private readonly mouse: ListMouseRouter<ExperimentalFeatureState>;
  private readonly draft = new Map<ExperimentalFeatureState['id'], boolean>();
  private readonly shownAt = Date.now();
  private readonly buttons = new ElementButtons({
    active: () => this.focused,
    onAct: () => this.updateElements(),
  });
  private readonly press = new PointerPressTracker();

  constructor(opts: ExperimentsSelectorOptions) {
    super();
    this.opts = opts;
    this.list = new SearchableList({
      items: opts.features,
      toSearchText: (feature) =>
        `${featureTitle(feature)} ${feature.id} ${featureDescription(feature)}`,
      searchable: true,
    });
    this.mouse = new ListMouseRouter(
      searchableListCursor(() => this.list),
      (feature) => this.toggleDraft(feature),
      {
        isFocused: () => this.focused,
      },
    );
  }

  protected applyInput(data: string): void {
    if (matchesKey(data, Key.escape)) {
      if (this.list.clearQuery()) return;
      this.opts.onCancel();
      return;
    }
    if (matchesKey(data, Key.enter)) {
      this.apply();
      return;
    }
    const decoded = printableChar(data);
    if (matchesKey(data, Key.space) || decoded === ' ') {
      // Only an empty query leaves the space ambiguous. Once the user has typed
      // something the list is being searched, and a space belongs to the query
      // ("web search") — toggling a draft there flips an experiment the user
      // never aimed at and Enter persists it.
      if (this.list.view().query.length > 0) {
        this.list.handleKey(data);
        return;
      }
      const selected = this.list.selected();
      if (selected !== undefined) this.toggleDraft(selected);
      return;
    }
    this.list.handleKey(data);
  }

  override handleMouse(event: TuiMouseEvent): TuiMouseDispatchResult | undefined {
    if (this.elements?.root.isConnected === true) {
      if (this.focused) return undefined;
      const focusResult = focusOnUnfocusedMouse(event);
      return focusResult === undefined ? undefined : mouseDispatch(this, event, focusResult);
    }
    const btnResult = this.buttons.handleMouse(event);
    if (btnResult !== undefined) {
      this.updateElements();
      return btnResult;
    }
    const result = mouseDispatch(this, event, this.mouse.handleMouse(event));
    this.updateElements();
    return result;
  }

  override render(width: number): string[] {
    const view = this.list.view();
    const titleSuffix =
      view.query.length === 0
        ? currentTheme.fg('textMuted', `  ${t('tui.dialogs.modelSelector.searchHint')}`)
        : '';
    const hintParts = [t('tui.dialogs.experimentsSelector.hintNavigate')];
    if (view.page.pageCount > 1) hintParts.push(t('tui.dialogs.experimentsSelector.hintPage'));
    hintParts.push(
      t('tui.dialogs.experimentsSelector.hintSpace'),
      t('tui.dialogs.experimentsSelector.hintEnter'),
      t('tui.dialogs.experimentsSelector.hintCancel'),
    );
    if (view.query.length > 0) hintParts.push(t('tui.dialogs.experimentsSelector.hintBackspace'));

    const lines: string[] = [
      currentTheme.fg('primary', '─'.repeat(width)),
      currentTheme.boldFg('primary', ` ${t('tui.dialogs.experimentsSelector.title')}`) +
        titleSuffix,
      currentTheme.fg('textMuted', ` ${hintParts.join(' · ')}`),
      '',
    ];

    if (view.query.length > 0) {
      lines.push(
        currentTheme.fg('primary', ` ${t('tui.dialogs.modelSelector.searchLabel')}`) +
          currentTheme.fg('text', view.query),
      );
    }

    if (view.items.length === 0) {
      lines.push(currentTheme.fg('textMuted', '   ' + t('tui.dialogs.modelSelector.noMatches')));
    }

    // Rows wrap to different heights, so with a terminal height the window
    // is budgeted in lines (centered on the selection) rather than the
    // item-count page slice; without one the page slice renders as before.
    const renderedItems = view.items.map((feature, i) =>
      this.renderFeature(feature, i === view.selectedIndex, width),
    );
    const terminalRows = this.opts.terminalRows?.();
    let visibleStart = view.page.start;
    let visibleEnd = view.page.end;
    if (terminalRows !== undefined && Number.isFinite(terminalRows) && terminalRows > 0) {
      // Lines around the items: blank, above/below indicators, Apply, border.
      const maxLines = Math.max(1, Math.floor(terminalRows) - lines.length - 5);
      const window = centeredWindowByLines(
        renderedItems.map((itemLines) => itemLines.length),
        view.selectedIndex,
        maxLines,
      );
      visibleStart = window.start;
      visibleEnd = window.end;
    }
    if (visibleStart > 0) {
      lines.push(
        currentTheme.fg(
          'textMuted',
          ` ${t('tui.dialogs.experimentsSelector.moreAbove', { count: visibleStart })}`,
        ),
      );
    }
    const regions: ListRowRegion[] = [];
    for (let i = visibleStart; i < visibleEnd; i++) {
      const start = lines.length;
      lines.push(...renderedItems[i]!);
      regions.push({ start, end: lines.length, index: i });
    }
    this.mouse.setRegions(regions);

    lines.push('');
    if (view.query.length > 0) {
      lines.push(
        currentTheme.fg(
          'textMuted',
          ` ${String(view.items.length)} / ${String(this.opts.features.length)}`,
        ),
      );
    } else if (visibleEnd < view.items.length) {
      lines.push(
        currentTheme.fg(
          'textMuted',
          ` ${t('tui.dialogs.experimentsSelector.more', { count: view.items.length - visibleEnd })}`,
        ),
      );
    }
    lines.push(this.renderApplyButton());
    lines.push(currentTheme.fg('primary', '─'.repeat(width)));
    return lines.map((line) => truncateToWidth(line, width, ELLIPSIS));
  }

  private apply(): void {
    const changes = this.draftChanges();
    if (changes.length > 0) this.opts.onApply(changes);
  }

  protected createElements(): LabElements {
    const searchHint = span(`  ${t('tui.dialogs.modelSelector.searchHint')}`, {
      color: themeColor('textMuted'),
    });
    const title = singleLine('');
    title.append(
      span(t('tui.dialogs.experimentsSelector.title'), {
        color: themeColor('primary'),
        bold: true,
      }),
      searchHint,
    );
    const query = span('', { color: themeColor('text') });
    const search = singleLine('');
    search.append(
      span(t('tui.dialogs.modelSelector.searchLabel'), { color: themeColor('primary') }),
      query,
    );
    const applyButton = singleLine(t('tui.dialogs.experimentsSelector.applyButton'), {
      flexShrink: 0,
      userSelect: 'none',
    });
    const applyRow = new Box();
    Object.assign(applyRow.style, { flexDirection: 'row', paddingLeft: 1 });
    const summary = span('', {});
    const summaryLine = singleLine('');
    summaryLine.append(span('  ', { userSelect: 'none' }), summary);
    applyRow.append(applyButton, summaryLine);
    const elements: LabElements = {
      root: ruledFrame(),
      searchHint,
      hint: singleLine('', { color: themeColor('textMuted') }),
      search,
      query,
      noMatches: singleLine(t('tui.dialogs.modelSelector.noMatches'), {
        color: themeColor('textMuted'),
      }),
      rows: new Box(),
      tally: singleLine('', { color: themeColor('textMuted') }),
      applyButton,
      summary,
      items: [],
    };
    this.press.watch(elements.root);
    elements.root.addEventListener('wheel', (event) => {
      if (!this.focused) return;
      event.preventDefault();
      const view = this.list.view();
      if (view.page.pageCount > 1 && event.deltaY !== 0) {
        const before = view.selectedIndex;
        if (event.deltaY < 0) this.list.pageUp();
        else this.list.pageDown();
        if (this.list.view().selectedIndex !== before) this.updateElements();
      }
    });
    elements.root.append(
      indented(1, title),
      indented(1, elements.hint),
      blankRow(),
      indented(1, search),
      indented(3, elements.noMatches),
      elements.rows,
      blankRow(),
      indented(1, elements.tally),
      applyRow,
    );
    this.buttons.set('apply', applyButton, () => {
      this.apply();
    });
    return elements;
  }

  protected syncElements(elements: LabElements): void {
    const view = this.list.view();
    const hintParts = [t('tui.dialogs.experimentsSelector.hintNavigate')];
    if (view.page.pageCount > 1) hintParts.push(t('tui.dialogs.experimentsSelector.hintPage'));
    hintParts.push(
      t('tui.dialogs.experimentsSelector.hintSpace'),
      t('tui.dialogs.experimentsSelector.hintEnter'),
      t('tui.dialogs.experimentsSelector.hintCancel'),
    );
    if (view.query.length > 0) hintParts.push(t('tui.dialogs.experimentsSelector.hintBackspace'));
    elements.hint.textContent = hintParts.join(' · ');
    elements.searchHint.hidden = view.query.length > 0;
    elements.search.hidden = view.query.length === 0;
    elements.query.textContent = view.query;
    elements.noMatches.hidden = view.items.length > 0;
    const shown = view.items.slice(view.page.start, view.page.end);
    if (
      elements.items.length !== shown.length ||
      elements.items.some((row, offset) => row.item !== shown[offset])
    ) {
      elements.items = shown.map((item) => this.itemRow(item));
      elements.rows.replaceChildren(...elements.items.map((row) => row.element));
    }
    elements.items.forEach((row, offset) => {
      row.index = view.page.start + offset;
      this.showItem(row, row.index === view.selectedIndex);
    });
    const more = view.items.length - view.page.end;
    elements.tally.hidden = view.query.length === 0 && more <= 0;
    elements.tally.textContent =
      view.query.length > 0
        ? `${String(view.items.length)} / ${String(this.opts.features.length)}`
        : t('tui.dialogs.experimentsSelector.more', { count: more });
    const count = this.draftChanges().length;
    Object.assign(elements.applyButton.style, {
      color: themeColor(count === 0 ? 'textDim' : 'primary'),
      bold: count > 0,
    });
    this.buttons.get('apply')!.disabled = count === 0;
    elements.summary.textContent =
      count === 0
        ? t('tui.dialogs.experimentsSelector.noChanges')
        : t(
            count === 1
              ? 'tui.dialogs.experimentsSelector.changeCount_one'
              : 'tui.dialogs.experimentsSelector.changeCount_other',
            { count },
          );
    elements.summary.style.color = themeColor(count === 0 ? 'textMuted' : 'success');
  }

  private itemRow(feature: ExperimentalFeatureState): LabItemRow {
    const { line, pointer, label: title } = choiceLine(featureTitle(feature));
    const status = new Span('');
    line.append('  ', status);
    const detail = singleLine('', { color: themeColor('textMuted') });
    const element = new Box();
    element.append(line, indented(4, detail));
    const description = wrapped(featureDescription(feature), 'textMuted');
    if (description !== undefined) element.append(indented(4, description));
    const row: LabItemRow = { element, item: feature, pointer, title, status, detail, index: 0 };
    this.press.bindListItem(element, this.list, {
      active: () => this.focused,
      shownAt: this.shownAt,
      index: () => row.index,
      onChange: () => this.updateElements(),
      activate: (chosen) => this.toggleDraft(chosen),
    });
    return row;
  }

  private showItem(row: LabItemRow, selected: boolean): void {
    showChoice(row.pointer, row.title, selected);
    const enabled = this.effectiveEnabled(row.item);
    row.status.textContent = enabled
      ? t('tui.dialogs.experimentsSelector.statusEnabled')
      : t('tui.dialogs.experimentsSelector.statusDisabled');
    row.status.style.color = themeColor(enabled ? 'success' : 'textDim');
    const detail = featureDetail(row.item);
    row.detail.textContent = this.isDraftChanged(row.item)
      ? `${detail}${t('tui.dialogs.experimentsSelector.modifiedSuffix')}`
      : detail;
  }

  private toggleDraft(feature: ExperimentalFeatureState): void {
    if (isLocked(feature)) return;

    const enabled = !this.effectiveEnabled(feature);
    if (enabled === feature.enabled) {
      this.draft.delete(feature.id);
      return;
    }
    this.draft.set(feature.id, enabled);
  }

  private effectiveEnabled(feature: ExperimentalFeatureState): boolean {
    return this.draft.get(feature.id) ?? feature.enabled;
  }

  private isDraftChanged(feature: ExperimentalFeatureState): boolean {
    return this.effectiveEnabled(feature) !== feature.enabled;
  }

  private draftChanges(): ExperimentalFeatureDraftChange[] {
    const changes: ExperimentalFeatureDraftChange[] = [];
    for (const feature of this.opts.features) {
      if (this.isDraftChanged(feature)) {
        changes.push({ id: feature.id, enabled: this.effectiveEnabled(feature) });
      }
    }
    return changes;
  }

  private renderApplyButton(): string {
    const changes = this.draftChanges();
    const count = changes.length;
    const label = t('tui.dialogs.experimentsSelector.applyButton');
    const summary =
      count === 0
        ? t('tui.dialogs.experimentsSelector.noChanges')
        : t(
            count === 1
              ? 'tui.dialogs.experimentsSelector.changeCount_one'
              : 'tui.dialogs.experimentsSelector.changeCount_other',
            { count },
          );
    const button =
      count === 0 ? currentTheme.fg('textDim', label) : currentTheme.boldFg('primary', label);
    const summaryText =
      count === 0 ? currentTheme.fg('textMuted', summary) : currentTheme.fg('success', summary);
    return ` ${button}  ${summaryText}`;
  }

  private renderFeature(
    feature: ExperimentalFeatureState,
    selected: boolean,
    width: number,
  ): string[] {
    const pointer = selected ? SELECT_POINTER : ' ';
    const prefix = currentTheme.fg(selected ? 'primary' : 'textDim', `  ${pointer} `);
    const title = featureTitle(feature);
    const description = featureDescription(feature);
    const label = selected ? currentTheme.boldFg('primary', title) : currentTheme.fg('text', title);
    const enabled = this.effectiveEnabled(feature);
    const status = enabled
      ? t('tui.dialogs.experimentsSelector.statusEnabled')
      : t('tui.dialogs.experimentsSelector.statusDisabled');
    const statusText = enabled
      ? currentTheme.fg('success', status)
      : currentTheme.fg('textDim', status);
    const detail = this.isDraftChanged(feature)
      ? `${featureDetail(feature)}${t('tui.dialogs.experimentsSelector.modifiedSuffix')}`
      : featureDetail(feature);
    const lines = [
      `${prefix}${label}  ${statusText}`,
      currentTheme.fg('textMuted', `    ${detail}`),
    ];
    const descriptionWidth = Math.max(1, width - 4);
    for (const line of wrapText(description, descriptionWidth)) {
      lines.push(currentTheme.fg('textMuted', `    ${line}`));
    }
    return lines;
  }
}

function isLocked(feature: ExperimentalFeatureState): boolean {
  return (
    feature.source === 'env' ||
    feature.source === 'master-env' ||
    feature.source === 'beta-config'
  );
}

interface LabElements {
  readonly root: Box;
  readonly searchHint: Span;
  readonly hint: TextBlock;
  readonly search: TextBlock;
  readonly query: Span;
  readonly noMatches: TextBlock;
  readonly rows: Box;
  readonly tally: TextBlock;
  readonly applyButton: TextBlock;
  readonly summary: Span;
  items: LabItemRow[];
}

interface LabItemRow {
  readonly element: Box;
  readonly item: ExperimentalFeatureState;
  readonly pointer: Span;
  readonly title: Span;
  readonly status: Span;
  readonly detail: TextBlock;
  index: number;
}

function featureDetail(feature: ExperimentalFeatureState): string {
  const source = sourceLabel(feature);
  const idPart = t('tui.dialogs.experimentsSelector.featureId', { id: feature.id });
  if (feature.source === 'env' || feature.source === 'master-env') {
    return `${idPart} · ${source}`;
  }
  return `${idPart} · ${source} · ${feature.env}`;
}

function sourceLabel(feature: ExperimentalFeatureState): string {
  switch (feature.source) {
    case 'master-env':
      return t('tui.dialogs.experimentsSelector.lockedByMasterEnv');
    case 'env':
      return t('tui.dialogs.experimentsSelector.lockedBy', { env: feature.env });
    case 'config':
      return t('tui.dialogs.experimentsSelector.sourceConfig');
    case 'beta-config':
      return t('tui.dialogs.experimentsSelector.sourceBetaConfig');
    case 'default':
      return t('tui.dialogs.experimentsSelector.sourceDefault');
  }
}

function featureTitle(feature: ExperimentalFeatureState): string {
  const key = `tui.dialogs.experimentsSelector.features.${feature.id}.title` as const;
  const translated = t(key);
  return translated === key ? feature.title : translated;
}

function featureDescription(feature: ExperimentalFeatureState): string {
  const key = `tui.dialogs.experimentsSelector.features.${feature.id}.description` as const;
  const translated = t(key);
  return translated === key ? feature.description : translated;
}
