// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import type { DirEntry } from '@/types/dir-entry';

type DirEntryDetails = Pick<
  DirEntry,
  'item_count' | 'link_type' | 'link_target' | 'link_status' | 'hard_link_count'
>;

/** Many entries as columns, see `src-tauri/src/dir_reader/entry_table.rs`. */
export type DirEntryTable = {
  names: string;
  folders: string[];
  folder: number[];
  kinds: [ext: string | null, mime: string | null][];
  kind: number[];
  size: number[];
  modified_time: number[];
  accessed_time: number[];
  created_time: number[];
  flags: number[];
  details: Record<number, DirEntryDetails>;
};

const IS_FILE = 1;
const IS_DIR = 2;
const IS_SYMLINK = 4;
const IS_HIDDEN = 8;

const NO_DETAILS: DirEntryDetails = {
  item_count: null,
  link_type: null,
  link_target: null,
  link_status: null,
  hard_link_count: null,
};

/** The entries of a list from the backend, which sends long lists as a table. */
export function fromDirEntryTable(list: DirEntry[] | DirEntryTable): DirEntry[] {
  if (!list || Array.isArray(list)) {
    return list;
  }

  return list.names.split('/').map((name, index) => {
    const [ext, mime] = list.kinds[list.kind[index]];
    const flags = list.flags[index];
    const details = list.details[index] ?? NO_DETAILS;

    return {
      name,
      ext,
      path: list.folders[list.folder[index]] + name,
      size: list.size[index],
      item_count: details.item_count,
      modified_time: list.modified_time[index],
      accessed_time: list.accessed_time[index],
      created_time: list.created_time[index],
      mime,
      is_file: (flags & IS_FILE) !== 0,
      is_dir: (flags & IS_DIR) !== 0,
      is_symlink: (flags & IS_SYMLINK) !== 0,
      is_hidden: (flags & IS_HIDDEN) !== 0,
      link_type: details.link_type,
      link_target: details.link_target,
      link_status: details.link_status,
      hard_link_count: details.hard_link_count,
    };
  });
}

/** Any backend answer whose `entries` may be a table. */
export function withDirEntries<Listing extends { entries: DirEntry[] }>(
  listing: Omit<Listing, 'entries'> & { entries: DirEntry[] | DirEntryTable },
): Listing {
  return {
    ...listing,
    entries: fromDirEntryTable(listing.entries),
  } as Listing;
}
