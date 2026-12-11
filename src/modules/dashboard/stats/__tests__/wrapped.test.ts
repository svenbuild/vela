// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { describe, expect, it } from 'vitest';
import { createDefaultLifetimeStats, createDefaultYearStats } from '@/stores/schemas/lifetime-stats';
import type { LifetimeStats } from '@/types/lifetime-stats';
import {
  buildWrapped,
  getOfferedWrappedYear,
  getWrappedYear,
  shouldAutoOpenWrapped,
} from '../wrapped';

function statsWithActiveDays(year: number, activeDays: number): LifetimeStats {
  const stats = createDefaultLifetimeStats(0);
  stats.years[year] = createDefaultYearStats();
  stats.years[year].counters.activeDays = activeDays;
  return stats;
}

describe('wrapped', () => {
  it('shows the running year in December and the past one until January 15', () => {
    expect(getWrappedYear(new Date(2026, 11, 1))).toBe(2026);
    expect(getWrappedYear(new Date(2026, 10, 30))).toBeNull();
    expect(getWrappedYear(new Date(2027, 0, 15, 23))).toBe(2026);
    expect(getWrappedYear(new Date(2027, 0, 16))).toBeNull();
  });

  it('opens once by itself when the year has 7 active days', () => {
    const now = new Date(2026, 11, 10);
    expect(shouldAutoOpenWrapped(statsWithActiveDays(2026, 6), now)).toBe(false);
    const stats = statsWithActiveDays(2026, 7);
    expect(shouldAutoOpenWrapped(stats, now)).toBe(true);
    stats.wrappedShownYear = 2026;
    expect(shouldAutoOpenWrapped(stats, now)).toBe(false);
    expect(shouldAutoOpenWrapped(stats, new Date(2026, 5, 1))).toBe(false);
  });

  it('offers last year after the Wrapped period', () => {
    const stats = statsWithActiveDays(2026, 20);
    expect(getOfferedWrappedYear(stats, new Date(2027, 3, 1))).toBe(2026);
    expect(getOfferedWrappedYear(stats, new Date(2028, 3, 1))).toBeNull();
  });

  it('builds the data of a year', () => {
    const stats = statsWithActiveDays(2026, 3);
    const year = stats.years[2026];
    year.counters.filesOpened = 12;
    year.fileTypes = {
      image: 9,
      pdf: 3,
    };
    year.weekdays[5] = 4;
    year.hours[22] = 7;
    stats.days = {
      '2025-12-31': 1,
      '2026-01-01': 1,
      '2026-01-02': 1,
      '2026-03-10': 1,
    };
    stats.badges = { undos: [new Date(2026, 4, 1).getTime()] };
    const wrapped = buildWrapped(stats, 2026, {
      frequentItems: [
        {
          path: '/old',
          openCount: 90,
          lastOpenedAt: new Date(2025, 1, 1).getTime(),
          isFile: false,
        },
        {
          path: '/file.txt',
          openCount: 50,
          lastOpenedAt: new Date(2026, 1, 1).getTime(),
          isFile: true,
        },
        {
          path: '/work',
          openCount: 20,
          lastOpenedAt: new Date(2026, 1, 1).getTime(),
          isFile: false,
        },
      ],
    });

    expect(wrapped).toMatchObject({
      year: 2026,
      activeDays: 3,
      bestStreak: 2,
      busiestWeekday: 5,
      busiestHour: 22,
      topFolder: {
        path: '/work',
        openCount: 20,
      },
      persona: { id: 'photographer' },
    });
    expect(wrapped.counters.filesOpened).toBe(12);
    expect(wrapped.topFileTypes.map(type => type.group)).toEqual(['image', 'pdf']);
    expect(wrapped.badges.map(badge => badge.id)).toEqual(['undos']);
  });

  it('keeps only the days of the year and finds the folder of the year in January after it', () => {
    const stats = statsWithActiveDays(2026, 2);
    stats.days = {
      '2025-12-31': 1,
      '2026-05-01': 2,
      '2027-01-02': 1,
    };
    const wrapped = buildWrapped(stats, 2026, {
      frequentItems: [{
        path: '/work',
        openCount: 40,
        lastOpenedAt: new Date(2027, 0, 5).getTime(),
        isFile: false,
      }],
    });

    expect(wrapped.days).toEqual({ '2026-05-01': 2 });
    expect(wrapped.topFolder?.path).toBe('/work');
  });

  it('counts "could save" only for commands with a key', () => {
    const stats = statsWithActiveDays(2026, 1);
    stats.years[2026].shortcuts.copy = {
      keyboard: 0,
      pointer: 10,
      palette: 0,
      pointerMs: [],
    };
    expect(buildWrapped(stats, 2026, { frequentItems: [] }, () => false).savings.couldSaveMs).toBe(0);
    expect(buildWrapped(stats, 2026, { frequentItems: [] }).savings.couldSaveMs).toBeGreaterThan(0);
  });

  it('builds an empty year without activity', () => {
    const wrapped = buildWrapped(createDefaultLifetimeStats(0), 2020, { frequentItems: [] });
    expect(wrapped.busiestHour).toBeNull();
    expect(wrapped.topFolder).toBeNull();
  });
});
