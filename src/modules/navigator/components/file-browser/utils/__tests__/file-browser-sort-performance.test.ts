// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { describe, expect, it } from 'vitest';
import type { DirEntry } from '@/types/dir-entry';
import type { ListSortColumn, NavigatorGrouping } from '@/types/user-settings';
import { createFileBrowserNameRanks, sortFileBrowserEntries, updateFileBrowserNameRanks } from '../file-browser-sort';
import { getFileBrowserEntrySections } from '../../file-browser-entry-groups';

const ENTRY_COUNT = 100_000;
const EXTENSIONS = ['png', 'jpg', 'pdf', 'txt', 'md', 'zip', 'rs', 'ts', 'mp4', 'flac', 'xlsx', 'sh', 'json', 'xyz'];
const WORDS = ['Report', 'photo', 'IMG', 'Übersicht', 'draft', 'Budget', 'notes', 'été', 'backup', 'Screenshot'];
const NOW = new Date(2026, 5, 10, 15).getTime();

function createListing(): DirEntry[] {
  let seed = 42;

  function random() {
    seed = (seed * 1103515245 + 12345) % 2147483648;
    return seed / 2147483648;
  }

  return Array.from({ length: ENTRY_COUNT }, (_, index) => {
    const isDirectory = index % 10 === 0;
    const extension = EXTENSIONS[index % EXTENSIONS.length];
    const word = WORDS[Math.floor(random() * WORDS.length)];
    const base = `${word} ${Math.floor(random() * 100_000)}_${index}`;
    const name = isDirectory ? base : `${base}.${extension}`;

    return {
      name,
      ext: isDirectory ? null : extension,
      path: `/big/${name}`,
      size: isDirectory ? 0 : Math.floor(random() * 6 * 1024 ** 3),
      item_count: null,
      modified_time: NOW - Math.floor(random() * 3 * 365 * 24 * 3600 * 1000),
      accessed_time: 0,
      created_time: 0,
      mime: null,
      is_file: !isDirectory,
      is_dir: isDirectory,
      is_symlink: false,
      is_hidden: false,
    };
  });
}

function measure<Result>(label: string, timings: string[], run: () => Result): Result {
  const start = performance.now();
  const result = run();
  timings.push(`${label}: ${(performance.now() - start).toFixed(0)} ms`);
  return result;
}

describe('file browser sort performance', () => {
  it('sorts and groups 100k entries fast and in collator order', () => {
    const listing = createListing();
    const timings: string[] = [];
    const nameRanks = measure('name order of the listing', timings, () => createFileBrowserNameRanks(listing));
    const refreshed = listing.map(entry => ({
      ...entry,
      modified_time: entry.modified_time + 1,
    }));
    const reusedRanks = measure('refresh with the same paths (rank reuse)', timings, () => (
      updateFileBrowserNameRanks(refreshed, nameRanks)
    ));

    expect(reusedRanks).toBe(nameRanks);

    const sortedByName = measure('sort by name', timings, () => sortFileBrowserEntries(listing, 'name', 'asc', {
      foldersFirst: true,
      nameRanks,
    }));
    const columns: ListSortColumn[] = ['kind', 'size', 'modified'];

    for (const column of columns) {
      measure(`sort by ${column}`, timings, () => sortFileBrowserEntries(listing, column, 'desc', {
        foldersFirst: true,
        nameRanks,
      }));
    }

    const groupings: NavigatorGrouping[] = ['kind', 'modified', 'size', 'name'];

    for (const grouping of groupings) {
      measure(`group by ${grouping}`, timings, () => getFileBrowserEntrySections(sortedByName, grouping, NOW));
    }

    const total = measure('cold: name order + sort by name + group by kind', timings, () => {
      const ranks = createFileBrowserNameRanks(listing);
      const sorted = sortFileBrowserEntries(listing, 'name', 'asc', {
        foldersFirst: true,
        nameRanks: ranks,
      });
      return getFileBrowserEntrySections(sorted, 'kind', NOW + 1);
    });

    console.info(`100k entries\n  ${timings.join('\n  ')}`);

    const collator = new Intl.Collator(undefined, { numeric: true });
    const folderCount = ENTRY_COUNT / 10;

    expect(sortedByName.slice(0, folderCount).every(entry => entry.is_dir)).toBe(true);

    const outOfOrder = sortedByName.filter((entry, index) => (
      index > 0
      && index !== folderCount
      && collator.compare(sortedByName[index - 1].name, entry.name) > 0
    ));

    expect(outOfOrder).toEqual([]);

    expect(total.reduce((count, section) => count + section.entries.length, 0)).toBe(ENTRY_COUNT);
  });
});
