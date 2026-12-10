// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import type { ShortcutId } from '@/types/user-settings';

export const LIFETIME_COUNTER_KEYS = [
  'bytesCopied',
  'bytesMoved',
  'copyJobs',
  'moveJobs',
  'itemsCopied',
  'itemsMoved',
  'itemsTrashed',
  'itemsDeleted',
  'trashEmptied',
  'archivesPacked',
  'archivesUnpacked',
  'foldersVisited',
  'filesOpened',
  'searches',
  'quickViews',
  'terminals',
  'lanShares',
  'lanBytes',
  'undos',
  'renames',
  'foldersCreated',
  'paletteOpens',
  'activeDays',
  /** Days with activity between 0:00 and 3:59. */
  'nightDays',
  /** Days with activity between 4:00 and 5:59. */
  'earlyDays',
  'newYearDays',
  'friday13Days',
] as const;

export type LifetimeCounterKey = typeof LIFETIME_COUNTER_KEYS[number];

export type LifetimeCounters = Record<LifetimeCounterKey, number>;

export interface LifetimeRecords {
  /** Only jobs of at least 2 s and 100 MB count. */
  fastestCopyBps: number;
  biggestFileBytes: number;
  biggestFileName: string;
  deepestDepth: number;
  deepestPath: string;
  longestName: string;
  /** Age of the oldest file opened, at the time it was opened. */
  oldestFileAgeMs: number;
  /** Lifetime only; a year's best streak comes from `days`. */
  bestStreak: number;
}

export type ShortcutSource = 'keyboard' | 'pointer' | 'palette';

export interface ShortcutUsage {
  keyboard: number;
  pointer: number;
  palette: number;
  /** Last pointer times from opening a menu to picking the action, newest last. */
  pointerMs: number[];
}

export interface YearStats {
  counters: LifetimeCounters;
  /** File type group (FILE_TYPE_EXTENSIONS keys and 'other') -> files opened. */
  fileTypes: Record<string, number>;
  hours: number[];
  /** Sunday = 0, like Date.getDay(). */
  weekdays: number[];
  records: LifetimeRecords;
  shortcuts: Record<string, ShortcutUsage>;
}

export interface LifetimeStats {
  __schemaVersion: number;
  /** First tracked time. */
  since: number;
  totals: YearStats;
  /** Keyed by the local year, like '2026'. */
  years: Record<string, YearStats>;
  /** Local day 'YYYY-MM-DD' -> recorded events. */
  days: Record<string, number>;
  lastNightDay: string;
  lastEarlyDay: string;
  /** Badge id -> unlock time per reached tier. */
  badges: Record<string, number[]>;
  wrappedShownYear: number;
}

export type LifetimeStatsEvent
  = | {
    kind: 'copyFinished';
    move: boolean;
    items: number;
    bytes: number;
    durationMs: number;
    biggestFileBytes: number;
    biggestFileName: string;
  }
  | {
    kind: 'deleted';
    trash: boolean;
    items: number;
    emptiedTrash?: boolean;
  }
  | {
    kind: 'archive';
    action: 'pack' | 'unpack';
  }
  | {
    kind: 'folderVisited';
    path: string;
  }
  | {
    kind: 'fileOpened';
    path: string;
    modifiedAt?: number;
  }
  | {
    kind: 'search' | 'quickView' | 'terminal' | 'lanShare' | 'undo' | 'rename' | 'folderCreated' | 'paletteOpen';
  }
  | {
    kind: 'lanBytes';
    bytes: number;
  }
  | {
    kind: 'shortcut';
    id: ShortcutId;
    source: ShortcutSource;
    pointerMs?: number;
  };
