<script setup lang="ts">
import { useI18n } from 'vue-i18n';
import type { CallState } from './contextTrace';

defineProps<{ status: CallState }>();
const { t } = useI18n();
</script>

<template>
  <span class="trace-state" :class="status" :data-status="status">
    {{ t(`inspector.callStatus.${status}`) }}
  </span>
</template>

<style scoped>
.trace-state { display: inline-flex; align-items: center; flex: none; gap: 6px; font-size: 12px; font-weight: 500; }
.trace-state::before { content: ''; width: 6px; height: 6px; border-radius: 50%; background: currentColor; }
.success { color: var(--color-success); }
.error { color: var(--color-danger); }
.pending { color: var(--color-warning); }
</style>
