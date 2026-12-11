// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { describe, expect, it } from 'vitest';
import { formatBadgeValue, formatDuration, formatWeekday, splitBytes } from '../format';

describe('stats format', () => {
  it('shows minutes below an hour and hours above', () => {
    expect(formatDuration(47 * 60_000, 'en')).toBe('47 min');
    expect(formatDuration(134 * 60_000, 'en')).toBe('2.2 hr');
    expect(formatDuration(-5, 'en')).toBe('0 min');
  });

  it('splits a size into number and unit', () => {
    expect(splitBytes(1.5 * 1024 ** 4)).toEqual({
      value: '1.5',
      unit: 'TB',
    });
  });

  it('formats badge values by their unit', () => {
    expect(formatBadgeValue('bytesCopied', 1024 ** 3, 'en')).toBe('1.0 GB');
    expect(formatBadgeValue('copySpeed', 100 * 1024 ** 2, 'en')).toBe('100 MB/s');
    expect(formatBadgeValue('timeSaved', 90, 'en')).toBe('1.5 hr');
    expect(formatBadgeValue('copyJobs', 1234.7, 'en')).toBe('1,234');
  });

  it('names the weekday with Sunday as 0', () => {
    expect(formatWeekday(0, 'en')).toBe('Sunday');
    expect(formatWeekday(2, 'en', 'short')).toBe('Tue');
  });
});
