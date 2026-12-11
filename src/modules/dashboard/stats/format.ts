// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { formatBytes } from '@/utils/format-bytes';
import { getBadgeUnit } from './badge-display';

export function formatCount(value: number, locale: string): string {
  return new Intl.NumberFormat(locale, { maximumFractionDigits: 0 }).format(value);
}

/** Minutes below an hour ("47 min"), hours with one decimal above ("2.2 hr"). */
export function formatDuration(ms: number, locale: string): string {
  const minutes = Math.max(0, ms) / 60_000;

  if (minutes < 60) {
    return new Intl.NumberFormat(locale, {
      style: 'unit',
      unit: 'minute',
      unitDisplay: 'short',
      maximumFractionDigits: 0,
    }).format(minutes);
  }

  return new Intl.NumberFormat(locale, {
    style: 'unit',
    unit: 'hour',
    unitDisplay: 'short',
    maximumFractionDigits: 1,
  }).format(minutes / 60);
}

export function formatSpeed(bytesPerSecond: number): string {
  return `${formatBytes(bytesPerSecond)}/s`;
}

/** "1.8 TB" as number and unit, for a big number with a small unit next to it. */
export function splitBytes(bytes: number): {
  value: string;
  unit: string;
} {
  const [value, unit] = formatBytes(bytes).split(' ');
  return {
    value,
    unit,
  };
}

export function formatBadgeValue(id: string, value: number, locale: string): string {
  switch (getBadgeUnit(id)) {
    case 'bytes':
      return formatBytes(value);
    case 'speed':
      return formatSpeed(value);
    case 'minutes':
      return formatDuration(value * 60_000, locale);
    default:
      return formatCount(Math.floor(value), locale);
  }
}

/** Weekday name; Sunday = 0 like Date.getDay(). */
export function formatWeekday(weekday: number, locale: string, style: 'long' | 'short' = 'long'): string {
  // 2023-01-01 was a Sunday.
  return new Date(2023, 0, 1 + weekday).toLocaleDateString(locale, { weekday: style });
}

export function formatHour(hour: number, locale: string, hour12?: boolean): string {
  return new Date(2023, 0, 1, hour).toLocaleTimeString(locale, {
    hour: '2-digit',
    minute: '2-digit',
    hour12,
  });
}
