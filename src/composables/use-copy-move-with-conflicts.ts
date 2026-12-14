// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { markRaw } from 'vue';
import { useI18n } from 'vue-i18n';
import { invoke } from '@tauri-apps/api/core';
import { toast, ToastStatic } from '@/components/ui/toaster';
import { invalidateGalleryListings } from '@/modules/gallery/utils/gallery-listing';
import type {
  ConflictItem,
  ConflictResolution,
  MovedPathPair,
  PathResolutionEntry,
} from '@/stores/runtime/clipboard';
import { useCopyMoveJobsStore, type StartCopyMoveJobOptions } from '@/stores/runtime/copy-move-jobs';
import { useUndoHistoryStore } from '@/stores/runtime/undo-history';
import {
  createCreatedItemsEntry,
  createMoveEntry,
  readPathStates,
  readSourceIdentities,
  type PathState,
} from '@/composables/file-operation-undo';
import { recordMovedPaths } from '@/composables/record-moved-paths';
import { useConflictResolutionDialog } from '@/composables/use-conflict-resolution-dialog';
import { useTopLevelNameConflictDialog } from '@/composables/use-top-level-name-conflict-dialog';
import {
  arePathsEquivalent,
  normalizePathForComparison,
  getSharedSourceDirectory,
  isDestinationInsideAnySourceDirectory,
  removeNestedPaths,
} from '@/utils/file-operation-paths';
import {
  getTopLevelNameConflicts,
  splitTopLevelSamePathSources,
} from '@/utils/top-level-name-conflicts';
import {
  resolveSourcePathIsDir,
  type CopyMoveJobOutcome,
  type CopyMoveOperationType,
} from '@/utils/copy-move-operation';
import { isArchiveEntryPath, isArchiveFolderPath } from '@/utils/archive-browse';
import { addToArchive, extractArchiveEntries } from '@/utils/archive-changes';
import { translateArchiveErrorMessage } from '@/utils/translate-archive-error-message';
import { getPathDisplayName, joinPath } from '@/utils/normalize-path';

function copyHistoryEntry(copiedPaths: MovedPathPair[], statesAfter?: Promise<PathState[]>) {
  return createCreatedItemsEntry(copiedPaths.map(copiedPath => copiedPath.to), statesAfter);
}

/**
 * Undo trashes the new copies or moves the items back. A replaced file cannot come back, and
 * a merge into existing folders is not reported item by item, so those have no undo. Copies
 * that only add files (new or kept both) report exactly those files.
 */
function getHistoryEntry(
  isCopy: boolean,
  perPathResolutions: PathResolutionEntry[] | undefined,
  mergesFolders: boolean,
  identitiesBefore: Map<string, number | null> | undefined,
) {
  if (!perPathResolutions) {
    return isCopy ? copyHistoryEntry : (moves: MovedPathPair[]) => createMoveEntry(moves, identitiesBefore);
  }

  const onlyAddsFiles = isCopy && !mergesFolders
    && perPathResolutions.every(entry => entry.resolution !== 'replace');
  return onlyAddsFiles ? copyHistoryEntry : undefined;
}

export function useCopyMoveWithConflicts() {
  const { t } = useI18n();
  const copyMoveJobsStore = useCopyMoveJobsStore();
  const {
    conflictDialogState,
    showConflictDialog,
    handleConflictResolution,
    handleConflictCancel,
  } = useConflictResolutionDialog();
  const {
    topLevelNameConflictDialogState,
    showTopLevelNameConflictDialog,
    handleTopLevelNameConflictRename,
    handleTopLevelNameConflictMerge,
    handleTopLevelNameConflictCancel,
  } = useTopLevelNameConflictDialog();

  /**
   * Into an archive the items are added (cut items stay where they are). Out of an archive they
   * are extracted, and cut entries are then removed from it unless one was skipped.
   */
  async function transferWithArchive(
    sourcePaths: string[],
    destinationPath: string,
    operation: CopyMoveOperationType,
  ): Promise<CopyMoveJobOutcome> {
    const sourcePathIsDir = await resolveSourcePathIsDir(sourcePaths);

    function outcome(
      success: boolean,
      cancelled = false,
      movedPaths: MovedPathPair[] = [],
      removedPaths: string[] = [],
    ): CopyMoveJobOutcome {
      return {
        success,
        copiedCount: success ? sourcePaths.length : 0,
        cancelled,
        sourcePathIsDir,
        movedPaths,
        removedPaths,
      };
    }

    if (isArchiveFolderPath(destinationPath)) {
      return outcome(await addToArchive(destinationPath, sourcePaths));
    }

    const resolution = await showConflictDialog(
      operation,
      () => invoke<ConflictItem[]>('check_extract_conflicts', {
        archivePath: '',
        destinationDir: destinationPath,
        entryPaths: sourcePaths,
      }),
      error => translateArchiveErrorMessage(String(error)),
    );

    if (resolution === null) {
      return outcome(false, true);
    }

    const perPathResolutions = resolution?.perPathResolutions;

    // A cut removes the entries from the archive in the same job, unless one was skipped.
    const removesSources = operation === 'move'
      && !perPathResolutions?.some(entry => entry.resolution === 'skip');

    if (!await extractArchiveEntries(sourcePaths, destinationPath, perPathResolutions, removesSources)) {
      return outcome(false);
    }

    if (!removesSources) {
      return outcome(true);
    }

    // Tabs, panes and the clipboard inside cut folders follow them, like after a normal move.
    // An item kept with a new name ("Keep both") is only removed, as its new path is not known.
    const renamedPaths = new Set(perPathResolutions
      ?.filter(entry => entry.resolution === 'auto-rename')
      .map(entry => entry.destination_path));
    const transferred = sourcePaths.map(from => ({
      from,
      to: joinPath(destinationPath, getPathDisplayName(from)),
    }));
    const movedPaths = transferred.filter(movedPath => !renamedPaths.has(movedPath.to));
    const removedPaths = transferred
      .filter(movedPath => renamedPaths.has(movedPath.to))
      .map(movedPath => movedPath.from);
    await recordMovedPaths(movedPaths);
    return outcome(true, false, movedPaths, removedPaths);
  }

  async function performCopyMoveWithConflicts(
    selectedPaths: string[],
    destinationPath: string,
    operation: CopyMoveOperationType,
    verify = false,
    job: Pick<StartCopyMoveJobOptions, 'compared' | 'signal'> = {},
  ): Promise<CopyMoveJobOutcome | null> {
    // A subfolder search can list a folder and its contents; the folder brings them along.
    const sourcePaths = job.compared ? selectedPaths : removeNestedPaths(selectedPaths);

    if (sourcePaths.length === 0) {
      return null;
    }

    // Results of several folders land side by side: two with one name would collide in the
    // destination, so nothing starts.
    const destinations = sourcePaths.map(path => joinPath(destinationPath, getPathDisplayName(path)));

    if (new Set(destinations.map(normalizePathForComparison)).size !== destinations.length) {
      toast.error(t('fileBrowser.archive.errors.sameNameSelected'));
      return null;
    }

    if (isArchiveFolderPath(destinationPath) || sourcePaths.some(isArchiveEntryPath)) {
      return transferWithArchive(sourcePaths, destinationPath, operation);
    }

    const isCopy = operation === 'copy';
    const sourcePathIsDir = await resolveSourcePathIsDir(sourcePaths);

    if (isDestinationInsideAnySourceDirectory(destinationPath, sourcePaths, sourcePathIsDir)) {
      toast.error(t('fileBrowser.cannotPasteIntoItself'));
      return null;
    }

    const {
      samePathSourcePaths,
      remainingSourcePaths,
    } = splitTopLevelSamePathSources(sourcePaths, destinationPath);

    if (operation === 'move' && samePathSourcePaths.length > 0) {
      toast.error(t('fileBrowser.cannotMoveToSameDirectory'));
      return null;
    }

    const sharedSourceDirectory = getSharedSourceDirectory(remainingSourcePaths);

    if (
      remainingSourcePaths.length > 0
      && operation === 'move'
      && sharedSourceDirectory !== null
      && arePathsEquivalent(sharedSourceDirectory, destinationPath)
    ) {
      toast.error(t('fileBrowser.cannotMoveToSameDirectory'));
      return null;
    }

    let conflictResolution: ConflictResolution | null = null;
    let perPathResolutions: PathResolutionEntry[] | undefined;
    let mergesFolders = false;
    const topLevelConflicts = await getTopLevelNameConflicts(remainingSourcePaths, destinationPath);

    if (topLevelConflicts.length > 0) {
      // Keep both or merge is only a question when a folder takes part on either side;
      // file conflicts go straight to the per-file choice.
      const sourceIsDirByPath = new Map(sourcePaths.map((path, index) => [path, sourcePathIsDir[index]]));
      const destinationIsDir = await resolveSourcePathIsDir(topLevelConflicts.map(conflict => conflict.destinationPath));
      mergesFolders = topLevelConflicts.some((conflict, index) =>
        sourceIsDirByPath.get(conflict.sourcePath) !== false || destinationIsDir[index],
      );
      const topLevelConflictDecision = mergesFolders
        ? await showTopLevelNameConflictDialog(topLevelConflicts)
        : 'merge';

      if (topLevelConflictDecision === null) {
        return {
          success: false,
          copiedCount: 0,
          cancelled: true,
          sourcePathIsDir,
          movedPaths: [],
        };
      }

      if (topLevelConflictDecision === 'rename') {
        conflictResolution = 'auto-rename';
      }
      else {
        const resolutionPayload = await showConflictDialog(operation, () =>
          invoke<ConflictItem[]>('check_conflicts', {
            sourcePaths: remainingSourcePaths,
            destinationPath,
          }),
        );

        if (resolutionPayload === null) {
          return {
            success: false,
            copiedCount: 0,
            cancelled: true,
            sourcePathIsDir,
            movedPaths: [],
          };
        }

        perPathResolutions = resolutionPayload?.perPathResolutions ?? [];
      }
    }

    const displayPath = destinationPath.split(/[/\\]/).pop() ?? destinationPath;
    const identitiesBefore = isCopy || perPathResolutions ? undefined : await readSourceIdentities(remainingSourcePaths);
    const normalHistory = getHistoryEntry(isCopy, perPathResolutions, mergesFolders, identitiesBefore);
    // Copies into their own folder and the rest of the paste form one undo step when both can be
    // undone. Only a copy has such copies, as a move into the same folder is refused above.
    const combineHistory = samePathSourcePaths.length > 0
      && remainingSourcePaths.length > 0
      && normalHistory !== undefined;
    let samePathCopies: MovedPathPair[] = [];
    // Read when the first job is done, so changes during the second job are noticed on undo.
    let samePathStates: Promise<PathState[]> = Promise.resolve([]);

    // When the second job does not run, the copies of the first keep their own undo step.
    function recordSamePathCopies() {
      const entry = combineHistory ? copyHistoryEntry(samePathCopies, samePathStates) : null;

      if (entry) {
        useUndoHistoryStore().record(entry);
      }
    }

    try {
      const samePathCopyResult = samePathSourcePaths.length > 0
        ? await copyMoveJobsStore.startJob(
            'copy',
            samePathSourcePaths,
            destinationPath,
            'auto-rename',
            undefined,
            {
              label: verify ? t('fileWorkflows.copyAndVerify') : t('notifications.copyingItems'),
              verify,
              ...job,
              displayPath,
              getHistoryEntry: combineHistory ? undefined : copyHistoryEntry,
            },
          )
        : null;
      samePathCopies = samePathCopyResult?.moved_paths ?? [];

      if (combineHistory) {
        samePathStates = readPathStates(samePathCopies.map(copy => copy.to));
      }

      if (samePathCopyResult?.cancelled || (verify && samePathCopyResult && !samePathCopyResult.success)) {
        recordSamePathCopies();
        return {
          success: false,
          copiedCount: samePathCopyResult.copied_count ?? 0,
          cancelled: Boolean(samePathCopyResult.cancelled),
          sourcePathIsDir,
          movedPaths: [],
        };
      }

      const normalResult = remainingSourcePaths.length > 0
        ? await copyMoveJobsStore.startJob(
            isCopy ? 'copy' : 'move',
            remainingSourcePaths,
            destinationPath,
            conflictResolution,
            perPathResolutions,
            {
              label: verify && isCopy ? t('fileWorkflows.copyAndVerify') : isCopy ? t('notifications.copyingItems') : t('notifications.movingItems'),
              verify: isCopy && verify,
              ...job,
              displayPath,
              getHistoryEntry: combineHistory
                ? transferred => copyHistoryEntry(
                  [...samePathCopies, ...transferred],
                  Promise.all([samePathStates, readPathStates(transferred.map(copy => copy.to))])
                    .then(states => states.flat()),
                )
                : normalHistory,
            },
          ).catch((error: unknown) => {
            recordSamePathCopies();
            throw error;
          })
        : null;
      const result = normalResult ?? samePathCopyResult;

      if (!result) {
        return {
          success: false,
          copiedCount: 0,
          cancelled: false,
          sourcePathIsDir,
          movedPaths: [],
        };
      }

      const copiedCount = (normalResult?.copied_count ?? 0) + (samePathCopyResult?.copied_count ?? 0);
      const success = verify ? result.success : Boolean(normalResult?.success || samePathCopyResult?.success);
      const movedPaths = operation === 'move'
        ? (normalResult?.moved_paths ?? [])
        : [];

      if (copiedCount > 0 || movedPaths.length > 0) {
        invalidateGalleryListings([destinationPath], sourcePathIsDir.some(Boolean));
      }

      if (movedPaths.length > 0) {
        await recordMovedPaths(movedPaths);
      }

      return {
        success,
        copiedCount,
        cancelled: Boolean(result.cancelled),
        sourcePathIsDir,
        movedPaths,
      };
    }
    catch (error: unknown) {
      toast.custom(markRaw(ToastStatic), {
        componentProps: {
          data: {
            title: isCopy ? t('fileBrowser.copyFailed') : t('fileBrowser.moveFailed'),
            description: String(error),
          },
        },
        duration: 5000,
      });
      return {
        success: false,
        copiedCount: 0,
        cancelled: false,
        sourcePathIsDir,
        movedPaths: [],
      };
    }
  }

  return {
    performCopyMoveWithConflicts,
    conflictDialogState,
    showConflictDialog,
    handleConflictResolution,
    handleConflictCancel,
    topLevelNameConflictDialogState,
    showTopLevelNameConflictDialog,
    handleTopLevelNameConflictRename,
    handleTopLevelNameConflictMerge,
    handleTopLevelNameConflictCancel,
  };
}
