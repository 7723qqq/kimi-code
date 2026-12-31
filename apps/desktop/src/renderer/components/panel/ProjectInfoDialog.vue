<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { basename } from '@moonshot-ai/app-core/lib';
import { Button, Dialog, Icon } from '@moonshot-ai/app-ui';

const props = defineProps<{
  open: boolean;
  cwd: string;
  gitInfo: { branch: string; ahead: number; behind: number } | null;
  changeCount: number;
  canOpenChanges: boolean;
  canOpenFiles: boolean;
  canOpenWith: boolean;
}>();

const emit = defineEmits<{
  close: [];
  viewChanges: [];
  viewFiles: [];
  openWith: [];
}>();

const { t } = useI18n();

const projectName = computed(() => basename(props.cwd) || props.cwd);
</script>

<template>
  <Dialog
    :open="open"
    size="sm"
    :title="t('panel.projectInfoTitle')"
    :description="cwd"
    @close="emit('close')"
  >
    <div class="pi">
      <p class="pi-row">
        <Icon name="folder" size="sm" />
        <b class="pi-name">{{ projectName }}</b>
      </p>
      <p v-if="gitInfo" class="pi-row">
        <Icon name="branch" size="sm" />
        <span>{{ gitInfo.branch }}</span>
        <span v-if="gitInfo.ahead > 0" class="pi-ahead">{{ t('panel.projectInfoAhead', { count: gitInfo.ahead }) }}</span>
        <span v-if="gitInfo.behind > 0" class="pi-behind">{{ t('panel.projectInfoBehind', { count: gitInfo.behind }) }}</span>
      </p>
      <p v-else class="pi-row pi-quiet">{{ t('panel.projectInfoNoGit') }}</p>
      <p class="pi-row">{{ t('panel.projectInfoChanges', { count: changeCount }) }}</p>
      <div class="pi-actions">
        <Button variant="secondary" size="sm" :disabled="!canOpenChanges" @click="emit('viewChanges')">
          {{ t('panel.projectInfoViewChanges') }}
        </Button>
        <Button variant="secondary" size="sm" :disabled="!canOpenFiles" @click="emit('viewFiles')">
          {{ t('panel.projectInfoViewFiles') }}
        </Button>
        <Button variant="secondary" size="sm" :disabled="!canOpenWith" @click="emit('openWith')">
          {{ t('panel.projectInfoOpenWith') }}
        </Button>
      </div>
    </div>
  </Dialog>
</template>

<style scoped>
.pi {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
}

.pi-row {
  display: flex;
  align-items: center;
  gap: var(--space-1-5);
  margin: 0;
  font-size: var(--text-sm);
  color: var(--color-text);
}

.pi-name {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.pi-ahead {
  color: var(--color-success);
}

.pi-behind {
  color: var(--color-text-muted);
}

.pi-quiet {
  color: var(--color-text-muted);
}

.pi-actions {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-2);
  padding-top: var(--space-2);
}
</style>
