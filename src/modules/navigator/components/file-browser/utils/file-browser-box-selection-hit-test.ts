// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import type { DirEntry } from '@/types/dir-entry';
import type { NavigatorViewMode } from '@/types/user-settings';
import { getFileBrowserGridMetrics, getViewModeLayout, type FileBrowserScrollAxis } from './file-browser-view-modes';
import {
  findVirtualRowRangeOverlappingContentSpan,
  type FileBrowserListVirtualRow,
  type FileBrowserVirtualRow,
} from './file-browser-virtual-rows';

export interface FileBrowserBoxSelectionBox {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

function rectsIntersect(
  leftA: number,
  topA: number,
  rightA: number,
  bottomA: number,
  leftB: number,
  topB: number,
  rightB: number,
  bottomB: number,
): boolean {
  return leftA < rightB && rightA > leftB && topA < bottomB && bottomA > topB;
}

function normalizeSelectionBox(box: FileBrowserBoxSelectionBox): FileBrowserBoxSelectionBox {
  return {
    left: Math.min(box.left, box.right),
    top: Math.min(box.top, box.bottom),
    right: Math.max(box.left, box.right),
    bottom: Math.max(box.top, box.bottom),
  };
}

function getListEntryBounds(
  row: FileBrowserListVirtualRow,
  contentRect: DOMRect,
  rowTop: number,
  contentWidth: number,
): {
  left: number;
  top: number;
  right: number;
  bottom: number;
} {
  return {
    left: contentRect.left,
    top: rowTop,
    right: contentRect.left + contentWidth,
    bottom: rowTop + row.size,
  };
}

/** Left edge of a cell that starts `inlineOffset` px from the inline start of the content. */
function getCellLeft(contentRect: DOMRect, inlineOffset: number, width: number, isRtl: boolean): number {
  return isRtl ? contentRect.right - inlineOffset - width : contentRect.left + inlineOffset;
}

function getGridEntryBounds(
  rowTop: number,
  columnIndex: number,
  columnWidth: number,
  columnGap: number,
  entryHeight: number,
  contentRect: DOMRect,
  isRtl: boolean,
): {
  left: number;
  top: number;
  right: number;
  bottom: number;
} {
  const left = getCellLeft(contentRect, columnIndex * (columnWidth + columnGap), columnWidth, isRtl);
  return {
    left,
    top: rowTop,
    right: left + columnWidth,
    bottom: rowTop + entryHeight,
  };
}

export function collectFileBrowserBoxSelectionEntries(options: {
  rows: readonly FileBrowserVirtualRow[];
  selectionBox: FileBrowserBoxSelectionBox;
  viewMode: NavigatorViewMode | undefined;
  contentRect: DOMRect;
  viewportRect: DOMRect;
  contentWidth: number;
  virtualContentOffset: number;
  scrollTop: number;
  increaseFileViewGaps: boolean;
  /** `x`: List columns, each row is a column placed along the inline axis. */
  scrollAxis?: FileBrowserScrollAxis;
  isRtl?: boolean;
}): DirEntry[] {
  const normalizedBox = normalizeSelectionBox(options.selectionBox);
  const isRtl = options.isRtl ?? false;

  if (options.scrollAxis === 'x') {
    return collectListColumnEntries(options, normalizedBox, isRtl);
  }

  const matchedEntries: DirEntry[] = [];
  const matchedPaths = new Set<string>();
  const selectionContentTop = normalizedBox.top - options.viewportRect.top
    + options.scrollTop
    - options.virtualContentOffset;
  const selectionContentBottom = normalizedBox.bottom - options.viewportRect.top
    + options.scrollTop
    - options.virtualContentOffset;
  const { startIndex, endIndex } = findVirtualRowRangeOverlappingContentSpan(
    options.rows,
    selectionContentTop,
    selectionContentBottom,
  );
  const candidateRows = options.rows.slice(startIndex, endIndex);

  function getRowTop(rowStart: number): number {
    return options.viewportRect.top + rowStart + options.virtualContentOffset - options.scrollTop;
  }

  if (getViewModeLayout(options.viewMode) !== 'grid') {
    for (const row of candidateRows) {
      if (row.type !== 'list-entry') {
        continue;
      }

      const bounds = getListEntryBounds(
        row,
        options.contentRect,
        getRowTop(row.start),
        options.contentWidth,
      );

      if (!rectsIntersect(
        normalizedBox.left,
        normalizedBox.top,
        normalizedBox.right,
        normalizedBox.bottom,
        bounds.left,
        bounds.top,
        bounds.right,
        bounds.bottom,
      )) {
        continue;
      }

      if (!matchedPaths.has(row.entry.path)) {
        matchedPaths.add(row.entry.path);
        matchedEntries.push(row.entry);
      }
    }

    return matchedEntries;
  }

  const { columnWidth, columnGap, entryHeight } = getFileBrowserGridMetrics(
    options.contentWidth,
    options.viewMode,
    options.increaseFileViewGaps,
  );

  for (const row of candidateRows) {
    if (row.type !== 'grid-items') {
      continue;
    }

    const rowTop = getRowTop(row.start + row.contentPaddingTop);

    row.entries.forEach((entry, columnIndex) => {
      const bounds = getGridEntryBounds(
        rowTop,
        columnIndex,
        columnWidth,
        columnGap,
        entryHeight,
        options.contentRect,
        isRtl,
      );

      if (!rectsIntersect(
        normalizedBox.left,
        normalizedBox.top,
        normalizedBox.right,
        normalizedBox.bottom,
        bounds.left,
        bounds.top,
        bounds.right,
        bounds.bottom,
      )) {
        return;
      }

      if (!matchedPaths.has(entry.path)) {
        matchedPaths.add(entry.path);
        matchedEntries.push(entry);
      }
    });
  }

  return matchedEntries;
}

function collectListColumnEntries(
  options: Parameters<typeof collectFileBrowserBoxSelectionEntries>[0],
  box: FileBrowserBoxSelectionBox,
  isRtl: boolean,
): DirEntry[] {
  const { minColumnWidth, entryHeight } = getFileBrowserGridMetrics(
    options.contentWidth,
    options.viewMode,
    options.increaseFileViewGaps,
  );
  const contentRect = options.contentRect;
  // The box in inline content coordinates, measured from where the first column starts
  const boxInlineStart = isRtl ? contentRect.right - box.right : box.left - contentRect.left;
  const boxInlineEnd = isRtl ? contentRect.right - box.left : box.right - contentRect.left;
  const { startIndex, endIndex } = findVirtualRowRangeOverlappingContentSpan(options.rows, boxInlineStart, boxInlineEnd);
  const matchedEntries: DirEntry[] = [];

  for (const row of options.rows.slice(startIndex, endIndex)) {
    if (row.type !== 'grid-items') {
      continue;
    }

    const left = getCellLeft(contentRect, row.start, minColumnWidth, isRtl);
    const columnTop = options.viewportRect.top + options.virtualContentOffset - options.scrollTop + row.contentPaddingTop;

    row.entries.forEach((entry, rowIndex) => {
      const top = columnTop + rowIndex * entryHeight;

      if (rectsIntersect(box.left, box.top, box.right, box.bottom, left, top, left + minColumnWidth, top + entryHeight)) {
        matchedEntries.push(entry);
      }
    });
  }

  return matchedEntries;
}
