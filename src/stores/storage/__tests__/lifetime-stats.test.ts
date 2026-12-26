// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import {
  afterEach, beforeEach, describe, expect, it, vi,
} from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { computed, nextTick } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { createDefaultLifetimeStats } from '@/stores/schemas/lifetime-stats';
import {
  applyLifetimeEvent,
  LIFETIME_STATS_DAYS_KEPT,
  LIFETIME_STATS_SAVE_DEBOUNCE_MS,
  LIFETIME_STATS_SAVE_MAX_WAIT_MS,
  useLifetimeStatsStore,
} from '@/stores/storage/lifetime-stats';
import { recordLifetimeStat } from '@/stores/storage/lifetime-stats-hooks';
import { useLanShareStore } from '@/stores/runtime/lan-share';
import type { LanShareSession } from '@/types/lan-share';

const {
  storedValues,
  saveMock,
  storageWrite,
  windowLabel,
  settings,
} = await vi.hoisted(async () => {
  const { reactive } = await import('vue');
  return {
    storedValues: new Map<string, unknown>(),
    saveMock: vi.fn(),
    storageWrite: {
      wait: Promise.resolve(),
      fail: false,
    },
    windowLabel: { value: 'main' },
    settings: reactive({ stats: { trackLifetime: true } }),
  };
});

vi.mock('@tauri-apps/plugin-store', () => ({
  LazyStore: class {
    async get(key: string) {
      return storedValues.get(key);
    }

    async set(key: string, value: unknown) {
      // Holds only the next write.
      const wait = storageWrite.wait;
      storageWrite.wait = Promise.resolve();
      await wait;

      if (storageWrite.fail) {
        storageWrite.fail = false;
        throw new Error('Disk full');
      }

      storedValues.set(key, structuredClone(value));
    }

    async save() {
      saveMock();
    }

    async length() {
      return storedValues.size;
    }

    async entries() {
      return Array.from(storedValues.entries());
    }
  },
}));

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(async () => 0),
}));

vi.mock('@tauri-apps/api/webviewWindow', () => ({
  getCurrentWebviewWindow: () => ({ label: windowLabel.value }),
}));

vi.mock('@/stores/storage/user-paths', () => ({
  useUserPathsStore: () => ({
    customPaths: { appUserDataLifetimeStatsPath: '/tmp/user-data/lifetime-stats.json' },
  }),
}));

vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => ({ userSettings: settings }),
}));

vi.mock('@/stores/storage/user-stats', () => ({
  useUserStatsStore: () => ({
    userStats: {
      favorites: [],
      tags: [],
      taggedItems: [],
    },
  }),
}));

describe('lifetime stats store', () => {
  beforeEach(async () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date(2026, 11, 10, 14));
    setActivePinia(createPinia());
    storedValues.clear();
    saveMock.mockReset();
    storageWrite.wait = Promise.resolve();
    storageWrite.fail = false;
    windowLabel.value = 'main';
    // Stores of earlier tests still watch the setting.
    settings.stats.trackLifetime = true;
    await nextTick();
    vi.mocked(invoke).mockReset();
    vi.mocked(invoke).mockResolvedValue(0);
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it.each(['error', 'ready'])('never writes a file with the status %s that could not be read', async (status) => {
    vi.spyOn(console, 'error').mockImplementation(() => {});
    vi.mocked(invoke).mockImplementation(async command => (command === 'get_startup_storage_bootstrap'
      ? {
          lifetimeStats: {
            path: 'lifetime-stats.json',
            status,
            data: null,
          },
        }
      : 0));
    vi.resetModules();
    setActivePinia(createPinia());
    const { useLifetimeStatsStore: useFreshStore } = await import('@/stores/storage/lifetime-stats');
    const store = useFreshStore();
    await store.init();
    store.record({ kind: 'search' });
    await store.flush();
    vi.mocked(console.error).mockRestore();

    expect(store.stats.totals.counters.searches).toBe(1);
    expect(storedValues.size).toBe(0);
    expect(saveMock).not.toHaveBeenCalled();
  });

  it('counts an event in the totals, the year, the day and the hour', () => {
    const stats = createDefaultLifetimeStats(0);
    applyLifetimeEvent(stats, {
      kind: 'copyFinished',
      move: false,
      items: 3,
      bytes: 300 * 1024 ** 2,
      durationMs: 2000,
      biggestFileBytes: 200,
      biggestFileName: 'big.iso',
    }, new Date(2026, 11, 10, 14));

    for (const target of [stats.totals, stats.years[2026]]) {
      expect(target.counters).toMatchObject({
        copyJobs: 1,
        itemsCopied: 3,
        bytesCopied: 300 * 1024 ** 2,
        activeDays: 1,
      });
      expect(target.hours[14]).toBe(1);
      expect(target.weekdays[4]).toBe(1);
      expect(target.records).toMatchObject({
        fastestCopyBps: 150 * 1024 ** 2,
        biggestFileBytes: 200,
        biggestFileName: 'big.iso',
      });
    }

    expect(stats.days).toEqual({ '2026-12-10': 1 });
  });

  it('splits years and keeps the lifetime totals', () => {
    const stats = createDefaultLifetimeStats(0);
    applyLifetimeEvent(stats, { kind: 'undo' }, new Date(2026, 11, 31, 23));
    applyLifetimeEvent(stats, { kind: 'undo' }, new Date(2027, 0, 1, 1));

    expect(stats.years[2026].counters.undos).toBe(1);
    expect(stats.years[2027].counters).toMatchObject({
      undos: 1,
      newYearDays: 1,
      nightDays: 1,
    });
    expect(stats.totals.counters).toMatchObject({
      undos: 2,
      activeDays: 2,
    });
    expect(stats.totals.records.bestStreak).toBe(2);
  });

  it('counts a day once for active, night and early days', () => {
    const stats = createDefaultLifetimeStats(0);

    for (const hour of [1, 2, 5, 5]) {
      applyLifetimeEvent(stats, { kind: 'search' }, new Date(2026, 2, 13, hour));
    }

    expect(stats.totals.counters).toMatchObject({
      searches: 4,
      activeDays: 1,
      nightDays: 1,
      earlyDays: 1,
      friday13Days: 1,
    });
  });

  it('ignores slow or small copies for the fastest copy', () => {
    const stats = createDefaultLifetimeStats(0);
    applyLifetimeEvent(stats, {
      kind: 'copyFinished',
      move: true,
      items: 1,
      bytes: 50 * 1024 ** 2,
      durationMs: 10,
      biggestFileBytes: 0,
      biggestFileName: '',
    }, new Date());

    expect(stats.totals.records.fastestCopyBps).toBe(0);
    expect(stats.totals.counters).toMatchObject({
      moveJobs: 1,
      itemsMoved: 1,
      bytesMoved: 50 * 1024 ** 2,
    });
  });

  it('records folders, files, names and old files', () => {
    const stats = createDefaultLifetimeStats(0);
    const now = new Date(2026, 11, 10);
    applyLifetimeEvent(stats, {
      kind: 'folderVisited',
      path: '/home/user/projects/a-very-long-folder-name',
    }, now);
    applyLifetimeEvent(stats, {
      kind: 'fileOpened',
      path: '/home/user/photo.JPG',
      modifiedAt: new Date(2000, 0, 1).getTime(),
    }, now);

    expect(stats.totals.counters).toMatchObject({
      foldersVisited: 1,
      filesOpened: 1,
    });
    expect(stats.totals.fileTypes).toEqual({ image: 1 });
    expect(stats.totals.records).toMatchObject({
      deepestDepth: 4,
      deepestPath: '/home/user/projects/a-very-long-folder-name',
      longestName: 'a-very-long-folder-name',
    });
    expect(stats.totals.records.oldestFileAgeMs).toBe(now.getTime() - new Date(2000, 0, 1).getTime());
  });

  it('keeps the last 15 pointer samples of a shortcut', () => {
    const stats = createDefaultLifetimeStats(0);

    for (let sample = 1; sample <= 20; sample++) {
      applyLifetimeEvent(stats, {
        kind: 'shortcut',
        id: 'copy',
        source: 'pointer',
        pointerMs: sample,
      }, new Date());
    }

    applyLifetimeEvent(stats, {
      kind: 'shortcut',
      id: 'copy',
      source: 'keyboard',
    }, new Date());
    expect(stats.totals.shortcuts.copy).toMatchObject({
      keyboard: 1,
      pointer: 20,
      palette: 0,
    });
    expect(stats.totals.shortcuts.copy.pointerMs).toEqual(Array.from({ length: 15 }, (_, index) => index + 6));
  });

  it('keeps 800 days', () => {
    const stats = createDefaultLifetimeStats(0);

    for (let day = 0; day < LIFETIME_STATS_DAYS_KEPT + 5; day++) {
      applyLifetimeEvent(stats, { kind: 'rename' }, new Date(2024, 0, 1 + day));
    }

    expect(Object.keys(stats.days)).toHaveLength(LIFETIME_STATS_DAYS_KEPT);
    expect(stats.days['2024-01-01']).toBeUndefined();
    expect(stats.totals.counters.activeDays).toBe(LIFETIME_STATS_DAYS_KEPT + 5);
  });

  it('does not count bytes of a share as activity', () => {
    const stats = createDefaultLifetimeStats(0);
    applyLifetimeEvent(stats, {
      kind: 'lanBytes',
      bytes: 10,
    }, new Date());
    expect(stats.totals.counters.lanBytes).toBe(10);
    expect(stats.days).toEqual({});
  });

  it('adds events recorded before the file was loaded', async () => {
    storedValues.set('totals', { counters: { undos: 4 } });
    const store = useLifetimeStatsStore();
    recordLifetimeStat({ kind: 'undo' });
    await vi.dynamicImportSettled();
    expect(store.stats.totals.counters.undos).toBe(0);

    await store.init();
    expect(store.stats.totals.counters.undos).toBe(5);
    expect(store.stats.days).toEqual({ '2026-12-10': 1 });
  });

  it('records nothing outside the main window or when turned off', async () => {
    const store = useLifetimeStatsStore();
    await store.init();
    windowLabel.value = 'quick-view';
    recordLifetimeStat({ kind: 'undo' });
    windowLabel.value = 'main';
    settings.stats.trackLifetime = false;
    recordLifetimeStat({ kind: 'undo' });
    await vi.dynamicImportSettled();
    expect(store.stats.totals.counters.undos).toBe(0);
  });

  it('saves 2 s after the last event, and at the latest after 10 s', async () => {
    const store = useLifetimeStatsStore();
    await store.init();
    saveMock.mockReset();

    for (let elapsed = 0; elapsed < LIFETIME_STATS_SAVE_MAX_WAIT_MS + 1000; elapsed += 1000) {
      store.record({ kind: 'search' });
      await vi.advanceTimersByTimeAsync(1000);
    }

    expect(saveMock).toHaveBeenCalledTimes(1);
    expect((storedValues.get('totals') as { counters: { searches: number } }).counters.searches).toBeGreaterThan(5);

    saveMock.mockReset();
    store.record({ kind: 'search' });
    await vi.advanceTimersByTimeAsync(LIFETIME_STATS_SAVE_DEBOUNCE_MS + 10);
    expect(saveMock).toHaveBeenCalledTimes(1);
  });

  it('stores unlock times of new badge tiers when saving', async () => {
    const store = useLifetimeStatsStore();
    await store.init();
    store.record({ kind: 'undo' });
    await vi.advanceTimersByTimeAsync(LIFETIME_STATS_SAVE_DEBOUNCE_MS);
    expect(store.stats.badges.undos).toEqual([Date.now()]);
    expect(storedValues.get('badges')).toEqual(store.stats.badges);
    expect(store.syncBadges().find(state => state.badge.id === 'undos')?.tier).toBe(1);
  });

  it('reset clears badges and the Wrapped year and saves at once', async () => {
    const store = useLifetimeStatsStore();
    await store.init();
    store.record({ kind: 'undo' });
    store.syncBadges();
    store.markWrappedShown(2026);
    saveMock.mockReset();

    await store.reset();
    expect(saveMock).toHaveBeenCalledTimes(1);
    expect(store.stats.badges).toEqual({});
    expect(store.stats.wrappedShownYear).toBe(0);
    expect(store.stats.totals.counters.undos).toBe(0);
    expect(storedValues.get('wrappedShownYear')).toBe(0);
  });

  it('clears kept names with the history', async () => {
    const store = useLifetimeStatsStore();
    await store.init();
    store.record({
      kind: 'folderVisited',
      path: '/home/user/secret',
    });
    saveMock.mockReset();
    await store.clearPaths();
    expect(saveMock).toHaveBeenCalledTimes(1);
    expect(store.stats.totals.records).toMatchObject({
      deepestDepth: 3,
      deepestPath: '',
      longestName: '',
    });
    expect(store.stats.years[2026].records.deepestPath).toBe('');
  });

  it('updates computed values that read the stats', async () => {
    const store = useLifetimeStatsStore();
    await store.init();
    const totals = computed(() => store.stats.totals);
    const undos = computed(() => totals.value.counters.undos);
    const days = computed(() => Object.keys(store.stats.days).length);
    expect(undos.value).toBe(0);
    store.record({ kind: 'undo' });
    expect(undos.value).toBe(1);
    expect(days.value).toBe(1);
  });

  it('flush saves events recorded while the stats were still loading', async () => {
    const store = useLifetimeStatsStore();
    const loading = store.init();
    store.record({ kind: 'undo' });
    await store.flush();
    await loading;
    expect((storedValues.get('totals') as { counters: { undos: number } }).counters.undos).toBe(1);
  });

  it('saves pending changes at once on flush', async () => {
    const store = useLifetimeStatsStore();
    await store.init();
    saveMock.mockReset();
    await store.flush();
    expect(saveMock).not.toHaveBeenCalled();

    store.record({ kind: 'undo' });
    await store.flush();
    expect(saveMock).toHaveBeenCalledTimes(1);
    expect((storedValues.get('totals') as { counters: { undos: number } }).counters.undos).toBe(1);
  });

  it('keeps changes unsaved when a save fails and flush tries again', async () => {
    const store = useLifetimeStatsStore();
    await store.init();
    store.record({ kind: 'undo' });
    storageWrite.fail = true;
    await store.flush();
    expect((storedValues.get('totals') as { counters: { undos: number } }).counters.undos).toBe(1);
  });

  it('flush waits for a running save and saves changes made during it', async () => {
    const store = useLifetimeStatsStore();
    await store.init();
    store.record({ kind: 'undo' });
    let finishWrite: (() => void) | undefined;
    storageWrite.wait = new Promise((resolve) => {
      finishWrite = resolve;
    });
    await vi.advanceTimersByTimeAsync(LIFETIME_STATS_SAVE_DEBOUNCE_MS);
    store.record({ kind: 'undo' });

    let isFlushed = false;
    const flushing = store.flush().then(() => {
      isFlushed = true;
    });
    await vi.advanceTimersByTimeAsync(0);
    expect(isFlushed).toBe(false);
    finishWrite?.();
    await flushing;
    expect((storedValues.get('totals') as { counters: { undos: number } }).counters.undos).toBe(2);
  });

  it('reset is not written over by an older save that still runs', async () => {
    const store = useLifetimeStatsStore();
    await store.init();
    store.record({ kind: 'undo' });
    let finishWrite: (() => void) | undefined;
    storageWrite.wait = new Promise((resolve) => {
      finishWrite = resolve;
    });
    await vi.advanceTimersByTimeAsync(LIFETIME_STATS_SAVE_DEBOUNCE_MS);

    const resetting = store.reset();
    await vi.advanceTimersByTimeAsync(0);
    finishWrite?.();
    await resetting;
    await vi.advanceTimersByTimeAsync(0);
    expect((storedValues.get('totals') as { counters: { undos: number } }).counters.undos).toBe(0);
  });

  it('reset and clearing names wait for a load that is still running', async () => {
    storedValues.set('totals', {
      counters: { undos: 4 },
      records: { deepestPath: '/kept/path' },
    });
    let finishLoad: ((sent: number) => void) | undefined;
    vi.mocked(invoke).mockImplementationOnce(() => new Promise((resolve) => {
      finishLoad = resolve;
    }));

    const store = useLifetimeStatsStore();
    const init = store.init();
    const clearing = store.clearPaths();
    await vi.advanceTimersByTimeAsync(0);
    finishLoad?.(0);
    await Promise.all([init, clearing]);
    expect(store.stats.totals.records.deepestPath).toBe('');
    expect((storedValues.get('totals') as { records: { deepestPath: string } }).records.deepestPath).toBe('');

    await store.reset();
    expect(store.stats.totals.counters.undos).toBe(0);
    expect((storedValues.get('totals') as { counters: { undos: number } }).counters.undos).toBe(0);
  });

  it('passes over share bytes sent while tracking is off and late answers', async () => {
    const store = useLifetimeStatsStore();
    await store.init();
    vi.mocked(invoke).mockResolvedValue(200);
    settings.stats.trackLifetime = false;
    await vi.advanceTimersByTimeAsync(0);
    vi.mocked(invoke).mockResolvedValue(500);
    settings.stats.trackLifetime = true;
    await vi.advanceTimersByTimeAsync(0);
    expect(store.stats.totals.counters.lanBytes).toBe(0);

    let answerLate: ((sent: number) => void) | undefined;
    vi.mocked(invoke).mockImplementationOnce(() => new Promise((resolve) => {
      answerLate = resolve;
    }));

    const late = store.syncLanBytes();
    vi.mocked(invoke).mockResolvedValueOnce(800);
    await store.syncLanBytes();
    answerLate?.(600);
    await late;
    expect(store.stats.totals.counters.lanBytes).toBe(300);
  });

  it('does not count share bytes sent before a reset', async () => {
    const store = useLifetimeStatsStore();
    await store.init();
    vi.mocked(invoke).mockResolvedValue(400);
    await store.reset();
    await store.syncLanBytes();
    expect(store.stats.totals.counters.lanBytes).toBe(0);
  });

  it('adds the bytes shares sent since the last look', async () => {
    vi.mocked(invoke).mockResolvedValueOnce(100);
    const store = useLifetimeStatsStore();
    await store.init();
    const lanShareStore = useLanShareStore();
    lanShareStore.sessions.push({ id: 'share' } as LanShareSession);
    await nextTick();

    vi.mocked(invoke).mockResolvedValueOnce(400);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(store.stats.totals.counters.lanBytes).toBe(300);

    vi.mocked(invoke).mockResolvedValueOnce(450);
    lanShareStore.sessions.splice(0);
    await nextTick();
    await vi.advanceTimersByTimeAsync(0);
    expect(store.stats.totals.counters.lanBytes).toBe(350);
    expect(store.stats.days).toEqual({});
  });
});
