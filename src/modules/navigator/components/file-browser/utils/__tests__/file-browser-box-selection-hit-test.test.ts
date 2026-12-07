// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it } from 'vitest';
import type { DirEntry } from '@/types/dir-entry';
import { createFileBrowserVirtualRows } from '../../composables/use-file-browser-virtual-layout';
import { getFileBrowserGridMetrics } from '../file-browser-view-modes';
import { collectFileBrowserBoxSelectionEntries } from '../file-browser-box-selection-hit-test';
import { findVirtualRowRangeOverlappingContentSpan } from '../file-browser-virtual-rows';

function createEntry(path: string): DirEntry {
  return {
    name: path.split('/').pop() ?? path,
    path,
    is_dir: false,
    is_file: true,
    is_hidden: false,
    is_symlink: false,
    size: 0,
    created_time: 0,
    modified_time: 0,
    accessed_time: 0,
    item_count: null,
    ext: null,
    mime: null,
  };
}

describe('collectFileBrowserBoxSelectionEntries', () => {
  it('selects intersecting list rows from virtual layout bounds', () => {
    const entries = [
      createEntry('/tmp/a'),
      createEntry('/tmp/b'),
      createEntry('/tmp/c'),
    ];
    const rows = createFileBrowserVirtualRows({
      entries,
      viewMode: 'details',
      viewportWidth: 800,
      grouping: 'none',
    });
    const contentRect = new DOMRect(100, 200, 800, 600);
    const viewportRect = new DOMRect(100, 200, 800, 600);

    const selectedEntries = collectFileBrowserBoxSelectionEntries({
      rows,
      selectionBox: {
        left: 100,
        top: 230,
        right: 900,
        bottom: 248,
      },
      viewMode: 'details',
      contentRect,
      viewportRect,
      contentWidth: 800,
      virtualContentOffset: 0,
      scrollTop: 0,
      increaseFileViewGaps: false,
    });

    expect(selectedEntries.map(entry => entry.path)).toEqual(['/tmp/b']);
  });

  it('aligns grid column bounds with the entries container offset', () => {
    const entries = [
      createEntry('/tmp/a'),
      createEntry('/tmp/b'),
      createEntry('/tmp/c'),
    ];
    const rows = createFileBrowserVirtualRows({
      entries,
      viewMode: 'tiles',
      viewportWidth: 800,
      grouping: 'kind',
    });
    const contentOffset = 20;
    const contentRect = new DOMRect(100 + contentOffset, 200, 800, 600);
    const viewportRect = new DOMRect(100, 200, 840, 600);
    const { columnGap: gridGap, columnWidth, rowGap } = getFileBrowserGridMetrics(800, 'tiles');
    const sectionHeaderSize = 42 + rowGap;
    const rowTop = 200 + sectionHeaderSize;
    const columnOneLeft = contentRect.left + columnWidth + gridGap;

    const selectedEntries = collectFileBrowserBoxSelectionEntries({
      rows,
      selectionBox: {
        left: columnOneLeft + 2,
        top: rowTop + 2,
        right: columnOneLeft + columnWidth - 2,
        bottom: rowTop + 40,
      },
      viewMode: 'tiles',
      contentRect,
      viewportRect,
      contentWidth: 800,
      virtualContentOffset: 0,
      scrollTop: 0,
      increaseFileViewGaps: false,
    });

    expect(selectedEntries.map(entry => entry.path)).toEqual(['/tmp/b']);

    const gapOnlySelection = collectFileBrowserBoxSelectionEntries({
      rows,
      selectionBox: {
        left: contentRect.left + (2 * columnWidth) + gridGap + 1,
        top: rowTop + 2,
        right: contentRect.left + (2 * columnWidth) + (2 * gridGap) - 1,
        bottom: rowTop + 40,
      },
      viewMode: 'tiles',
      contentRect,
      viewportRect,
      contentWidth: 800,
      virtualContentOffset: 0,
      scrollTop: 0,
      increaseFileViewGaps: false,
    });

    expect(gapOnlySelection).toEqual([]);
  });

  it('hits List columns side by side, from the right in right-to-left layouts', () => {
    const entries = ['a', 'b', 'c', 'd', 'e'].map(name => createEntry(`/tmp/${name}`));
    // Two rows per column: [a, b] [c, d] [e], each column 220 px wide plus a 12 px gap
    const rows = createFileBrowserVirtualRows({
      entries,
      viewMode: 'list',
      viewportWidth: 800,
      viewportHeight: 90,
      grouping: 'none',
    });
    const contentRect = new DOMRect(100, 200, 800, 600);

    function select(left: number, top: number, isRtl: boolean) {
      return collectFileBrowserBoxSelectionEntries({
        rows,
        selectionBox: {
          left,
          top,
          right: left + 10,
          bottom: top + 5,
        },
        viewMode: 'list',
        contentRect,
        viewportRect: contentRect,
        contentWidth: 800,
        virtualContentOffset: 0,
        scrollTop: 0,
        increaseFileViewGaps: false,
        scrollAxis: 'x',
        isRtl,
      }).map(entry => entry.name);
    }

    // Entries start below the 16 px top padding, 26 px per row
    expect(select(100 + 232 + 10, 200 + 16 + 26 + 5, false)).toEqual(['d']);
    expect(select(900 - 20, 200 + 16 + 5, true)).toEqual(['a']);
    expect(select(900 - 232 - 20, 200 + 16 + 26 + 5, true)).toEqual(['d']);
  });

  it('narrows row scans to the selection vertical span', () => {
    const entries = Array.from({ length: 200 }, (_, index) => createEntry(`/tmp/item-${index}`));
    const rows = createFileBrowserVirtualRows({
      entries,
      viewMode: 'details',
      viewportWidth: 800,
      grouping: 'none',
    });
    const contentRect = new DOMRect(100, 200, 800, 600);
    const viewportRect = new DOMRect(100, 200, 800, 600);
    const selectionBox = {
      left: 100,
      top: 230,
      right: 900,
      bottom: 248,
    };
    const { startIndex, endIndex } = findVirtualRowRangeOverlappingContentSpan(
      rows,
      selectionBox.top - viewportRect.top,
      selectionBox.bottom - viewportRect.top,
    );

    expect(endIndex - startIndex).toBeLessThan(rows.length);

    const selectedEntries = collectFileBrowserBoxSelectionEntries({
      rows,
      selectionBox,
      viewMode: 'details',
      contentRect,
      viewportRect,
      contentWidth: 800,
      virtualContentOffset: 0,
      scrollTop: 0,
      increaseFileViewGaps: false,
    });

    expect(selectedEntries).toHaveLength(1);
    expect(selectedEntries[0]?.path).toBe('/tmp/item-1');
  });
});
