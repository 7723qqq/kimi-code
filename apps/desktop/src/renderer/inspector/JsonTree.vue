<script setup lang="ts">
import { computed, ref } from 'vue';
import { useI18n } from 'vue-i18n';
import { Icon, Link } from '@moonshot-ai/app-ui';

const { t } = useI18n();

const props = withDefaults(defineProps<{ value: unknown; name?: string; depth?: number; root?: boolean }>(), { depth: 0, root: false });
const expanded = ref(false);
const kind = computed(() => {
  if (props.value === null) return 'null';
  if (Array.isArray(props.value)) return 'array';
  return typeof props.value;
});
const entries = computed<[string, unknown][]>(() => {
  if (Array.isArray(props.value)) return props.value.map((item, index) => [String(index), item]);
  if (props.value && typeof props.value === 'object') return Object.entries(props.value as Record<string, unknown>);
  return [];
});
const open = ref(props.root || (props.depth < 1 && entries.value.length <= 8) || (props.depth < 2 && entries.value.length <= 4));
const isBranch = computed(() => (kind.value === 'object' || kind.value === 'array') && entries.value.length > 0);
const isLongString = computed(() => typeof props.value === 'string' && (props.value.length > 280 || props.value.includes('\n')));
const stringText = computed(() => {
  if (typeof props.value !== 'string') return '';
  if (expanded.value || !isLongString.value) return props.value;
  return `${props.value.slice(0, 240).replace(/\s+/g, ' ').trim()}…`;
});
const summary = computed(() => {
  if (kind.value === 'array') return `[${entries.value.length}]`;
  if (kind.value === 'object') return `{${entries.value.slice(0, 3).map(([key]) => key).join(', ')}${entries.value.length > 3 ? ', …' : ''}}`;
  return String(props.value);
});
</script>

<template>
  <div v-if="root && isBranch" class="json-root">
    <JsonTree v-for="[key, child] in entries" :key="key" :name="key" :value="child" :depth="depth + 1" />
  </div>
  <details v-else-if="isBranch" class="json-branch" :open="open" @toggle="open = ($event.target as HTMLDetailsElement).open">
    <summary><Icon class="disclosure" name="chevron-right" size="sm" /><span v-if="name !== undefined" class="key">{{ name }}</span><span class="meta">{{ summary }}</span></summary>
    <div v-if="open" class="children">
      <JsonTree v-for="[key, child] in entries" :key="key" :name="key" :value="child" :depth="depth + 1" />
    </div>
  </details>
  <div v-else class="json-leaf" :class="{ multiline: isLongString && expanded }">
    <span v-if="name !== undefined" class="key">{{ name }}</span>
    <span class="value" :data-kind="kind">{{ kind === 'string' ? stringText : summary }}</span>
    <Link v-if="isLongString" class="jt-expand" :aria-expanded="expanded" :aria-label="expanded ? t('inspector.collapseValue') : t('inspector.expandValue', { n: String(value).length })" @click="expanded = !expanded">{{ expanded ? '−' : `+${String(value).length.toLocaleString()}` }}</Link>
  </div>
</template>

<style scoped>
.json-root, .json-branch, .json-leaf { min-width: 0; font: 14px/1.75 var(--mono); }
summary, .json-leaf { display: flex; align-items: baseline; gap: 12px; padding: 2px 0; border-radius: var(--radius-xs); }
.json-leaf > .value { flex: 1; }
@container inspector (max-width: 850px) {
  .json-root, .json-branch, .json-leaf { font-size: 13px; }
  .json-leaf { flex-wrap: wrap; gap: 2px; }
  .json-leaf .key { flex: 0 0 100%; }
}
summary { cursor: pointer; list-style: none; user-select: none; }
summary::-webkit-details-marker { display: none; }
summary:hover, .json-leaf:hover { background: var(--color-hover); }
summary:focus-visible { outline: none; box-shadow: var(--p-focus-ring); }
.disclosure { color: var(--color-text-faint); flex: none; align-self: center; }
details[open] > summary > .disclosure { transform: rotate(90deg); }
.children { margin-left: var(--space-3); padding-left: var(--space-2); border-left: var(--p-hairline) solid var(--color-line); }
.key { color: var(--color-text-muted); flex: 0 0 min(45%, max(90px, 20%)); min-width: 0; overflow-wrap: anywhere; }
.meta { color: var(--color-text-faint); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.value { color: var(--color-text); min-width: 0; white-space: pre-wrap; overflow-wrap: anywhere; }
.multiline { align-items: flex-start; }
.value[data-kind="string"] { color: var(--color-success); }
.value[data-kind="number"], .value[data-kind="boolean"], .value[data-kind="null"] { color: var(--color-accent); }
</style>
