<script setup lang="ts">
import { computed, inject, onBeforeUnmount, ref, watch } from 'vue';
import { useI18n } from 'vue-i18n';
import { Markdown } from '@moonshot-ai/app-markdown';
import { panelApiKey } from '@moonshot-ai/app-client/panel';
import type { ToolCall } from '@moonshot-ai/app-core/client/types';
import { formatDuration } from '@moonshot-ai/app-core/lib';
import { useHistoryState } from '../historyState';
import ToolDisclosure from './ToolDisclosure.vue';
import ToolPanel from './ToolPanel.vue';

const props = withDefaults(defineProps<{ tool: ToolCall; mobile?: boolean }>(), { mobile: false });

const { t } = useI18n();
const panelApi = inject(panelApiKey);

const status = computed<'running' | 'ok' | 'error'>(() => {
  const value = props.tool.status as string;
  return value === 'error' || value === 'cancelled' ? 'error' : value === 'ok' ? 'ok' : 'running';
});

const title = computed(() => {
  if (status.value === 'running') return t('tools.advisor.consulting');
  if (status.value === 'error') return t('tools.advisor.failed');
  return t('tools.advisor.consulted');
});

const text = computed(() => {
  const outputText = props.tool.output?.join('\n') ?? '';
  return outputText.length > 0 ? outputText : (props.tool.resultText ?? '');
});
const expandable = computed(() => text.value.length > 0);

const nowMs = ref(Date.now());
let timer: ReturnType<typeof setInterval> | undefined;
watch(
  () => props.tool.status,
  (value) => {
    if (timer !== undefined) {
      clearInterval(timer);
      timer = undefined;
    }
    if (value === 'running') {
      nowMs.value = Date.now();
      timer = setInterval(() => {
        nowMs.value = Date.now();
      }, 1000);
    }
  },
  { immediate: true },
);
onBeforeUnmount(() => {
  if (timer !== undefined) clearInterval(timer);
});

const elapsedLabel = computed(() => {
  if (status.value !== 'running') return props.tool.timing ?? '';
  const startedAt = props.tool.startedAt;
  if (startedAt === undefined) return '';
  const startMs = Date.parse(startedAt);
  if (!Number.isFinite(startMs)) return '';
  return formatDuration(Math.max(0, nowMs.value - startMs));
});

const open = useHistoryState(`tool:${props.tool.id}:open`, props.tool.defaultExpanded === true && expandable.value);

watch(
  () => [props.tool.defaultExpanded, text.value.length] as const,
  ([defaultExpanded]) => {
    if (defaultExpanded === true && expandable.value) open.value = true;
  },
);
</script>

<template>
  <ToolDisclosure :status="status" :open="open" :expandable="expandable" @toggle="open = !open">
    <span class="adv-title">{{ title }}</span>
    <template #trailing>
      <span v-if="elapsedLabel" class="tl-chip adv-time">{{ elapsedLabel }}</span>
    </template>
    <template #body>
      <ToolPanel scroll>
        <Markdown
          :text="text"
          :state-key="`advisor:${tool.id}`"
          :open-file="panelApi?.openFile"
        />
      </ToolPanel>
    </template>
  </ToolDisclosure>
</template>

<style scoped>
.adv-title {
  color: var(--color-text);
  font-weight: var(--weight-medium);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.adv-time {
  font-variant-numeric: tabular-nums;
}
</style>
