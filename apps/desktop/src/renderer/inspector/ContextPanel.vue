<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, shallowRef, watch } from 'vue';
import { useI18n } from 'vue-i18n';
import { Button, EmptyState, Icon, Link, ScrollArea, Select, Spinner } from '@moonshot-ai/app-ui';
import { getClientApi, sessionObservationOptions, useKimiWebClient } from '@moonshot-ai/app-client/client';
import { ContextComposition } from '@moonshot-ai/app-components/support';
import { formatTokenEstimate, formatTokens } from '@moonshot-ai/app-core/lib';
import type { ReadRequestOptions, SessionContextItemSummary, SessionContextSummary } from '@moonshot-ai/app-core/api';
import ContextCallState from './ContextCallState.vue';
import ContextItemDetail from './ContextItemDetail.vue';
import { buildContextTrace } from './contextTrace';

type ViewMode = 'calls' | 'messages' | 'usage';

const props = defineProps<{ sessionId: string; selection?: { role?: string; view?: ViewMode } }>();
const { t, locale } = useI18n();
const client = useKimiWebClient();

const PAGE_LIMIT = 20;
const MAX_REQUEST_LIMIT = 500;
const root = ref<HTMLElement>();
const searchInput = ref<HTMLInputElement>();
const narrow = ref(window.innerWidth < 720);
const view = ref<ViewMode>('messages');
const grouped = computed(() => view.value === 'calls');
const queries = reactive({ messages: '', calls: '' });
const selection = reactive({ messages: '', calls: '' });
const current = computed<'calls' | 'messages'>(() => grouped.value ? 'calls' : 'messages');
const query = computed({
  get: () => queries[current.value],
  set: (value: string) => { queries[current.value] = value; },
});
const statusFilter = ref('');
const selectedFilterRoles = ref<string[]>([]);
const summary = shallowRef<SessionContextSummary | null>(null);
const tools = shallowRef<SessionContextItemSummary[]>([]);
const items = shallowRef<SessionContextItemSummary[]>([]);
const trace = computed(() => buildContextTrace(items.value));
const loading = ref(false);
const error = ref('');
const toolsOpen = ref(false);
const showEntry = ref(false);
const raw = ref(false);
const searching = computed(() => !!query.value.trim());
const wantsSearchText = computed(() => !!(queries.messages.trim() || queries.calls.trim()));
let indexed = false;
let requestSeq = 0;
let resize: ResizeObserver | undefined;

onMounted(() => {
  if (!root.value) return;
  function measure(): void {
    narrow.value = (root.value?.clientWidth || window.innerWidth) < 720;
  }
  measure();
  resize = new ResizeObserver(measure);
  resize.observe(root.value);
});
onBeforeUnmount(() => {
  requestSeq++;
  resize?.disconnect();
});

async function fetchContext(options?: ReadRequestOptions): Promise<void> {
  const sid = props.sessionId;
  const seq = ++requestSeq;
  error.value = '';
  loading.value = !!sid;
  if (!sid) return;
  const includeSearchText = wantsSearchText.value;
  try {
    const api = getClientApi();
    const next: SessionContextItemSummary[] = [];
    let firstSummary: SessionContextSummary | undefined;
    let definitions: SessionContextItemSummary[] = [];
    let total: number | undefined;
    // Only keep one session snapshot. Page requests are bounded; search and pairing
    // operate on the complete set of outlines, not the 20 currently visible rows.
    for (;;) {
      const res = await api.getSessionContextItems(sid, {
        offset: next.length, limit: MAX_REQUEST_LIMIT, includeSearchText,
      }, options);
      if (seq !== requestSeq || props.sessionId !== sid) return;
      if (!firstSummary) {
        firstSummary = res.summary;
        definitions = res.tools;
        total = res.total;
      }
      if (res.summary.session_id !== sid || total !== res.total || (res.has_more && res.items.length === 0)) {
        throw new Error(t('inspector.snapshotChanged'));
      }
      next.push(...res.items);
      if (!res.has_more || next.length >= res.total) break;
    }
    if (!firstSummary || next.length !== total || new Set(next.map((item) => item.id)).size !== total) {
      throw new Error(t('inspector.snapshotChanged'));
    }
    const initial = !summary.value;
    indexed = includeSearchText;
    summary.value = firstSummary;
    tools.value = definitions;
    items.value = next;
    if (initial) {
      view.value = props.selection?.role ? 'messages'
        : props.selection?.view ?? (trace.value.calls.length > 0 ? 'calls' : 'usage');
      await nextTick();
      const panel = root.value;
      if (panel?.closest('[role="dialog"]')?.contains(document.activeElement)) {
        panel.querySelector<HTMLElement>('nav [aria-pressed="true"]')?.focus({ preventScroll: true });
      }
    }
  } catch (err) {
    if (seq !== requestSeq || props.sessionId !== sid) return;
    if (err instanceof Error && err.name === 'AbortError') return;
    error.value = err instanceof Error ? err.message : String(err);
  } finally {
    if (seq === requestSeq) loading.value = false;
  }
}

watch(
  [() => props.sessionId, () => props.selection],
  () => {
    const role = props.selection?.role;
    selectedFilterRoles.value = role ? [role] : [];
    queries.messages = queries.calls = '';
    selection.messages = selection.calls = '';
    statusFilter.value = '';
    summary.value = null;
    tools.value = [];
    items.value = [];
    indexed = false;
    toolsOpen.value = false;
    showEntry.value = false;
    raw.value = false;
    void fetchContext();
  },
  { immediate: true },
);

watch(wantsSearchText, (needed) => {
  if (needed && !indexed) void fetchContext();
});

watch(
  [
    () => client.status.value?.ctxUsed,
    () => client.status.value?.ctxMax,
    () => client.status.value?.modelId,
    () => client.activity.value,
    () => client.compaction?.value?.status,
  ],
  ([used, max, model, activity, compactStatus], [prevUsed, prevMax, prevModel, prevActivity, prevCompactStatus]) => {
    if (!props.sessionId) return;
    const settled = prevCompactStatus === 'running' && compactStatus !== 'running';
    if (used !== prevUsed || max !== prevMax || model !== prevModel || activity !== prevActivity || settled) {
      void fetchContext(sessionObservationOptions(props.sessionId));
    }
  },
);

const captured = computed(() => new Date(summary.value?.captured_at ?? 0).toLocaleTimeString(
  locale.value, { hour: '2-digit', minute: '2-digit', second: '2-digit', hour12: false },
));
const roleOptions = computed(() => (summary.value?.groups ?? []).map((group) => group.role));
const filterOptions = computed(() => grouped.value
  ? [{ value: '', label: t('inspector.allStatuses') }, ...['success', 'error', 'pending'].map(
    (value) => ({ value, label: t(`inspector.callStatus.${value}`) }),
  )]
  : [{ value: '', label: t('inspector.allCategories') }, ...roleOptions.value.map(
    (value) => ({ value, label: t(`inspector.role.${value}`, value) }),
  )]);
const filterValue = computed(() => {
  if (grouped.value) return statusFilter.value;
  if (selectedFilterRoles.value.length > 1) return 'multiple';
  return selectedFilterRoles.value[0] ?? '';
});
const filtering = computed(() => !!filterValue.value || searching.value);
const groupDefinitions = computed(() => !grouped.value && !filtering.value && tools.value.length > 0);
const definitionSize = computed(() => tools.value.reduce((acc, item) => acc + item.tokens, 0));

function setFilter(value: string): void {
  if (grouped.value) statusFilter.value = value;
  else selectedFilterRoles.value = value ? [value] : [];
}

function toggleRole(role: string): void {
  selectedFilterRoles.value = selectedFilterRoles.value.includes(role)
    ? selectedFilterRoles.value.filter((value) => value !== role)
    : [...selectedFilterRoles.value, role];
}

function clearFilters(): void {
  query.value = '';
  setFilter('');
  searchInput.value?.focus();
}

function itemLabel(item: SessionContextItemSummary): string {
  if (item.segment === 'tool_call' && item.name) return t('inspector.callName', { name: item.name });
  return item.segment ? t(`inspector.segment.${item.segment}`) : t(`inspector.role.${item.role}`, item.role);
}

function matchesQuery(item: SessionContextItemSummary, term: string): boolean {
  if (!term) return true;
  const call = trace.value.byItem.get(item.id);
  const text = [
    item.sequence !== undefined ? `#${item.sequence}` : '',
    itemLabel(item), t(`inspector.role.${item.role}`, item.role), item.name, item.preview,
    item.tool_call_id, item.search_text,
  ];
  if (grouped.value && call) {
    text.push(`#${call.index}`, t(`inspector.callStatus.${call.status}`), call.title,
      call.response?.preview, call.response?.search_text);
  }
  return text.some((part) => part?.toLowerCase().includes(term));
}

const navigableItems = computed<SessionContextItemSummary[]>(() => {
  const term = query.value.trim().toLowerCase();
  if (grouped.value) {
    return trace.value.calls.filter((call) => !statusFilter.value || statusFilter.value === call.status)
      .map((call) => call.request).filter((item) => matchesQuery(item, term));
  }
  const roles = selectedFilterRoles.value;
  const rows = items.value.slice();
  if (!groupDefinitions.value || toolsOpen.value) {
    rows.splice(rows[0]?.id === 'system' ? 1 : 0, 0, ...tools.value);
  }
  return rows.filter((item) => (roles.length === 0 || roles.includes(item.role)) && matchesQuery(item, term));
});
const total = computed(() => navigableItems.value.length);
const selectedIndex = computed(() => Math.max(0,
  navigableItems.value.findIndex((item) => item.id === selection[current.value]),
));
const selectedItem = computed(() => navigableItems.value[selectedIndex.value]);
const page = computed(() => Math.floor(selectedIndex.value / PAGE_LIMIT));
const pageCount = computed(() => Math.ceil(total.value / PAGE_LIMIT));
const rows = computed(() => navigableItems.value.slice(page.value * PAGE_LIMIT, (page.value + 1) * PAGE_LIMIT)
  .map((item) => {
    const call = grouped.value ? trace.value.byItem.get(item.id) : undefined;
    const name = item.segment === 'tool_call' ? '' : item.name;
    return {
      item, call, number: call?.index ?? item.sequence,
      label: call ? item.name : itemLabel(item),
      preview: call ? call.title : [name, item.preview].filter(Boolean).join(' · '),
    };
  }));
const noRecords = computed(() => !total.value && !(groupDefinitions.value && !toolsOpen.value));
const noCalls = computed(() => grouped.value && trace.value.calls.length === 0);

function selectedButton(): HTMLButtonElement | undefined {
  return root.value?.querySelector<HTMLButtonElement>('.trace-entry[aria-pressed="true"]') ?? undefined;
}

function changeView(next: ViewMode, role?: string): void {
  view.value = next;
  showEntry.value = false;
  if (role !== undefined) {
    queries.messages = '';
    selection.messages = '';
    selectedFilterRoles.value = [role];
    void nextTick(() => (narrow.value ? searchInput.value : selectedButton())?.focus());
  }
}

function selectItem(item: SessionContextItemSummary, open = true): void {
  selection[current.value] = item.id;
  showEntry.value = open;
  void nextTick(() => {
    if (narrow.value && open) {
      if (!(document.activeElement?.closest('.trace-toolbar'))) {
        root.value?.querySelector<HTMLElement>('.message-back')?.focus();
      }
    } else if (open && !document.activeElement?.closest('.trace-toolbar')) {
      selectedButton()?.focus({ preventScroll: true });
    }
  });
}

function jumpTo(item: SessionContextItemSummary): void {
  changeView(grouped.value ? 'messages' : 'calls');
  if (!navigableItems.value.some((entry) => entry.id === item.id)) {
    query.value = '';
    setFilter('');
  }
  selectItem(item);
}

function backToList(): void {
  showEntry.value = false;
  void nextTick(() => selectedButton()?.focus());
}

function navigateItem(direction: number): void {
  const next = navigableItems.value[selectedIndex.value + direction];
  if (next) selectItem(next);
}

function goToPage(next: number): void {
  const target = navigableItems.value[next * PAGE_LIMIT];
  if (target) selectItem(target, false);
}

function onKeydown(event: KeyboardEvent): void {
  if (event.defaultPrevented || event.isComposing || event.ctrlKey || event.altKey || event.metaKey
    || event.shiftKey || view.value === 'usage' || !selectedItem.value) return;
  if (event.target instanceof Element && event.target.closest('input,textarea,select,[role="combobox"],[contenteditable]')) return;
  if (event.key === 'Escape' && narrow.value && showEntry.value) backToList();
  else if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') navigateItem(event.key === 'ArrowLeft' ? -1 : 1);
  else return;
  event.preventDefault();
  event.stopPropagation();
}

watch([view, query, filterValue, selectedFilterRoles], () => {
  if (view.value === 'usage') return;
  if (!navigableItems.value.some((item) => item.id === selection[current.value])) selection[current.value] = '';
  showEntry.value = false;
}, { flush: 'sync' });
watch([selectedItem, page, view, showEntry], () => {
  if (!selectedItem.value) showEntry.value = false;
  if (!narrow.value || !showEntry.value) selectedButton()?.scrollIntoView?.({ block: 'nearest' });
}, { flush: 'post' });
</script>

<template>
  <section ref="root" class="model-inspector" data-testid="inspector" :aria-label="t('inspector.title')" @keydown="onKeydown">
    <div v-if="error" class="current-error" role="alert">
      <span>{{ error }}</span>
      <Button variant="secondary" @click="fetchContext()">{{ t('inspector.retry') }}</Button>
    </div>
    <div v-if="loading && !summary" class="current-loading"><Spinner size="sm" /></div>
    <EmptyState v-else-if="!sessionId" :title="t('inspector.selectSession')" />
    <template v-else-if="summary">
      <div class="trace-bar">
        <nav class="trace-nav" :aria-label="t('inspector.viewLabel')">
          <button type="button" data-view="calls" :aria-pressed="grouped" @click="changeView('calls')">
            {{ t('inspector.callsView') }} <small>{{ trace.calls.length }}</small>
          </button>
          <button type="button" data-view="messages" :aria-pressed="view === 'messages'" @click="changeView('messages')">
            {{ t('inspector.messageOrder') }} <small>{{ items.length + tools.length }}</small>
          </button>
          <button type="button" data-view="usage" :aria-pressed="view === 'usage'" @click="changeView('usage')">
            {{ t('inspector.usageView') }}
          </button>
        </nav>
        <div class="trace-bar-meta">
          <span class="current-time" data-testid="traceCaptured" aria-live="polite">{{ t('inspector.captured', { time: captured }) }}</span>
          <button type="button" class="trace-refresh" data-testid="traceRefresh" :aria-label="t('inspector.refresh')" :disabled="loading" @click="fetchContext()">
            <Spinner v-if="loading" size="sm" />{{ t('inspector.refresh') }}
          </button>
          <dl class="ctx-models">
            <div><dt>{{ t('inspector.currentModel') }}</dt><dd>{{ client.status.value?.modelId || summary.model || t('inspector.notReported') }}</dd></div>
            <div><dt :title="t('inspector.responseModelHint')">{{ t('inspector.responseModel') }}</dt><dd>{{ summary.response_model || t('inspector.notReported') }}</dd></div>
          </dl>
        </div>
      </div>

      <ScrollArea v-if="view === 'usage'" class="context-scroll" :class="{ refreshing: loading }" orientation="both">
        <section class="trace-usage" :aria-label="t('inspector.usageView')">
          <ContextComposition
            :snapshot="summary"
            :ctx-used="client.status.value?.ctxUsed"
            :ctx-max="client.status.value?.ctxMax"
            :model-id="client.status.value?.modelId"
            :loop-control="client.config?.value?.loopControl"
            size="expanded"
            can-open-detail
            @toggle="(role) => changeView('messages', role)"
          >
            <template #headline-extra>
              <span>{{ t('inspector.traceTokens', { n: formatTokens(summary.tokens.used) }) }}</span>
            </template>
          </ContextComposition>
          <p>{{ t('inspector.usageHint') }}</p>
        </section>
      </ScrollArea>

      <div v-else class="trace-browser" data-testid="traceBrowser" :class="{ 'show-entry': showEntry, 'no-records': noRecords }">
        <div class="trace-index">
          <div class="trace-controls">
            <label class="trace-search">
              <Icon name="search" size="sm" />
              <input
                ref="searchInput"
                v-model="query"
                type="search"
                data-testid="traceQuery"
                :aria-label="t('inspector.searchLabel')"
                :placeholder="t('inspector.searchPlaceholder')"
              >
            </label>
            <Select
              :key="current"
              data-testid="traceFilter"
              :aria-label="t(grouped ? 'inspector.filterStatus' : 'inspector.filterCategory')"
              :options="filterOptions"
              :model-value="filterValue"
              :placeholder="t('inspector.categoriesCount', { n: selectedFilterRoles.length })"
              @update:model-value="setFilter"
            />
          </div>
          <div v-if="!grouped && roleOptions.length" class="trace-chips" data-testid="traceRoleChips" role="group" :aria-label="t('inspector.roleChipsLabel')">
            <button
              v-for="role in roleOptions"
              :key="role"
              type="button"
              class="trace-chip"
              :data-role-toggle="role"
              :aria-pressed="selectedFilterRoles.includes(role)"
              @click="toggleRole(role)"
            >
              {{ t(`inspector.role.${role}`, role) }}
            </button>
            <Link v-if="selectedFilterRoles.length" class="clear-filter" @click="setFilter('')">{{ t('inspector.clearRoles') }}</Link>
          </div>

          <ScrollArea class="trace-list" data-testid="traceList" role="group" :aria-label="t('inspector.recordsLabel')">
            <div class="context-blocks">
              <button
                v-if="groupDefinitions && !page"
                type="button"
                class="context-row definitions"
                :aria-expanded="toolsOpen"
                @click="toolsOpen = !toolsOpen"
              >
                <Icon :name="toolsOpen ? 'chevron-down' : 'chevron-right'" size="sm" />
                <span>{{ t('inspector.role.definition') }} · {{ tools.length }}</span>
                <small>{{ t('inspector.traceTokens', { n: formatTokenEstimate(definitionSize) }) }}</small>
              </button>
              <button
                v-for="row in rows"
                :key="row.item.id"
                type="button"
                class="trace-entry context-row"
                :data-entry="row.item.id"
                :data-context-role="row.item.role"
                :aria-pressed="selectedItem?.id === row.item.id"
                @click="selectItem(row.item)"
              >
                <span v-if="row.number !== undefined" class="trace-number">#{{ row.number }}</span>
                <span v-else class="role-marker" />
                <span class="entry-content">
                  <span class="entry-heading">
                    <b>{{ row.label }}</b>
                    <ContextCallState v-if="row.call" :status="row.call.status" />
                    <small v-else>{{ t('inspector.traceTokens', { n: formatTokenEstimate(row.item.tokens) }) }}</small>
                  </span>
                  <span class="block-preview">{{ row.preview }}</span>
                </span>
              </button>
              <div v-if="noRecords" class="trace-empty">
                <Spinner v-if="loading" size="sm" />
                <template v-else>
                  <Icon name="search" size="md" />
                  <p>{{ t(noCalls ? 'inspector.noCalls' : filtering ? 'inspector.noMatchingRecords' : 'inspector.noRecords') }}</p>
                  <Link v-if="noCalls" @click="changeView('messages')">{{ t('inspector.showMessages') }}</Link>
                  <Link v-else-if="filtering" @click="clearFilters">{{ t('inspector.clearFilters') }}</Link>
                </template>
              </div>
            </div>
          </ScrollArea>

          <div class="trace-list-pager">
            <button type="button" data-testid="tracePagePrev" :disabled="!page" @click="goToPage(page - 1)">{{ t('inspector.pagePrev') }}</button>
            <span role="status" data-testid="tracePageInfo">{{ total ? t('inspector.pageInfo', { page: page + 1, pages: pageCount, count: total }) : '0 / 0' }}</span>
            <button type="button" data-testid="tracePageNext" :disabled="page + 1 >= pageCount" @click="goToPage(page + 1)">{{ t('inspector.pageNext') }}</button>
          </div>
        </div>

        <section v-if="!narrow || showEntry" class="trace-detail" data-testid="traceDetail" :aria-label="t('inspector.detailLabel')">
          <ContextItemDetail
            v-if="selectedItem"
            v-model:raw="raw"
            :session-id="sessionId"
            :item="selectedItem"
            :call="trace.byItem.get(selectedItem.id)"
            :grouped="grouped"
            :narrow="narrow"
            :label="itemLabel(selectedItem)"
            :index="selectedIndex"
            :total="total"
            @back="backToList"
            @jump="jumpTo"
            @navigate="navigateItem"
          />
          <EmptyState v-else :title="t('inspector.selectRecord')" />
        </section>
      </div>
    </template>
  </section>
</template>

<style scoped>
.model-inspector { height: 100%; min-height: 0; min-width: 0; display: flex; flex-direction: column; container: inspector / inline-size; background: var(--color-bg); color: var(--color-text); font: 14px/1.5 var(--font-ui); -webkit-app-region: no-drag; }
.current-time { color: var(--color-text-muted); font-size: 11px; font-variant-numeric: tabular-nums; white-space: nowrap; }
button { color: inherit; font: inherit; border: 0; padding: 0; background: transparent; cursor: pointer; }
button:hover:not(:disabled) { background: var(--color-hover); }
button:disabled { opacity: .45; cursor: default; }
button:focus-visible { outline: 2px solid var(--color-accent); outline-offset: 1px; }
.current-error { display: flex; align-items: center; justify-content: space-between; gap: var(--space-2); padding: var(--space-2) var(--space-3); color: var(--color-danger); font-size: var(--text-xs); overflow-wrap: anywhere; }
.current-loading { display: flex; align-items: center; justify-content: center; flex: 1; }
.context-scroll { flex: 1; min-height: 0; }
.refreshing { opacity: .5; }
.trace-bar { display: flex; align-items: center; justify-content: space-between; gap: 12px; flex: none; padding: 0 20px 12px; border-bottom: 1px solid var(--color-line); }
.trace-nav { display: inline-flex; flex: none; gap: 2px; padding: 3px; border-radius: 10px; background: var(--color-well); }
.trace-bar button { display: inline-flex; justify-content: center; align-items: center; min-height: 32px; gap: 6px; padding: 6px 12px; border-radius: 7px; color: var(--color-text-muted); font-size: 13px; }
.trace-nav small { font: 12px var(--mono); }
.trace-nav button[aria-pressed="true"] { background: var(--color-bg); color: var(--color-accent); font-weight: 600; box-shadow: var(--shadow-xs); }
.trace-bar-meta { display: flex; flex-wrap: wrap; align-items: center; justify-content: end; gap: 6px; min-width: 0; }
.trace-refresh { border: 1px solid var(--color-line); }
.ctx-models { display: flex; min-width: 0; gap: 18px; margin: 0; font-size: 12px; line-height: 1.4; }
.ctx-models div { display: flex; flex-direction: column; min-width: 0; gap: 4px; color: var(--color-text-muted); }
.ctx-models dd { margin: 0; overflow-wrap: anywhere; color: var(--color-text); font: 600 12px var(--mono); user-select: text; }
.trace-browser { flex: 1; min-height: 0; display: grid; grid-template-columns: clamp(268px, 30%, 320px) minmax(0, 1fr); }
.trace-index, .trace-detail { display: flex; flex-direction: column; min-width: 0; min-height: 0; }
.trace-index { background: var(--color-sidebar-bg); border-right: 1px solid var(--color-line); }
.trace-controls { display: flex; align-items: center; gap: 6px; flex: none; padding: 12px; min-height: 63px; }
.trace-controls :deep(.ui-select) { flex: 0 0 120px; min-width: 0; height: auto; }
.trace-controls :deep(.ui-select__trigger), .trace-search { height: 35px; padding: 0 7px; border: 1px solid var(--color-line); border-radius: 8px; background: var(--color-bg); font-size: 13px; }
.trace-search { display: flex; align-items: center; gap: 4px; flex: 1; min-width: 0; color: var(--color-text-muted); }
.trace-search:focus-within { outline: 2px solid var(--color-accent); outline-offset: 1px; }
.trace-search input { flex: 1; min-width: 0; width: 0; padding: 0; border: 0; outline: none; background: transparent; color: var(--color-text); font: inherit; }
.trace-search input::placeholder { color: var(--color-text-muted); }
.trace-chips { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-1); flex: none; padding: 0 var(--space-3) var(--space-2); }
.trace-chip { min-height: 26px; padding: 3px var(--space-2); border: var(--p-hairline) solid var(--color-line); border-radius: var(--radius-full); background: var(--color-bg); color: var(--color-text-muted); font: inherit; font-size: var(--text-xs); cursor: pointer; }
.trace-chip[aria-pressed="true"] { border-color: var(--color-accent); background: var(--color-selected); color: var(--color-accent); font-weight: var(--weight-medium); }
.trace-chip:focus-visible { outline: none; box-shadow: var(--p-focus-ring); }
.trace-list { flex: 1; min-height: 0; }
.trace-list-pager { display: flex; align-items: center; justify-content: space-between; gap: 6px; flex: none; margin: 6px 0; color: var(--color-text-muted); font-size: 12px; text-align: center; }
.trace-list-pager button { min-height: 26px; padding: 3px 8px; border: 1px solid var(--color-line); border-radius: 7px; color: var(--color-text); }
.trace-empty { display: flex; flex-direction: column; align-items: center; gap: var(--space-2); margin: 48px 0; color: var(--color-text-faint); text-align: center; }
.trace-browser.no-records { display: block; }
.trace-browser.no-records .trace-index { height: 100%; border-right: 0; }
.trace-browser.no-records .trace-detail { display: none; }
.trace-browser.no-records .trace-controls { width: min(100%, 440px); margin: 0 auto; }
.trace-usage { width: min(640px, 100%); margin: 0 auto; padding: var(--space-4); font-size: var(--text-xs); }
.trace-usage :deep(.ctx-composition-bar) { height: 10px; }
.trace-usage :deep(.ctx-role-row) { min-height: 38px; font-size: var(--text-sm); }
.trace-usage :deep(.ctx-role-share) { width: 60px; text-align: right; }
.trace-usage :deep(.ctx-models) { display: none; }
.trace-usage :deep(.ctx-headline) { font-size: 14px; }
.trace-usage p { padding: 6px 8px; color: var(--color-text-muted); font-size: 13px; }
.context-blocks { display: flex; flex-direction: column; min-width: 0; padding: 0 10px 12px; }
.context-row { display: flex; align-items: baseline; width: 100%; gap: 10px; margin-bottom: 4px; padding: 10px; border-radius: 8px; text-align: left; }
.context-row small { margin-left: auto; color: var(--color-text-muted); font: 12px var(--mono); white-space: nowrap; }
.definitions { align-items: center; font-size: 13px; }
.context-row[data-entry="system"] { order: -1; }
.trace-entry[aria-pressed="true"] { background: var(--color-selected); color: var(--color-accent); box-shadow: inset 0 0 0 1px color-mix(in oklch, var(--color-accent) 16%, transparent); }
.trace-entry[aria-pressed="true"] :is(.block-preview, .trace-number) { color: var(--color-accent); }
.role-marker { width: 8px; height: 8px; margin-inline: 8px; border-radius: var(--radius-context-segment); background: var(--context-color, var(--color-text-muted)); flex: none; }
.trace-number { min-width: 24px; color: var(--color-text-muted); font: 12px var(--mono); flex: none; }
.entry-content { flex: 1; min-width: 0; }
.entry-heading { display: flex; align-items: center; justify-content: space-between; gap: 6px; }
.entry-heading b, .block-preview { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.block-preview { margin-top: 4px; color: var(--color-text-muted); font-size: 13px; }
@container inspector (max-width: 719px) {
  .trace-bar { padding: 4px 12px 8px; flex-direction: column-reverse; align-items: stretch; gap: 8px; }
  .trace-bar-meta { justify-content: start; }
  .trace-bar button { flex: 1; min-height: 44px; gap: 4px; padding: 4px; }
  .ctx-models { flex-basis: 100%; gap: 6px; }
  .ctx-models div { flex-direction: row; flex-wrap: wrap; align-items: baseline; gap: 6px; }
  .trace-browser { display: flex; flex-direction: column; }
  .trace-index { border-right: 0; }
  .trace-browser:not(.show-entry) .trace-detail, .trace-browser.show-entry .trace-index { display: none; }
  .trace-index, .trace-detail { flex: 1; }
  .context-row { min-height: 44px; padding: 8px 12px; }
  .block-preview { font-size: 14px; }
  .trace-chip, .trace-list-pager button, .trace-controls :deep(.ui-select__trigger), .trace-search { min-height: 44px; }
  .trace-search input { font-size: 16px; }
  .trace-usage { padding: 14px 8px; }
  .trace-usage :deep(.ctx-role-row) { min-height: 44px; font-size: 13px; }
}
@container inspector (max-width: 355px) {
  .trace-nav small { display: none; }
  .trace-controls :deep(.ui-select) { flex-basis: 42%; }
}
@media (max-height: 460px) { .trace-bar { padding-bottom: 4px; } .trace-chips { max-height: 76px; overflow-y: auto; } }
</style>
