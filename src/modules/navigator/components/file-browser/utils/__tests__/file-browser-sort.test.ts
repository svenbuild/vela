// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it } from 'vitest';
import type { DirEntry } from '@/types/dir-entry';
import type { ListSortColumn, ListSortDirection } from '@/types/user-settings';
import { createFileBrowserNameRanks, sortFileBrowserEntries, updateFileBrowserNameRanks } from '../file-browser-sort';

function createEntry(overrides: Partial<DirEntry>): DirEntry {
  return {
    name: 'item',
    ext: null,
    path: `/items/${overrides.name ?? 'item'}`,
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

describe('sortFileBrowserEntries', () => {
  it('sorts directories together with files by the active key', () => {
    const entries = [
      createEntry({
        name: 'alpha.txt',
        path: '/alpha.txt',
      }),
      createEntry({
        name: 'zeta',
        path: '/zeta',
        is_file: false,
        is_dir: true,
      }),
      createEntry({
        name: 'beta',
        path: '/beta',
        is_file: false,
        is_dir: true,
      }),
    ];
    const sorted = sortFileBrowserEntries(entries, 'name', 'asc');

    expect(sorted.map(entry => entry.name)).toEqual(['alpha.txt', 'beta', 'zeta']);
  });

  it('mixes directories and files by the active sort', () => {
    const entries = [
      createEntry({
        name: 'zeta',
        path: '/zeta',
        is_file: false,
        is_dir: true,
        modified_time: 30,
      }),
      createEntry({
        name: 'alpha.txt',
        path: '/alpha.txt',
        modified_time: 10,
      }),
      createEntry({
        name: 'beta',
        path: '/beta',
        is_file: false,
        is_dir: true,
        modified_time: 20,
      }),
    ];

    expect(sortFileBrowserEntries(entries, 'name', 'asc').map(entry => entry.name)).toEqual([
      'alpha.txt',
      'beta',
      'zeta',
    ]);

    expect(sortFileBrowserEntries(entries, 'modified', 'asc').map(entry => entry.name)).toEqual([
      'alpha.txt',
      'beta',
      'zeta',
    ]);
  });

  it('breaks size ties by name', () => {
    const entries = [
      createEntry({
        name: 'small-folder',
        path: '/small-folder',
        is_file: false,
        is_dir: true,
      }),
      createEntry({
        name: 'large-folder',
        path: '/large-folder',
        is_file: false,
        is_dir: true,
      }),
    ];
    const sorted = sortFileBrowserEntries(entries, 'size', 'desc');

    expect(sorted.map(entry => entry.name)).toEqual(['large-folder', 'small-folder']);
  });

  it('sorts tags by normalized tag name lists', () => {
    const entries = [
      createEntry({
        path: '/zeta',
        name: 'zeta.txt',
      }),
      createEntry({
        path: '/untagged-b',
        name: 'untagged-b.txt',
      }),
      createEntry({
        path: '/untagged-a',
        name: 'untagged-a.txt',
      }),
      createEntry({
        path: '/alpha-beta',
        name: 'alpha-beta.txt',
      }),
      createEntry({
        path: '/alpha',
        name: 'alpha.txt',
      }),
    ];

    const sorted = sortFileBrowserEntries(entries, 'tags', 'asc', {
      tags: [
        {
          id: 'beta',
          name: 'Beta',
          color: '#3b82f6',
        },
        {
          id: 'alpha',
          name: 'Alpha',
          color: '#ef4444',
        },
        {
          id: 'zeta',
          name: 'Zeta',
          color: '#22c55e',
        },
      ],
      taggedItems: [
        {
          path: '/alpha-beta',
          tagIds: ['beta', 'alpha'],
          addedAt: 0,
          isFile: true,
        },
        {
          path: '/zeta',
          tagIds: ['zeta'],
          addedAt: 0,
          isFile: true,
        },
        {
          path: '/alpha',
          tagIds: ['alpha'],
          addedAt: 0,
          isFile: true,
        },
      ],
    });

    expect(sorted.map(entry => entry.path)).toEqual([
      '/untagged-a',
      '/untagged-b',
      '/alpha',
      '/alpha-beta',
      '/zeta',
    ]);
  });

  it('sorts files by kind', () => {
    const entries = [
      createEntry({
        name: 'shortcut',
        link_type: 'shortcut',
      }),
      createEntry({
        name: 'normal',
      }),
      createEntry({
        name: 'hardlink',
        link_type: 'hardlink',
      }),
    ];

    const sorted = sortFileBrowserEntries(entries, 'kind', 'asc');

    // A hard link keeps the Kind of a plain file.
    expect(sorted.map(entry => entry.name)).toEqual(['hardlink', 'normal', 'shortcut']);
  });

  it('sorts files by hard link count', () => {
    const entries = [
      createEntry({
        name: 'two',
        hard_link_count: 2,
      }),
      createEntry({
        name: 'one',
        hard_link_count: 1,
      }),
    ];

    const sorted = sortFileBrowserEntries(entries, 'links', 'asc');

    expect(sorted.map(entry => entry.name)).toEqual(['one', 'two']);
  });

  it('sorts link columns from metadata context without mutating entries', () => {
    const entries = [
      createEntry({
        name: 'two',
      }),
      createEntry({
        name: 'one',
      }),
    ];
    const hardLinkCountsByName = new Map([
      ['two', 2],
      ['one', 1],
    ]);

    const sorted = sortFileBrowserEntries(entries, 'links', 'asc', {
      tags: [],
      taggedItems: [],
      getLinkSortFields: entry => ({
        link_type: null,
        link_status: null,
        hard_link_count: hardLinkCountsByName.get(entry.name) ?? null,
      }),
    });

    expect(sorted.map(entry => entry.name)).toEqual(['one', 'two']);
    expect(entries.every(entry => entry.hard_link_count === undefined)).toBe(true);
  });

  it('sorts files by link status', () => {
    const entries = [
      createEntry({
        name: 'valid',
        link_type: 'symlink',
        link_status: 'valid',
      }),
      createEntry({
        name: 'broken',
        link_type: 'symlink',
        link_status: 'broken',
      }),
    ];

    const sorted = sortFileBrowserEntries(entries, 'linkStatus', 'asc');

    expect(sorted.map(entry => entry.name)).toEqual(['broken', 'valid']);
  });

  it('sorts names naturally, case-insensitive and with accents next to their base letter', () => {
    const names = ['file10.txt', 'File2.txt', 'file1.txt', 'b.txt', 'Été.txt', 'apple.txt', 'Zoo', '_draft', 'éclair'];
    const entries = names.map(name => createEntry({
      name,
      path: `/${name}`,
    }));

    expect(sortFileBrowserEntries(entries, 'name', 'asc').map(entry => entry.name)).toEqual([
      '_draft',
      'apple.txt',
      'b.txt',
      'éclair',
      'Été.txt',
      'file1.txt',
      'File2.txt',
      'file10.txt',
      'Zoo',
    ]);
  });

  it('keeps folders first for every column and direction when asked', () => {
    const entries = [
      createEntry({
        name: 'big.iso',
        size: 900,
        modified_time: 3,
        created_time: 1,
        ext: 'iso',
      }),
      createEntry({
        name: 'zeta',
        is_dir: true,
        is_file: false,
        modified_time: 1,
        created_time: 3,
      }),
      createEntry({
        name: 'a.txt',
        size: 10,
        modified_time: 2,
        created_time: 2,
        ext: 'txt',
      }),
      createEntry({
        name: 'alpha',
        is_dir: true,
        is_file: false,
        modified_time: 4,
        created_time: 4,
      }),
    ];
    const columns: ListSortColumn[] = ['name', 'size', 'modified', 'created', 'kind', 'items', 'tags', 'links', 'linkStatus'];
    const directions: ListSortDirection[] = ['asc', 'desc'];

    for (const column of columns) {
      for (const direction of directions) {
        const sorted = sortFileBrowserEntries(entries, column, direction, { foldersFirst: true });
        expect(sorted.slice(0, 2).every(entry => entry.is_dir), `${column} ${direction}`).toBe(true);
      }
    }

    expect(sortFileBrowserEntries(entries, 'name', 'desc', { foldersFirst: true }).map(entry => entry.name))
      .toEqual(['zeta', 'alpha', 'big.iso', 'a.txt']);
    expect(sortFileBrowserEntries(entries, 'modified', 'desc', { foldersFirst: true }).map(entry => entry.name))
      .toEqual(['alpha', 'zeta', 'big.iso', 'a.txt']);
    expect(sortFileBrowserEntries(entries, 'size', 'asc', { foldersFirst: false }).map(entry => entry.name))
      .toEqual(['alpha', 'zeta', 'a.txt', 'big.iso']);
  });

  it('sorts by Kind name', () => {
    const entries = [
      createEntry({
        name: 'b.png',
        ext: 'png',
      }),
      createEntry({
        name: 'contract.pdf',
        ext: 'pdf',
      }),
      createEntry({
        name: 'a.png',
        ext: 'png',
      }),
      createEntry({
        name: 'build.sh',
        ext: 'sh',
      }),
    ];

    expect(sortFileBrowserEntries(entries, 'kind', 'asc').map(entry => entry.name))
      .toEqual(['contract.pdf', 'a.png', 'b.png', 'build.sh']);
    expect(sortFileBrowserEntries(entries, 'kind', 'desc').map(entry => entry.name))
      .toEqual(['build.sh', 'a.png', 'b.png', 'contract.pdf']);
  });

  it('treats names that differ only in case or leading zeros as equal and keeps their order', () => {
    const entries = ['file2.txt', 'alpha02.txt', 'File2.txt', 'alpha2.txt', 'b.txt'].map(name => createEntry({
      name,
      path: `/${name}`,
    }));

    expect(sortFileBrowserEntries(entries, 'name', 'asc').map(entry => entry.name))
      .toEqual(['alpha02.txt', 'alpha2.txt', 'b.txt', 'file2.txt', 'File2.txt']);
    expect(sortFileBrowserEntries(entries, 'name', 'desc').map(entry => entry.name))
      .toEqual(['file2.txt', 'File2.txt', 'b.txt', 'alpha02.txt', 'alpha2.txt']);

    const nameRanks = createFileBrowserNameRanks(entries);
    expect(nameRanks.get('/file2.txt')?.rank).toBe(nameRanks.get('/File2.txt')?.rank);
    expect(nameRanks.get('/alpha02.txt')?.rank).toBe(nameRanks.get('/alpha2.txt')?.rank);
  });

  it('sorts names with high code points like the collator', () => {
    const names = ['\uFE10b', 'a\uFFFD', '\u{1F600}x', 'z', 'a'];
    const entries = names.map(name => createEntry({
      name,
      path: `/${name}`,
    }));
    const collator = new Intl.Collator(undefined, {
      numeric: true,
      sensitivity: 'accent',
    });

    expect(sortFileBrowserEntries(entries, 'name', 'asc').map(entry => entry.name))
      .toEqual([...names].sort(collator.compare));
  });

  it('reuses name ranks when a refresh keeps the same paths', () => {
    const listing = ['b', 'a'].map(name => createEntry({
      name,
      path: `/${name}`,
    }));
    const nameRanks = createFileBrowserNameRanks(listing);
    const refreshed = listing.map(entry => ({
      ...entry,
      modified_time: 5,
    }));

    expect(updateFileBrowserNameRanks(refreshed, nameRanks)).toBe(nameRanks);
    expect(updateFileBrowserNameRanks([...refreshed, createEntry({
      name: 'c',
      path: '/c',
    })], nameRanks)).not.toBe(nameRanks);
  });

  it('recomputes name ranks when a drive gets a new volume label', () => {
    const listing = [
      createEntry({
        name: 'Backup',
        path: 'C:/',
      }),
      createEntry({
        name: 'Data',
        path: 'D:/',
      }),
    ];
    const nameRanks = createFileBrowserNameRanks(listing);
    const relabelled = [listing[0], {
      ...listing[1],
      name: 'Archive',
    }];
    const updatedRanks = updateFileBrowserNameRanks(relabelled, nameRanks);

    expect(updatedRanks).not.toBe(nameRanks);
    expect(sortFileBrowserEntries(relabelled, 'name', 'asc', { nameRanks: updatedRanks }).map(entry => entry.name))
      .toEqual(['Archive', 'Backup']);
    expect(sortFileBrowserEntries(relabelled, 'name', 'asc', { nameRanks }).map(entry => entry.name))
      .toEqual(['Archive', 'Backup']);
  });

  it('gives the same order with precomputed name ranks of a larger listing', () => {
    const listing = ['c10', 'c9', 'B', 'a', 'é', 'd'].map(name => createEntry({
      name,
      path: `/${name}`,
    }));
    const nameRanks = createFileBrowserNameRanks(listing);
    const filtered = listing.filter(entry => entry.name !== 'd');

    expect(sortFileBrowserEntries(filtered, 'name', 'asc', { nameRanks }).map(entry => entry.name))
      .toEqual(sortFileBrowserEntries(filtered, 'name', 'asc').map(entry => entry.name));
    expect(sortFileBrowserEntries(filtered, 'name', 'asc', { nameRanks }).map(entry => entry.name))
      .toEqual(['a', 'B', 'c9', 'c10', 'é']);
  });
});
