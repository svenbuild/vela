// SPDX-License-Identifier: GPL-3.0-or-later

import { describe, expect, it } from 'vitest';
import { createFileEntry } from '@/test-support/dir-entries';
import type { DirEntry } from '@/types/dir-entry';
import { groupGalleryItems, mergeGalleryListings } from '../gallery-items';

function media(name: string, modified: Date): DirEntry {
  return createFileEntry(`/pictures/${name}`, {
    modified_time: modified.getTime(),
    created_time: new Date(1999, 0, 1).getTime(),
  });
}

describe('Gallery month groups', () => {
  it('groups by local modification month and year, newest first without mutating the listing', () => {
    const old = media('old.jpg', new Date(2025, 0, 4));
    const december = media('clip.webm', new Date(2025, 11, 31, 23, 59));
    const january = media('new.jpg', new Date(2026, 0, 1));
    const later = media('later.jpg', new Date(2026, 0, 9));
    const first = [january, december, old];
    const second = [later, january];
    const entries = mergeGalleryListings([first, second]);

    expect(groupGalleryItems(entries).map(group => ({
      month: group.date.getMonth(),
      year: group.date.getFullYear(),
      names: group.entries.map(entry => entry.name),
    }))).toEqual([
      {
        month: 0,
        year: 2026,
        names: ['later.jpg', 'new.jpg'],
      },
      {
        month: 11,
        year: 2025,
        names: ['clip.webm'],
      },
      {
        month: 0,
        year: 2025,
        names: ['old.jpg'],
      },
    ]);
  });
});
