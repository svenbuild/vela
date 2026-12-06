// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import {
  afterEach, beforeEach, describe, expect, it, vi,
} from 'vitest';
import { computed } from 'vue';

const MINUTE = 60 * 1000;

async function loadLocalDay() {
  vi.resetModules();
  return import('../local-day');
}

describe('local day', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('uses the clock of the first call, not of the module load', async () => {
    vi.setSystemTime(new Date(2026, 2, 10, 23, 50));
    const { getLocalDayStart } = await loadLocalDay();

    vi.setSystemTime(new Date(2026, 2, 11, 0, 10));

    expect(getLocalDayStart()).toBe(new Date(2026, 2, 11).getTime());
  });

  it('catches up within 15 minutes when timers stopped during suspend', async () => {
    vi.setSystemTime(new Date(2026, 2, 10, 10));
    const { getLocalDayStart } = await loadLocalDay();
    expect(getLocalDayStart()).toBe(new Date(2026, 2, 10).getTime());

    vi.setSystemTime(new Date(2026, 2, 12, 9));
    vi.advanceTimersByTime(15 * MINUTE);

    expect(getLocalDayStart()).toBe(new Date(2026, 2, 12).getTime());
  });

  it('updates readers only when the day changes', async () => {
    vi.setSystemTime(new Date(2026, 2, 10, 22));
    const { getLocalDayStart } = await loadLocalDay();
    let runs = 0;
    const dayStart = computed(() => {
      runs++;
      return getLocalDayStart();
    });

    expect(dayStart.value).toBe(new Date(2026, 2, 10).getTime());
    vi.advanceTimersByTime(60 * MINUTE);
    expect(dayStart.value).toBe(new Date(2026, 2, 10).getTime());
    expect(runs).toBe(1);

    vi.advanceTimersByTime(90 * MINUTE);
    expect(dayStart.value).toBe(new Date(2026, 2, 11).getTime());
    expect(runs).toBe(2);
  });
});
