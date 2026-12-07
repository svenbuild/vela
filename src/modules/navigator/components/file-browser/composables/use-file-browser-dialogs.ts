// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { ref } from 'vue';
import type { DirEntry } from '@/types/dir-entry';

export function useFileBrowserDialogs(options: {
  createNewItem: (itemType: 'directory' | 'file', targetPaths?: string[]) => Promise<boolean>;
}) {
  const openWithState = ref({
    isOpen: false,
    entries: [] as DirEntry[],
  });

  function openOpenWithDialog(entries: DirEntry[]) {
    openWithState.value = {
      isOpen: true,
      entries: [...entries],
    };
  }

  function closeOpenWithDialog() {
    openWithState.value = {
      isOpen: false,
      entries: [],
    };
  }

  /** Kept under its old name for the callers: like Explorer, it now creates the item at once and starts the inline rename. */
  function openNewItemDialog(type: 'directory' | 'file', targetPaths?: string[]) {
    void options.createNewItem(type, targetPaths);
  }

  return {
    openWithState,
    openOpenWithDialog,
    closeOpenWithDialog,
    openNewItemDialog,
  };
}
