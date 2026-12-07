// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { describe, expect, it } from 'vitest';
import {
  getSecondsLeft, getTransferPercent, getTransferWork, ITEM_COST_BYTES, updateTransferRate,
} from '@/utils/transfer-rate';

describe('transfer rate', () => {
  it('needs two samples for a speed and then smooths it', () => {
    const first = updateTransferRate(undefined, 0, 1000);
    expect(first.perSecond).toBeNull();

    const second = updateTransferRate(first, 100, 2000);
    expect(second.perSecond).toBe(100);

    const third = updateTransferRate(second, 400, 3000);
    expect(third.perSecond).toBeCloseTo(160);
  });

  it('estimates the time left from the smoothed speed', () => {
    expect(getSecondsLeft({
      done: 100,
      time: 0,
      perSecond: 50,
    }, 1100)).toBe(20);
    expect(getSecondsLeft({
      done: 100,
      time: 0,
      perSecond: null,
    }, 1100)).toBeUndefined();
  });

  it('counts items next to bytes, so one big file does not make the job look done', () => {
    // A move of one 2 GB file and 20,000 small files: the big file and 249 small ones are done.
    const bigFile = 2 * 1024 ** 3;
    const percent = getTransferPercent(getTransferWork({
      itemsDone: 250,
      itemsTotal: 20_001,
      bytesDone: bigFile + 249 * 1024,
      bytesTotal: bigFile + 20_000 * 1024,
    }));

    expect(percent).toBeGreaterThan(40);
    expect(percent).toBeLessThan(70);
    expect(getTransferPercent(getTransferWork({
      itemsDone: 1,
      itemsTotal: 4,
      bytesDone: 0,
      bytesTotal: 0,
    }))).toBe(25);
    expect(getTransferWork({
      itemsDone: 2,
      itemsTotal: 3,
      bytesDone: 10,
      bytesTotal: 20,
    })).toEqual({
      done: 10 + 2 * ITEM_COST_BYTES,
      total: 20 + 3 * ITEM_COST_BYTES,
    });
    expect(getTransferPercent({
      done: 0,
      total: 0,
    })).toBeUndefined();
  });
});
