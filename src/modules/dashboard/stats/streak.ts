// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

/** Local day as 'YYYY-MM-DD'. */
export function toDayKey(date: Date): string {
  const month = String(date.getMonth() + 1).padStart(2, '0');
  const day = String(date.getDate()).padStart(2, '0');
  return `${date.getFullYear()}-${month}-${day}`;
}

/** The local day before or after, also across DST changes (the date moves, not 24 hours). */
export function addDays(date: Date, days: number): Date {
  return new Date(date.getFullYear(), date.getMonth(), date.getDate() + days);
}

export function parseDayKey(key: string): Date {
  const [year, month, day] = key.split('-').map(Number);
  return new Date(year, month - 1, day);
}

function countDaysBack(days: Record<string, number>, from: Date): number {
  let count = 0;

  for (let date = from; (days[toDayKey(date)] ?? 0) > 0; date = addDays(date, -1)) {
    count++;
  }

  return count;
}

/** Current streak ends today, or yesterday while today has no activity yet. */
export function getStreaks(days: Record<string, number>, today = new Date()): {
  current: number;
  best: number;
} {
  const current = countDaysBack(days, today) || countDaysBack(days, addDays(today, -1));
  const activeKeys = Object.keys(days).filter(key => days[key] > 0).sort();
  let best = 0;
  let run = 0;
  let previous = '';

  for (const key of activeKeys) {
    run = previous && toDayKey(addDays(parseDayKey(previous), 1)) === key ? run + 1 : 1;
    best = Math.max(best, run);
    previous = key;
  }

  return {
    current,
    best,
  };
}
