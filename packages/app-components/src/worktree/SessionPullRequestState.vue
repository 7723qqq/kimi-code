<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { Badge } from '@moonshot-ai/app-ui';
import { pullRequestStateKey } from './sessionDirectoryDisplay';

const props = defineProps<{
  state: string;
}>();

const { t } = useI18n();
const key = computed(() => pullRequestStateKey(props.state));
const label = computed(() => t(`worktreeSession.prState.${key.value}`));
const variant = computed(() => {
  if (key.value === 'open') return 'success';
  if (key.value === 'closed') return 'danger';
  return 'neutral';
});
</script>

<template>
  <Badge class="spr-state" :class="`pr-${key}`" size="sm" :variant="variant">{{ label }}</Badge>
</template>

<style scoped>
.spr-state { flex: none; }
.spr-state.pr-merged { color: var(--color-done); background: var(--color-done-soft); border-color: var(--color-done-bd); }
</style>
