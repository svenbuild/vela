// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { invoke } from '@tauri-apps/api/core';
import { recordDeletedPaths } from '@/composables/record-deleted-paths';
import { recordMovedPaths } from '@/composables/record-moved-paths';
import { recordRenamedPath, recordStrandedRename } from '@/composables/record-renamed-path';
import { i18n } from '@/localization';
import type { FileOperationResult, MovedPathPair } from '@/stores/runtime/clipboard';
import { useCopyMoveJobsStore } from '@/stores/runtime/copy-move-jobs';
import { useDeleteJobsStore } from '@/stores/runtime/delete-jobs';
import { useDirSizesStore } from '@/stores/runtime/dir-sizes';
import type { HistoryEntry } from '@/stores/runtime/undo-history';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { useUserStatsStore } from '@/stores/storage/user-stats';
import { useWorkspacesStore } from '@/stores/storage/workspaces';
import { getParentDirectory, getPathLeafName, isSameOrDescendantPath, joinPath } from '@/utils/normalize-path';
import type { TrashMutationResult } from '@/utils/trash';
import { showOperationToast } from '@/utils/operation-toast';

type PathFingerprint = {
  isDir: boolean;
  size: number;
  modifiedMs: number | null;
};

/** What a path looked like right after an operation; `null` means nothing was there. */
type PathState = {
  path: string;
  fingerprint: PathFingerprint | null;
};

async function readPathStates(paths: string[]): Promise<PathState[]> {
  const fingerprints = await invoke<(PathFingerprint | null)[]>('get_path_fingerprints', { paths });
  return paths.map((path, index) => ({
    path,
    fingerprint: fingerprints[index] ?? null,
  }));
}

function missingPaths(paths: string[]): PathState[] {
  return paths.map(path => ({
    path,
    fingerprint: null,
  }));
}

function isSameFingerprint(left: PathFingerprint | null, right: PathFingerprint | null) {
  if (!left || !right) {
    return left === right;
  }

  return left.isDir === right.isDir && left.size === right.size && left.modifiedMs === right.modifiedMs;
}

/** Stops an undo or redo when a path changed on disk since the operation. */
async function expectUnchanged(expected: PathState[]) {
  const current = await readPathStates(expected.map(state => state.path));
  const changed = expected.find((state, index) => !isSameFingerprint(state.fingerprint, current[index].fingerprint));

  if (changed) {
    throw new Error(i18n.global.t('undoHistory.changedSince', { name: getPathLeafName(changed.path) }));
  }
}

async function refreshDirectories(directoryPaths: string[]) {
  const uniquePaths = [...new Set(directoryPaths)];
  await useDirSizesStore().invalidate(uniquePaths);
  useWorkspacesStore().handleDirectoryContentsChanged(uniquePaths);
}

function isCaseOnlyRename(rename: MovedPathPair) {
  return rename.from !== rename.to && rename.from.toLowerCase() === rename.to.toLowerCase();
}

async function renameItem(sourcePath: string, newName: string) {
  const result = await invoke<FileOperationResult>('rename_item', {
    sourcePath,
    newName,
  });

  if (!result.success) {
    await recordStrandedRename(result);
    throw new Error(result.error ?? i18n.global.t('notifications.failedToRenameItem'));
  }

  const newPath = joinPath(getParentDirectory(sourcePath), newName);
  await recordRenamedPath(sourcePath, newPath);
  return newPath;
}

/**
 * Renames items inside their folders. When a new name is still taken by
 * another item of the same batch (a swap), all items go through a temporary
 * name first. Returns the renames that were done; the error stops the rest.
 */
export async function applyRenames(renames: MovedPathPair[]): Promise<{
  done: MovedPathPair[];
  error: string | null;
}> {
  const done: MovedPathPair[] = [];
  const sourceKeys = new Set(renames.map(rename => rename.from.toLowerCase()));
  const needsTemporaryNames = renames.some(rename =>
    !isCaseOnlyRename(rename) && sourceKeys.has(rename.to.toLowerCase()),
  );
  const pending = renames.map(rename => ({
    ...rename,
    current: rename.from,
  }));

  try {
    if (needsTemporaryNames) {
      const stamp = Date.now().toString(36);

      for (const [index, rename] of pending.entries()) {
        rename.current = await renameItem(rename.current, `.vela-rename-${stamp}-${index}`);
      }
    }

    for (const rename of pending) {
      await renameItem(rename.current, getPathLeafName(rename.to));
      rename.current = rename.to;
      done.push({
        from: rename.from,
        to: rename.to,
      });
    }

    return {
      done,
      error: null,
    };
  }
  catch (error) {
    // Items left on a temporary name go back to their old name.
    for (const rename of pending) {
      if (rename.current !== rename.from && rename.current !== rename.to) {
        await renameItem(rename.current, getPathLeafName(rename.from)).catch(() => undefined);
      }
    }

    return {
      done,
      error: error instanceof Error ? error.message : String(error),
    };
  }
}

async function applyRenamesOrThrow(renames: MovedPathPair[]) {
  const { error } = await applyRenames(renames);

  if (error) {
    throw new Error(error);
  }
}

function reverse(pairs: MovedPathPair[]): MovedPathPair[] {
  return pairs.map(pair => ({
    from: pair.to,
    to: pair.from,
  }));
}

export function createRenameEntry(renames: MovedPathPair[]): HistoryEntry {
  let statesAfter = readPathStates(renames.map(rename => rename.to));
  let statesBefore: Promise<PathState[]> = Promise.resolve([]);

  function freePaths(paths: (rename: MovedPathPair) => string) {
    return missingPaths(renames.filter(rename => !isCaseOnlyRename(rename)).map(paths));
  }

  return {
    async undo() {
      await expectUnchanged([...await statesAfter, ...freePaths(rename => rename.from)]);
      await applyRenamesOrThrow(reverse(renames));
      statesBefore = readPathStates(renames.map(rename => rename.from));
    },
    async redo() {
      await expectUnchanged([...await statesBefore, ...freePaths(rename => rename.to)]);
      await applyRenamesOrThrow(renames);
      statesAfter = readPathStates(renames.map(rename => rename.to));
    },
  };
}

export function showRenamedToast(oldPath: string, newPath: string) {
  showOperationToast({
    title: i18n.global.t('notifications.renamed'),
    paths: {
      sources: [oldPath],
      destination: newPath,
    },
    history: createRenameEntry([{
      from: oldPath,
      to: newPath,
    }]),
  });
}

async function movePairs(moves: MovedPathPair[]) {
  const sourcesByDirectory = new Map<string, string[]>();

  for (const move of moves) {
    const directory = getParentDirectory(move.to);
    sourcesByDirectory.set(directory, [...(sourcesByDirectory.get(directory) ?? []), move.from]);
  }

  for (const [directory, sourcePaths] of sourcesByDirectory) {
    const result = await useCopyMoveJobsStore().startJob('move', sourcePaths, directory, 'skip', undefined, {
      label: i18n.global.t('notifications.movingItems'),
      displayPath: getPathLeafName(directory),
    });

    if (result.moved_paths?.length) {
      await recordMovedPaths(result.moved_paths);
    }

    if (!result.success) {
      throw new Error(result.error ?? i18n.global.t('fileBrowser.moveFailed'));
    }
  }

  await refreshDirectories(moves.flatMap(move => [getParentDirectory(move.from), getParentDirectory(move.to)]));
}

/** Moving back needs the old names; a move that had to rename an item ("name (2)") has no undo. */
export function createMoveEntry(moves: MovedPathPair[]): HistoryEntry | null {
  const someItemWasRenamed = moves.some(move => getPathLeafName(move.from) !== getPathLeafName(move.to));

  if (moves.length === 0 || someItemWasRenamed) {
    return null;
  }

  let statesAfter = readPathStates(moves.map(move => move.to));
  let statesBefore: Promise<PathState[]> = Promise.resolve([]);

  return {
    async undo() {
      await expectUnchanged([...await statesAfter, ...missingPaths(moves.map(move => move.from))]);
      await movePairs(reverse(moves));
      statesBefore = readPathStates(moves.map(move => move.from));
    },
    async redo() {
      await expectUnchanged([...await statesBefore, ...missingPaths(moves.map(move => move.to))]);
      await movePairs(moves);
      statesAfter = readPathStates(moves.map(move => move.to));
    },
  };
}

async function trashPaths(paths: string[]) {
  const sharedDirectory = getParentDirectory(paths[0]);
  const result = await useDeleteJobsStore().startJob(paths, true, {
    label: i18n.global.t('notifications.trashingItems'),
    displayPath: getPathLeafName(sharedDirectory),
  });

  if (result.deletedPaths.length > 0) {
    recordDeletedPaths(result.deletedPaths);
  }

  if (!result.success) {
    throw new Error(result.error ?? i18n.global.t('notifications.errorTrashItems'));
  }
}

type StoredState = {
  items: ReturnType<ReturnType<typeof useUserStatsStore>['getItemsUnderPaths']>;
  folderSettings: ReturnType<ReturnType<typeof useUserSettingsStore>['getFolderSettingsUnderPaths']>;
};

function readStoredState(paths: string[]): StoredState {
  return {
    items: useUserStatsStore().getItemsUnderPaths(paths),
    folderSettings: useUserSettingsStore().getFolderSettingsUnderPaths(paths),
  };
}

/** Restores items from the trash to where they were, with their favorites, tags and folder settings. */
async function restorePaths(paths: string[], stored: StoredState | null) {
  const results = await invoke<TrashMutationResult[]>('restore_trashed_items', { paths });
  const restored = results.filter(result => result.status === 'done');
  const warnings = restored.flatMap(result => result.warnings?.map(warning => `${result.id}: ${warning}`) ?? []);

  if (restored.length > 0) {
    function wasRestored(path: string) {
      return restored.some(result => isSameOrDescendantPath(path, result.id));
    }

    function keepItem(item: { path: string }) {
      return wasRestored(item.path);
    }

    if (stored) {
      await useUserStatsStore().restoreItems({
        favorites: stored.items.favorites.filter(keepItem),
        taggedItems: stored.items.taggedItems.filter(keepItem),
        history: stored.items.history.filter(keepItem),
        frequentItems: stored.items.frequentItems.filter(keepItem),
      });
      await useUserSettingsStore().restoreFolderSettings(Object.fromEntries(
        Object.entries(stored.folderSettings).filter(([path]) => wasRestored(path)),
      ));
    }

    await refreshDirectories(restored.map(result => getParentDirectory(result.id)));
  }

  if (warnings.length > 0) {
    showOperationToast({
      title: i18n.global.t('warning'),
      description: warnings.join('\n'),
    });
  }

  const failures = results.flatMap((result) => {
    if (result.status === 'error') {
      return [result.message];
    }

    if (result.status === 'conflict') {
      return [`${result.path}: ${i18n.global.t('topLevelConflictDialog.title')}`];
    }

    return [];
  });

  if (failures.length > 0) {
    throw new Error(failures.join('\n'));
  }
}

/** For copies and new items: undo moves them to the trash, redo restores them. */
export function createCreatedItemsEntry(createdPaths: string[]): HistoryEntry | null {
  if (createdPaths.length === 0) {
    return null;
  }

  let statesAfter = readPathStates(createdPaths);

  return {
    async undo() {
      await expectUnchanged(await statesAfter);
      await trashPaths(createdPaths);
    },
    async redo() {
      await restorePaths(createdPaths, null);
      statesAfter = readPathStates(createdPaths);
    },
  };
}

/** For items moved to the trash: undo restores them, redo trashes them again. */
export function createTrashEntry(trashedPaths: string[]): HistoryEntry | null {
  if (trashedPaths.length === 0) {
    return null;
  }

  let stored = readStoredState(trashedPaths);
  let statesAfter: Promise<PathState[]> = Promise.resolve([]);

  return {
    async undo() {
      await restorePaths(trashedPaths, stored);
      statesAfter = readPathStates(trashedPaths);
    },
    async redo() {
      await expectUnchanged(await statesAfter);
      stored = readStoredState(trashedPaths);
      await trashPaths(trashedPaths);
    },
  };
}
