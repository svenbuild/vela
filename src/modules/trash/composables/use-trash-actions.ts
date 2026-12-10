// SPDX-License-Identifier: GPL-3.0-or-later

import { computed, ref, shallowRef, type Ref } from 'vue';
import { useI18n } from 'vue-i18n';
import { toast } from '@/components/ui/toaster';
import { getPathDisplayValue, getPathSegments } from '@/utils/normalize-path';
import { purgeTrashItems, restoreTrashItems, type TrashEntry, type TrashMutationResult } from '@/utils/trash';
import { recordLifetimeStat } from '@/stores/storage/lifetime-stats-hooks';

export type TrashAction = 'restoreSelected' | 'restoreAll' | 'delete' | 'empty';
type Job = 'restore' | 'delete';

export function useTrashActions(
  entries: Ref<TrashEntry[]>,
  selected: Ref<Set<string>>,
  refresh: () => Promise<void> | undefined,
) {
  const { t } = useI18n();
  const busy = ref<Job | null>(null);
  const confirmation = shallowRef<{
    action: 'delete' | 'empty';
    entries: TrashEntry[];
  } | null>(null);
  const entriesById = computed(() => new Map(entries.value.map(entry => [entry.id, entry])));
  const selection = computed(() => [...selected.value].flatMap((id) => {
    const entry = entriesById.value.get(id);
    return entry ? [entry] : [];
  }));
  const canRestoreAll = computed(() => entries.value.some(entry => entry.originalPath));
  const canRestoreSelected = computed(() => selection.value.some(entry => entry.originalPath));

  function canRun(action: TrashAction) {
    if (busy.value || confirmation.value) return false;
    if (action === 'restoreAll') return canRestoreAll.value;
    if (action === 'restoreSelected') return canRestoreSelected.value;
    return action === 'delete' ? selection.value.length > 0 : entries.value.length > 0;
  }

  function runAction(action: TrashAction) {
    if (!canRun(action)) return;

    if (action === 'empty' || action === 'delete') {
      confirmation.value = {
        action,
        entries: [...(action === 'empty' ? entries.value : selection.value)],
      };
      return;
    }

    const targets = action === 'restoreAll' ? entries.value : selection.value;
    const ids = targets.flatMap(({ id, originalPath }) =>
      originalPath
        ? [{
            id,
            depth: getPathSegments(originalPath).length,
          }]
        : [])
      .sort((a, b) => a.depth - b.depth)
      .map(({ id }) => id);
    return mutate('restore', ids);
  }

  function confirmDeletion() {
    const request = confirmation.value;
    confirmation.value = null;
    if (!request) return;

    return mutate('delete', request.entries.map(entry => entry.id), request.action === 'empty');
  }

  function report(job: Job, results: TrashMutationResult[], failure?: {
    count: number;
    message: string;
  }) {
    const conflicts = results.filter(result => result.status === 'conflict');
    const done = results.filter(result => result.status === 'done');
    const errors = results.filter(result => result.status === 'error');
    const warnings = done.reduce((count, result) => count + (result.warnings?.length ?? 0), 0);
    const errorsCount = failure?.count ?? errors.length;
    const description = [
      conflicts[0] && t('vela.trash.restoreConflict', { path: getPathDisplayValue(conflicts[0].path) }),
      failure?.message ?? errors[0]?.message,
      warnings > 0 && t('vela.trash.warningCount', { count: warnings }),
    ].filter(Boolean).join('\n');
    const title = [
      t(job === 'restore' ? 'vela.trash.restoreSummary' : 'vela.trash.deleteSummary', { done: done.length }),
      conflicts.length > 0 && t('vela.trash.restoreConflicts', { conflicts: conflicts.length }),
      errorsCount > 0 && t(job === 'restore' ? 'vela.trash.restoreErrors' : 'vela.trash.deleteErrors', { errors: errorsCount }),
    ].filter(Boolean).join(' · ');
    const message = errorsCount && job === 'delete' ? t('vela.trash.deleteFailed') : title;
    const details = message === title ? description : [title, description].filter(Boolean).join('\n');
    const notify = errorsCount ? toast.error : conflicts.length || warnings ? toast.warning : toast.success;
    notify(message, { description: details });
  }

  async function mutate(job: Job, ids: string[], emptiedTrash = false) {
    busy.value = job;

    try {
      const results = await (job === 'restore' ? restoreTrashItems(ids) : purgeTrashItems(ids));

      const purged = job === 'delete' ? results.filter(result => result.status === 'done').length : 0;

      if (purged > 0) {
        recordLifetimeStat({
          kind: 'deleted',
          trash: false,
          items: purged,
          emptiedTrash,
        });
      }

      report(job, results);
    }
    catch (error) {
      report(job, [], {
        count: ids.length,
        message: String(error),
      });
    }
    finally {
      await refresh();
      busy.value = null;
    }
  }

  return {
    entriesById,
    busy,
    confirmation,
    canRun,
    runAction,
    confirmDeletion,
  };
}
