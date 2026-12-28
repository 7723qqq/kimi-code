import {
  Key,
  matchesKey,
  truncateToWidth,
  visibleWidth,
  type TuiMouseEvent,
  type TuiMouseEventResult,
} from '@moonshot-ai/pi-tui';
import { Box, Span, themeColor, type TextBlock } from '@moonshot-ai/pi-tui/dom';
import {
  BETA_MASTER_CONFIG_KEY,
  MASTER_ENV,
  type BetaMasterSwitchState,
  type ExperimentalFeatureState,
} from '@moonshot-ai/kimi-code-sdk/lite';

import { getLocale, t } from '#/i18n';
import { SELECT_POINTER } from '#/tui/constant/symbols';
import { currentTheme } from '#/tui/theme';
import { regionAt, type ListRowRegion } from '#/tui/utils/mouse';
import { focusOnUnfocusedMouse } from '#/tui/utils/mouse-hit-test';
import { pageView } from '#/tui/utils/paging';
import { printableChar } from '#/tui/utils/printable-key';
import {
  SearchableList,
  type SearchableListView,
} from '#/tui/utils/searchable-list';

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
import { MIGRATED_EDGE_GUARD_FLAG_IDS } from './edge-guard-selector';
import type {
  ExperimentalFeatureDraftChange,
  ExperimentsSelectorOptions,
} from './experiments-selector-types';

const ELLIPSIS = '…';
const DEFAULT_BETA_STATE: BetaMasterSwitchState = {
  profile: 'cli',
  enabled: false,
  source: 'default',
  env: MASTER_ENV,
};

type SelectorGroup = 'beta' | 'experimental';

type SelectorItem =
  | {
      readonly kind: 'beta-master';
      readonly id: string;
      readonly title: string;
      readonly description: string;
      readonly group: 'beta';
      readonly state: BetaMasterSwitchState;
    }
  | {
      readonly kind: 'feature';
      readonly id: string;
      readonly title: string;
      readonly description: string;
      readonly group: SelectorGroup;
      readonly feature: ExperimentalFeatureState;
    };

function localizedFeatureTitle(feature: ExperimentalFeatureState): string {
  if (getLocale() === 'en') return feature.title;
  const key = `tui.dialogs.experimentsSelector.features.${feature.id}.title`;
  const translated = t(key as never);
  return translated === key ? feature.title : translated;
}

function localizedFeatureDescription(feature: ExperimentalFeatureState): string {
  if (getLocale() === 'en') return feature.description;
  const key = `tui.dialogs.experimentsSelector.features.${feature.id}.description`;
  const translated = t(key as never);
  return translated === key ? feature.description : translated;
}

function renderSearchableListStatus(view: SearchableListView<unknown>): string[] {
  const lines: string[] = [];
  if (view.query.length > 0) {
    lines.push(
      currentTheme.fg('primary', ` ${t('tui.dialogs.modelSelector.searchLabel')}`) +
        currentTheme.fg('text', view.query),
    );
  }
  if (view.items.length === 0) {
    lines.push(
      currentTheme.fg(
        'textMuted',
        `   ${t('tui.dialogs.modelSelector.noMatches')}`,
      ),
    );
  }
  return lines;
}

export class AlignedExperimentsSelectorComponent extends ElementDialog<LabElements> {
  private readonly opts: ExperimentsSelectorOptions;
  private readonly betaState: BetaMasterSwitchState;
  private readonly items: readonly SelectorItem[];
  private readonly list: SearchableList<SelectorItem>;
  private readonly draft = new Map<string, boolean>();
  private readonly shownAt = Date.now();
  private lineRegions: readonly ListRowRegion[] = [];
  private readonly buttons = new ElementButtons({
    active: () => this.focused,
    onAct: () => {
      this.updateElements();
    },
  });
  private readonly press = new PointerPressTracker();

  private view(): SearchableListView<SelectorItem> {
    const view = this.list.view();
    return { ...view, page: pageView(view.items.length, view.selectedIndex, 8) };
  }

  constructor(opts: ExperimentsSelectorOptions) {
    super();
    this.opts = opts;
    this.betaState = opts.betaState ?? DEFAULT_BETA_STATE;
    const visibleFeatures = opts.features.filter(
      (feature) => feature.stage !== 'ga' && !MIGRATED_EDGE_GUARD_FLAG_IDS.has(feature.id),
    );
    const betaItems: SelectorItem[] = [
      {
        kind: 'beta-master',
        id: BETA_MASTER_CONFIG_KEY,
        title: t('tui.dialogs.experimentsSelector.betaMasterTitle'),
        description: t('tui.dialogs.experimentsSelector.betaMasterDescription'),
        group: 'beta',
        state: this.betaState,
      },
      ...visibleFeatures
        .filter((feature) => feature.stage === 'beta')
        .map(
          (feature): SelectorItem => ({
            kind: 'feature',
            id: feature.id,
            title: localizedFeatureTitle(feature),
            description: localizedFeatureDescription(feature),
            group: 'beta',
            feature,
          }),
        ),
    ];
    const experimentalItems: SelectorItem[] = visibleFeatures
      .filter((feature) => feature.stage === 'experimental')
      .map(
        (feature): SelectorItem => ({
          kind: 'feature',
          id: feature.id,
          title: localizedFeatureTitle(feature),
          description: localizedFeatureDescription(feature),
          group: 'experimental',
          feature,
        }),
      );
    this.items = [...betaItems, ...experimentalItems];
    this.list = new SearchableList({
      items: this.items,
      toSearchText: (item) => `${item.title} ${item.id} ${item.description} ${item.group}`,
      searchable: true,
    });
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
      const selected = this.list.selected();
      if (selected !== undefined) this.toggleDraft(selected);
      return;
    }
    this.list.handleKey(data);
  }

  handleMouse(event: TuiMouseEvent): TuiMouseEventResult | undefined {
    if (this.elements?.root.isConnected !== true) {
      if (event.screenX !== event.x || event.screenY !== event.y) return undefined;
      const region = regionAt(this.lineRegions, event);
      if (region === undefined) return undefined;
      if (event.type === 'press') {
        this.list.moveTo(region.index);
        return { handled: true, render: true };
      }
      if (event.type === 'click') {
        const item = this.items[region.index];
        if (item !== undefined) this.toggleDraft(item);
        return { handled: true, render: true };
      }
      return { handled: true };
    }
    return this.focused ? undefined : focusOnUnfocusedMouse(event);
  }

  render(width: number): string[] {
    const view = this.view();
    const titleSuffix =
      view.query.length === 0
        ? currentTheme.fg(
            'textMuted',
            `  ${t('tui.dialogs.modelSelector.searchHint')}`,
          )
        : '';
    const hintParts = [t('tui.dialogs.experimentsSelector.hintNavigate')];
    if (view.page.pageCount > 1) {
      hintParts.push(t('tui.dialogs.experimentsSelector.hintPage'));
    }
    hintParts.push(
      t('tui.dialogs.experimentsSelector.hintSpace'),
      t('tui.dialogs.experimentsSelector.hintEnter'),
      t('tui.dialogs.experimentsSelector.hintCancel'),
    );
    if (view.query.length > 0) {
      hintParts.push(
        t('tui.dialogs.experimentsSelector.hintBackspace'),
      );
    }

    const lines: string[] = [
      currentTheme.fg('primary', '─'.repeat(width)),
      currentTheme.boldFg(
        'primary',
        ` ${t('tui.dialogs.experimentsSelector.alignedTitle')}`,
      ) + titleSuffix,
      currentTheme.fg('textMuted', ` ${hintParts.join(' · ')}`),
      '',
      ...renderSearchableListStatus(view),
    ];
    const regions: ListRowRegion[] = [];
    let currentGroup: SelectorGroup | undefined;
    for (let i = view.page.start; i < view.page.end; i++) {
      const item = view.items[i];
      if (item === undefined) continue;
      if (item.group !== currentGroup) {
        if (currentGroup !== undefined) lines.push('');
        currentGroup = item.group;
        const [heading, groupHint] = groupHeadings(item.group);
        lines.push(
          truncateToWidth(
            currentTheme.boldFg('textStrong', ` ${heading}`) +
              currentTheme.fg('textMuted', groupHint),
            Math.max(1, width),
          ),
        );
      }
      const selected = i === view.selectedIndex;
      const start = lines.length;
      lines.push(...this.renderItem(item, selected, width));
      regions.push({ start, end: lines.length, index: i });
    }
    this.lineRegions = regions;

    lines.push('');
    if (view.query.length > 0) {
      lines.push(
        currentTheme.fg(
          'textMuted',
          ` ${String(view.items.length)} / ${String(this.items.length)}`,
        ),
      );
    } else if (view.page.end < view.items.length) {
      lines.push(
        currentTheme.fg(
          'textMuted',
          ` ▼ ${String(view.items.length - view.page.end)} more`,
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
    const searchHint = span(
      `  ${t('tui.dialogs.modelSelector.searchHint')}`,
      { color: themeColor('textMuted') },
    );
    const title = singleLine('');
    title.append(
      span(t('tui.dialogs.experimentsSelector.alignedTitle'), {
        color: themeColor('primary'),
        bold: true,
      }),
      searchHint,
    );
    const query = span('', { color: themeColor('text') });
    const search = singleLine('');
    search.append(
      span(t('tui.dialogs.modelSelector.searchLabel'), {
        color: themeColor('primary'),
      }),
      query,
    );
    const applyButton = singleLine(
      t('tui.dialogs.experimentsSelector.applyButton'),
      { flexShrink: 0, userSelect: 'none' },
    );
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
      const view = this.view();
      if (view.page.pageCount > 1 && event.deltaY !== 0) {
        const before = view.selectedIndex;
        if (event.deltaY < 0) this.list.pageUp();
        else this.list.pageDown();
        if (this.view().selectedIndex !== before) this.updateElements();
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
    const view = this.view();
    const hintParts = [t('tui.dialogs.experimentsSelector.hintNavigate')];
    if (view.page.pageCount > 1) {
      hintParts.push(t('tui.dialogs.experimentsSelector.hintPage'));
    }
    hintParts.push(
      t('tui.dialogs.experimentsSelector.hintSpace'),
      t('tui.dialogs.experimentsSelector.hintEnter'),
      t('tui.dialogs.experimentsSelector.hintCancel'),
    );
    if (view.query.length > 0) {
      hintParts.push(t('tui.dialogs.experimentsSelector.hintBackspace'));
    }
    elements.hint.textContent = hintParts.join(' · ');
    elements.searchHint.hidden = view.query.length > 0;
    elements.search.hidden = view.query.length === 0;
    elements.query.textContent = view.query;
    elements.noMatches.hidden = view.items.length > 0;
    const shown = view.items.slice(view.page.start, view.page.end);
    if (elements.items.length !== shown.length || elements.items.some((row, offset) => row.item !== shown[offset])) {
      elements.items = shown.map((item) => this.itemRow(item));
      elements.rows.replaceChildren(...groupedRows(elements.items));
    }
    elements.items.forEach((row, offset) => {
      row.index = view.page.start + offset;
      this.showItem(row, row.index === view.selectedIndex);
    });
    const more = view.items.length - view.page.end;
    elements.tally.hidden = view.query.length === 0 && more <= 0;
    elements.tally.textContent =
      view.query.length > 0
        ? `${String(view.items.length)} / ${String(this.items.length)}`
        : `▼ ${String(more)} more`;
    const count = this.draftChanges().length;
    Object.assign(elements.applyButton.style, {
      color: themeColor(count === 0 ? 'textDim' : 'primary'),
      bold: count > 0,
    });
    const applyButton = this.buttons.get('apply');
    if (applyButton !== undefined) applyButton.disabled = count === 0;
    elements.summary.textContent = this.summaryText(count);
    elements.summary.style.color = themeColor(count === 0 ? 'textMuted' : 'success');
  }

  private itemRow(item: SelectorItem): LabItemRow {
    const { line, pointer, label: title } = choiceLine(item.title);
    const status = new Span('');
    line.append('  ', status);
    const detail = singleLine('', { color: themeColor('textMuted') });
    const element = new Box();
    element.append(line, indented(4, detail));
    const description = wrapped(item.description, 'textMuted');
    if (description !== undefined) element.append(indented(4, description));
    const row: LabItemRow = { element, item, pointer, title, status, detail, index: 0 };
    this.press.bindListItem(element, this.list, {
      active: () => this.focused,
      shownAt: this.shownAt,
      index: () => row.index,
      onChange: () => {
        this.updateElements();
      },
      activate: (chosen) => {
        this.toggleDraft(chosen);
      },
    });
    return row;
  }

  private showItem(row: LabItemRow, selected: boolean): void {
    showChoice(row.pointer, row.title, selected);
    const enabled = this.effectiveItemEnabled(row.item);
    row.status.textContent = enabled
      ? t('tui.dialogs.experimentsSelector.statusEnabled')
      : t('tui.dialogs.experimentsSelector.statusDisabled');
    row.status.style.color = themeColor(enabled ? 'success' : 'textDim');
    const detail = this.itemDetail(row.item);
    row.detail.textContent = this.isDraftChanged(row.item)
      ? `${detail}${t('tui.dialogs.experimentsSelector.modifiedSuffix')}`
      : detail;
  }

  private effectiveBetaMasterEnabled(): boolean {
    if (this.betaState.source === 'env') return true;
    return this.draft.get(BETA_MASTER_CONFIG_KEY) ?? this.betaState.enabled;
  }

  private baselineItemEnabled(item: SelectorItem): boolean {
    if (item.kind === 'beta-master') return item.state.enabled;
    const { feature } = item;
    if (feature.source === 'env') return feature.enabled;
    if (feature.stage === 'beta' && this.effectiveBetaMasterEnabled()) return true;
    if (feature.configValue !== undefined) return feature.configValue;
    if (feature.source === 'master-env' || feature.source === 'beta-config') return false;
    return feature.enabled;
  }

  private isItemLocked(item: SelectorItem): boolean {
    if (item.kind === 'beta-master') return item.state.source === 'env';
    if (item.feature.source === 'env') return true;
    if (item.feature.stage === 'beta' && this.effectiveBetaMasterEnabled()) return true;
    return false;
  }

  private toggleDraft(item: SelectorItem): void {
    if (this.isItemLocked(item)) return;
    const next = !this.effectiveItemEnabled(item);
    const initial =
      item.kind === 'beta-master'
        ? item.state.enabled
        : (item.feature.configValue ??
          (item.feature.source === 'master-env' || item.feature.source === 'beta-config'
            ? false
            : item.feature.enabled));
    if (next === initial) {
      this.draft.delete(item.id);
      return;
    }
    this.draft.set(item.id, next);
  }

  private effectiveItemEnabled(item: SelectorItem): boolean {
    if (item.kind === 'beta-master') return this.effectiveBetaMasterEnabled();
    if (item.feature.source === 'env') return item.feature.enabled;
    if (item.feature.stage === 'beta' && this.effectiveBetaMasterEnabled()) return true;
    if (this.draft.has(item.id)) return this.draft.get(item.id) ?? false;
    return this.baselineItemEnabled(item);
  }

  private isDraftChanged(item: SelectorItem): boolean {
    if (this.isItemLocked(item)) return false;
    return this.draft.has(item.id);
  }

  private draftChanges(): ExperimentalFeatureDraftChange[] {
    const changes: ExperimentalFeatureDraftChange[] = [];
    for (const item of this.items) {
      if (this.isDraftChanged(item)) {
        const enabled = this.draft.get(item.id);
        if (enabled !== undefined) changes.push({ id: item.id, enabled });
      }
    }
    return changes;
  }

  private summaryText(count: number): string {
    if (count === 0) return t('tui.dialogs.experimentsSelector.noChanges');
    return t(
      count === 1
        ? 'tui.dialogs.experimentsSelector.changeCount_one'
        : 'tui.dialogs.experimentsSelector.changeCount_other',
      { count },
    );
  }

  private renderApplyButton(): string {
    const changes = this.draftChanges();
    const count = changes.length;
    const label = t('tui.dialogs.experimentsSelector.applyButton');
    const summary = this.summaryText(count);
    const button =
      count === 0
        ? currentTheme.fg('textDim', label)
        : currentTheme.boldFg('primary', label);
    const summaryText =
      count === 0 ? currentTheme.fg('textMuted', summary) : currentTheme.fg('success', summary);
    return ` ${button}  ${summaryText}`;
  }

  private renderItem(item: SelectorItem, selected: boolean, width: number): string[] {
    const pointer = selected ? SELECT_POINTER : ' ';
    const prefix = currentTheme.fg(selected ? 'primary' : 'textDim', `  ${pointer} `);
    const label = selected
      ? currentTheme.boldFg('primary', item.title)
      : currentTheme.fg('text', item.title);
    const enabled = this.effectiveItemEnabled(item);
    const status = enabled
      ? t('tui.dialogs.experimentsSelector.statusEnabled')
      : t('tui.dialogs.experimentsSelector.statusDisabled');
    const statusText = enabled
      ? currentTheme.fg('success', status)
      : currentTheme.fg('textDim', status);
    const baseDetail = this.itemDetail(item);
    const detail = this.isDraftChanged(item)
      ? `${baseDetail}${t('tui.dialogs.experimentsSelector.modifiedSuffix')}`
      : baseDetail;
    const lines = [
      `${prefix}${label}  ${statusText}`,
      currentTheme.fg('textMuted', `    ${detail}`),
    ];
    const descriptionWidth = Math.max(1, width - 4);
    for (const line of wrapText(item.description, descriptionWidth)) {
      lines.push(currentTheme.fg('textMuted', `    ${line}`));
    }
    return lines;
  }

  private itemDetail(item: SelectorItem): string {
    const idPart = t('tui.dialogs.experimentsSelector.featureId', { id: item.id });
    const locked = (env: string): string =>
      t('tui.dialogs.experimentsSelector.lockedBy', { env });
    if (item.kind === 'beta-master') {
      if (item.state.source === 'env') {
        return `${idPart} · ${locked(item.state.env)}`;
      }
      const source =
        item.state.source === 'config'
          ? t('tui.dialogs.experimentsSelector.sourceConfig')
          : item.state.source === 'default'
            ? t('tui.dialogs.experimentsSelector.sourceDefault')
            : item.state.source;
      return `${idPart} · ${source} · ${item.state.env}`;
    }
    const { feature } = item;
    const timingSuffix = effectTimingLabel(feature.effectTiming);
    if (feature.source === 'env') {
      return `${idPart} · ${locked(feature.env)}${timingSuffix}`;
    }
    if (feature.stage === 'beta' && this.betaState.source === 'env') {
      return `${idPart} · ${locked(this.betaState.env)}${timingSuffix}`;
    }
    const baseSource =
      feature.configValue !== undefined
        ? t('tui.dialogs.experimentsSelector.sourceConfig')
        : t('tui.dialogs.experimentsSelector.sourceDefault');
    return `${idPart} · ${baseSource} · ${feature.env}${timingSuffix}`;
  }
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
  readonly item: SelectorItem;
  readonly pointer: Span;
  readonly title: Span;
  readonly status: Span;
  readonly detail: TextBlock;
  index: number;
}

function groupHeadings(group: SelectorGroup): readonly [string, string] {
  return group === 'beta'
    ? [
        t('tui.dialogs.experimentsSelector.groupBetaTitle'),
        t('tui.dialogs.experimentsSelector.groupBetaHint'),
      ]
    : [
        t('tui.dialogs.experimentsSelector.groupExperimentalTitle'),
        t('tui.dialogs.experimentsSelector.groupExperimentalHint'),
      ];
}

function groupedRows(rows: readonly LabItemRow[]): Box[] {
  const out: Box[] = [];
  let group: SelectorGroup | undefined;
  for (const row of rows) {
    if (row.item.group !== group) {
      if (group !== undefined) out.push(blankRow());
      group = row.item.group;
      const [name, hint] = groupHeadings(group);
      const heading = singleLine('');
      heading.append(
        span(name, { color: themeColor('textStrong'), bold: true }),
        span(hint, { color: themeColor('textMuted') }),
      );
      out.push(indented(1, heading));
    }
    out.push(row.element);
  }
  return out;
}

function effectTimingLabel(timing: ExperimentalFeatureState['effectTiming']): string {
  switch (timing) {
    case 'immediate':
      return '';
    case 'next-session':
      return t('tui.dialogs.experimentsSelector.effectNewSessions');
    case 'restart':
      return t('tui.dialogs.experimentsSelector.effectRestart');
  }
}

function wrapText(text: string, width: number): string[] {
  const maxWidth = Math.max(1, width);
  const words = text
    .trim()
    .split(/\s+/)
    .filter((word) => word.length > 0);
  const lines: string[] = [];
  let current = '';

  for (const word of words) {
    const candidate = current.length === 0 ? word : `${current} ${word}`;
    if (visibleWidth(candidate) <= maxWidth) {
      current = candidate;
      continue;
    }
    if (current.length > 0) lines.push(current);
    current = visibleWidth(word) <= maxWidth ? word : truncateToWidth(word, maxWidth, ELLIPSIS);
  }

  if (current.length > 0) lines.push(current);
  return lines;
}
