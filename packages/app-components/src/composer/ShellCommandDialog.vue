<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { Button, Dialog, Spinner } from '@moonshot-ai/app-ui';

const props = defineProps<{
  open: boolean;
  command: string;
  status: 'running' | 'done' | 'error';
  stdout: string;
  stderr: string;
  isError?: boolean;
  backgrounded?: boolean;
  error?: string;
}>();

const emit = defineEmits<{
  'update:open': [value: boolean];
  cancel: [];
  close: [];
}>();

const { t } = useI18n();

const output = computed(() => {
  if (props.error) return props.error;
  const out = props.stdout.trimEnd();
  const err = props.stderr.trimEnd();
  if (out && err) return `${out}\n${err}`;
  if (out) return out;
  if (err) return err;
  return props.isError ? t('composer.shellExitError') : t('composer.shellNoOutput');
});

function onClose(): void {
  if (props.status === 'running') emit('cancel');
  else emit('close');
}
</script>

<template>
  <Dialog
    :open="open"
    size="xl"
    :title="t('composer.shellTitle')"
    :close-on-overlay="false"
    @close="onClose"
  >
    <div class="shell-dialog">
      <div class="shell-dialog__command"><span class="shell-dialog__prompt">$</span> {{ command }}</div>
      <div v-if="status === 'running'" class="shell-dialog__running">
        <Spinner size="sm" />
        <span>{{ t('composer.shellRunning') }}</span>
      </div>
      <template v-else>
        <pre class="shell-dialog__output" :class="{ 'shell-dialog__output--error': isError || status === 'error' }">{{ output }}</pre>
        <div v-if="backgrounded" class="shell-dialog__note">{{ t('composer.shellBackgrounded') }}</div>
      </template>
    </div>
    <template #foot>
      <div class="shell-dialog__foot">
        <Button v-if="status === 'running'" variant="secondary" @click="emit('cancel')">
          {{ t('composer.shellCancel') }}
        </Button>
        <Button v-else variant="primary" @click="emit('close')">{{ t('composer.shellClose') }}</Button>
      </div>
    </template>
  </Dialog>
</template>

<style scoped>
.shell-dialog {
  display: flex;
  flex-direction: column;
  gap: 10px;
  min-height: 160px;
}

.shell-dialog__command {
  font-family: var(--font-mono, monospace);
  font-size: var(--text-sm, 13px);
  color: var(--color-text);
  word-break: break-all;
}

.shell-dialog__prompt {
  color: var(--color-text-muted);
}

.shell-dialog__running {
  display: flex;
  align-items: center;
  gap: 8px;
  color: var(--color-text-muted);
  font-size: var(--text-sm, 13px);
  padding: 8px 0;
}

.shell-dialog__output {
  margin: 0;
  max-height: 48vh;
  overflow: auto;
  padding: 10px 12px;
  border: 1px solid var(--color-line);
  border-radius: var(--radius-md, 8px);
  background: var(--color-surface, var(--color-bg));
  color: var(--color-text);
  font-family: var(--font-mono, monospace);
  font-size: var(--text-xs, 12px);
  line-height: 1.5;
  white-space: pre-wrap;
  word-break: break-word;
}

.shell-dialog__output--error {
  color: var(--color-danger, var(--color-danger));
}

.shell-dialog__note {
  color: var(--color-text-muted);
  font-size: var(--text-xs, 12px);
}

.shell-dialog__foot {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}
</style>