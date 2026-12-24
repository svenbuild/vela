// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { recordMovedPaths } from '@/composables/record-moved-paths';
import { useClipboardStore, type FileOperationResult, type MovedPathPair } from '@/stores/runtime/clipboard';
import { useDirSizesStore } from '@/stores/runtime/dir-sizes';
import { useItemCountsStore } from '@/stores/runtime/item-counts';
import { useLinkMetadataStore } from '@/stores/runtime/link-metadata';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { useUserStatsStore } from '@/stores/storage/user-stats';
import { useWorkspacesStore } from '@/stores/storage/workspaces';
import { getParentDirectory } from '@/utils/normalize-path';

function remapCachedPaths(renames: MovedPathPair[]) {
  useDirSizesStore().remapPaths(renames);
  useItemCountsStore().remapPaths(renames);
  useLinkMetadataStore().remapPaths(renames);
  useClipboardStore().remapPaths(renames);
}

export async function recordRenamedPath(oldPath: string, newPath: string): Promise<void> {
  const workspacesStore = useWorkspacesStore();
  const userStatsStore = useUserStatsStore();
  const userSettingsStore = useUserSettingsStore();

  workspacesStore.handlePathRenamed(oldPath, newPath);
  await userStatsStore.handlePathRenamed(oldPath, newPath);
  await userSettingsStore.handlePathRenamed(oldPath, newPath);
  remapCachedPaths([{
    from: oldPath,
    to: newPath,
  }]);
  workspacesStore.handleDirectoryContentsChanged([getParentDirectory(oldPath)]);
}

/**
 * Several renames at once: the stored data is saved once, not per item.
 * No new path may be the old path of another pair.
 */
export async function recordRenamedPaths(renames: MovedPathPair[]): Promise<void> {
  if (renames.length === 1) {
    await recordRenamedPath(renames[0].from, renames[0].to);
    return;
  }

  remapCachedPaths(renames);
  await recordMovedPaths(renames);
  useWorkspacesStore().handleDirectoryContentsChanged([...new Set(renames.map(({ from }) => getParentDirectory(from)))]);
}

export async function recordStrandedRename(result: FileOperationResult): Promise<void> {
  const stranded = result.moved_paths?.[0];

  if (!stranded?.from || !stranded.to || stranded.from === stranded.to) {
    return;
  }

  await recordRenamedPath(stranded.from, stranded.to);
}
