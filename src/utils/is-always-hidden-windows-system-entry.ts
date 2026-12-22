// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import normalizePath, {
  getParentPath,
  getPathLeafName,
  isWindowsDriveRootPath,
} from '@/utils/normalize-path';

export const ALWAYS_HIDDEN_WINDOWS_DRIVE_ROOT_ENTRY_NAMES = new Set([
  '$recycle.bin',
  'config.msi',
  'system volume information',
  'onedrivetemp',
  'recovery',
  'hiberfil.sys',
  'pagefile.sys',
  'swapfile.sys',
  'dumpstack.log.tmp',
  'documents and settings',
]);

const hiddenNameLengths = new Set([...ALWAYS_HIDDEN_WINDOWS_DRIVE_ROOT_ENTRY_NAMES].map(name => name.length));

export function isAlwaysHiddenWindowsSystemEntry(path: string, entryName?: string): boolean {
  const originalName = entryName ?? getPathLeafName(normalizePath(path));

  // This runs for every entry of a listing, and most names already have another length.
  if (!hiddenNameLengths.has(originalName.length)) {
    return false;
  }

  const name = originalName.toLowerCase();

  // The name test is cheap and almost always fails, so the parent path is only resolved for these names.
  if (!ALWAYS_HIDDEN_WINDOWS_DRIVE_ROOT_ENTRY_NAMES.has(name)) {
    return false;
  }

  const parentPath = getParentPath(normalizePath(path));
  return !!parentPath && isWindowsDriveRootPath(parentPath);
}
