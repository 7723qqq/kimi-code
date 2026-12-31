<script setup lang="ts">
import { useI18n } from 'vue-i18n';
import { Dialog } from '@moonshot-ai/app-ui';
import ContextPanel from './ContextPanel.vue';

const props = defineProps<{ sessionId: string; selection?: { role?: string; view?: 'calls' | 'usage' } }>();
const emit = defineEmits<{ close: [] }>();
const { t } = useI18n();
</script>

<template>
  <Dialog
    open
    size="xl"
    height="fixed"
    level="grouped"
    :padded="false"
    :title="t('inspector.dialogTitle')"
    panel-class="ctx-inspector-dialog"
    @close="emit('close')"
  >
    <ContextPanel :session-id="props.sessionId" :selection="props.selection" />
  </Dialog>
</template>

<style>
/* 基准 #dialog:has(#inspector)：width:min(980px,96vw);height:min(680px,90dvh);max-height:94dvh。 */
.ui-dialog__overlay:has(> .ctx-inspector-dialog) {
  align-items: center;
  padding: 0;
}
.ui-dialog.ctx-inspector-dialog {
  width: min(980px, 96vw);
  height: min(680px, 90dvh);
  max-height: 94dvh;
  border: 1px solid var(--color-line);
}
.ui-dialog.ctx-inspector-dialog .ui-dialog__head {
  align-items: center;
  border-bottom: 0;
  padding: 10px 20px;
}
.ui-dialog.ctx-inspector-dialog .ui-dialog__close {
  margin: 0;
  width: 32px;
  height: 32px;
}
.ui-dialog.ctx-inspector-dialog .ui-dialog__body {
  display: flex;
  padding: 0;
  overflow: hidden;
}
.ui-dialog.ctx-inspector-dialog .ui-dialog__body > * {
  flex: 1;
  min-width: 0;
}
@media (max-width: 719px) {
  .ui-dialog.ctx-inspector-dialog {
    max-width: calc(100vw - 12px);
    width: 100%;
    height: 96dvh;
    max-height: 94dvh;
    border-radius: 14px;
  }
  .ui-dialog.ctx-inspector-dialog .ui-dialog__head { padding: 4px 6px 0 14px; }
  .ui-dialog.ctx-inspector-dialog .ui-dialog__close { width: 44px; height: 44px; }
}
@media (max-height: 460px) {
  .ui-dialog.ctx-inspector-dialog {
    height: 100dvh;
    max-height: 100dvh;
    overflow: auto;
  }
}
</style>
