// SPDX-License-Identifier: GPL-3.0-or-later

import type { DirEntry } from '@/types/dir-entry';

export interface GalleryMonth {
  key: string;
  date: Date;
  entries: DirEntry[];
}

export function groupGalleryItems(entries: readonly DirEntry[]): GalleryMonth[] {
  const sorted = [...entries].sort((a, b) => b.modified_time - a.modified_time || a.path.localeCompare(b.path));
  const months = new Map<string, GalleryMonth>();

  for (const entry of sorted) {
    const date = new Date(entry.modified_time);
    const key = `${date.getFullYear()}-${date.getMonth()}`;
    let month = months.get(key);

    if (!month) {
      month = {
        key,
        date,
        entries: [],
      };
      months.set(key, month);
    }

    month.entries.push(entry);
  }

  return [...months.values()];
}
