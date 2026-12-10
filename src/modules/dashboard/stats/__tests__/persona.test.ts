// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { describe, expect, it } from 'vitest';
import { createDefaultYearStats } from '@/stores/schemas/lifetime-stats';
import { getPersona, getTopFileTypes } from '../persona';

describe('persona', () => {
  it('is an explorer without opened files', () => {
    expect(getPersona(createDefaultYearStats())).toEqual({
      id: 'explorer',
      group: null,
      time: null,
    });
  });

  it('follows the most opened file type outside "other"', () => {
    const stats = createDefaultYearStats();
    stats.fileTypes = {
      other: 50,
      code: 20,
      image: 10,
    };
    expect(getPersona(stats)).toMatchObject({
      id: 'developer',
      group: 'code',
    });
    expect(getTopFileTypes(stats, 2).map(type => type.group)).toEqual(['other', 'code']);
  });

  it('adds the night owl or early bird time', () => {
    const stats = createDefaultYearStats();
    stats.hours[1] = 30;
    stats.hours[14] = 70;
    expect(getPersona(stats).time).toBe('nightOwl');
    stats.hours[1] = 0;
    stats.hours[6] = 40;
    expect(getPersona(stats).time).toBe('earlyBird');
    stats.hours[6] = 5;
    expect(getPersona(stats).time).toBeNull();
  });
});
