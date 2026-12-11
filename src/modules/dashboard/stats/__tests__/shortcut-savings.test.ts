// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { describe, expect, it } from 'vitest';
import type { ShortcutUsage } from '@/types/lifetime-stats';
import {
  computeShortcutSavings,
  DEFAULT_POINTER_MS,
  getPointerCostMs,
  MAX_POINTER_MS,
  MIN_POINTER_MS,
} from '../shortcut-savings';

function usage(keyboard: number, pointer: number, pointerMs: number[] = []): ShortcutUsage {
  return {
    keyboard,
    pointer,
    palette: 0,
    pointerMs,
  };
}

describe('shortcut savings', () => {
  it('uses 1.5 s until five samples exist', () => {
    expect(getPointerCostMs({ copy: usage(1, 1, [900, 1000]) }, 'copy')).toBe(DEFAULT_POINTER_MS);
  });

  it('uses the median of its own samples', () => {
    expect(getPointerCostMs({ copy: usage(0, 5, [800, 900, 1000, 5000, 6000]) }, 'copy')).toBe(1000);
  });

  it('falls back to the median of all samples', () => {
    const shortcuts = {
      copy: usage(0, 3, [1000, 2000, 3000]),
      paste: usage(0, 3, [4000, 5000, 6000]),
      rename: usage(0, 0),
    };
    expect(getPointerCostMs(shortcuts, 'rename')).toBe(3500);
  });

  it('clamps the cost', () => {
    expect(getPointerCostMs({ copy: usage(0, 5, [50, 60, 70, 80, 90]) }, 'copy')).toBe(MIN_POINTER_MS);
    expect(getPointerCostMs({ copy: usage(0, 5, [1e6, 1e6, 1e6, 1e6, 1e6]) }, 'copy')).toBe(MAX_POINTER_MS);
  });

  it('adds keyboard savings and pointer chances of commands a pointer can reach', () => {
    const savings = computeShortcutSavings({
      copy: usage(10, 2),
      navigateDown: usage(500, 0),
      paste: usage(0, 4),
    }, id => id !== 'paste');
    expect(savings.savedMs).toBe(10 * DEFAULT_POINTER_MS);
    expect(savings.couldSaveMs).toBe(2 * DEFAULT_POINTER_MS);
    expect(savings.shortcuts.map(saving => saving.id)).toEqual(['copy', 'paste']);
  });
});
