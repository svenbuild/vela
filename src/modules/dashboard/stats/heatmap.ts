// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { addDays, toDayKey } from './streak';

export const HEATMAP_WEEKS = 26;
const WEEK_MS = 7 * 24 * 60 * 60 * 1000;

export type HeatmapLevel = 0 | 1 | 2 | 3 | 4;

export interface HeatmapCell {
  date: string;
  count: number;
  level: HeatmapLevel;
  isToday: boolean;
  /** A future day, or a day before `firstDay`: not shown. */
  isOutside: boolean;
}

/** First day of the week of a locale, Sunday = 0; Monday when the browser does not know. */
export function getWeekStart(locale: string): number {
  try {
    const intlLocale = new Intl.Locale(locale) as Intl.Locale & {
      getWeekInfo?: () => { firstDay: number };
      weekInfo?: { firstDay: number };
    };
    const firstDay = intlLocale.getWeekInfo?.().firstDay ?? intlLocale.weekInfo?.firstDay ?? 1;
    return firstDay % 7;
  }
  catch {
    return 1;
  }
}

function getWeekStartDay(date: Date, weekStartsOn: number): Date {
  return addDays(date, -((date.getDay() - weekStartsOn + 7) % 7));
}

function quantile(sorted: number[], fraction: number): number {
  return sorted[Math.max(0, Math.ceil(fraction * sorted.length) - 1)];
}

/**
 * Weeks as columns of 7 days, oldest first; the last column holds today. Levels 1 to 4 split the
 * active days of the shown range into quarters, so the busiest quarter is level 4. With
 * `firstDay` the first column holds that day, and `weeks` is not used.
 */
export function buildHeatmap(
  days: Record<string, number>,
  today = new Date(),
  options: {
    weeks?: number;
    weekStartsOn?: number;
    firstDay?: Date;
  } = {},
): HeatmapCell[][] {
  const weekStartsOn = options.weekStartsOn ?? 1;
  const todayKey = toDayKey(today);
  const firstKey = options.firstDay ? toDayKey(options.firstDay) : '';
  const lastWeekStart = getWeekStartDay(today, weekStartsOn);
  const weeks = options.firstDay
    ? Math.max(1, Math.round((lastWeekStart.getTime() - getWeekStartDay(options.firstDay, weekStartsOn).getTime()) / WEEK_MS) + 1)
    : options.weeks ?? HEATMAP_WEEKS;
  const start = addDays(lastWeekStart, -7 * (weeks - 1));
  const columns = Array.from({ length: weeks }, (_, week) => Array.from({ length: 7 }, (_, weekday) => {
    const date = toDayKey(addDays(start, week * 7 + weekday));
    const isOutside = date > todayKey || date < firstKey;
    return {
      date,
      count: isOutside ? 0 : days[date] ?? 0,
      isOutside,
    };
  }));
  const activeCounts = columns.flat().map(cell => cell.count).filter(count => count > 0).sort((a, b) => a - b);
  const limits = [0.25, 0.5, 0.75].map(fraction => quantile(activeCounts, fraction));

  return columns.map(column => column.map(cell => ({
    ...cell,
    level: (cell.count > 0 ? 1 + limits.filter(limit => cell.count > limit).length : 0) as HeatmapLevel,
    isToday: cell.date === todayKey,
  })));
}
