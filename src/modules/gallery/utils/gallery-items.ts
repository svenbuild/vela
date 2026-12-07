// SPDX-License-Identifier: GPL-3.0-or-later

import type { DirEntry } from '@/types/dir-entry';

export interface GalleryMonth {
  key: string;
  date: Date;
  entries: DirEntry[];
}

export function mergeGalleryListings(sources: readonly DirEntry[][]): readonly DirEntry[] {
  if (sources.length < 2) return sources[0] ?? [];

  const seen = new Set<string>();
  const entries = sources.flat().sort((a, b) => b.modified_time - a.modified_time);

  return entries.filter((entry) => {
    if (seen.has(entry.path)) return false;
    seen.add(entry.path);
    return true;
  });
}

export function groupGalleryItems(entries: readonly DirEntry[]): GalleryMonth[] {
  const months: GalleryMonth[] = [];
  let month: GalleryMonth | undefined;
  let monthStart = Infinity;

  for (const entry of entries) {
    if (!month || entry.modified_time < monthStart) {
      const date = new Date(entry.modified_time);
      const key = `${date.getFullYear()}-${date.getMonth()}`;
      month = {
        key,
        date,
        entries: [],
      };
      months.push(month);
      const start = new Date(date);
      start.setDate(1);
      start.setHours(0, 0, 0, 0);
      monthStart = start.getTime();
    }

    month.entries.push(entry);
  }

  return months;
}
