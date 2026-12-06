// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { shallowRef } from 'vue';

export function startOfLocalDay(time: number): number {
  const date = new Date(time);
  return new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
}

const localDayStart = shallowRef(startOfLocalDay(Date.now()));
let midnightTimer: ReturnType<typeof setTimeout> | null = null;

function scheduleNextDay() {
  const now = new Date();
  const nextMidnight = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1).getTime();

  midnightTimer = setTimeout(() => {
    localDayStart.value = startOfLocalDay(Date.now());
    scheduleNextDay();
  }, nextMidnight - now.getTime() + 1000);
}

/**
 * Start of today in local time. Reactive: computeds that read it rerun after midnight,
 * so date groups, keyboard navigation and range selection always use the same day.
 */
export function getLocalDayStart(): number {
  if (!midnightTimer) {
    scheduleNextDay();
  }

  return localDayStart.value;
}
