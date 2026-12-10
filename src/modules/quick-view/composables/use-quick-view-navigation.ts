// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { ref, shallowRef, watch } from 'vue';
import type { DirEntry } from '@/types/dir-entry';
import {
  fetchQuickViewSiblingPathsFromDisk,
  resolveQuickViewFile,
} from '@/stores/runtime/quick-view';

interface QuickViewNavigationOptions {
  /** Runs before the shown file changes, e.g. to keep unsaved text. */
  beforeChange: () => void;
  /** Runs after the user moved to another file. */
  onSelect: (path: string) => void | Promise<void>;
}

function uniqueSiblingPaths(paths: string[]): string[] {
  return Array.from(new Set(paths));
}

export function useQuickViewNavigation(options: QuickViewNavigationOptions) {
  const currentFilePath = ref<string | null>(null);
  const resolvedSiblingPaths = ref<string[]>([]);
  const siblingPathsProvidedByMain = ref(false);
  // Entry of the shown file when its extension is unknown (for the thumbnail), read with its type.
  const activeEntry = shallowRef<DirEntry | null>(null);
  const isCheckingActiveFile = ref(false);
  let loadId = 0;
  let activeFileCheckId = 0;

  watch(currentFilePath, async (path) => {
    const checkId = ++activeFileCheckId;
    activeEntry.value = null;
    isCheckingActiveFile.value = Boolean(path);

    if (!path) {
      return;
    }

    const { entry } = await resolveQuickViewFile(path);

    if (checkId === activeFileCheckId) {
      activeEntry.value = entry;
      isCheckingActiveFile.value = false;
    }
  }, { immediate: true });

  async function ensureResolvedSiblingPaths(): Promise<string[]> {
    const path = currentFilePath.value;

    if (!path) {
      return [];
    }

    if (resolvedSiblingPaths.value.length > 1 || siblingPathsProvidedByMain.value) {
      return resolvedSiblingPaths.value;
    }

    const loadIdAtStart = loadId;
    const paths = uniqueSiblingPaths(await fetchQuickViewSiblingPathsFromDisk(path));

    if (loadIdAtStart === loadId) {
      resolvedSiblingPaths.value = paths;
    }

    return resolvedSiblingPaths.value;
  }

  /** Shows a file sent by the main window. Resolves to false when a newer load replaced it. */
  async function load(path: string, siblingPaths: string[] | null): Promise<boolean> {
    const id = ++loadId;

    if (path !== currentFilePath.value) {
      options.beforeChange();
      currentFilePath.value = path;
    }

    resolvedSiblingPaths.value = uniqueSiblingPaths(siblingPaths ?? []);
    siblingPathsProvidedByMain.value = siblingPaths !== null;
    await ensureResolvedSiblingPaths();

    return id === loadId;
  }

  async function selectPath(path: string) {
    if (path === currentFilePath.value) {
      return;
    }

    // Changes at once, so quick arrow presses each move one file further.
    options.beforeChange();
    currentFilePath.value = path;
    await options.onSelect(path);
  }

  async function goToSibling(offset: number) {
    if (!currentFilePath.value) {
      return;
    }

    const paths = await ensureResolvedSiblingPaths();
    const currentPath = currentFilePath.value;

    if (paths.length <= 1 || !currentPath) {
      return;
    }

    const currentIndex = paths.indexOf(currentPath);
    const nextIndex = (currentIndex >= 0 ? currentIndex : 0) + offset;

    if (nextIndex >= 0 && nextIndex < paths.length) {
      await selectPath(paths[nextIndex]);
    }
  }

  function reset() {
    ++loadId;
    currentFilePath.value = null;
    resolvedSiblingPaths.value = [];
    siblingPathsProvidedByMain.value = false;
  }

  return {
    currentFilePath,
    resolvedSiblingPaths,
    activeEntry,
    isCheckingActiveFile,
    load,
    selectPath,
    goToSibling,
    reset,
  };
}
