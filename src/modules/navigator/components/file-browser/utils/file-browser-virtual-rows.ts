// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import type { DirEntry } from '@/types/dir-entry';
import type {
  FileBrowserSectionIcon,
  FileBrowserSectionId,
} from '../file-browser-entry-groups';

export type FileBrowserGridSectionKey = FileBrowserSectionId;
export type FileBrowserGridEntryVariant = 'dir' | 'image' | 'video' | 'other';

interface FileBrowserSectionLabel {
  sectionKey: FileBrowserGridSectionKey;
  labelKey: string | null;
  label: string;
  icon: FileBrowserSectionIcon;
  contentPaddingTop: number;
}

interface FileBrowserVirtualRowBase {
  key: string;
  start: number;
  size: number;
}

export interface FileBrowserListVirtualRow extends FileBrowserVirtualRowBase {
  type: 'list-entry';
  entry: DirEntry;
  entryIndex: number;
}

export interface FileBrowserListSectionVirtualRow extends FileBrowserVirtualRowBase, FileBrowserSectionLabel {
  type: 'list-section';
  count: number;
}

export interface FileBrowserGridSectionVirtualRow extends FileBrowserVirtualRowBase, FileBrowserSectionLabel {
  type: 'grid-section';
  count: number;
  stickyIndex: number;
}

export interface FileBrowserGridItemsVirtualRow extends FileBrowserVirtualRowBase {
  type: 'grid-items';
  sectionKey: FileBrowserGridSectionKey;
  contentPaddingTop: number;
  stickyHeaderSize: number;
  entries: DirEntry[];
  rowIndex: number;
}

export type FileBrowserVirtualRow
  = FileBrowserListVirtualRow
    | FileBrowserListSectionVirtualRow
    | FileBrowserGridSectionVirtualRow
    | FileBrowserGridItemsVirtualRow;

export function getVirtualRowEnd(row: FileBrowserVirtualRow): number {
  return row.start + row.size;
}

export function findVirtualRowRangeOverlappingContentSpan(
  rows: readonly FileBrowserVirtualRow[],
  contentTop: number,
  contentBottom: number,
): {
  startIndex: number;
  endIndex: number;
} {
  let startIndex = 0;
  let endIndex = rows.length - 1;
  let firstOverlappingIndex = rows.length;

  while (startIndex <= endIndex) {
    const middleIndex = Math.floor((startIndex + endIndex) / 2);

    if (getVirtualRowEnd(rows[middleIndex]) >= contentTop) {
      firstOverlappingIndex = middleIndex;
      endIndex = middleIndex - 1;
    }
    else {
      startIndex = middleIndex + 1;
    }
  }

  startIndex = firstOverlappingIndex;
  endIndex = rows.length;

  while (startIndex < endIndex) {
    const middleIndex = Math.floor((startIndex + endIndex) / 2);

    if (rows[middleIndex].start <= contentBottom) {
      startIndex = middleIndex + 1;
    }
    else {
      endIndex = middleIndex;
    }
  }

  return {
    startIndex: firstOverlappingIndex,
    endIndex: startIndex,
  };
}

export function getVirtualRowEntries(rows: FileBrowserVirtualRow[]): DirEntry[] {
  const entries: DirEntry[] = [];

  for (const row of rows) {
    if (row.type === 'list-entry') {
      entries.push(row.entry);
    }
    else if (row.type === 'grid-items') {
      entries.push(...row.entries);
    }
  }

  return entries;
}
