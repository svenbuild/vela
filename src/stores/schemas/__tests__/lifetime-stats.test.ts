// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { describe, expect, it } from 'vitest';
import {
  createDefaultLifetimeStats,
  migrateLifetimeStatsStorage,
  parseLifetimeStats,
} from '../lifetime-stats';

describe('lifetime stats schema', () => {
  it('gives defaults without a file', () => {
    expect(parseLifetimeStats(null, 5)).toEqual(createDefaultLifetimeStats(5));
  });

  it('replaces invalid values with defaults', () => {
    const stats = parseLifetimeStats({
      since: 'yesterday',
      totals: {
        counters: {
          copyJobs: 4,
          undos: -2,
          renames: 'many',
        },
        hours: [1, 'x', 3],
        records: {
          biggestFileName: 7,
          deepestDepth: 12,
        },
        shortcuts: {
          copy: {
            keyboard: 3,
            pointerMs: [500, 'slow', -1, ...Array.from({ length: 20 }, () => 900)],
          },
        },
      },
      years: {
        2026: { counters: { searches: 2 } },
        bogus: {},
      },
      days: {
        '2026-12-10': 4,
        '2026-12-11': null,
      },
      badges: {
        undos: [100, 'x'],
        broken: 3,
      },
      wrappedShownYear: '2026',
    }, 9);

    expect(stats.since).toBe(9);
    expect(stats.totals.counters).toMatchObject({
      copyJobs: 4,
      undos: 0,
      renames: 0,
      bytesCopied: 0,
    });
    expect(stats.totals.hours).toHaveLength(24);
    expect(stats.totals.hours.slice(0, 3)).toEqual([1, 0, 3]);
    expect(stats.totals.weekdays).toEqual([0, 0, 0, 0, 0, 0, 0]);
    expect(stats.totals.records.biggestFileName).toBe('');
    expect(stats.totals.records.deepestDepth).toBe(12);
    expect(stats.totals.shortcuts.copy).toMatchObject({
      keyboard: 3,
      pointer: 0,
    });
    expect(stats.totals.shortcuts.copy.pointerMs).toHaveLength(15);
    expect(Object.keys(stats.years)).toEqual(['2026']);
    expect(stats.years[2026].counters.searches).toBe(2);
    expect(stats.days).toEqual({
      '2026-12-10': 4,
      '2026-12-11': 0,
    });
    expect(stats.badges).toEqual({ undos: [100] });
    expect(stats.wrappedShownYear).toBe(0);
  });

  it('writes the schema version to a new file', async () => {
    const values = new Map<string, unknown>();
    await migrateLifetimeStatsStorage({
      get: async <T>(key: string) => values.get(key) as T | undefined,
      set: async (key, value) => {
        values.set(key, value);
      },
      save: async () => {},
    });
    expect(values.get('__schemaVersion')).toBe(1);
  });
});
