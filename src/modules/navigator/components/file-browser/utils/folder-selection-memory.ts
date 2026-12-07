// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import normalizePath from '@/utils/normalize-path';
import { arePathsEquivalent } from '@/utils/file-operation-paths';

export const FOLDER_SELECTION_MEMORY_LIMIT = 50;

/** Per tab: the selected paths of the last folders left, oldest first. The focused path is last. */
const memoryByTab = new Map<string, Map<string, string[]>>();

/** Remembers the selection of a folder; returns the folder that dropped out of the memory, if any. */
export function rememberFolderSelection(tabId: string, folderPath: string, selectedPaths: string[]): string | null {
  const folders = memoryByTab.get(tabId) ?? new Map<string, string[]>();
  const key = normalizePath(folderPath);
  memoryByTab.set(tabId, folders);
  folders.delete(key);
  folders.set(key, selectedPaths);

  if (folders.size <= FOLDER_SELECTION_MEMORY_LIMIT) {
    return null;
  }

  const oldestFolder = folders.keys().next().value!;
  folders.delete(oldestFolder);
  return oldestFolder;
}

export function recallFolderSelection(tabId: string, folderPath: string): string[] | undefined {
  return memoryByTab.get(tabId)?.get(normalizePath(folderPath));
}

/** The child of `ancestorPath` that leads to `descendantPath`, or null when it is not an ancestor. */
export function getChildTowards(
  ancestorPath: string,
  descendantPath: string,
  getParent: (path: string) => string | null,
): string | null {
  let childPath = descendantPath;
  let parentPath = getParent(childPath);

  while (parentPath && parentPath !== childPath) {
    if (arePathsEquivalent(parentPath, ancestorPath)) {
      return childPath;
    }

    childPath = parentPath;
    parentPath = getParent(childPath);
  }

  return null;
}
