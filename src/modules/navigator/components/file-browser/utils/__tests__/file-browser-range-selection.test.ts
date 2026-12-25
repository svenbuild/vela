// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it } from 'vitest';
import { createFileEntry } from '@/test-support/dir-entries';
import {
  applyRangeSelection,
  getEntriesInInclusiveRange,
} from '../file-browser-range-selection';

describe('getEntriesInInclusiveRange', () => {
  const entries = [
    createFileEntry('/tmp/a'),
    createFileEntry('/tmp/b'),
    createFileEntry('/tmp/c'),
    createFileEntry('/tmp/d'),
    createFileEntry('/tmp/e'),
  ];

  it('returns the same slice when the range is selected backwards', () => {
    expect(getEntriesInInclusiveRange(entries, entries[3], entries[1]).map(entry => entry.path)).toEqual([
      '/tmp/b',
      '/tmp/c',
      '/tmp/d',
    ]);
  });

  it('returns a single entry when both ends are the same item', () => {
    expect(getEntriesInInclusiveRange(entries, entries[2], entries[2]).map(entry => entry.path)).toEqual([
      '/tmp/c',
    ]);
  });

  it('returns an empty list when either end is missing from the visual order', () => {
    expect(getEntriesInInclusiveRange(entries, entries[0], createFileEntry('/tmp/missing'))).toEqual([]);
    expect(getEntriesInInclusiveRange(entries, createFileEntry('/tmp/missing'), entries[0])).toEqual([]);
  });
});

describe('applyRangeSelection', () => {
  const firstRange = [
    createFileEntry('/tmp/a'),
    createFileEntry('/tmp/b'),
    createFileEntry('/tmp/c'),
  ];
  const secondRange = [
    createFileEntry('/tmp/e'),
    createFileEntry('/tmp/f'),
  ];

  it('keeps the original selection and appends a second range when additive', () => {
    expect(applyRangeSelection(firstRange, secondRange, true).map(entry => entry.path)).toEqual([
      '/tmp/a',
      '/tmp/b',
      '/tmp/c',
      '/tmp/e',
      '/tmp/f',
    ]);
  });

  it('does not duplicate entries that already belong to the original selection', () => {
    const overlappingRange = [
      createFileEntry('/tmp/c'),
      createFileEntry('/tmp/d'),
    ];

    expect(applyRangeSelection(firstRange, overlappingRange, true).map(entry => entry.path)).toEqual([
      '/tmp/a',
      '/tmp/b',
      '/tmp/c',
      '/tmp/d',
    ]);
  });
});
