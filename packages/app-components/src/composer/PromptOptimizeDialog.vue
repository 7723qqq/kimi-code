<script setup lang="ts">
import { useI18n } from 'vue-i18n';
import { Button, Dialog, Spinner } from '@moonshot-ai/app-ui';

const props = defineProps<{
  open: boolean;
  phase: 'running' | 'review' | 'timeout';
  original: string;
  rewritten: string;
}>();

const emit = defineEmits<{
  'update:open': [value: boolean];
  accept: [];
  discard: [];
  retry: [];
  cancel: [];
}>();

const { t } = useI18n();

function onClose(): void {
  if (props.phase === 'running') emit('cancel');
  else emit('discard');
}
</script>

<template>
  <Dialog
    :open="open"
    size="xl"
    :title="t('commands.optimize.reviewTitle')"
    :close-on-overlay="phase !== 'running'"
    :hide-close="phase === 'running'"
    @close="onClose"
  >
    <div class="opt-dialog">
      <div v-if="phase === 'running'" class="opt-dialog__running">
        <Spinner size="sm" />
        <span>{{ t('commands.optimize.running') }}</span>
      </div>
      <template v-else-if="phase === 'review'">
        <div class="opt-dialog__panes">
          <div class="opt-dialog__pane">
            <div class="opt-dialog__label">{{ t('commands.optimize.reviewOriginal') }}</div>
            <textarea class="opt-dialog__text" readonly :value="original" />
          </div>
          <div class="opt-dialog__pane">
            <div class="opt-dialog__label">{{ t('commands.optimize.reviewRewritten') }}</div>
            <textarea class="opt-dialog__text" readonly :value="rewritten" />
          </div>
        </div>
        <div class="opt-dialog__hint">{{ t('commands.optimize.reviewHint') }}</div>
      </template>
      <div v-else class="opt-dialog__timeout">
        {{ t('commands.optimize.timedOut') }}
      </div>
    </div>
    <template #foot>
      <div class="opt-dialog__foot">
        <template v-if="phase === 'running'">
          <Button variant="secondary" @click="emit('cancel')">{{ t('commands.optimize.cancel') }}</Button>
        </template>
        <template v-else-if="phase === 'timeout'">
          <Button variant="secondary" @click="emit('discard')">{{ t('commands.optimize.discard') }}</Button>
          <Button variant="primary" @click="emit('retry')">{{ t('commands.optimize.retry') }}</Button>
        </template>
        <template v-else>
          <Button variant="secondary" @click="emit('discard')">{{ t('commands.optimize.discard') }}</Button>
          <Button variant="primary" @click="emit('accept')">{{ t('commands.optimize.accept') }}</Button>
        </template>
      </div>
    </template>
  </Dialog>
</template>

<style scoped>
.opt-dialog {
  display: flex;
  flex-direction: column;
  gap: 12px;
  min-height: 180px;
}

.opt-dialog__running {
  flex: 1;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  color: var(--color-text-muted);
  font-size: var(--text-sm, 13px);
}

.opt-dialog__panes {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  gap: 12px;
}

.opt-dialog__pane {
  display: flex;
  flex-direction: column;
  gap: 6px;
  min-width: 0;
}

.opt-dialog__label {
  color: var(--color-text-muted);
  font-size: var(--text-xs, 12px);
  font-weight: 600;
}

.opt-dialog__text {
  width: 100%;
  min-height: 240px;
  max-height: 46vh;
  resize: vertical;
  padding: 10px 12px;
  border: 1px solid var(--color-line);
  border-radius: var(--radius-md, 8px);
  background: var(--color-surface, var(--color-bg));
  color: var(--color-text);
  font-family: var(--font-ui);
  font-size: var(--text-sm, 13px);
  line-height: 1.55;
  white-space: pre-wrap;
}

.opt-dialog__hint {
  color: var(--color-text-muted);
  font-size: var(--text-xs, 12px);
}

.opt-dialog__timeout {
  flex: 1;
  display: flex;
  align-items: center;
  justify-content: center;
  text-align: center;
  color: var(--color-text-muted);
  font-size: var(--text-sm, 13px);
  padding: 8px 12px;
}

.opt-dialog__foot {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}
</style>