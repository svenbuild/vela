// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { useDirSizesStore } from '@/stores/runtime/dir-sizes';
import { usePlatformStore } from '@/stores/runtime/platform';
import { createLinksAtDestination } from '@/utils/link-operations';
import type { DragOperationType } from '@/utils/file-drag';
import { useCopyMoveWithConflicts } from '@/composables/use-copy-move-with-conflicts';

export function useFileDropOperation() {
  const dirSizesStore = useDirSizesStore();
  const {
    performCopyMoveWithConflicts,
    conflictDialogState,
    handleConflictResolution,
    handleConflictCancel,
    topLevelNameConflictDialogState,
    handleTopLevelNameConflictRename,
    handleTopLevelNameConflictMerge,
    handleTopLevelNameConflictCancel,
  } = useCopyMoveWithConflicts();

  async function performDrop(
    sourcePaths: string[],
    targetPath: string,
    operation: DragOperationType,
  ): Promise<boolean> {
    if (operation === 'link') {
      const kind = usePlatformStore().isWindows ? 'shortcut' : 'symlink';
      const result = await createLinksAtDestination(sourcePaths, targetPath, kind);

      if (result.createdPaths.length > 0) {
        dirSizesStore.invalidate([targetPath]);
      }

      return result.createdPaths.length > 0;
    }

    const result = await performCopyMoveWithConflicts(sourcePaths, targetPath, operation);

    if (!result || result.cancelled) {
      return false;
    }

    if (result.copiedCount === 0) {
      return false;
    }

    const sourcesForSizes = sourcePaths.map((path, index) => ({
      path,
      is_dir: result.sourcePathIsDir[index] ?? false,
    }));
    await dirSizesStore.refreshSizesAfterCopyMove(sourcesForSizes, targetPath, [targetPath]);
    return true;
  }

  return {
    conflictDialogState,
    handleConflictResolution,
    handleConflictCancel,
    topLevelNameConflictDialogState,
    handleTopLevelNameConflictRename,
    handleTopLevelNameConflictMerge,
    handleTopLevelNameConflictCancel,
    performDrop,
  };
}
