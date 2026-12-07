// SPDX-License-Identifier: GPL-3.0-or-later

import type { TrashEntry } from '@/utils/trash';
import type { ListSortDirection } from '@/types/user-settings';

export type TrashRow = TrashEntry & {
  location: string | null;
  itemType: string;
  extension: string;
};

export type TrashColumn = 'name' | 'location' | 'deletionDate' | 'size' | 'itemType';

export function sortTrashRows(
  rows: readonly TrashRow[],
  column: TrashColumn,
  direction: ListSortDirection,
  collator: Intl.Collator,
): TrashRow[] {
  const order = direction === 'asc' ? 1 : -1;
  return [...rows].sort((a, b) => {
    const left = a[column];
    const right = b[column];

    if (left === null && right !== null) return 1;
    if (right === null && left !== null) return -1;

    let comparison = 0;
    if (typeof left === 'number' && typeof right === 'number') comparison = left - right;
    if (typeof left === 'string' && typeof right === 'string') comparison = collator.compare(left, right);

    return order * comparison || collator.compare(a.name, b.name);
  });
}

export function selectTrashRange(
  rows: readonly TrashRow[],
  selected: ReadonlySet<string>,
  anchor: number,
  target: number,
  additive: boolean,
): Set<string> {
  const range = rows.slice(Math.min(anchor, target), Math.max(anchor, target) + 1);
  const result = new Set(additive ? selected : []);
  for (const row of range) result.add(row.id);
  return result;
}
