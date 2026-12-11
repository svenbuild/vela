// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { describe, expect, it } from 'vitest';
import { addDays, getStreaks, toDayKey } from '../streak';

function daysOf(...keys: string[]): Record<string, number> {
  return Object.fromEntries(keys.map(key => [key, 1]));
}

describe('streak', () => {
  it('writes local day keys', () => {
    expect(toDayKey(new Date(2026, 0, 5, 23, 59))).toBe('2026-01-05');
  });

  it('counts the current streak up to today', () => {
    const today = new Date(2026, 11, 10, 12);
    expect(getStreaks(daysOf('2026-12-08', '2026-12-09', '2026-12-10'), today).current).toBe(3);
  });

  it('keeps the streak while today has no activity yet', () => {
    const today = new Date(2026, 11, 10, 8);
    expect(getStreaks(daysOf('2026-12-08', '2026-12-09'), today).current).toBe(2);
    expect(getStreaks(daysOf('2026-12-07', '2026-12-08'), today).current).toBe(0);
  });

  it('runs across month and year ends', () => {
    const today = new Date(2027, 0, 1, 9);
    const streaks = getStreaks(daysOf('2026-11-30', '2026-12-01', '2026-12-31', '2027-01-01'), today);
    expect(streaks).toEqual({
      current: 2,
      best: 2,
    });
  });

  it('runs across a DST change', () => {
    // Europe moves the clock on the last Sunday of March and October.
    const days = daysOf('2026-03-28', '2026-03-29', '2026-03-30', '2026-10-24', '2026-10-25', '2026-10-26', '2026-10-27');
    expect(getStreaks(days, new Date(2026, 9, 27, 10))).toEqual({
      current: 4,
      best: 4,
    });
    expect(toDayKey(addDays(new Date(2026, 2, 29), 1))).toBe('2026-03-30');
  });

  it('ignores days with zero activity', () => {
    expect(getStreaks({
      '2026-12-01': 1,
      '2026-12-02': 0,
      '2026-12-03': 2,
    }, new Date(2026, 11, 3)).best).toBe(1);
  });
});
