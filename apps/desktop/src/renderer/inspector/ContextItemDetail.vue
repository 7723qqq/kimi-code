<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import { useI18n } from 'vue-i18n';
import { Button, EmptyState, Icon, IconButton, Link, ScrollArea, Spinner } from '@moonshot-ai/app-ui';
import { getClientApi } from '@moonshot-ai/app-client/client';
import { copyTextToClipboard, formatTokens } from '@moonshot-ai/app-core/lib';
import type { SessionContextItemDetail, SessionContextItemSummary } from '@moonshot-ai/app-core/api';
import ContextCallState from './ContextCallState.vue';
import ContextPartView from './ContextPartView.vue';
import JsonTree from './JsonTree.vue';
import { contextItemText } from './contextCopy';
import type { ContextCall } from './contextTrace';

const props = defineProps<{
  sessionId: string;
  item: SessionContextItemSummary;
  call?: ContextCall;
  grouped: boolean;
  narrow: boolean;
  label: string;
  index: number;
  total: number;
}>();
const emit = defineEmits<{
  back: [];
  navigate: [direction: number];
  jump: [target: SessionContextItemSummary];
}>();
const { t } = useI18n();
const raw = defineModel<boolean>('raw', { default: false });
const details = shallowRef<SessionContextItemDetail[]>([]);
const loading = ref(false);
const loadError = ref('');
const copiedSection = ref('');
const manualCopyText = ref('');
const manual = ref<HTMLTextAreaElement>();
let fetchSeq = 0;
let copySeq = 0;
let copyResetTimer: ReturnType<typeof setTimeout> | undefined;

const result = computed(() => props.grouped ? props.call?.response : undefined);
const outlines = computed(() => result.value ? [props.item, result.value] : [props.item]);

async function loadDetail(): Promise<void> {
  const sid = props.sessionId;
  const seq = ++fetchSeq;
  loading.value = true;
  loadError.value = '';
  details.value = [];
  resetCopyState();
  try {
    const next = await Promise.all(outlines.value.map(async (item) => {
      const detail = await getClientApi().getSessionContextItem(sid, item.id);
      const source = asObj(detail.raw);
      const id = item.role === 'tool' ? source['toolCallId'] : source['id'];
      if (detail.id !== item.id || detail.role !== item.role
        || (item.tool_call_id !== undefined && item.tool_call_id !== id)) {
        throw new Error(t('inspector.snapshotChanged'));
      }
      return detail;
    }));
    if (seq === fetchSeq) details.value = next;
  } catch (error) {
    if (seq !== fetchSeq) return;
    loadError.value = error instanceof Error ? error.message : String(error);
  } finally {
    if (seq === fetchSeq) loading.value = false;
  }
}

function resetCopyState(): void {
  copySeq++;
  copiedSection.value = '';
  manualCopyText.value = '';
  clearTimeout(copyResetTimer);
}

watch([() => props.sessionId, outlines], () => void loadDetail(), { immediate: true });
watch(raw, resetCopyState);
onBeforeUnmount(() => {
  fetchSeq++;
  resetCopyState();
});

async function copySection(id: string, text: string): Promise<void> {
  resetCopyState();
  const seq = copySeq;
  const copied = await copyTextToClipboard(text).catch(() => false);
  if (seq !== copySeq) return;
  if (copied) {
    copiedSection.value = id;
    copyResetTimer = setTimeout(resetCopyState, 1500);
  } else {
    manualCopyText.value = text;
    await nextTick();
    manual.value?.focus();
    manual.value?.select();
  }
}

function asObj(val: unknown): Record<string, unknown> {
  return val !== null && typeof val === 'object' && !Array.isArray(val) ? (val as Record<string, unknown>) : {};
}

const title = computed(() => {
  const { call, item } = props;
  if (call) return [call.request.name, call.title].filter(Boolean).join(' · ');
  return item.name || item.preview || props.label;
});
const metadata = computed(() => {
  const { call, item } = props;
  const duration = call?.response?.duration_ms;
  const name = props.grouped && call ? t('inspector.callNumber', { n: call.index }) : [
    item.sequence && t('inspector.messageNumber', { n: item.sequence }), props.label,
  ].filter(Boolean).join(' · ');
  return [name, call?.id, duration === undefined ? '' : t('inspector.duration', { n: Math.round(duration) })]
    .filter(Boolean).join(' · ');
});

interface Section {
  id: string;
  heading: string;
  tokens: number;
  text: string;
  fields?: unknown;
  target?: SessionContextItemSummary;
  parts?: SessionContextItemDetail['parts'];
}

const sections = computed<Section[]>(() => {
  const [first, second] = details.value;
  if (!first) return [];
  if (raw.value) {
    const payload = props.grouped ? { request: first.raw, response: second?.raw ?? null } : first.raw;
    return [{
      id: 'source', heading: t('inspector.rawJson'), tokens: first.tokens + (second?.tokens ?? 0),
      text: JSON.stringify(payload, null, 2) ?? '',
    }];
  }
  return details.value.map((detail, index) => {
    const request = detail.segment === 'tool_call';
    const heading = request ? t('inspector.request') : detail.role === 'tool' ? t('inspector.result') : props.label;
    const args = request ? detail.parts.find((part) => part.kind === 'function')?.data : undefined;
    const text = args === undefined ? contextItemText(detail)
      : typeof args === 'string' ? args : JSON.stringify(args, null, 2) ?? '';
    const rich = !request && (detail.parts.length > 1
      || detail.parts.some((part) => part.name || part.kind === 'media' || part.kind === 'definition'));
    return {
      id: detail.id, tokens: detail.tokens, heading, text,
      fields: typeof args === 'string' ? undefined : args,
      target: props.grouped ? outlines.value[index] : undefined,
      parts: rich ? detail.parts : undefined,
    };
  });
});
</script>

<template>
  <section class="context-message" :data-context-role="item.role">
    <div class="trace-toolbar">
      <button v-if="narrow" type="button" class="message-back" data-testid="traceBack" :aria-label="t('inspector.backToList')" @click="emit('back')">
        <Icon name="chevron-left" size="sm" />{{ t('inspector.list') }}
      </button>
      <div class="trace-format" role="group" :aria-label="t('inspector.formatLabel')">
        <button type="button" data-format="parsed" :aria-pressed="!raw" @click="raw = false">{{ t('inspector.parsedContent') }}</button>
        <button type="button" data-format="source" :aria-pressed="raw" @click="raw = true">{{ t('inspector.rawJson') }}</button>
      </div>
      <div class="trace-pager">
        <IconButton size="sm" data-testid="tracePrev" :label="t('inspector.previousItem')" :tooltip="t('inspector.previousItem')" :disabled="index <= 0" @click="emit('navigate', -1)">
          <Icon name="chevron-left" size="sm" />
        </IconButton>
        <span data-testid="tracePosition" role="status">{{ index + 1 }} / {{ total }}</span>
        <IconButton size="sm" data-testid="traceNext" :label="t('inspector.nextItem')" :tooltip="t('inspector.nextItem')" :disabled="index >= total - 1" @click="emit('navigate', 1)">
          <Icon name="chevron-right" size="sm" />
        </IconButton>
      </div>
    </div>
    <div v-if="loading" class="message-loading"><Spinner size="sm" /></div>
    <div v-else-if="loadError" class="message-error" role="alert">
      <span>{{ loadError }}</span>
      <Button variant="secondary" @click="loadDetail()">{{ t('inspector.retry') }}</Button>
    </div>
    <ScrollArea v-else :key="`${item.id}:${raw}`" class="message-body" data-testid="traceContent">
      <div class="trace-content">
        <header class="trace-heading">
          <div class="heading-line">
            <h3 :title="title">{{ title }}</h3>
            <ContextCallState v-if="call" :status="call.status" />
          </div>
          <div class="heading-meta">
            <span>{{ metadata }}</span>
            <Link v-if="!grouped && call" data-jump="pair" @click="emit('jump', call.request)">
              {{ t('inspector.jumpToCall', { n: call.index }) }}<Icon name="chevron-right" size="sm" />
            </Link>
          </div>
        </header>
        <section v-for="section in sections" :key="section.id" class="trace-section">
          <div class="section-head">
            <b>{{ section.heading }}</b>
            <small>{{ t('inspector.traceTokens', { n: formatTokens(section.tokens) }) }}</small>
            <span class="spacer" />
            <Link v-if="section.target" :data-jump="section.target === item ? 'request' : 'response'" :title="t('inspector.jumpToMessage')" @click="emit('jump', section.target)">
              {{ t('inspector.messageNumber', { n: section.target.sequence }) }}<Icon name="chevron-right" size="sm" />
            </Link>
            <IconButton
              size="sm"
              :data-copy="section.id"
              :label="raw ? t('inspector.copyJson') : t('inspector.copySection', { section: section.heading })"
              :tooltip="t('inspector.copySection', { section: section.heading })"
              :disabled="!section.text"
              @click="copySection(section.id, section.text)"
            >
              <Icon :name="copiedSection === section.id ? 'check' : 'copy'" size="sm" />
            </IconButton>
          </div>
          <div v-if="section.parts" class="part-list">
            <ContextPartView v-for="(part, idx) in section.parts" :key="idx" :part="part" :role="item.role" />
          </div>
          <div v-else-if="section.fields !== undefined" class="trace-fields">
            <JsonTree :value="section.fields" root />
          </div>
          <pre v-else-if="section.text" class="source-pre">{{ section.text }}</pre>
          <EmptyState v-else :title="t('inspector.emptyMessage')" />
        </section>
        <div v-if="grouped && !raw && !result" class="trace-wait">
          <Icon name="clock" size="sm" />{{ t('inspector.pendingResult') }}
        </div>
      </div>
    </ScrollArea>
    <div v-if="manualCopyText || copiedSection" class="copy-status" data-testid="traceCopyStatus" role="status">
      <label v-if="manualCopyText" class="copy-status-label">
        {{ t('inspector.copyManual') }}
        <textarea ref="manual" readonly rows="4" data-testid="manual" :value="manualCopyText" @focus="($event.target as HTMLTextAreaElement).select()" />
      </label>
      <span v-else class="copy-status-label">{{ t('inspector.copied') }}</span>
    </div>
  </section>
</template>

<style scoped>
.context-message { display: flex; flex-direction: column; height: 100%; min-width: 0; min-height: 0; color: var(--color-text); }
.trace-toolbar, .trace-format, .trace-pager, .message-back, .heading-line, .heading-meta, .section-head, .trace-wait { display: flex; align-items: center; }
.trace-toolbar { flex: none; justify-content: space-between; gap: 8px; min-height: 63px; padding: 12px 20px; border-bottom: 1px solid var(--color-line); }
.trace-format { padding: 3px; gap: 2px; border-radius: 10px; background: var(--color-well); }
.trace-format button, .message-back { min-height: 28px; padding: 4px 10px; background: transparent; border: 0; border-radius: 7px; color: var(--color-text-muted); font: 13px var(--font-ui); cursor: pointer; }
.trace-format button:hover { background: var(--color-hover); }
.trace-format button[aria-pressed="true"] { background: var(--color-bg); color: var(--color-accent); font-weight: 600; box-shadow: var(--shadow-xs); }
.trace-toolbar button:focus-visible { outline: 2px solid var(--color-accent); outline-offset: 1px; }
.trace-pager { color: var(--color-text-muted); font: 13px var(--mono); gap: 4px; white-space: nowrap; }
.message-back { color: var(--color-accent); padding: 0; }
.message-loading { display: flex; align-items: center; justify-content: center; flex: 1; }
.message-error { display: flex; align-items: center; justify-content: space-between; gap: var(--space-2); padding: var(--space-3); color: var(--color-danger); }
.message-body { flex: 1; min-height: 0; }
.trace-content { padding: 20px 24px; overflow-wrap: anywhere; user-select: text; }
.heading-line { gap: 14px; }
.heading-line h3 { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; overflow: hidden; margin: 0; min-width: 0; font-size: 18px; font-weight: 650; line-height: 1.4; }
.heading-meta { gap: 6px; justify-content: space-between; flex-wrap: wrap; margin-top: 6px; font-size: 13px; color: var(--color-text-muted); }
.trace-section { margin-top: 16px; }
.section-head { flex-wrap: wrap; gap: 8px; margin-bottom: 6px; min-height: 32px; }
.section-head small { font: 12px var(--mono); color: var(--color-text-muted); }
.spacer { flex: 1; }
.part-list { display: flex; flex-direction: column; gap: var(--space-2); }
.source-pre, .trace-fields { margin: 0; padding: 13px 16px; border: 1px solid var(--color-line); border-radius: 10px; background: var(--color-sidebar-bg); font: 14px/1.75 var(--mono); white-space: pre-wrap; overflow-wrap: anywhere; }
.trace-wait { gap: 8px; color: var(--color-warning); padding: 20px 0; }
@container inspector (max-width: 850px) {
  .trace-content { padding: 16px; }
  .trace-toolbar { padding: 10px 12px; }
  .source-pre, .trace-fields { padding: 10px 12px; font-size: 13px; }
}
@container inspector (max-width: 719px) {
  .trace-toolbar { padding: 4px 8px; gap: 2px; min-height: 56px; flex-wrap: wrap; }
  .trace-pager { gap: 0; font-size: 12px; margin-left: auto; }
  .trace-pager :deep(button), .trace-format button, .message-back { min-width: 44px; min-height: 44px; }
  .trace-format button { padding: 0 6px; }
  .section-head { gap: 4px; }
  .section-head :deep(button), .heading-meta :deep(button) { min-height: 44px; }
}
.copy-status { position: sticky; bottom: 0; padding: var(--space-2) var(--space-3); text-align: center; }
.copy-status-label { display: block; width: fit-content; max-width: 100%; margin: 0 auto; padding: var(--space-2) var(--space-3); border-radius: var(--radius-md); background: var(--color-text); color: var(--color-bg); font-size: var(--text-xs); text-align: left; }
.copy-status textarea { display: block; width: 100%; max-width: 100%; margin-top: var(--space-1-5); font: 13px var(--font-mono); color: var(--color-text); background: var(--color-bg); border-radius: var(--radius-sm); }
</style>
