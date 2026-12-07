// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { i18n } from '@/localization';
import type { PathResolutionEntry } from '@/stores/runtime/clipboard';
import { useArchiveJobsStore, type StartArchiveJobRequest } from '@/stores/runtime/archive-jobs';
import { useWorkspacesStore } from '@/stores/storage/workspaces';
import { getParentDirectory, getPathDisplayName } from '@/utils/normalize-path';
import { isArchiveEntryPath, preparePathsForOpening } from '@/utils/archive-browse';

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

/** `movedOut`: the entries were just extracted by a move; links and special files then stay. */
export function deleteArchiveEntries(entryPaths: string[], movedOut = false): Promise<boolean> {
  return worked(runArchiveJob({
    kind: 'deleteFromArchive',
    entryPaths,
    movedOut,
  }, getParentDirectory(entryPaths[0])));
}

export function renameArchiveEntry(entryPath: string, newName: string): Promise<boolean> {
  return worked(runArchiveJob({
    kind: 'renameInArchive',
    entryPath,
    newName,
  }, getParentDirectory(entryPath)));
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

export function extractArchiveEntries(
  entryPaths: string[],
  destinationDir: string,
  perPathResolutions?: PathResolutionEntry[],
): Promise<boolean> {
  return worked(runArchiveJob(
    {
      kind: 'extractEntries',
      entryPaths,
      destinationDir,
      perPathResolutions,
    },
    destinationDir,
    i18n.global.t('fileBrowser.archive.copyingOut'),
  ));
}
