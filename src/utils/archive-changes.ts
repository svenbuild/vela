// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { i18n } from '@/localization';
import { toast } from '@/components/ui/toaster';
import type { MovedPathPair, PathResolutionEntry } from '@/stores/runtime/clipboard';
import { useArchiveJobsStore, type StartArchiveJobRequest } from '@/stores/runtime/archive-jobs';
import { useWorkspacesStore } from '@/stores/storage/workspaces';
import { getParentDirectory, getPathDisplayName } from '@/utils/normalize-path';
import { isArchiveEntryPath, preparePathsForOpening } from '@/utils/archive-browse';
import { recordDeletedPaths } from '@/composables/record-deleted-paths';
import { arePathsEquivalent } from '@/utils/file-operation-paths';
import { basenameFromPath } from '@/utils/source-display-name';
import { recordRenamedPath } from '@/composables/record-renamed-path';

/**
 * Runs an archive job in the status center and refreshes `changedFolder` when it worked.
 * Returns the path the job reports, or null when it failed.
 */
async function runArchiveJob(
  request: StartArchiveJobRequest,
  changedFolder: string,
  label = i18n.global.t('fileBrowser.archive.updating'),
): Promise<string | null> {
  const resultPath = await useArchiveJobsStore().runJob(request, {
    label,
    displayPath: getPathDisplayName(changedFolder) || changedFolder,
  });

  if (resultPath !== null) {
    useWorkspacesStore().handleDirectoryContentsChanged([changedFolder]);
  }

  return resultPath;
}

async function worked(job: Promise<string | null>): Promise<boolean> {
  return await job !== null;
}

/** Deletes entries; tabs and panes inside them leave, like after a normal delete. */
export async function deleteArchiveEntries(entryPaths: string[]): Promise<boolean> {
  const deleted = await worked(runArchiveJob({
    kind: 'deleteFromArchive',
    entryPaths,
  }, getParentDirectory(entryPaths[0])));

  if (deleted) {
    recordDeletedPaths(entryPaths);
  }

  return deleted;
}

/** Renames an entry; tabs, panes and the clipboard inside it follow the new path. */
export async function renameArchiveEntry(entryPath: string, newName: string): Promise<boolean> {
  const newPath = await runArchiveJob({
    kind: 'renameInArchive',
    entryPath,
    newName,
  }, getParentDirectory(entryPath));

  if (newPath === null) {
    return false;
  }

  await recordRenamedPath(entryPath, newPath);
  return true;
}

/**
 * Renames entries one after the other. A new name that is the old name of another entry in
 * the batch would need a temporary name inside the archive, so such a batch is refused.
 */
export async function renameArchiveEntries(renames: MovedPathPair[]): Promise<void> {
  if (renames.some(rename => renames.some(other => arePathsEquivalent(rename.to, other.from)))) {
    toast.error(i18n.global.t('fileBrowser.archive.errors.renameChain'));
    return;
  }

  for (const rename of renames) {
    if (!await renameArchiveEntry(rename.from, basenameFromPath(rename.to))) {
      return;
    }
  }
}

/** Returns the path of the new item ("name (2)" when the name was taken), or null. */
export function createArchiveItem(folder: string, name: string, isDirectory: boolean): Promise<string | null> {
  return runArchiveJob({
    kind: 'newItemInArchive',
    folder,
    name,
    isDirectory,
  }, folder);
}

/** Adds files to an archive folder; entries of other archives are unpacked first. */
export async function addToArchive(folder: string, sourcePaths: string[]): Promise<boolean> {
  const diskPaths = sourcePaths.some(isArchiveEntryPath)
    ? await preparePathsForOpening(sourcePaths)
    : sourcePaths;
  return worked(runArchiveJob({
    kind: 'addToArchive',
    folder,
    sourcePaths: diskPaths,
  }, folder));
}

/**
 * Copies entries out of their archive. `moveOut` (cut) then removes them from the archive in
 * the same job, unless one was skipped or the archive changed meanwhile.
 */
export async function extractArchiveEntries(
  entryPaths: string[],
  destinationDir: string,
  perPathResolutions?: PathResolutionEntry[],
  moveOut = false,
): Promise<boolean> {
  const extracted = await worked(runArchiveJob(
    {
      kind: 'extractEntries',
      entryPaths,
      destinationDir,
      perPathResolutions,
      moveOut,
    },
    destinationDir,
    i18n.global.t('fileBrowser.archive.copyingOut'),
  ));

  if (extracted && moveOut) {
    useWorkspacesStore().handleDirectoryContentsChanged([getParentDirectory(entryPaths[0])]);
  }

  return extracted;
}
