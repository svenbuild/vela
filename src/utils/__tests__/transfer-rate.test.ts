// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { describe, expect, it } from 'vitest';
import { getSecondsLeft, getTransferPercent, updateTransferRate } from '@/utils/transfer-rate';

describe('transfer rate', () => {
  it('needs two samples for a speed and then smooths it', () => {
    const first = updateTransferRate(undefined, 0, 1000);
    expect(first.bytesPerSecond).toBeNull();

    const second = updateTransferRate(first, 100, 2000);
    expect(second.bytesPerSecond).toBe(100);

    const third = updateTransferRate(second, 400, 3000);
    expect(third.bytesPerSecond).toBeCloseTo(160);
  });

  it('estimates the time left from the smoothed speed', () => {
    expect(getSecondsLeft({
      bytes: 100,
      time: 0,
      bytesPerSecond: 50,
    }, 1100)).toBe(20);
    expect(getSecondsLeft({
      bytes: 100,
      time: 0,
      bytesPerSecond: null,
    }, 1100)).toBeUndefined();
  });

  it('measures progress by bytes, or by items when nothing is copied byte by byte', () => {
    expect(getTransferPercent({
      itemsDone: 1,
      itemsTotal: 4,
      bytesDone: 750,
      bytesTotal: 1000,
    })).toBe(75);
    expect(getTransferPercent({
      itemsDone: 1,
      itemsTotal: 4,
      bytesDone: 0,
      bytesTotal: 0,
    })).toBe(25);
    expect(getTransferPercent({
      itemsDone: 0,
      itemsTotal: 0,
      bytesDone: 0,
      bytesTotal: 0,
    })).toBeUndefined();
  });
});
