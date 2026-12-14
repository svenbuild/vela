// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { describe, expect, it } from 'vitest';
import type { CompareEntry, CompareSide, CompareStatus } from '../api';
import {
  canCopy,
  canSelect,
  canSelectInBulk,
  countByFilter,
  isSingleSideFolder,
  matchesFilter,
  pickCompareRoots,
  sortCompareEntries,
} from '../compare-rows';

function side(overrides: Partial<CompareSide> = {}): CompareSide {
  return {
    path: '/root/item',
    isDir: false,
    isLink: false,
    size: 1,
    modifiedMs: 1000,
    ...overrides,
  };
}

function entry(
  status: CompareStatus,
  left: CompareSide | null = side(),
  right: CompareSide | null = side(),
  relativePath = 'item',
): CompareEntry {
  return {
    relativePath,
    left,
    right,
    status,
  };
}

describe('canCopy', () => {
  it('copies an entry on one side only to the other side, never back', () => {
    const leftOnly = entry('leftOnly', side(), null);
    const rightOnly = entry('rightOnly', null, side());

    expect(canCopy(leftOnly, 'leftToRight')).toBe(true);
    expect(canCopy(leftOnly, 'rightToLeft')).toBe(false);
    expect(canCopy(rightOnly, 'rightToLeft')).toBe(true);
    expect(canCopy(rightOnly, 'leftToRight')).toBe(false);
  });

  it.each(['leftNewer', 'rightNewer', 'different'] as const)('copies a %s file in both directions', (status) => {
    expect(canCopy(entry(status), 'leftToRight')).toBe(true);
    expect(canCopy(entry(status), 'rightToLeft')).toBe(true);
  });

  it.each(['equal', 'conflict', 'error'] as const)('never copies a %s entry', (status) => {
    expect(canSelect(entry(status))).toBe(false);
  });

  it('never copies a link or onto a link', () => {
    const link = side({ isLink: true });

    expect(canSelect(entry('leftOnly', link, null))).toBe(false);
    expect(canSelect(entry('different', link, link))).toBe(false);
    expect(canCopy(entry('different', side(), link), 'leftToRight')).toBe(false);
    expect(canCopy(entry('different', side(), link), 'rightToLeft')).toBe(false);
  });

  it('never copies a file over a folder', () => {
    expect(canSelect(entry('different', side(), side({ isDir: true })))).toBe(false);
  });
});

describe('individual folders', () => {
  const folder = entry('rightOnly', null, side({ isDir: true }));

  it('can be selected, but not by a range or select all', () => {
    expect(isSingleSideFolder(folder)).toBe(true);
    expect(canSelect(folder)).toBe(true);
    expect(canSelectInBulk(folder)).toBe(false);
  });

  it('are no label for files or for folders that cannot be copied', () => {
    expect(isSingleSideFolder(entry('leftOnly', side(), null))).toBe(false);
    expect(isSingleSideFolder(entry('conflict', side({ isDir: true }), side()))).toBe(false);
    expect(canSelectInBulk(entry('leftOnly', side(), null))).toBe(true);
  });
});

describe('filters', () => {
  const entries = (['leftOnly', 'rightOnly', 'leftNewer', 'rightNewer', 'different', 'equal', 'conflict', 'error'] as const)
    .map(status => entry(status));

  it('counts every filter over the same entries', () => {
    expect(countByFilter(entries)).toEqual({
      differences: 7,
      all: 8,
      leftOnly: 1,
      rightOnly: 1,
      changed: 3,
      problems: 2,
    });
  });

  it('keeps equal entries out of the differences', () => {
    expect(matchesFilter(entry('equal'), 'differences')).toBe(false);
    expect(matchesFilter(entry('equal'), 'all')).toBe(true);
    expect(matchesFilter(entry('error'), 'differences')).toBe(true);
  });
});

describe('sortCompareEntries', () => {
  it('sorts folder by folder in natural order and keeps a folder before its contents', () => {
    const paths = ['b.txt', 'a/file10.txt', 'a b.txt', 'a/file2.txt', 'a', 'a/sub/x.txt'];
    const sorted = sortCompareEntries(paths.map(path => entry('different', side(), side(), path)));

    expect(sorted.map(item => item.relativePath)).toEqual([
      'a',
      'a/file2.txt',
      'a/file10.txt',
      'a/sub/x.txt',
      'a b.txt',
      'b.txt',
    ]);
  });
});

describe('pickCompareRoots', () => {
  it('fills only the left side with one pane', () => {
    expect(pickCompareRoots(['/one'], 0)).toEqual({
      left: '/one',
      right: '',
    });
  });

  it('takes the focused pane and its neighbour in pane order', () => {
    expect(pickCompareRoots(['/one', '/two'], 1)).toEqual({
      left: '/one',
      right: '/two',
    });
    expect(pickCompareRoots(['/one', '/two', '/three'], 1)).toEqual({
      left: '/two',
      right: '/three',
    });
    expect(pickCompareRoots(['/one', '/two', '/three'], 2)).toEqual({
      left: '/two',
      right: '/three',
    });
  });

  it('leaves both sides empty without a pane', () => {
    expect(pickCompareRoots([], -1)).toEqual({
      left: '',
      right: '',
    });
  });
});
