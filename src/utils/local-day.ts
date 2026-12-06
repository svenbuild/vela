// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { shallowRef, type ShallowRef } from 'vue';

// Timers stop while the computer sleeps, so the day is checked at least this often.
const MAX_CHECK_DELAY_MS = 15 * 60 * 1000;

export function startOfLocalDay(time: number): number {
  const date = new Date(time);
  return new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
}

let localDayStart: ShallowRef<number> | null = null;

function scheduleDayCheck() {
  const now = new Date();
  const nextMidnight = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1).getTime();
  const delay = Math.min(nextMidnight - now.getTime() + 1000, MAX_CHECK_DELAY_MS);

  setTimeout(() => {
    const dayStart = startOfLocalDay(Date.now());

    if (localDayStart && localDayStart.value !== dayStart) {
      localDayStart.value = dayStart;
    }

    scheduleDayCheck();
  }, delay);
}

/**
 * Start of today in local time. Reactive: computeds that read it rerun when the day changes,
 * so date groups, keyboard navigation and range selection always use the same day.
 */
export function getLocalDayStart(): number {
  if (!localDayStart) {
    localDayStart = shallowRef(startOfLocalDay(Date.now()));
    scheduleDayCheck();
  }

  return localDayStart.value;
}
