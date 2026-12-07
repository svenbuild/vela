// SPDX-License-Identifier: GPL-3.0-or-later

import { describe, expect, it } from 'vitest';
import { selectTrashRange, sortTrashRows, type TrashRow } from '../trash-rows';

const collator = new Intl.Collator('en', { numeric: true });
const rows: TrashRow[] = [
  {
    id: 'first',
    name: 'Photo 10.png',
    originalPath: '/photos/Photo 10.png',
    location: '/photos',
    size: 20,
    deletionDate: 100,
    itemCount: null,
    isDir: false,
    extension: 'png',
    itemType: 'PNG image',
  },
  {
    id: 'second',
    name: 'Photo 2.png',
    originalPath: '/archive/Photo 2.png',
    location: '/archive',
    size: 300,
    deletionDate: 50,
    itemCount: null,
    isDir: false,
    extension: 'png',
    itemType: 'PNG image',
  },
  {
    id: 'third',
    name: 'Reference',
    originalPath: null,
    location: null,
    size: null,
    deletionDate: null,
    itemCount: 1,
    isDir: true,
    extension: '',
    itemType: 'Folder',
  },
];

describe('Trash rows', () => {
  it('sorts all columns by the displayed text or raw number', () => {
    expect(sortTrashRows(rows, 'name', 'asc', collator).map(row => row.id)).toEqual(['second', 'first', 'third']);
    expect(sortTrashRows(rows, 'location', 'asc', collator).map(row => row.id)).toEqual(['second', 'first', 'third']);
    expect(sortTrashRows(rows, 'deletionDate', 'desc', collator).map(row => row.id)).toEqual(['first', 'second', 'third']);
    expect(sortTrashRows(rows, 'size', 'desc', collator).map(row => row.id)).toEqual(['second', 'first', 'third']);
    expect(sortTrashRows(rows, 'itemType', 'asc', collator).map(row => row.id)).toEqual(['third', 'second', 'first']);
    expect(rows.map(row => row.id)).toEqual(['first', 'second', 'third']);
  });

  it('keeps unavailable metadata at the end in either direction', () => {
    expect(sortTrashRows(rows, 'size', 'asc', collator).map(row => row.id)).toEqual(['first', 'second', 'third']);
    expect(sortTrashRows(rows, 'location', 'desc', collator).map(row => row.id)).toEqual(['first', 'second', 'third']);
  });

  it('selects a range in displayed order and distinguishes entries with the same original path', () => {
    const copies = [rows[0], rows[1], {
      ...rows[0],
      id: 'another-copy',
    }, rows[2]];
    const selected = new Set(['third']);

    expect(selectTrashRange(copies, selected, 2, 0, false)).toEqual(new Set(['first', 'second', 'another-copy']));
    expect(selectTrashRange(copies, selected, 0, 2, true)).toEqual(new Set(['first', 'second', 'another-copy', 'third']));
  });
});
