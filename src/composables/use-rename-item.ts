// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { invoke } from '@tauri-apps/api/core';
import { markRaw, toRaw } from 'vue';
import { useI18n } from 'vue-i18n';
import { toast, ToastStatic } from '@/components/ui/toaster';
import { recordRenamedPath, recordStrandedRename } from '@/composables/record-renamed-path';
import { showRenamedToast } from '@/composables/file-operation-undo';
import type { FileOperationResult } from '@/stores/runtime/clipboard';
import { useWorkspacesStore } from '@/stores/storage/workspaces';
import type { DirEntry } from '@/types/dir-entry';
import { describeFileOperationError } from '@/utils/file-operation-error';
import { arePathsEquivalent } from '@/utils/file-operation-paths';
import { getParentDirectory, joinPath } from '@/utils/normalize-path';
import { getRenameConflictError } from '@/utils/rename-conflict';
import { isArchiveEntryPath } from '@/utils/archive-browse';
import { renameArchiveEntry } from '@/utils/archive-changes';
import { recordLifetimeStat } from '@/stores/storage/lifetime-stats-hooks';

export function useRenameItem() {
  const { t } = useI18n();
  const workspacesStore = useWorkspacesStore();

  function reportError(description: string) {
    toast.custom(markRaw(ToastStatic), {
      componentProps: {
        data: {
          title: t('notifications.failedToRenameItem'),
          description,
        },
      },
    });
    return null;
  }

  /** `listedSiblingNames`: the names beside the entry, when the caller lists another folder than the current tab. */
  return async function renameItem(
    entry: Pick<DirEntry, 'name' | 'path'>,
    name: string,
    listedSiblingNames?: string[],
  ): Promise<string | null> {
    const newName = name.trim();

    if (!newName || newName === entry.name) {
      return null;
    }

    const parent = getParentDirectory(entry.path);
    const tab = workspacesStore.currentTab;
    const siblingNames = listedSiblingNames ?? (tab && arePathsEquivalent(tab.path, parent)
      // Raw, as reading 100k entries through reactive proxies takes most of a second
      ? toRaw(tab.dirEntries).map(sibling => sibling.name)
      : []);
    const conflict = getRenameConflictError(siblingNames, entry.name, newName, parent);

    if (conflict) {
      return reportError(conflict);
    }

    if (isArchiveEntryPath(entry.path)) {
      return await renameArchiveEntry(entry.path, newName) ? joinPath(parent, newName) : null;
    }

    try {
      const result = await invoke<FileOperationResult>('rename_item', {
        sourcePath: entry.path,
        newName,
      });

      if (!result.success) {
        await recordStrandedRename(result);
        return reportError(describeFileOperationError(result.error || '', entry.path));
      }

      const newPath = joinPath(parent, newName);
      recordLifetimeStat({ kind: 'rename' });
      showRenamedToast(entry.path, newPath);
      await recordRenamedPath(entry.path, newPath);
      return newPath;
    }
    catch (error) {
      return reportError(describeFileOperationError(String(error), entry.path));
    }
  };
}
