<script setup lang="ts">
import { computed, onBeforeUnmount, ref } from 'vue';
import { useI18n } from 'vue-i18n';
import type { AppCatalogModel, ProviderModelProtocol } from '@moonshot-ai/app-core/api';
import {
  applyCatalogDefaults,
  emptyModelRow,
  findCatalogModel,
  type ModelRow,
} from '@moonshot-ai/app-core/lib';
import { Button, Checkbox, Icon, IconButton, Input, Select } from '@moonshot-ai/app-ui';
import ProviderModelAdvancedDialog from './ProviderModelAdvancedDialog.vue';

const CATALOG_FILL_DELAY_MS = 300;

const props = withDefaults(
  defineProps<{
    managed?: boolean;
    catalogModels?: readonly AppCatalogModel[];
  }>(),
  { managed: false, catalogModels: () => [] },
);

const rows = defineModel<ModelRow[]>({ required: true });
const emit = defineEmits<{ change: [] }>();

const { t } = useI18n();

const rowKeys = new WeakMap<ModelRow, number>();
const freshRows = new WeakSet<ModelRow>();
let rowKeySeq = 0;
function rowKey(row: ModelRow): number {
  let key = rowKeys.get(row);
  if (key === undefined) {
    key = ++rowKeySeq;
    rowKeys.set(row, key);
    if (row.model.trim() === '') freshRows.add(row);
  }
  return key;
}

function addRow(): void {
  rows.value = [...rows.value, emptyModelRow()];
  emit('change');
}

function removeRow(row: ModelRow): void {
  if (rows.value.length <= 1) return;
  rows.value = rows.value.filter((item) => item !== row);
  emit('change');
}

const fillTimers = new Map<ModelRow, ReturnType<typeof setTimeout>>();

function fillFromCatalog(row: ModelRow): void {
  const match = findCatalogModel(props.catalogModels, row.model);
  if (match === undefined) return;
  Object.assign(row, applyCatalogDefaults(row, match, { capabilities: freshRows.has(row) }));
}

function cancelFill(row: ModelRow): boolean {
  const pending = fillTimers.get(row);
  if (pending === undefined) return false;
  clearTimeout(pending);
  fillTimers.delete(row);
  return true;
}

function onModelInput(row: ModelRow): void {
  emit('change');
  cancelFill(row);
  fillTimers.set(
    row,
    setTimeout(() => {
      fillTimers.delete(row);
      fillFromCatalog(row);
    }, CATALOG_FILL_DELAY_MS),
  );
}

onBeforeUnmount(() => {
  for (const timer of fillTimers.values()) clearTimeout(timer);
  fillTimers.clear();
});

const editingRow = ref<ModelRow | null>(null);

function openAdvanced(row: ModelRow): void {
  if (cancelFill(row)) fillFromCatalog(row);
  editingRow.value = row;
}

function closeAdvanced(): void {
  editingRow.value = null;
}

function confirmAdvanced(
  patch: Pick<ModelRow, 'model' | 'maxContextSize' | 'maxOutputSize' | 'supportEfforts' | 'capabilities'>,
): void {
  const row = editingRow.value;
  if (row === null) return;
  cancelFill(row);
  Object.assign(row, patch);
  freshRows.delete(row);
  editingRow.value = null;
  emit('change');
}

const CAPABILITY_OPTIONS: readonly string[] = [
  'tool_use',
  'thinking',
  'always_thinking',
  'image_in',
  'video_in',
  'audio_in',
  'pdf_in',
  'dynamically_loaded_tools',
];
const EFFORT_OPTIONS: readonly string[] = ['low', 'medium', 'high', 'max', 'xhigh'];
const OFF_EFFORT_OPTIONS: readonly string[] = ['none'];
const SUGGESTED_EFFORTS = ['low', 'medium', 'high'] as const;

const listDrafts = new WeakMap<
  ModelRow,
  Partial<Record<'capabilities' | 'supportEfforts', string>>
>();

function customValues(row: ModelRow, key: 'capabilities' | 'supportEfforts'): string[] {
  const canonical = new Set(key === 'capabilities' ? CAPABILITY_OPTIONS : EFFORT_OPTIONS);
  return row[key].filter((value) => !canonical.has(value));
}

function customValue(row: ModelRow, key: 'capabilities' | 'supportEfforts'): string {
  return listDrafts.get(row)?.[key] ?? customValues(row, key).join(', ');
}

function splitCustom(value: string): string[] {
  return value
    .split(',')
    .map((item) => item.trim())
    .filter((item) => item.length > 0);
}

function toggleCapability(row: ModelRow, capability: string, checked: boolean): void {
  const custom = customValues(row, 'capabilities');
  const canonical = new Set(CAPABILITY_OPTIONS);
  const selected = new Set(row.capabilities.filter((value) => canonical.has(value)));
  if (checked) selected.add(capability);
  else selected.delete(capability);
  row.capabilities = [
    ...CAPABILITY_OPTIONS.filter((value) => selected.has(value)),
    ...custom,
  ];
  emit('change');
}

function toggleEffort(row: ModelRow, effort: string, checked: boolean): void {
  const custom = customValues(row, 'supportEfforts');
  const canonical = new Set(EFFORT_OPTIONS);
  const selected = new Set(row.supportEfforts.filter((value) => canonical.has(value)));
  if (checked) selected.add(effort);
  else selected.delete(effort);
  row.supportEfforts = [...EFFORT_OPTIONS.filter((value) => selected.has(value)), ...custom];
  emit('change');
}

function setDefaultEfforts(row: ModelRow, checked: boolean): void {
  if (!checked) return;
  row.supportEfforts = [];
  emit('change');
}

function useSuggestedEfforts(row: ModelRow): void {
  row.supportEfforts = [...SUGGESTED_EFFORTS];
  emit('change');
}

function hasThinking(row: ModelRow): boolean {
  const capabilities = new Set(row.capabilities);
  return capabilities.has('thinking') || capabilities.has('always_thinking');
}

function onCustomListInput(
  row: ModelRow,
  key: 'capabilities' | 'supportEfforts',
  value: string,
): void {
  const draft = listDrafts.get(row) ?? {};
  draft[key] = value;
  listDrafts.set(row, draft);
  const canonical = key === 'capabilities' ? CAPABILITY_OPTIONS : EFFORT_OPTIONS;
  const canonicalSet = new Set(canonical);
  const selected = row[key].filter((item) => canonicalSet.has(item));
  const selectedSet = new Set(selected);
  row[key] = [...canonical.filter((item) => selectedSet.has(item)), ...splitCustom(value)];
  emit('change');
}

function onCustomListBlur(row: ModelRow, key: 'capabilities' | 'supportEfforts'): void {
  const draft = listDrafts.get(row);
  if (draft !== undefined) {
    delete draft[key];
    listDrafts.set(row, draft);
  }
  row[key] = [...row[key]];
}

function effortListId(row: ModelRow): string {
  return `pmt-efforts-${rowKey(row)}`;
}

function offEffortListId(row: ModelRow): string {
  return `pmt-off-efforts-${rowKey(row)}`;
}

function effortOptions(row: ModelRow): string[] {
  const values = new Set(row.supportEfforts);
  const current = row.defaultEffort?.trim();
  if (current !== undefined && current.length > 0) values.add(current);
  return [...values];
}

function offEffortOptions(row: ModelRow): string[] {
  const values = new Set(OFF_EFFORT_OPTIONS);
  const current = row.offEffort?.trim();
  if (current !== undefined && current.length > 0) values.add(current);
  return [...values];
}

function setOptionalNumber(
  row: ModelRow,
  key: 'maxInputSize' | 'maxOutputSize',
  value: string,
): void {
  const trimmed = value.trim();
  const size = Number(trimmed);
  row[key] =
    trimmed.length > 0 && Number.isFinite(size) && size > 0 ? Math.trunc(size) : undefined;
  emit('change');
}

function setOptionalString(
  row: ModelRow,
  key: 'defaultEffort' | 'offEffort',
  value: string,
): void {
  const trimmed = value.trim();
  row[key] = trimmed.length === 0 ? undefined : trimmed;
  emit('change');
}

function setProtocol(row: ModelRow, value: string): void {
  row.protocol = value === '' ? undefined : (value as ProviderModelProtocol);
  emit('change');
}

function setAdaptiveThinking(row: ModelRow, value: boolean): void {
  row.adaptiveThinking = value;
  emit('change');
}

const protocolOptions = computed(() => [
  { value: '', label: t('providers.protocolDefault') },
  { value: 'anthropic', label: 'Anthropic' },
  { value: 'openai', label: 'OpenAI' },
  { value: 'openai_responses', label: 'OpenAI Responses' },
]);
</script>

<template>
  <div class="pmt">
    <div class="pmt-grid pmt-head">
      <span>{{ t('providers.colModelId') }}<span class="req"> *</span></span>
      <span>{{ t('providers.colContext') }}<span class="req"> *</span></span>
      <span>{{ t('providers.colDisplayName') }}</span>
      <span />
    </div>
    <div v-for="row in rows" :key="rowKey(row)" class="pmt-grid">
      <Input
        v-model="row.model"
        size="sm"
        :placeholder="t('providers.modelIdPlaceholder')"
        :disabled="managed"
        autocomplete="off"
        spellcheck="false"
        @input="onModelInput(row)"
      />
      <Input
        v-model="row.maxContextSize"
        size="sm"
        inputmode="numeric"
        :placeholder="t('providers.modelContextPlaceholder')"
        :disabled="managed"
        autocomplete="off"
        spellcheck="false"
        @input="emit('change')"
      />
      <Input
        v-model="row.displayName"
        size="sm"
        :placeholder="t('providers.modelNamePlaceholder')"
        :disabled="managed"
        autocomplete="off"
        spellcheck="false"
        @input="emit('change')"
      />
      <span v-if="!managed" class="pmt-actions">
        <IconButton
          size="sm"
          :label="t('providers.advanced.button')"
          :tooltip="t('providers.advanced.button')"
          @click="openAdvanced(row)"
        >
          <Icon name="sliders" size="sm" />
        </IconButton>
        <IconButton
          size="sm"
          :label="t('providers.removeModel')"
          :tooltip="t('providers.removeModel')"
          :disabled="rows.length <= 1"
          @click="removeRow(row)"
        >
          <Icon name="trash" size="sm" />
        </IconButton>
      </span>
      <span v-else />
      <details v-if="!managed" class="pmt-advanced">
        <summary>{{ t('providers.advancedModel') }}</summary>
        <div class="pmt-advanced-grid">
          <label class="pmt-field">
            <span>{{ t('providers.colMaxInput') }}</span>
            <Input
              :model-value="row.maxInputSize === undefined ? '' : String(row.maxInputSize)"
              size="sm"
              inputmode="numeric"
              :placeholder="t('providers.maxOutputPlaceholder')"
              autocomplete="off"
              spellcheck="false"
              @update:model-value="setOptionalNumber(row, 'maxInputSize', $event)"
            />
          </label>
          <label class="pmt-field">
            <span>{{ t('providers.colMaxOutput') }}</span>
            <Input
              :model-value="row.maxOutputSize === undefined ? '' : String(row.maxOutputSize)"
              size="sm"
              inputmode="numeric"
              :placeholder="t('providers.maxOutputPlaceholder')"
              autocomplete="off"
              spellcheck="false"
              @update:model-value="setOptionalNumber(row, 'maxOutputSize', $event)"
            />
          </label>
          <label class="pmt-field">
            <span>{{ t('providers.colDefaultEffort') }}</span>
            <Input
              :model-value="row.defaultEffort ?? ''"
              size="sm"
              :list="effortListId(row)"
              :placeholder="t('providers.effortPlaceholder')"
              autocomplete="off"
              spellcheck="false"
              @update:model-value="setOptionalString(row, 'defaultEffort', $event)"
            />
            <datalist :id="effortListId(row)">
              <option v-for="value in effortOptions(row)" :key="value" :value="value" />
            </datalist>
          </label>
          <label class="pmt-field">
            <span>{{ t('providers.colOffEffort') }}</span>
            <Input
              :model-value="row.offEffort ?? ''"
              size="sm"
              :list="offEffortListId(row)"
              :placeholder="t('providers.effortPlaceholder')"
              autocomplete="off"
              spellcheck="false"
              @update:model-value="setOptionalString(row, 'offEffort', $event)"
            />
            <datalist :id="offEffortListId(row)">
              <option v-for="value in offEffortOptions(row)" :key="value" :value="value" />
            </datalist>
          </label>
          <div class="pmt-field pmt-field-wide">
            <span>{{ t('providers.colCapabilities') }}</span>
            <div class="pmt-options">
              <Checkbox
                v-for="capability in CAPABILITY_OPTIONS"
                :key="capability"
                :model-value="row.capabilities.includes(capability)"
                @update:model-value="toggleCapability(row, capability, $event)"
              >
                {{ t(`providers.capability.${capability}`) }}
              </Checkbox>
            </div>
            <Input
              :model-value="customValue(row, 'capabilities')"
              size="sm"
              :placeholder="t('providers.customCapabilities')"
              autocomplete="off"
              spellcheck="false"
              @update:model-value="onCustomListInput(row, 'capabilities', $event)"
              @blur="onCustomListBlur(row, 'capabilities')"
            />
          </div>
          <div class="pmt-field pmt-field-wide">
            <span>{{ t('providers.colSupportEfforts') }}</span>
            <div class="pmt-options">
              <Checkbox
                :model-value="row.supportEfforts.length === 0"
                @update:model-value="setDefaultEfforts(row, $event)"
              >
                {{ t('providers.defaultEffortsState') }}
              </Checkbox>
              <Checkbox
                v-for="effort in EFFORT_OPTIONS"
                :key="effort"
                :model-value="row.supportEfforts.includes(effort)"
                @update:model-value="toggleEffort(row, effort, $event)"
              >
                {{ t(`providers.effort.${effort}`) }}
              </Checkbox>
              <Button
                v-if="row.supportEfforts.length === 0 && hasThinking(row)"
                variant="outline"
                size="xs"
                @click="useSuggestedEfforts(row)"
              >
                {{ t('providers.useSuggestedEfforts') }}
              </Button>
            </div>
            <Input
              :model-value="customValue(row, 'supportEfforts')"
              size="sm"
              :placeholder="t('providers.customEfforts')"
              autocomplete="off"
              spellcheck="false"
              @update:model-value="onCustomListInput(row, 'supportEfforts', $event)"
              @blur="onCustomListBlur(row, 'supportEfforts')"
            />
          </div>
          <label class="pmt-field">
            <span>{{ t('providers.colProtocol') }}</span>
            <Select
              :model-value="row.protocol ?? ''"
              size="sm"
              :options="protocolOptions"
              @update:model-value="setProtocol(row, $event)"
            />
          </label>
          <label class="pmt-field">
            <span>{{ t('providers.colModelBaseUrl') }}</span>
            <Input
              v-model="row.baseUrl"
              size="sm"
              :placeholder="t('providers.modelBaseUrlPlaceholder')"
              autocomplete="off"
              spellcheck="false"
              @input="emit('change')"
            />
          </label>
          <label class="pmt-check">
            <Checkbox
              :model-value="row.adaptiveThinking !== false"
              @update:model-value="setAdaptiveThinking(row, $event)"
            />
            <span>{{ t('providers.colAdaptiveThinking') }}</span>
          </label>
        </div>
      </details>
    </div>
    <div v-if="!managed">
      <Button variant="outline" size="xs" @click="addRow">
        <Icon name="plus" size="sm" />
        {{ t('providers.addModel') }}
      </Button>
    </div>
    <ProviderModelAdvancedDialog
      :open="editingRow !== null"
      :row="editingRow"
      @close="closeAdvanced"
      @confirm="confirmAdvanced"
    />
  </div>
</template>

<style scoped>
.pmt { display: flex; flex-direction: column; gap: var(--space-2); }
.pmt-grid {
  display: grid;
  grid-template-columns: minmax(0, 1.4fr) minmax(0, 0.7fr) minmax(0, 1fr) auto;
  gap: var(--space-2);
  align-items: center;
}
.pmt-head {
  font-size: var(--text-xs);
  color: var(--color-text-muted);
}
.pmt-actions {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
}
.pmt-advanced {
  grid-column: 1 / -1;
  padding: var(--space-2) 0 var(--space-1);
}
.pmt-advanced summary {
  font-size: var(--text-xs);
  color: var(--color-text-muted);
  cursor: pointer;
}
.pmt-advanced-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: var(--space-2) var(--space-3);
  padding-top: var(--space-2);
}
.pmt-field {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
  font-size: var(--text-xs);
  color: var(--color-text-muted);
}
.pmt-field-wide { grid-column: 1 / -1; }
.pmt-options {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-2) var(--space-3);
}
.pmt-check {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  font-size: var(--text-sm);
  color: var(--color-text);
}
.req { color: var(--color-danger); }

@media (max-width: 640px) {
  .pmt-grid { grid-template-columns: minmax(0, 1fr) auto; }
}
</style>
