<script setup lang="ts">
import { computed, ref } from 'vue';
import { useI18n } from 'vue-i18n';
import { Button, Dialog } from '@moonshot-ai/app-ui';
import { useKimiWebClient } from '@moonshot-ai/app-client/client';
import type { AppModel } from '@moonshot-ai/app-core/api';
import { logWarn } from '@moonshot-ai/app-core/lib';

const ACK_STORAGE_KEY = 'kimi-code.model-migration-ack.v1';

const { t } = useI18n();
const client = useKimiWebClient();

function readAcks(): Record<string, string> {
  try {
    const raw = localStorage.getItem(ACK_STORAGE_KEY);
    if (!raw) return {};
    const parsed: unknown = JSON.parse(raw);
    if (typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) return {};
    return parsed as Record<string, string>;
  } catch {
    return {};
  }
}

const acks = ref<Record<string, string>>(readAcks());
const busy = ref(false);

function acknowledge(fromKey: string, toKey: string): void {
  acks.value = { ...acks.value, [fromKey]: toKey };
  try {
    localStorage.setItem(ACK_STORAGE_KEY, JSON.stringify(acks.value));
  } catch (error) {
    if (!(error instanceof DOMException && (error.name === 'SecurityError' || error.name === 'QuotaExceededError'))) {
      logWarn('[model-migration] failed to persist acknowledgement', error);
    }
  }
}

function matchesModel(model: AppModel, refId: string): boolean {
  return (
    model.id === refId ||
    model.model === refId ||
    `${model.provider}/${model.model}` === refId
  );
}

const migration = computed(() => {
  const currentId = client.status.value.modelId;
  const models = client.models.value;
  const from = models.find((model) => matchesModel(model, currentId) || model.model === currentId);
  const upgrade = from?.upgrade;
  if (!from || !upgrade) return null;
  if (upgrade.model === from.id || upgrade.model === from.model) return null;
  const target = models.find(
    (model) =>
      model !== from &&
      model.provider === from.provider &&
      (model.id === upgrade.model || model.model === upgrade.model || `${model.provider}/${model.model}` === upgrade.model),
  );
  const resolvedTarget =
    target ??
    models.find(
      (model) =>
        model !== from &&
        (model.id === upgrade.model || model.model === upgrade.model || `${model.provider}/${model.model}` === upgrade.model),
    );
  if (!resolvedTarget || resolvedTarget.id === from.id) return null;
  if (acks.value[from.id] === resolvedTarget.id) return null;
  return { from, to: resolvedTarget, upgrade };
});

const noticeText = computed(() => {
  const item = migration.value;
  if (!item) return '';
  const custom = item.upgrade.migrationMarkdown.trim();
  const base =
    custom.length > 0
      ? custom
      : t('composer.modelMigrationRecommend', {
          from: item.from.displayName ?? item.from.id,
          to: item.to.displayName ?? item.to.id,
        });
  const retirementAt = item.upgrade.retirementAt;
  if (!retirementAt) return base;
  const timestamp = Date.parse(retirementAt);
  if (!Number.isFinite(timestamp)) return base;
  return `${base}\n\n${t('composer.modelMigrationRetirement', { date: new Date(timestamp).toLocaleDateString() })}`;
});

const open = computed(() => migration.value !== null);

function keepCurrent(): void {
  const item = migration.value;
  if (!item) return;
  acknowledge(item.from.id, item.to.id);
}

async function switchToTarget(): Promise<void> {
  const item = migration.value;
  if (!item || busy.value) return;
  busy.value = true;
  try {
    const ok = await client.selectModel(item.to.id);
    if (ok) acknowledge(item.from.id, item.to.id);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <Dialog
    :open="open"
    size="md"
    :title="t('composer.modelMigrationTitle')"
    @close="keepCurrent"
  >
    <div class="mig-dialog">
      <div class="mig-dialog__text">{{ noticeText }}</div>
      <div class="mig-dialog__target">
        {{ t('composer.modelMigrationTarget', { name: migration?.to.displayName ?? migration?.to.id ?? '' }) }}
      </div>
    </div>
    <template #foot>
      <div class="mig-dialog__foot">
        <Button variant="secondary" :disabled="busy" @click="keepCurrent">
          {{ t('composer.modelMigrationKeep') }}
        </Button>
        <Button variant="primary" :loading="busy" @click="switchToTarget">
          {{ t('composer.modelMigrationSwitchTo', { name: migration?.to.displayName ?? migration?.to.id ?? '' }) }}
        </Button>
      </div>
    </template>
  </Dialog>
</template>

<style scoped>
.mig-dialog {
  display: flex;
  flex-direction: column;
  gap: 10px;
  font-size: var(--text-sm, 13px);
  line-height: 1.55;
}

.mig-dialog__text {
  white-space: pre-wrap;
  color: var(--color-text);
}

.mig-dialog__target {
  color: var(--color-text-muted);
  font-size: var(--text-xs, 12px);
}

.mig-dialog__foot {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}
</style>