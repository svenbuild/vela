// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import type { CompareEntry, CompareStatus } from './api';

export type CopyDirection = 'leftToRight' | 'rightToLeft';

export type CompareFilter = 'differences' | 'all' | 'leftOnly' | 'rightOnly' | 'changed' | 'problems';

/** `null` lets every status through. */
const FILTER_STATUSES: Record<CompareFilter, CompareStatus[] | null> = {
  differences: ['leftOnly', 'rightOnly', 'leftNewer', 'rightNewer', 'different', 'conflict', 'error'],
  all: null,
  leftOnly: ['leftOnly'],
  rightOnly: ['rightOnly'],
  changed: ['leftNewer', 'rightNewer', 'different'],
  problems: ['conflict', 'error'],
};

export const COMPARE_FILTERS = Object.keys(FILTER_STATUSES) as CompareFilter[];

export function matchesFilter(entry: CompareEntry, filter: CompareFilter): boolean {
  return FILTER_STATUSES[filter]?.includes(entry.status) ?? true;
}

export function countByFilter(entries: readonly CompareEntry[]): Record<CompareFilter, number> {
  const counts = Object.fromEntries(COMPARE_FILTERS.map(filter => [filter, 0])) as Record<CompareFilter, number>;

  for (const entry of entries) {
    for (const filter of COMPARE_FILTERS) {
      if (matchesFilter(entry, filter)) counts[filter]++;
    }
  }

  return counts;
}

/** Folder by folder, names in natural order; a folder's own entry comes before its contents. */
export function sortCompareEntries(entries: readonly CompareEntry[]): CompareEntry[] {
  const collator = new Intl.Collator(undefined, { numeric: true });

  return entries
    .map(entry => ({
      entry,
      parts: entry.relativePath.split('/'),
    }))
    .sort((first, second) => {
      const shared = Math.min(first.parts.length, second.parts.length);

      for (let index = 0; index < shared; index++) {
        const order = collator.compare(first.parts[index], second.parts[index]);
        if (order !== 0) return order;
      }

      return first.parts.length - second.parts.length;
    })
    .map(row => row.entry);
}

/**
 * The same rules as `copyComparedEntries`, plus: equal entries have nothing to copy. A copy
 * needs a source, never touches a link and never crosses a file and a folder. An entry on one
 * side only can therefore go to the other side, never the other way round (that would delete).
 */
export function canCopy(entry: CompareEntry, direction: CopyDirection): boolean {
  if (entry.status === 'equal' || entry.status === 'conflict' || entry.status === 'error') return false;

  const source = direction === 'leftToRight' ? entry.left : entry.right;
  const target = direction === 'leftToRight' ? entry.right : entry.left;

  return !!source && !source.isLink && !target?.isLink && (!target || target.isDir === source.isDir);
}

export function canSelect(entry: CompareEntry): boolean {
  return canCopy(entry, 'leftToRight') || canCopy(entry, 'rightToLeft');
}

/** A one-sided directory is known to be empty only after a recursive scan. */
export function isSingleSideFolder(entry: CompareEntry): boolean {
  return canSelect(entry) && !!(entry.left ?? entry.right)?.isDir;
}

/** What a range or "select all" picks. Single-sided folders are left out: they need their own click. */
export function canSelectInBulk(entry: CompareEntry): boolean {
  return canSelect(entry) && !isSingleSideFolder(entry);
}

/**
 * The sides to start with: the focused pane and its neighbour, in pane order. With one pane
 * only the left side is filled. `panePaths` holds '' for a pane that shows no real folder.
 */
export function pickCompareRoots(panePaths: readonly string[], focusedIndex: number): {
  left: string;
  right: string;
} {
  const focused = Math.min(Math.max(0, focusedIndex), panePaths.length - 1);
  const neighbour = focused + 1 < panePaths.length ? focused + 1 : focused - 1;

  if (neighbour < 0) {
    return {
      left: panePaths[focused] ?? '',
      right: '',
    };
  }

  return {
    left: panePaths[Math.min(focused, neighbour)],
    right: panePaths[Math.max(focused, neighbour)],
  };
}
