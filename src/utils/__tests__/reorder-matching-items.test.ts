// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it } from 'vitest';
import {
  applyDropResult,
  reorderMatchingItems,
} from '@/utils/reorder-matching-items';

describe('applyDropResult', () => {
  it('uses the spliced item when payload differs', () => {
    expect(applyDropResult(['a', 'b', 'c'], {
      removedIndex: 2,
      addedIndex: 0,
      payload: 'ignored',
    })).toEqual(['c', 'a', 'b']);
  });
});

describe('reorderMatchingItems', () => {
  it('reorders only matching items and leaves others in place', () => {
    const source = [
      { id: 'work-1' },
      { id: 'other' },
      { id: 'work-2' },
      { id: 'work-3' },
    ];
    const nextSubset = [
      { id: 'work-3' },
      { id: 'work-1' },
      { id: 'work-2' },
    ];

    expect(reorderMatchingItems(source, nextSubset, item => item.id)).toEqual([
      { id: 'work-3' },
      { id: 'other' },
      { id: 'work-1' },
      { id: 'work-2' },
    ]);
  });

  it('keeps empty-tag slots when reordering visible tags', () => {
    const tags = [
      { id: 'important' },
      { id: 'archive' },
      { id: 'work' },
      { id: 'personal' },
    ];
    const nextVisible = [
      { id: 'personal' },
      { id: 'important' },
      { id: 'work' },
    ];

    expect(reorderMatchingItems(tags, nextVisible, tag => tag.id)).toEqual([
      { id: 'personal' },
      { id: 'archive' },
      { id: 'important' },
      { id: 'work' },
    ]);
  });
});
