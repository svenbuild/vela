// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import type { DirContents, DirEntry } from '@/types/dir-entry';

/** The link fields of an entry whose links were already looked up: there are none. */
export const NO_LINKS = {
  link_type: null,
  link_target: null,
  link_status: null,
  hard_link_count: null,
};

export function createFileEntry(path: string, overrides: Partial<DirEntry> = {}): DirEntry {
  return {
    name: path.split('/').pop() ?? path,
    ext: null,
    path,
    size: 0,
    item_count: null,
    modified_time: 0,
    accessed_time: 0,
    created_time: 0,
    mime: null,
    is_file: true,
    is_dir: false,
    is_symlink: false,
    is_hidden: false,
    ...overrides,
  };
}

/** A text file with its links looked up, as it is on the clipboard. */
export function createTextFileEntry(overrides: Partial<DirEntry> = {}): DirEntry {
  return createFileEntry('C:/Source/file.txt', {
    ext: 'txt',
    size: 100,
    modified_time: 1,
    accessed_time: 1,
    created_time: 1,
    mime: 'text/plain',
    ...NO_LINKS,
    ...overrides,
  });
}

export function createFolderEntry(path: string, overrides: Partial<DirEntry> = {}): DirEntry {
  return createFileEntry(path, {
    is_file: false,
    is_dir: true,
    ...overrides,
  });
}

export function createDirContents(path: string, entries: DirEntry[] = []): DirContents {
  return {
    path,
    entries,
    total_count: entries.length,
    dir_count: entries.filter(entry => entry.is_dir).length,
    file_count: entries.filter(entry => entry.is_file).length,
    opened_directory_times: {
      modified_time: 0,
      accessed_time: 0,
      created_time: 0,
    },
  };
}
