// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import type { Ref } from 'vue';
import type { DirEntry } from '@/types/dir-entry';
import type { FileBrowserGridDirection, ScrollToFileBrowserPath } from './use-file-browser-virtual-layout';

export function useFileBrowserKeyboardNavigation(options: {
  /** The entries in display order (groups applied) and the position of each path in it. */
  orderedEntries: Ref<DirEntry[]>;
  orderedEntryIndexByPath: Ref<Map<string, number>>;
  selectedEntries: Ref<DirEntry[]>;
  lastSelectedEntry: Ref<DirEntry | null>;
  focusedEntry: Ref<DirEntry | null>;
  layout: () => 'list' | 'grid' | undefined;
  /** List view: entries run down the columns, so up and down step through them and left and right change column. */
  columnsFlowDown: () => boolean;
  /** Right-to-left layout: the grids start on the right, so the arrow keys swap. */
  isRtl: () => boolean;
  selectEntry: (entry: DirEntry) => void;
  selectRange: (fromEntry: DirEntry, toEntry: DirEntry, additive?: boolean) => void;
  clearPendingFocusRequest: () => void;
  cancelPendingScrollRestore: () => void;
  scrollToPath: ScrollToFileBrowserPath;
  getEntryElement?: (path: string) => HTMLElement | null;
  getGridNavigationEntry?: (path: string, direction: FileBrowserGridDirection) => DirEntry | null;
  goBack: () => void;
  /** Details and List: Left goes up a folder and Right opens the item, instead of moving in the row. */
  arrowsChangeFolder?: () => boolean;
  goUp?: () => void;
  openEntries: (entries: DirEntry[]) => void;
  entriesContainerRef: Ref<HTMLElement | null>;
}) {
  function getFocusedEntry(): DirEntry | null {
    if (options.focusedEntry.value) {
      return options.focusedEntry.value;
    }

    if (options.lastSelectedEntry.value) {
      return options.lastSelectedEntry.value;
    }

    const selected = options.selectedEntries.value;
    return selected.length > 0 ? selected[selected.length - 1] : null;
  }

  function cancelPendingNavigation() {
    options.clearPendingFocusRequest();
    options.cancelPendingScrollRestore();
  }

  function applyNavigationTarget(entry: DirEntry, extendSelection: boolean) {
    cancelPendingNavigation();

    if (extendSelection) {
      const anchor = options.lastSelectedEntry.value
        ?? options.focusedEntry.value
        ?? entry;
      options.selectRange(anchor, entry);
    }
    else {
      options.selectEntry(entry);
    }

    void options.scrollToPath(entry.path, 'nearest', (element) => {
      element.focus({ preventScroll: true });
    });
  }

  function navigateFlat(direction: 'previous' | 'next', extendSelection: boolean) {
    const entries = options.orderedEntries.value;

    if (entries.length === 0) return;

    const focusedEntry = getFocusedEntry();
    let targetIndex: number;

    if (!focusedEntry) {
      targetIndex = direction === 'next' ? 0 : entries.length - 1;
    }
    else {
      const currentIndex = options.orderedEntryIndexByPath.value.get(focusedEntry.path);

      if (currentIndex === undefined) {
        targetIndex = direction === 'next' ? 0 : entries.length - 1;
      }
      else {
        targetIndex = direction === 'next' ? currentIndex + 1 : currentIndex - 1;
      }
    }

    if (targetIndex < 0 || targetIndex >= entries.length) return;

    applyNavigationTarget(entries[targetIndex], extendSelection);
  }

  function navigateGridVertical(direction: 'up' | 'down', extendSelection: boolean) {
    const navigationEntries = options.orderedEntries.value;

    if (navigationEntries.length === 0) return;

    const focusedEntry = getFocusedEntry();

    if (!focusedEntry) {
      applyNavigationTarget(
        direction === 'down' ? navigationEntries[0] : navigationEntries[navigationEntries.length - 1],
        extendSelection,
      );
      return;
    }

    const virtualTargetEntry = options.getGridNavigationEntry?.(focusedEntry.path, direction);

    if (virtualTargetEntry) {
      applyNavigationTarget(virtualTargetEntry, extendSelection);
    }
  }

  function isGridAcross(): boolean {
    return options.layout() === 'grid' && !options.columnsFlowDown();
  }

  function navigateColumn(direction: 'left' | 'right', extendSelection: boolean) {
    const focusedEntry = getFocusedEntry();
    const targetEntry = focusedEntry
      ? options.getGridNavigationEntry?.(focusedEntry.path, direction)
      : null;

    if (targetEntry) {
      applyNavigationTarget(targetEntry, extendSelection);
    }
    else if (!focusedEntry) {
      navigateFlat(direction === 'right' ? 'next' : 'previous', extendSelection);
    }
  }

  function navigateUp(extendSelection = false) {
    if (isGridAcross()) {
      navigateGridVertical('up', extendSelection);
    }
    else {
      navigateFlat('previous', extendSelection);
    }
  }

  function navigateDown(extendSelection = false) {
    if (isGridAcross()) {
      navigateGridVertical('down', extendSelection);
    }
    else {
      navigateFlat('next', extendSelection);
    }
  }

  // Left goes up, Right opens the focused item; right-to-left swaps them. Shift still extends the selection.
  function changeFolder(isForward: boolean) {
    if (!isForward) {
      options.goUp?.();
      return;
    }

    const focusedEntry = getFocusedEntry();

    if (focusedEntry) {
      options.openEntries([focusedEntry]);
    }
    else {
      navigateFlat('next', false);
    }
  }

  function navigateHorizontal(arrow: 'left' | 'right', extendSelection: boolean) {
    if (!extendSelection && options.arrowsChangeFolder?.()) {
      changeFolder((arrow === 'right') !== options.isRtl());
      return;
    }

    const isRtlGrid = options.layout() === 'grid' && options.isRtl();
    const isForward = (arrow === 'right') !== isRtlGrid;

    if (options.columnsFlowDown()) {
      navigateColumn(isForward ? 'right' : 'left', extendSelection);
    }
    else {
      navigateFlat(isForward ? 'next' : 'previous', extendSelection);
    }
  }

  function navigateLeft(extendSelection = false) {
    navigateHorizontal('left', extendSelection);
  }

  function navigateRight(extendSelection = false) {
    navigateHorizontal('right', extendSelection);
  }

  function navigateBoundary(boundary: 'start' | 'end', extendSelection = false) {
    const entry = options.orderedEntries.value.at(boundary === 'start' ? 0 : -1);

    if (entry) {
      applyNavigationTarget(entry, extendSelection);
    }
  }

  function openSelected() {
    const selected = options.selectedEntries.value;

    if (selected.length > 0) {
      options.openEntries([...selected]);
    }
  }

  return {
    getFocusedEntry,
    cancelPendingNavigation,
    navigateUp,
    navigateDown,
    navigateLeft,
    navigateRight,
    navigateBoundary,
    openSelected,
  };
}
