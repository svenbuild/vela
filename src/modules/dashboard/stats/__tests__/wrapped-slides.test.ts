// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { describe, expect, it } from 'vitest';
import { createDefaultLifetimeStats, createDefaultYearStats } from '@/stores/schemas/lifetime-stats';
import { buildWrapped } from '../wrapped';
import { getWrappedSlides, WRAPPED_SLIDES } from '../wrapped-slides';

describe('wrapped slides', () => {
  it('shows only the intro and the persona for an empty year', () => {
    const data = buildWrapped(createDefaultLifetimeStats(0), 2026, { frequentItems: [] });
    expect(getWrappedSlides(data)).toEqual(['intro', 'persona']);
  });

  it('shows every slide in order when all data is there', () => {
    const stats = createDefaultLifetimeStats(0);
    const year = createDefaultYearStats();
    stats.years[2026] = year;
    Object.assign(year.counters, {
      bytesMoved: 1,
      activeDays: 7,
      filesOpened: 3,
      undos: 1,
    });
    year.shortcuts.copy = {
      keyboard: 40,
      pointer: 0,
      palette: 0,
      pointerMs: [],
    };
    stats.badges = { undos: [new Date(2026, 4, 1).getTime()] };
    const data = buildWrapped(stats, 2026, {
      frequentItems: [{
        path: '/work',
        openCount: 4,
        lastOpenedAt: new Date(2026, 1, 1).getTime(),
        isFile: false,
      }],
    });

    expect(getWrappedSlides(data)).toEqual([...WRAPPED_SLIDES]);
  });

  it('leaves out the shortcuts slide when the keyboard saved less than a minute', () => {
    const stats = createDefaultLifetimeStats(0);
    const year = createDefaultYearStats();
    stats.years[2026] = year;
    year.shortcuts.copy = {
      keyboard: 1,
      pointer: 50,
      palette: 0,
      pointerMs: [],
    };
    const data = buildWrapped(stats, 2026, { frequentItems: [] });
    expect(data.savings.couldSaveMs).toBeGreaterThan(0);
    expect(getWrappedSlides(data)).not.toContain('shortcuts');
  });
});
