// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import type { FileTypeGroup } from '@/constants';
import { createDefaultYearStats } from '@/stores/schemas/lifetime-stats';
import type { LifetimeCounters, LifetimeStats } from '@/types/lifetime-stats';
import type { UserStats } from '@/types/user-stats';
import { getBadgesUnlockedIn } from './badges';
import { getPersona, getTopFileTypes, type Persona } from './persona';
import { computeShortcutSavings, type ShortcutSavings } from './shortcut-savings';
import { getStreaks } from './streak';

export const WRAPPED_MIN_ACTIVE_DAYS = 7;
/** Wrapped of the past year stays reachable until this day of January. */
const WRAPPED_LAST_JANUARY_DAY = 15;

export interface WrappedData {
  year: number;
  counters: LifetimeCounters;
  activeDays: number;
  /** Activity per day of that year only. */
  days: Record<string, number>;
  bestStreak: number;
  topFileTypes: Array<{
    group: FileTypeGroup;
    count: number;
  }>;
  /** Sunday = 0; null without activity. */
  busiestWeekday: number | null;
  busiestHour: number | null;
  badges: ReturnType<typeof getBadgesUnlockedIn>;
  /**
   * The folder opened most often of those still opened in that year or later; null when unknown.
   * `openCount` counts all years.
   */
  topFolder: {
    path: string;
    openCount: number;
  } | null;
  savings: ShortcutSavings;
  persona: Persona;
}

/** December shows the running year, January 1 to 15 the past one, other days none. */
export function getWrappedYear(now: Date): number | null {
  if (now.getMonth() === 11) {
    return now.getFullYear();
  }

  return now.getMonth() === 0 && now.getDate() <= WRAPPED_LAST_JANUARY_DAY ? now.getFullYear() - 1 : null;
}

export function getActiveDaysInYear(stats: LifetimeStats, year: number): number {
  return stats.years[year]?.counters.activeDays ?? 0;
}

export function hasWrapped(stats: LifetimeStats, year: number): boolean {
  return getActiveDaysInYear(stats, year) >= WRAPPED_MIN_ACTIVE_DAYS;
}

/** Opens once per year by itself, on the first start inside the Wrapped period. */
export function shouldAutoOpenWrapped(stats: LifetimeStats, now: Date): boolean {
  const year = getWrappedYear(now);
  return year !== null && stats.wrappedShownYear < year && hasWrapped(stats, year);
}

/** The year the Stats tab offers: the current Wrapped, else last year's when it has data. */
export function getOfferedWrappedYear(stats: LifetimeStats, now: Date): number | null {
  const year = getWrappedYear(now) ?? now.getFullYear() - 1;
  return hasWrapped(stats, year) ? year : null;
}

function indexOfMax(counts: number[]): number | null {
  const max = Math.max(...counts);
  return max > 0 ? counts.indexOf(max) : null;
}

/** `hasBinding` as in computeShortcutSavings, so "could save" matches the Stats tab. */
export function buildWrapped(
  stats: LifetimeStats,
  year: number,
  user: Pick<UserStats, 'frequentItems'>,
  hasBinding?: (id: string) => boolean,
): WrappedData {
  const yearStats = stats.years[year] ?? createDefaultYearStats();
  const yearPrefix = `${year}-`;
  const yearDays = Object.fromEntries(Object.entries(stats.days).filter(([day]) => day.startsWith(yearPrefix)));
  const topFolder = user.frequentItems
    .filter(item => !item.isFile && new Date(item.lastOpenedAt).getFullYear() >= year)
    .sort((a, b) => b.openCount - a.openCount)[0];

  return {
    year,
    counters: yearStats.counters,
    activeDays: yearStats.counters.activeDays,
    days: yearDays,
    bestStreak: getStreaks(yearDays, new Date(year, 11, 31)).best,
    topFileTypes: getTopFileTypes(yearStats),
    busiestWeekday: indexOfMax(yearStats.weekdays),
    busiestHour: indexOfMax(yearStats.hours),
    badges: getBadgesUnlockedIn(stats, year),
    topFolder: topFolder
      ? {
          path: topFolder.path,
          openCount: topFolder.openCount,
        }
      : null,
    savings: computeShortcutSavings(yearStats.shortcuts, hasBinding),
    persona: getPersona(yearStats),
  };
}
