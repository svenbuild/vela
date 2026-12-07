// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { onBeforeUnmount, watch } from 'vue';
import type { Ref } from 'vue';
import type { DirEntry } from '@/types/dir-entry';
import { arePathsEquivalent } from '@/utils/file-operation-paths';
import type { PendingFocusRequest } from './use-file-browser-focus';
import {
  getChildTowards,
  recallFolderSelection,
  rememberFolderSelection,
} from '../utils/folder-selection-memory';

const UP_FOCUS_TIMEOUT_MS = 3000;

/**
 * Going up selects the folder you came from. Coming back to a folder of this tab restores its selection
 * (the scroll position is kept per folder by the scroll restoration).
 */
export function useFileBrowserFolderMemory(options: {
  tabId: () => string | undefined;
  currentPath: Ref<string>;
  /** Changes when a listing has loaded. */
  dirContents: Ref<unknown>;
  selectedEntries: Ref<DirEntry[]>;
  focusedEntry: Ref<DirEntry | null>;
  pendingFocusRequest: Ref<PendingFocusRequest | null>;
  selectEntryByPath: (path: string, additionalPaths?: string[]) => boolean;
  requestFocusEntryAfterRefresh: (parentPath: string, entryPath: string, expiresAt?: number) => void;
  cancelPendingScrollRestore: () => void;
  getParentPath: (path: string) => string | null;
  forgetFolder: (folderPath: string) => void;
}) {
  // The folder the selection belongs to; currentPath can already point to the next folder.
  let shownPath = options.currentPath.value;
  // Set once a navigation saved the selection; the cleared selection while the next folder loads is not saved again.
  let isSelectionSaved = false;

  function rememberSelection() {
    const tabId = options.tabId();

    if (!tabId || !shownPath || isSelectionSaved) {
      return;
    }

    isSelectionSaved = true;

    const focusedPath = options.focusedEntry.value?.path;
    const selectedPaths = options.selectedEntries.value.map(entry => entry.path);
    const orderedPaths = focusedPath && selectedPaths.includes(focusedPath)
      ? [...selectedPaths.filter(path => path !== focusedPath), focusedPath]
      : selectedPaths;
    const droppedFolder = rememberFolderSelection(tabId, shownPath, orderedPaths);

    if (droppedFolder) {
      options.forgetFolder(droppedFolder);
    }
  }

  watch(options.dirContents, () => {
    isSelectionSaved = false;
  });

  watch(options.currentPath, (path, previousPath) => {
    shownPath = path;
    isSelectionSaved = false;
    const tabId = options.tabId();
    const pendingRequest = options.pendingFocusRequest.value;

    // A reveal, paste or rename in this folder already asked for its own item.
    if (!path || !tabId || (pendingRequest && arePathsEquivalent(pendingRequest.targetPath, path))) {
      return;
    }

    const cameFromPath = previousPath ? getChildTowards(path, previousPath, options.getParentPath) : null;

    if (cameFromPath) {
      options.cancelPendingScrollRestore();
      options.requestFocusEntryAfterRefresh(path, cameFromPath, Date.now() + UP_FOCUS_TIMEOUT_MS);
      return;
    }

    const rememberedPaths = recallFolderSelection(tabId, path) ?? [];

    // The last path held the focus; if it is gone, the newest surviving one takes it.
    for (let index = rememberedPaths.length - 1; index >= 0; index--) {
      const others = rememberedPaths.filter((_, otherIndex) => otherIndex !== index);

      if (options.selectEntryByPath(rememberedPaths[index], others)) {
        break;
      }
    }
  });

  onBeforeUnmount(rememberSelection);

  return { rememberSelection };
}
