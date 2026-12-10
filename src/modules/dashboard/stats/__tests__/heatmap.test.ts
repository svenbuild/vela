// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { describe, expect, it } from 'vitest';
import { buildHeatmap, getWeekStart } from '../heatmap';

describe('heatmap', () => {
  const today = new Date(2026, 11, 10, 12); // Thursday

  it('has 26 weeks of 7 days with today in the last week', () => {
    const grid = buildHeatmap({}, today);
    expect(grid).toHaveLength(26);
    expect(grid.every(week => week.length === 7)).toBe(true);
    expect(grid[25][0].date).toBe('2026-12-07');
    expect(grid[25][3]).toMatchObject({
      date: '2026-12-10',
      isToday: true,
    });
    expect(grid[25][4].isOutside).toBe(true);
  });

  it('starts weeks on Sunday when asked', () => {
    expect(buildHeatmap({}, today, { weekStartsOn: 0 })[25][0].date).toBe('2026-12-06');
  });

  it('splits active days into four levels', () => {
    const grid = buildHeatmap({
      '2026-12-07': 1,
      '2026-12-08': 2,
      '2026-12-09': 3,
      '2026-12-10': 4,
    }, today);
    expect(grid[25].slice(0, 4).map(cell => cell.level)).toEqual([1, 2, 3, 4]);
    expect(grid[24][0].level).toBe(0);
  });

  it('ignores future days', () => {
    expect(buildHeatmap({ '2026-12-12': 5 }, today)[25][5].count).toBe(0);
  });

  it('starts at the week of the first day and hides the days before it', () => {
    const grid = buildHeatmap({
      '2025-12-31': 3,
      '2026-01-01': 1,
    }, new Date(2026, 11, 31), { firstDay: new Date(2026, 0, 1) });
    expect(grid[0][0]).toMatchObject({
      date: '2025-12-29',
      count: 0,
      isOutside: true,
    });
    expect(grid[0][3]).toMatchObject({
      date: '2026-01-01',
      count: 1,
      isOutside: false,
    });
    expect(grid.at(-1)!.some(cell => cell.isToday)).toBe(true);
    expect(grid).toHaveLength(53);
  });

  it('reads the week start of a locale', () => {
    expect([0, 1]).toContain(getWeekStart('en-US'));
    expect(getWeekStart('not a locale')).toBe(1);
  });
});
