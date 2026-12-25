// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { createTrashEntry } from '@/composables/file-operation-undo';
import { recordDeletedPaths } from '@/composables/record-deleted-paths';
import { i18n } from '@/localization';
import { useDeleteJobsStore } from '@/stores/runtime/delete-jobs';
import { getSharedSourceDirectory } from '@/utils/file-operation-paths';
import { showOperationToast } from '@/utils/operation-toast';
import type { planDeleteJobs } from '@/utils/recycle-bin-delete';
import { basenameFromPath } from '@/utils/source-display-name';

type DeleteJobs = NonNullable<Awaited<ReturnType<typeof planDeleteJobs>>>;

/** Runs the jobs one after the other; `onDeleted` follows each one that removed something. */
export async function runDeleteJobs(jobs: DeleteJobs, onDeleted?: () => void): Promise<boolean> {
  const { t } = i18n.global;
  const deleteJobsStore = useDeleteJobsStore();
  let allSucceeded = true;

  for (const job of jobs) {
    const sharedParentDirectory = getSharedSourceDirectory(job.paths);
    const displayPath = sharedParentDirectory
      ? basenameFromPath(sharedParentDirectory)
      : '';

    try {
      const result = await deleteJobsStore.startJob(job.paths, job.useTrash, {
        label: job.useTrash ? t('notifications.trashingItems') : t('notifications.deletingItems'),
        displayPath,
        getHistoryEntry: createTrashEntry,
      });

      if (result.deletedPaths.length > 0) {
        recordDeletedPaths(result.deletedPaths);
        onDeleted?.();
      }

      if (!result.success || result.cancelled) {
        allSucceeded = false;
      }
    }
    catch (error) {
      allSucceeded = false;
      showOperationToast({
        title: job.useTrash ? t('notifications.errorTrashItems') : t('notifications.errorDeleteItems'),
        description: String(error),
      });
    }
  }

  return allSucceeded;
}
