// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { defineStore } from 'pinia';
import { invoke } from '@tauri-apps/api/core';
import { LazyStore } from '@tauri-apps/plugin-store';
import { useDebounceFn } from '@vueuse/core';
import { ref, toRaw, watch } from 'vue';
import { evaluateBadges, type BadgeState } from '@/modules/dashboard/stats/badges';
import { getStreaks, toDayKey } from '@/modules/dashboard/stats/streak';
import {
  createDefaultLifetimeStats,
  createDefaultYearStats,
  migrateLifetimeStatsStorage,
  parseLifetimeStats,
  SHORTCUT_POINTER_SAMPLES,
} from '@/stores/schemas/lifetime-stats';
import { useLanShareStore } from '@/stores/runtime/lan-share';
import { getStartupStorageFile, isStartupStorageFileUnreadable } from './utils/startup-storage-bootstrap';
import { useUserPathsStore } from './user-paths';
import { useUserSettingsStore } from './user-settings';
import { useUserStatsStore } from './user-stats';
import type {
  LifetimeCounterKey,
  LifetimeRecords,
  LifetimeStats,
  LifetimeStatsEvent,
  YearStats,
} from '@/types/lifetime-stats';
import { getFileTypeGroup } from '@/utils/file-type-group';
import { getPathLeafName, getPathSegments } from '@/utils/normalize-path';
import { getPathOrUrlExtension } from '@/utils/remote-file';
import { isSecondaryWebviewWindow } from '@/utils/main-webview-window';

export const LIFETIME_STATS_SAVE_DEBOUNCE_MS = 2000;
export const LIFETIME_STATS_SAVE_MAX_WAIT_MS = 10_000;
export const LIFETIME_STATS_DAYS_KEPT = 800;
export const LAN_BYTES_POLL_MS = 60_000;
const FASTEST_COPY_MIN_MS = 2000;
const FASTEST_COPY_MIN_BYTES = 100 * 1024 ** 2;

const SIMPLE_EVENT_COUNTERS = {
  search: 'searches',
  quickView: 'quickViews',
  terminal: 'terminals',
  lanShare: 'lanShares',
  undo: 'undos',
  rename: 'renames',
  folderCreated: 'foldersCreated',
  paletteOpen: 'paletteOpens',
} as const satisfies Record<string, LifetimeCounterKey>;

function addCount(targets: YearStats[], key: LifetimeCounterKey, amount = 1) {
  for (const target of targets) {
    target.counters[key] += amount;
  }
}

function updateRecords(targets: YearStats[], update: (records: LifetimeRecords) => void) {
  for (const target of targets) {
    update(target.records);
  }
}

function recordName(targets: YearStats[], path: string) {
  const name = getPathLeafName(path);
  updateRecords(targets, (records) => {
    if (name.length > records.longestName.length) {
      records.longestName = name;
    }
  });
}

function pruneDays(days: Record<string, number>) {
  const keys = Object.keys(days);

  if (keys.length > LIFETIME_STATS_DAYS_KEPT) {
    for (const key of keys.sort().slice(0, keys.length - LIFETIME_STATS_DAYS_KEPT)) {
      delete days[key];
    }
  }
}

function countActivity(stats: LifetimeStats, targets: YearStats[], at: Date) {
  const day = toDayKey(at);
  const hour = at.getHours();
  const isNewDay = !stats.days[day];
  stats.days[day] = (stats.days[day] ?? 0) + 1;

  for (const target of targets) {
    target.hours[hour]++;
    target.weekdays[at.getDay()]++;
  }

  if (isNewDay) {
    addCount(targets, 'activeDays');
    pruneDays(stats.days);
    stats.totals.records.bestStreak = Math.max(stats.totals.records.bestStreak, getStreaks(stats.days, at).current);

    if (at.getMonth() === 0 && at.getDate() === 1) addCount(targets, 'newYearDays');
    if (at.getDate() === 13 && at.getDay() === 5) addCount(targets, 'friday13Days');
  }

  if (hour < 4 && stats.lastNightDay !== day) {
    stats.lastNightDay = day;
    addCount(targets, 'nightDays');
  }
  else if (hour >= 4 && hour < 6 && stats.lastEarlyDay !== day) {
    stats.lastEarlyDay = day;
    addCount(targets, 'earlyDays');
  }
}

/** Adds one event to the lifetime totals and to the year, day and hour of `at`. */
export function applyLifetimeEvent(stats: LifetimeStats, event: LifetimeStatsEvent, at: Date) {
  const year = String(at.getFullYear());
  stats.years[year] ??= createDefaultYearStats();
  const targets = [stats.totals, stats.years[year]];

  // Bytes of a share come in by polling, not by an action of the user.
  if (event.kind !== 'lanBytes') {
    countActivity(stats, targets, at);
  }

  switch (event.kind) {
    case 'copyFinished': {
      addCount(targets, event.move ? 'moveJobs' : 'copyJobs');
      addCount(targets, event.move ? 'itemsMoved' : 'itemsCopied', event.items);
      addCount(targets, event.move ? 'bytesMoved' : 'bytesCopied', event.bytes);
      const isLongCopy = event.durationMs >= FASTEST_COPY_MIN_MS && event.bytes >= FASTEST_COPY_MIN_BYTES;
      const bytesPerSecond = isLongCopy ? event.bytes * 1000 / event.durationMs : 0;
      updateRecords(targets, (records) => {
        records.fastestCopyBps = Math.max(records.fastestCopyBps, bytesPerSecond);

        if (event.biggestFileBytes > records.biggestFileBytes) {
          records.biggestFileBytes = event.biggestFileBytes;
          records.biggestFileName = event.biggestFileName;
        }
      });
      break;
    }

    case 'deleted':
      addCount(targets, event.trash ? 'itemsTrashed' : 'itemsDeleted', event.items);

      if (event.emptiedTrash) addCount(targets, 'trashEmptied');
      break;
    case 'archive':
      addCount(targets, event.action === 'pack' ? 'archivesPacked' : 'archivesUnpacked');
      break;

    case 'folderVisited': {
      addCount(targets, 'foldersVisited');
      const depth = getPathSegments(event.path).length;
      updateRecords(targets, (records) => {
        if (depth > records.deepestDepth) {
          records.deepestDepth = depth;
          records.deepestPath = event.path;
        }
      });
      recordName(targets, event.path);
      break;
    }

    case 'fileOpened': {
      addCount(targets, 'filesOpened');
      const group = getFileTypeGroup({
        isDirectory: false,
        extension: getPathOrUrlExtension(event.path),
      });
      const ageMs = event.modifiedAt ? at.getTime() - event.modifiedAt : 0;
      targets.forEach(target => target.fileTypes[group] = (target.fileTypes[group] ?? 0) + 1);
      updateRecords(targets, (records) => {
        records.oldestFileAgeMs = Math.max(records.oldestFileAgeMs, ageMs);
      });
      recordName(targets, event.path);
      break;
    }

    case 'lanBytes':
      addCount(targets, 'lanBytes', event.bytes);
      break;
    case 'shortcut':
      for (const target of targets) {
        const usage = target.shortcuts[event.id] ??= {
          keyboard: 0,
          pointer: 0,
          palette: 0,
          pointerMs: [],
        };
        usage[event.source]++;

        if (event.pointerMs) {
          usage.pointerMs = [...usage.pointerMs, event.pointerMs].slice(-SHORTCUT_POINTER_SAMPLES);
        }
      }

      break;
    default:
      addCount(targets, SIMPLE_EVENT_COUNTERS[event.kind]);
  }
}

export const useLifetimeStatsStore = defineStore('lifetimeStats', () => {
  const userPathsStore = useUserPathsStore();
  const userSettingsStore = useUserSettingsStore();
  const stats = ref<LifetimeStats>(createDefaultLifetimeStats());
  const isLoaded = ref(false);
  let storage: LazyStore | null = null;
  let initPromise: Promise<void> | null = null;
  // Changes are counted, so a change made while a save runs or a failed save keeps them unsaved.
  let changeCount = 0;
  let savedChangeCount = 0;
  let saveQueue = Promise.resolve();
  let pendingEvents: Array<{
    event: LifetimeStatsEvent;
    at: number;
  }> = [];
  let lastLanBytesSent = 0;
  let lanPollTimer: ReturnType<typeof setInterval> | undefined;

  const debouncedSave = useDebounceFn(save, LIFETIME_STATS_SAVE_DEBOUNCE_MS, {
    maxWait: LIFETIME_STATS_SAVE_MAX_WAIT_MS,
  });

  function hasUnsavedChanges() {
    return changeCount !== savedChangeCount;
  }

  function markChanged() {
    changeCount++;
    void debouncedSave();
  }

  /** Use recordLifetimeStat in actions; it records only in the main window. */
  function record(event: LifetimeStatsEvent, at = Date.now()) {
    if (!userSettingsStore.userSettings.stats.trackLifetime) {
      return;
    }

    if (!isLoaded.value) {
      pendingEvents.push({
        event,
        at,
      });
      return;
    }

    applyLifetimeEvent(stats.value, event, new Date(at));
    markChanged();
  }

  function updateBadgeUnlocks(): {
    states: BadgeState[];
    changed: boolean;
  } {
    const states = evaluateBadges({
      stats: stats.value,
      user: useUserStatsStore().userStats,
    });
    const now = Date.now();
    let changed = false;

    for (const state of states) {
      const times = stats.value.badges[state.badge.id] ?? [];

      if (times.length < state.tier) {
        stats.value.badges[state.badge.id] = [...times, ...Array<number>(state.tier - times.length).fill(now)];
        changed = true;
      }
    }

    return {
      states,
      changed,
    };
  }

  /** Badge states for the dashboard; new tiers get their unlock time. */
  function syncBadges(): BadgeState[] {
    const { states, changed } = updateBadgeUnlocks();

    if (changed) {
      markChanged();
    }

    return states;
  }

  /** Saves run one after another, so an older save never writes over a newer one. */
  function save(): Promise<void> {
    saveQueue = saveQueue.then(writeFile);
    return saveQueue;
  }

  async function writeFile() {
    if (!storage) {
      return;
    }

    const savingChangeCount = changeCount;

    try {
      updateBadgeUnlocks();

      for (const [key, value] of Object.entries(toRaw(stats.value))) {
        await storage.set(key, value);
      }

      await storage.save();
      savedChangeCount = savingChangeCount;
    }
    catch (error) {
      console.error('Failed to save lifetime stats:', error);
    }
  }

  /**
   * Adds the bytes LAN shares sent since the last look. Bytes sent while tracking is off are
   * passed over, and an older answer that arrives late adds nothing. Without `countBytes` it only
   * moves the marker.
   */
  async function syncLanBytes(countBytes = true) {
    try {
      const sent = await invoke<number>('get_lan_share_bytes_sent');

      if (sent > lastLanBytesSent) {
        const bytes = sent - lastLanBytesSent;
        lastLanBytesSent = sent;

        if (countBytes) {
          record({
            kind: 'lanBytes',
            bytes,
          });
        }
      }
    }
    catch (error) {
      console.error('Failed to read the LAN share bytes:', error);
    }
  }

  function watchLanShares() {
    watch(() => useLanShareStore().sessions.length > 0, (isSharing) => {
      clearInterval(lanPollTimer);
      lanPollTimer = isSharing ? setInterval(() => syncLanBytes(), LAN_BYTES_POLL_MS) : undefined;

      if (!isSharing) {
        void syncLanBytes();
      }
    });
    // Bytes sent while tracking was off are never counted, even when they are read after it is on again.
    watch(() => userSettingsStore.userSettings.stats.trackLifetime, () => {
      void syncLanBytes(false);
    });
  }

  /** Loads the file in the main window. Events recorded before are added once it is loaded. */
  function init(): Promise<void> {
    initPromise ??= load();
    return initPromise;
  }

  async function load() {
    try {
      const file = await getStartupStorageFile('lifetimeStats');
      const lazyStore = new LazyStore(userPathsStore.customPaths.appUserDataLifetimeStatsPath);

      // The store plugin starts empty when its own read fails.
      if (isStartupStorageFileUnreadable(file) || (file?.status === 'ready' && await lazyStore.length() === 0)) {
        throw new Error('The file cannot be read');
      }

      await migrateLifetimeStatsStorage(lazyStore);
      stats.value = parseLifetimeStats(Object.fromEntries(await lazyStore.entries()));

      // A further window only shows the stats; the main window keeps and saves them, and each
      // save of the main window is read again here
      if (isSecondaryWebviewWindow()) {
        const reload = useDebounceFn(async () => {
          stats.value = parseLifetimeStats(Object.fromEntries(await lazyStore.entries()));
        }, 500);
        await lazyStore.onChange(() => void reload());
      }
      else {
        storage = lazyStore;
      }
    }
    catch (error) {
      // Without the file nothing is saved, so a file that could not be read is never overwritten.
      console.error('Failed to load lifetime stats:', error);
    }

    lastLanBytesSent = await invoke<number>('get_lan_share_bytes_sent').catch(() => 0);
    isLoaded.value = true;
    const events = pendingEvents;
    pendingEvents = [];

    for (const { event, at } of events) {
      applyLifetimeEvent(stats.value, event, new Date(at));
    }

    if (events.length > 0) {
      markChanged();
    }

    if (!isSecondaryWebviewWindow()) {
      watchLanShares();
    }
  }

  function markWrappedShown(year: number) {
    stats.value.wrappedShownYear = Math.max(stats.value.wrappedShownYear, year);
    markChanged();
  }

  /** Saves pending changes at once, for example before the app quits. */
  async function flush() {
    // Events recorded while the stats still load are saved once the load is done.
    await initPromise?.catch(() => undefined);

    if (isLoaded.value) {
      await syncLanBytes();
    }

    await saveQueue;

    // Events can arrive while a save runs; a failed save gives up after a few tries.
    for (let attempt = 0; attempt < 3 && hasUnsavedChanges(); attempt++) {
      await save();
    }
  }

  /** Clearing the history also clears the file and folder names kept as records; saves at once. */
  async function clearPaths() {
    // A load that is still running would bring the names back.
    await initPromise;

    for (const yearStats of [stats.value.totals, ...Object.values(stats.value.years)]) {
      yearStats.records.biggestFileName = '';
      yearStats.records.deepestPath = '';
      yearStats.records.longestName = '';
    }

    await save();
  }

  /** Starts over and saves at once. */
  async function reset() {
    await initPromise;
    // Bytes the LAN share sent before the reset do not count afterwards.
    await syncLanBytes(false);
    pendingEvents = [];
    stats.value = createDefaultLifetimeStats();
    await save();
  }

  return {
    stats,
    isLoaded,
    init,
    record,
    syncBadges,
    syncLanBytes,
    markWrappedShown,
    flush,
    clearPaths,
    reset,
  };
});
