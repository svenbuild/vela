// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import { createTextFileEntry } from '@/test-support/dir-entries';
import {
  canTransferClipboardItemTo,
  createFileClipboardItem,
  filterClipboardToolbarItems,
  getCachedDirectorySizeLabel,
} from '../clipboard-toolbar-items';

describe('clipboard toolbar items', () => {
  it('uses a cached directory size when one is already available', () => {
    const folder = createTextFileEntry({
      name: 'Videos',
      path: 'C:/Users/aleks/Videos',
      size: 0,
      is_file: false,
      is_dir: true,
    });

    expect(getCachedDirectorySizeLabel(folder, {
      size: 0,
      status: 'Loading',
      fileCount: 0,
      dirCount: 0,
      calculatedAt: 1,
    })).toBeUndefined();

    const item = createFileClipboardItem(folder, {
      size: 1048576,
      status: 'Complete',
      fileCount: 3,
      dirCount: 1,
      calculatedAt: 1,
    });

    expect(item.sizeLabel).toBe('1.0 MB');
  });

  it('filters items by name, path, and parent directory', () => {
    const items = [
      createFileClipboardItem(createTextFileEntry({
        name: 'notes.txt',
        path: 'C:/Work/notes.txt',
      })),
      createFileClipboardItem(createTextFileEntry({
        name: 'photo.png',
        path: 'C:/Users/aleks/Pictures/photo.png',
        ext: 'png',
        mime: 'image/png',
      })),
    ];

    expect(filterClipboardToolbarItems(items, 'notes')).toHaveLength(1);
    expect(filterClipboardToolbarItems(items, 'pictures')).toHaveLength(1);
    expect(filterClipboardToolbarItems(items, '  PHOTO  ')).toHaveLength(1);
    expect(filterClipboardToolbarItems(items, '100 b')).toHaveLength(2);
    expect(filterClipboardToolbarItems(items, '')).toHaveLength(2);
  });

  it('blocks moving an item into its own parent folder while allowing copies', () => {
    const fileItem = createFileClipboardItem(createTextFileEntry({
      name: 'report.pdf',
      path: 'C:/Source/report.pdf',
    }));
    const folderItem = createFileClipboardItem(createTextFileEntry({
      name: 'Source',
      path: 'C:/Source',
      is_dir: true,
      is_file: false,
    }));

    expect(canTransferClipboardItemTo(fileItem, 'C:/Source', 'copy')).toBe(true);
    expect(canTransferClipboardItemTo(fileItem, 'c:/source', 'move')).toBe(false);
    expect(canTransferClipboardItemTo(fileItem, 'C:/Target', 'move')).toBe(true);
    expect(canTransferClipboardItemTo(folderItem, 'C:/Source/Subfolder', 'copy')).toBe(false);
  });
});
