// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import {
  LIFETIME_COUNTER_KEYS,
  type LifetimeCounters,
  type LifetimeRecords,
  type LifetimeStats,
  type ShortcutUsage,
  type YearStats,
} from '@/types/lifetime-stats';
import type { StorageAdapter } from './schema-utils';
import {
  getNumber,
  getString,
  isRecord,
  migrateStorageSchema,
} from './schema-utils';

export const LIFETIME_STATS_SCHEMA_VERSION_KEY = '__schemaVersion';
export const LIFETIME_STATS_SCHEMA_VERSION = 1;
export const SHORTCUT_POINTER_SAMPLES = 15;

export function createDefaultYearStats(): YearStats {
  return {
    counters: Object.fromEntries(LIFETIME_COUNTER_KEYS.map(key => [key, 0])) as LifetimeCounters,
    fileTypes: {},
    hours: Array.from({ length: 24 }, () => 0),
    weekdays: Array.from({ length: 7 }, () => 0),
    records: {
      fastestCopyBps: 0,
      biggestFileBytes: 0,
      biggestFileName: '',
      deepestDepth: 0,
      deepestPath: '',
      longestName: '',
      oldestFileAgeMs: 0,
      bestStreak: 0,
    },
    shortcuts: {},
  };
}

export function createDefaultLifetimeStats(now = Date.now()): LifetimeStats {
  return {
    __schemaVersion: LIFETIME_STATS_SCHEMA_VERSION,
    since: now,
    totals: createDefaultYearStats(),
    years: {},
    days: {},
    lastNightDay: '',
    lastEarlyDay: '',
    badges: {},
    wrappedShownYear: 0,
  };
}

function getCount(value: unknown): number {
  return Math.max(0, getNumber(value, 0));
}

function parseCountRecord(value: unknown): Record<string, number> {
  if (!isRecord(value)) {
    return {};
  }

  return Object.fromEntries(Object.entries(value).map(([key, count]) => [key, getCount(count)]));
}

function parseCountList(value: unknown, length: number): number[] {
  const list = Array.isArray(value) ? value : [];
  return Array.from({ length }, (_, index) => getCount(list[index]));
}

function parseShortcutUsage(value: unknown): ShortcutUsage {
  const usage = isRecord(value) ? value : {};
  const samples = Array.isArray(usage.pointerMs) ? usage.pointerMs : [];

  return {
    keyboard: getCount(usage.keyboard),
    pointer: getCount(usage.pointer),
    palette: getCount(usage.palette),
    pointerMs: samples.filter((sample): sample is number => getNumber(sample, -1) > 0).slice(-SHORTCUT_POINTER_SAMPLES),
  };
}

function parseYearStats(value: unknown): YearStats {
  const defaults = createDefaultYearStats();

  if (!isRecord(value)) {
    return defaults;
  }

  const counters = isRecord(value.counters) ? value.counters : {};
  const records = isRecord(value.records) ? value.records : {};
  const shortcuts = isRecord(value.shortcuts) ? value.shortcuts : {};
  const parsedRecords = Object.fromEntries(Object.entries(defaults.records).map(([key, fallback]) => [
    key,
    typeof fallback === 'string' ? getString(records[key], fallback) : getCount(records[key]),
  ])) as unknown as LifetimeRecords;

  return {
    counters: Object.fromEntries(LIFETIME_COUNTER_KEYS.map(key => [key, getCount(counters[key])])) as LifetimeCounters,
    fileTypes: parseCountRecord(value.fileTypes),
    hours: parseCountList(value.hours, 24),
    weekdays: parseCountList(value.weekdays, 7),
    records: parsedRecords,
    shortcuts: Object.fromEntries(Object.entries(shortcuts).map(([id, usage]) => [id, parseShortcutUsage(usage)])),
  };
}

function parseBadges(value: unknown): Record<string, number[]> {
  if (!isRecord(value)) {
    return {};
  }

  return Object.fromEntries(Object.entries(value).flatMap(([id, times]) => Array.isArray(times)
    ? [[id, times.filter((time): time is number => getNumber(time, -1) > 0)]]
    : []));
}

/** Stored values of the wrong type fall back to their defaults. */
export function parseLifetimeStats(record: Record<string, unknown> | null, now = Date.now()): LifetimeStats {
  const defaults = createDefaultLifetimeStats(now);

  if (!record) {
    return defaults;
  }

  const years = isRecord(record.years) ? record.years : {};

  return {
    __schemaVersion: LIFETIME_STATS_SCHEMA_VERSION,
    since: getNumber(record.since, defaults.since),
    totals: parseYearStats(record.totals),
    years: Object.fromEntries(Object.entries(years)
      .filter(([year]) => /^\d{4}$/.test(year))
      .map(([year, stats]) => [year, parseYearStats(stats)])),
    days: parseCountRecord(record.days),
    lastNightDay: getString(record.lastNightDay, ''),
    lastEarlyDay: getString(record.lastEarlyDay, ''),
    badges: parseBadges(record.badges),
    wrappedShownYear: getCount(record.wrappedShownYear),
  };
}

async function migrateLifetimeStatsStep(_storage: StorageAdapter, fromVersion: number, toVersion: number) {
  // Version 1 is the first one; a new file has nothing to move.
  if (fromVersion === 0 && toVersion === 1) {
    return;
  }
}

export async function migrateLifetimeStatsStorage(storage: StorageAdapter) {
  await migrateStorageSchema({
    storage,
    schemaVersionKey: LIFETIME_STATS_SCHEMA_VERSION_KEY,
    latestSchemaVersion: LIFETIME_STATS_SCHEMA_VERSION,
    migrateStep: migrateLifetimeStatsStep,
  });
}
