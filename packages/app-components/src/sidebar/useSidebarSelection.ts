import { computed, ref, watch, type ComputedRef } from 'vue';
import { useI18n } from 'vue-i18n';
import type { Session } from '@moonshot-ai/app-core/client/types';
import { useKimiWebClient } from '@moonshot-ai/app-client/client';
import { useConfirmDialog } from '@moonshot-ai/app-client/composables';
import { useSessionAdminBatch } from '../admin/useSessionAdminBatch';

type BatchAction = 'archive' | 'restore' | 'delete';

/** Keep selection local to the sidebar; never overwrite an open manager's selection. */
export function useSidebarSelection(rows: ComputedRef<Session[]>, tabs: Readonly<{ value: boolean }>) {
  const { t } = useI18n();
  const client = useKimiWebClient();
  const { confirm } = useConfirmDialog();
  const { runSessionAdminBatch } = useSessionAdminBatch();
  const selected = ref(new Set<string>());
  const running = ref(false);
  const chosen = computed(() => rows.value.filter((row) => selected.value.has(row.id)));
  const selectedOpen = computed(() => chosen.value.filter((row) => !row.archived));
  const selectedDone = computed(() => chosen.value.filter((row) => row.archived));
  const selectLabel = computed(() => tabs.value ? t('sidebar.complete') : t('sidebar.archive'));

  watch(rows, (next) => {
    if (selected.value.size === 0) return;
    const visible = new Set(next.map((row) => row.id));
    for (const id of selected.value) if (!visible.has(id)) selected.value.delete(id);
  });

  function toggleAll(): void {
    if (running.value) return;
    selected.value = chosen.value.length === rows.value.length
      ? new Set()
      : new Set(rows.value.map((row) => row.id));
  }

  async function runBatch(action: BatchAction): Promise<void> {
    if (running.value) return;
    const deleting = action === 'delete';
    const targets = deleting ? chosen.value : action === 'restore' ? selectedDone.value : selectedOpen.value;
    if (targets.length === 0) return;
    const label = deleting ? t('sidebar.delete') : action === 'restore' ? t('sidebar.reopen') : selectLabel.value;
    const names = targets.map((row) => [row.workspaceName, row.title || t('sidebar.untitledSession')].filter(Boolean).join(' / '));
    running.value = true;
    try {
      const confirmed = await confirm({
        title: t('sidebar.batchConfirm', { action: label, count: targets.length }),
        blocks: deleting
          ? [{ type: 'text', text: t('sidebar.batchDeleteWarning') }, { type: 'list', items: names }]
          : [{ type: 'list', items: names }],
        variant: deleting ? 'danger' : 'primary',
        initialFocus: 'cancel',
        confirmLabel: deleting ? t('sidebar.deleteConfirmButton') : label,
        cancelLabel: t('common.cancel'),
      });
      if (!confirmed) return;
      const current = new Map(chosen.value.map((row) => [row.id, row]));
      const confirmedRows = targets.filter((row) => current.has(row.id) && current.get(row.id)?.archived === row.archived);
      if (!deleting) {
        await runSessionAdminBatch(action, confirmedRows.map((row) => row.id));
        return;
      }
      let deleted = 0;
      for (const row of confirmedRows) {
        if (!selected.value.has(row.id)) continue;
        // Worktrees have a separate branch/directory removal decision, not covered by the bulk prompt.
        if (row.environment) await client.deleteSessionWithToast(row.id);
        else if (await client.deleteSession(row.id)) {
          selected.value.delete(row.id);
          deleted += 1;
        }
      }
      if (deleted) client.notify({ severity: 'info', title: t('sidebar.batchDeleted', { count: deleted }) });
    } finally {
      running.value = false;
    }
  }

  return { selected, selectedOpen, selectedDone, selectLabel, running, toggleAll, runBatch };
}
