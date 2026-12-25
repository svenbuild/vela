// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { invoke } from '@tauri-apps/api/core';
import { recordDeletedPaths } from '@/composables/record-deleted-paths';
import { recordMovedPaths } from '@/composables/record-moved-paths';
import { recordRenamedPaths, recordStrandedRename } from '@/composables/record-renamed-path';
import { i18n } from '@/localization';
import type { FileOperationResult, MovedPathPair } from '@/stores/runtime/clipboard';
import { useCopyMoveJobsStore } from '@/stores/runtime/copy-move-jobs';
import { useDeleteJobsStore } from '@/stores/runtime/delete-jobs';
import { useDirSizesStore } from '@/stores/runtime/dir-sizes';
import type { HistoryEntry } from '@/stores/runtime/undo-history';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { useUserStatsStore } from '@/stores/storage/user-stats';
import { useWorkspacesStore } from '@/stores/storage/workspaces';
import { normalizePathForComparison } from '@/utils/file-operation-paths';
import { createParentPathLookup, getParentDirectory, getPathLeafName, joinPath } from '@/utils/normalize-path';
import type { TrashMutationResult } from '@/utils/trash';
import { showOperationToast } from '@/utils/operation-toast';

/** For a folder, entries, size and digest cover the whole tree inside it. */
type PathFingerprint = {
  isDir: boolean;
  entries: number;
  size: number;
  modifiedMs: number | null;
  digest: number;
  /** Tells an item apart from another one put in its place; a move between drives changes it. */
  identity: number | null;
  /** False when part of a folder could not be read; then it never counts as unchanged. */
  complete: boolean;
};

/** What a path looked like right after an operation; `null` means nothing was there. */
export type PathState = {
  path: string;
  fingerprint: PathFingerprint | null;
};

export async function readPathStates(paths: string[]): Promise<PathState[]> {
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

/** Identities of the items at these paths, read before they are moved; empty when they cannot be read. */
export async function readSourceIdentities(paths: string[]): Promise<Map<string, number | null>> {
  try {
    const identities = await invoke<(number | null)[]>('get_path_identities', { paths });
    return new Map(paths.map((path, index) => [normalizePathForComparison(path), identities[index] ?? null]));
  }
  catch {
    return new Map();
  }
}

/**
 * A move between drives gives an item a new identity. Per path: the identity the item there
 * had before its first such move, and what the last move left there.
 */
type IdentityChange = {
  before: number;
  after: PathFingerprint;
};

const identityChanges = new Map<string, IdentityChange>();

function recordMovedIdentities(moves: MovedPathPair[], identitiesBefore: (number | null)[], statesAfter: PathState[]) {
  moves.forEach((move, index) => {
    const after = statesAfter[index].fingerprint;
    const identity = identitiesBefore[index];
    const earlier = identityChanges.get(normalizePathForComparison(move.from));
    const before = earlier?.after.identity === identity ? earlier.before : identity;

    if (after && before !== null && before !== after.identity) {
      identityChanges.set(normalizePathForComparison(move.to), {
        before,
        after,
      });
    }
  });
}

/** The item at the path came there by moves from an item with the expected identity, and did not change since. */
function cameFromIdentity(path: string, expected: PathFingerprint | null, now: PathFingerprint | null) {
  const change = identityChanges.get(normalizePathForComparison(path));
  return change !== undefined && change.before === expected?.identity && isSameFingerprint(change.after, now);
}

function isSameFingerprint(left: PathFingerprint | null, right: PathFingerprint | null, ignoreIdentity = false) {
  if (!left || !right) {
    return left === right;
  }

  return left.complete && right.complete
    && (ignoreIdentity || left.identity === right.identity)
    && left.isDir === right.isDir
    && left.entries === right.entries
    && left.digest === right.digest
    && left.size === right.size
    && left.modifiedMs === right.modifiedMs;
}

/**
 * Stops an undo or redo when a path changed on disk since the operation. Before items go to the
 * trash, one that could not be read then or now counts as changed.
 */
async function expectUnchanged(expected: PathState[], toTrash = false) {
  const current = await readPathStates(expected.map(state => state.path));
  const changed = expected.find((state, index) => {
    const now = current[index].fingerprint;

    if (toTrash && (!state.fingerprint || !now)) {
      return true;
    }

    return !isSameFingerprint(state.fingerprint, now, cameFromIdentity(state.path, state.fingerprint, now));
  });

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

async function renameOnDisk(sourcePath: string, newName: string) {
  const result = await invoke<FileOperationResult>('rename_item', {
    sourcePath,
    newName,
  });

  if (!result.success) {
    await recordStrandedRename(result);
    throw new Error(result.error ?? i18n.global.t('notifications.failedToRenameItem'));
  }
}

type PendingRename = MovedPathPair & {
  current: string;
  temporary: string | null;
};

/**
 * Renames each item to its target and updates the stores once for all of them.
 * Within one call no target is the old path of another item, so the order does not matter.
 * Returns the first error; `keepGoing` tries the remaining items anyway.
 */
async function renameAll(
  items: PendingRename[],
  getTarget: (item: PendingRename) => string,
  keepGoing: boolean,
): Promise<unknown> {
  const steps: MovedPathPair[] = [];
  let failure: unknown = null;

  for (const item of items) {
    const target = getTarget(item);

    if (item.current === target) {
      continue;
    }

    try {
      await renameOnDisk(item.current, getPathLeafName(target));
      steps.push({
        from: item.current,
        to: target,
      });
      item.current = target;
    }
    catch (error) {
      failure ??= error;

      if (!keepGoing) {
        break;
      }
    }
  }

  if (steps.length > 0) {
    await recordRenamedPaths(steps);
  }

  return failure;
}

/**
 * Renames items inside their folders. When a new name is still taken by
 * another item of the same batch (a swap), all items go through a temporary
 * name first. On an error every item goes back to its old name; the error
 * names the items that could not.
 */
export async function applyRenames(renames: MovedPathPair[]): Promise<{
  done: MovedPathPair[];
  error: string | null;
}> {
  const sourceKeys = new Set(renames.map(rename => rename.from.toLowerCase()));
  const needsTemporaryNames = renames.some(rename =>
    !isCaseOnlyRename(rename) && sourceKeys.has(rename.to.toLowerCase()),
  );
  const stamp = Date.now().toString(36);
  const pending: PendingRename[] = renames.map((rename, index) => ({
    from: rename.from,
    to: rename.to,
    current: rename.from,
    temporary: needsTemporaryNames
      ? joinPath(getParentDirectory(rename.from), `.vela-rename-${stamp}-${index}`)
      : null,
  }));

  let failure = needsTemporaryNames
    ? await renameAll(pending, item => item.temporary!, false)
    : null;
  failure ??= await renameAll(pending, item => item.to, false);

  if (!failure) {
    return {
      done: renames,
      error: null,
    };
  }

  // Finished renames go back first (newest first), then the temporary names.
  const finished = pending.filter(item => item.current === item.to).reverse();
  await renameAll(finished, item => item.temporary ?? item.from, true);
  await renameAll(pending, item => item.from, true);

  const stranded = pending.filter(item => item.current !== item.from);
  const message = failure instanceof Error ? failure.message : String(failure);

  return {
    done: stranded
      .filter(item => item.current === item.to)
      .map(item => ({
        from: item.from,
        to: item.to,
      })),
    error: stranded.length > 0
      ? `${message}\n${i18n.global.t('batchRename.notRestored', { paths: stranded.map(item => item.current).join('\n') })}`
      : message,
  };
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

  /**
   * Paths that must be free; a name the batch itself frees up on the other side does not count.
   * Compared like the volume does, so on Windows "A" and "a" are the same name.
   */
  function freePaths(side: 'from' | 'to') {
    const otherSide = new Set(renames.map(rename => normalizePathForComparison(side === 'from' ? rename.to : rename.from)));
    return missingPaths(renames
      .filter(rename => !isCaseOnlyRename(rename))
      .map(rename => rename[side])
      .filter(path => !otherSide.has(normalizePathForComparison(path))));
  }

  return {
    async undo() {
      await expectUnchanged([...await statesAfter, ...freePaths('from')]);
      await applyRenamesOrThrow(reverse(renames));
      statesBefore = readPathStates(renames.map(rename => rename.from));
    },
    async redo() {
      await expectUnchanged([...await statesBefore, ...freePaths('to')]);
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
    const sourcePaths = sourcesByDirectory.get(directory);

    if (sourcePaths) {
      sourcePaths.push(move.from);
    }
    else {
      sourcesByDirectory.set(directory, [move.from]);
    }
  }

  for (const [directory, sourcePaths] of sourcesByDirectory) {
    const result = await useCopyMoveJobsStore().startJob('move', sourcePaths, directory, 'skip', undefined, {
      label: i18n.global.t('notifications.movingItems'),
      displayPath: getPathLeafName(directory),
      isUndoStep: true,
    });

    if (result.moved_paths?.length) {
      await recordMovedPaths(result.moved_paths);
    }

    // A skipped item counts as a failure, so the step is not taken as done.
    if (!result.success || (result.moved_paths?.length ?? 0) < sourcePaths.length) {
      throw new Error(result.error ?? i18n.global.t('fileBrowser.moveFailed'));
    }
  }

  await refreshDirectories(moves.flatMap(move => [getParentDirectory(move.from), getParentDirectory(move.to)]));
}

function identitiesOf(states: PathState[]) {
  return states.map(state => state.fingerprint?.identity ?? null);
}

/**
 * Moving back needs the old names; a move that had to rename an item ("name (2)") has no undo.
 * `identitiesBefore` comes from `readSourceIdentities`.
 */
export function createMoveEntry(
  moves: MovedPathPair[],
  identitiesBefore = new Map<string, number | null>(),
): HistoryEntry | null {
  const someItemWasRenamed = moves.some(move => getPathLeafName(move.from) !== getPathLeafName(move.to));

  if (moves.length === 0 || someItemWasRenamed) {
    return null;
  }

  let statesAfter = readPathStates(moves.map(move => move.to));
  let statesBefore: Promise<PathState[]> = Promise.resolve([]);
  const recorded = statesAfter
    .then(states => recordMovedIdentities(
      moves,
      moves.map(move => identitiesBefore.get(normalizePathForComparison(move.from)) ?? null),
      states,
    ))
    .catch(() => undefined);

  return {
    async undo() {
      await recorded;
      const verified = await statesAfter;
      await expectUnchanged([...verified, ...missingPaths(moves.map(move => move.from))]);
      await movePairs(reverse(moves));
      const states = await readPathStates(moves.map(move => move.from));
      recordMovedIdentities(reverse(moves), identitiesOf(verified), states);
      statesBefore = Promise.resolve(states);
    },
    async redo() {
      const verified = await statesBefore;
      await expectUnchanged([...verified, ...missingPaths(moves.map(move => move.to))]);
      await movePairs(moves);
      const states = await readPathStates(moves.map(move => move.to));
      recordMovedIdentities(moves, identitiesOf(verified), states);
      statesAfter = Promise.resolve(states);
    },
  };
}

/** Items in the trash; `ids` names the exact trash entry of each path when known. */
type TrashedItems = {
  paths: string[];
  ids: (string | null)[];
};

async function trashPaths(paths: string[]): Promise<TrashedItems> {
  const sharedDirectory = getParentDirectory(paths[0]);
  const result = await useDeleteJobsStore().startJob(paths, true, {
    label: i18n.global.t('notifications.trashingItems'),
    displayPath: getPathLeafName(sharedDirectory),
    isUndoStep: true,
  });

  if (result.deletedPaths.length > 0) {
    recordDeletedPaths(result.deletedPaths);
  }

  if (!result.success) {
    throw new Error(result.error ?? i18n.global.t('notifications.errorTrashItems'));
  }

  return {
    paths: result.deletedPaths,
    ids: result.trashIds,
  };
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
async function restorePaths(trashed: TrashedItems, stored: StoredState | null) {
  // Only the exact entries of the delete come back; a path without one is never guessed,
  // as that could restore an older item of the same name.
  const known = trashed.paths.flatMap((path, index) => {
    const id = trashed.ids[index];
    return id
      ? [{
          path,
          id,
        }]
      : [];
  });
  const paths = known.map(item => item.path);
  const results = known.length > 0
    ? await invoke<TrashMutationResult[]>('restore_trash_items', { ids: known.map(item => item.id) })
    : [];
  const unknownPaths = trashed.paths.filter((_, index) => !trashed.ids[index]);
  const restoredPaths = paths.filter((_, index) => results[index]?.status === 'done');
  const warnings = results.flatMap((result, index) =>
    result.status === 'done' ? result.warnings?.map(warning => `${paths[index]}: ${warning}`) ?? [] : [],
  );

  if (restoredPaths.length > 0) {
    const { isSameOrInside: wasRestored } = createParentPathLookup(restoredPaths);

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

    await refreshDirectories(restoredPaths.map(path => getParentDirectory(path)));
  }

  if (warnings.length > 0) {
    showOperationToast({
      title: i18n.global.t('warning'),
      description: warnings.join('\n'),
    });
  }

  const failures = results.flatMap((result, index) => {
    if (result.status === 'error') {
      return [`${paths[index]}: ${result.message}`];
    }

    if (result.status === 'conflict') {
      return [`${result.path}: ${i18n.global.t('topLevelConflictDialog.title')}`];
    }

    return [];
  }).concat(unknownPaths.map(path => i18n.global.t('undoHistory.notInTrash', { name: getPathLeafName(path) })));

  if (failures.length > 0) {
    throw new Error(failures.join('\n'));
  }
}

/** For copies and new items: undo moves them to the trash, redo restores them. */
/** `statesAfter` is read when the items were made, unless that was earlier than this call. */
export function createCreatedItemsEntry(
  createdPaths: string[],
  statesAfter = readPathStates(createdPaths),
): HistoryEntry | null {
  if (createdPaths.length === 0) {
    return null;
  }

  let trashed: TrashedItems | null = null;
  // Trashing forgets favorites, tags and folder settings; redo brings them back.
  let stored: StoredState | null = null;

  return {
    async undo() {
      await expectUnchanged(await statesAfter, true);
      stored = readStoredState(createdPaths);
      trashed = await trashPaths(createdPaths);
    },
    async redo() {
      await restorePaths(trashed ?? {
        paths: createdPaths,
        ids: [],
      }, stored);
      statesAfter = readPathStates(createdPaths);
    },
  };
}

/** For items moved to the trash: undo restores them, redo trashes them again. */
export function createTrashEntry(trashedPaths: string[], trashIds: (string | null)[] = []): HistoryEntry | null {
  if (!trashIds.some(Boolean)) {
    return null;
  }

  let stored = readStoredState(trashedPaths);
  let trashed: TrashedItems = {
    paths: trashedPaths,
    ids: trashIds,
  };
  let statesAfter: Promise<PathState[]> = Promise.resolve([]);

  return {
    async undo() {
      await restorePaths(trashed, stored);
      statesAfter = readPathStates(trashed.paths);
    },
    async redo() {
      await expectUnchanged(await statesAfter, true);
      stored = readStoredState(trashed.paths);
      trashed = await trashPaths(trashed.paths);
    },
  };
}
