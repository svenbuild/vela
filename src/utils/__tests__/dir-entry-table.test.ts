// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { describe, expect, it } from 'vitest';
import type { DirEntry } from '@/types/dir-entry';
import { fromDirEntryTable, type DirEntryTable } from '../dir-entry-table';

const file: DirEntry = {
  name: 'Übung 1.txt',
  ext: 'txt',
  path: 'C:/a/Übung 1.txt',
  size: 12,
  item_count: null,
  modified_time: 1_600_000_000_001,
  accessed_time: 1_600_000_000_002,
  created_time: 1_600_000_000_003,
  mime: 'text/plain',
  is_file: true,
  is_dir: false,
  is_symlink: false,
  is_hidden: true,
  link_type: null,
  link_target: null,
  link_status: null,
  hard_link_count: null,
};

const linkedFolder: DirEntry = {
  ...file,
  name: 'link',
  ext: null,
  path: 'C:/a/b/link',
  size: 0,
  item_count: 3,
  mime: null,
  is_file: false,
  is_dir: true,
  is_symlink: true,
  is_hidden: false,
  link_type: 'symlink',
  link_target: 'C:/target',
  link_status: 'valid',
  hard_link_count: 1,
};

const table: DirEntryTable = {
  names: 'Übung 1.txt/link',
  folders: ['C:/a/', 'C:/a/b/'],
  folder: [0, 1],
  kinds: [['txt', 'text/plain'], [null, null]],
  kind: [0, 1],
  size: [12, 0],
  modified_time: [1_600_000_000_001, 1_600_000_000_001],
  accessed_time: [1_600_000_000_002, 1_600_000_000_002],
  created_time: [1_600_000_000_003, 1_600_000_000_003],
  flags: [1 + 8, 2 + 4],
  details: {
    1: {
      item_count: 3,
      link_type: 'symlink',
      link_target: 'C:/target',
      link_status: 'valid',
      hard_link_count: 1,
    },
  },
};

describe('fromDirEntryTable', () => {
  it('restores every field of the entries', () => {
    expect(fromDirEntryTable(table)).toStrictEqual([file, linkedFolder]);
  });

  it('keeps a plain list as it is', () => {
    const entries = [file];
    expect(fromDirEntryTable(entries)).toBe(entries);
  });
});
