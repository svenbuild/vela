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

export async function recordRenamedPath(oldPath: string, newPath: string): Promise<void> {
  const workspacesStore = useWorkspacesStore();
  const userStatsStore = useUserStatsStore();
  const userSettingsStore = useUserSettingsStore();
  const dirSizesStore = useDirSizesStore();
  const itemCountsStore = useItemCountsStore();
  const linkMetadataStore = useLinkMetadataStore();
  const clipboardStore = useClipboardStore();

  workspacesStore.handlePathRenamed(oldPath, newPath);
  await userStatsStore.handlePathRenamed(oldPath, newPath);
  await userSettingsStore.handlePathRenamed(oldPath, newPath);
  dirSizesStore.remapPath(oldPath, newPath);
  itemCountsStore.remapPath(oldPath, newPath);
  linkMetadataStore.remapPath(oldPath, newPath);
  clipboardStore.remapPaths(oldPath, newPath);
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

  const dirSizesStore = useDirSizesStore();
  const itemCountsStore = useItemCountsStore();
  const linkMetadataStore = useLinkMetadataStore();
  const clipboardStore = useClipboardStore();

  for (const { from, to } of renames) {
    dirSizesStore.remapPath(from, to);
    itemCountsStore.remapPath(from, to);
    linkMetadataStore.remapPath(from, to);
    clipboardStore.remapPaths(from, to);
  }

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
