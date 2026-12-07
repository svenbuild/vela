// SPDX-License-Identifier: GPL-3.0-or-later

import {
  afterEach, beforeEach, describe, expect, it, vi,
} from 'vitest';
import { effectScope, nextTick, ref } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import type { DirChangeSubscriber } from '@/modules/navigator/utils/dir-change-listener';

const { subscribers, runningScan } = vi.hoisted(() => ({
  subscribers: [] as DirChangeSubscriber[],
  runningScan: {
    current: undefined as {
      startedAt: number;
      listing: Promise<unknown>;
    } | undefined,
  },
}));

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@/modules/navigator/utils/dir-change-listener', () => ({
  subscribeDirChange: (subscriber: DirChangeSubscriber) => {
    subscribers.push(subscriber);
    return () => subscribers.splice(subscribers.indexOf(subscriber), 1);
  },
}));
vi.mock('../../utils/gallery-listing', () => ({ getRunningGalleryScan: () => runningScan.current }));

import { GALLERY_WATCH_DEBOUNCE_MS, useGalleryWatcher } from '../use-gallery-watcher';

function calls(name: string) {
  return vi.mocked(invoke).mock.calls.filter(([command]) => command === name).map(([, args]) => args);
}

function change(subscriber: DirChangeSubscriber, watchedPath: string, changedPath = '') {
  subscriber.onChange({
    watchedPath,
    changedPath,
    kind: 'change',
  });
}

async function mountWatcher(sources: () => readonly string[], refresh = vi.fn().mockResolvedValue(undefined)) {
  const scope = effectScope();
  const watcher = scope.run(() => useGalleryWatcher(sources, refresh))!;
  await vi.advanceTimersByTimeAsync(0);
  return {
    scope,
    watcher,
    refresh,
  };
}

describe('Gallery watcher', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    subscribers.length = 0;
    runningScan.current = undefined;
    vi.mocked(invoke).mockReset().mockResolvedValue(undefined);
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('watches the source roots, refreshes once after a burst and releases on leave', async () => {
    const sources = ref(['/pictures', '/wallpapers']);
    const { scope, refresh } = await mountWatcher(() => sources.value);

    expect(calls('watch_directory')).toEqual([{ path: '/pictures' }, { path: '/wallpapers' }]);
    expect(subscribers).toHaveLength(2);

    change(subscribers[0], '/pictures', '/pictures/a.jpg');
    change(subscribers[0], '/pictures');
    await vi.advanceTimersByTimeAsync(GALLERY_WATCH_DEBOUNCE_MS - 1);
    expect(refresh).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(refresh).toHaveBeenCalledTimes(1);
    expect(refresh).toHaveBeenCalledWith('/pictures');

    sources.value = ['/pictures'];
    await nextTick();
    expect(calls('unwatch_directory')).toEqual([{ path: '/wallpapers' }]);

    scope.stop();
    expect(calls('unwatch_directory')).toEqual([{ path: '/wallpapers' }, { path: '/pictures' }]);
    expect(subscribers).toHaveLength(0);
  });

  it('debounces every source on its own', async () => {
    const { refresh } = await mountWatcher(() => ['/pictures', '/wallpapers']);

    change(subscribers[0], '/pictures', '/pictures/a.jpg');
    await vi.advanceTimersByTimeAsync(GALLERY_WATCH_DEBOUNCE_MS / 2);
    change(subscribers[1], '/wallpapers', '/wallpapers/b.jpg');
    await vi.advanceTimersByTimeAsync(GALLERY_WATCH_DEBOUNCE_MS / 2);

    expect(refresh.mock.calls).toEqual([['/pictures']]);
    await vi.advanceTimersByTimeAsync(GALLERY_WATCH_DEBOUNCE_MS / 2);
    expect(refresh.mock.calls).toEqual([['/pictures'], ['/wallpapers']]);
  });

  it('ignores a batched event of a parent folder', async () => {
    const { refresh } = await mountWatcher(() => ['/home/me/pictures']);

    change(subscribers[0], '/home/me');
    await vi.advanceTimersByTimeAsync(GALLERY_WATCH_DEBOUNCE_MS * 2);
    expect(refresh).not.toHaveBeenCalled();

    change(subscribers[0], '/home/me/pictures');
    await vi.advanceTimersByTimeAsync(GALLERY_WATCH_DEBOUNCE_MS);
    expect(refresh).toHaveBeenCalledTimes(1);
  });

  it('waits for a scan that started before the change and then refreshes once', async () => {
    const { refresh } = await mountWatcher(() => ['/pictures']);

    let finishScan: () => void = () => {};

    runningScan.current = {
      startedAt: Date.now(),
      listing: new Promise<void>((resolve) => {
        finishScan = resolve;
      }),
    };

    await vi.advanceTimersByTimeAsync(10);
    change(subscribers[0], '/pictures', '/pictures/a.jpg');
    await vi.advanceTimersByTimeAsync(GALLERY_WATCH_DEBOUNCE_MS * 2);
    expect(refresh).not.toHaveBeenCalled();

    runningScan.current = undefined;
    finishScan();
    await vi.advanceTimersByTimeAsync(0);
    expect(refresh).toHaveBeenCalledTimes(1);
  });

  it('skips the refresh when the running scan started after the change', async () => {
    const { refresh } = await mountWatcher(() => ['/pictures']);

    change(subscribers[0], '/pictures', '/pictures/a.jpg');
    await vi.advanceTimersByTimeAsync(10);
    runningScan.current = {
      startedAt: Date.now(),
      listing: new Promise(() => {}),
    };
    await vi.advanceTimersByTimeAsync(GALLERY_WATCH_DEBOUNCE_MS);

    expect(refresh).not.toHaveBeenCalled();
  });

  it('queues one follow-up for changes during a refresh', async () => {
    let finishRefresh: () => void = () => {};

    const refresh = vi.fn(() => new Promise<void>((resolve) => {
      finishRefresh = resolve;
    }));
    await mountWatcher(() => ['/pictures'], refresh);

    change(subscribers[0], '/pictures', '/pictures/a.jpg');
    await vi.advanceTimersByTimeAsync(GALLERY_WATCH_DEBOUNCE_MS);
    expect(refresh).toHaveBeenCalledTimes(1);

    for (let index = 0; index < 3; index++) {
      change(subscribers[0], '/pictures', `/pictures/${index}.jpg`);
      await vi.advanceTimersByTimeAsync(GALLERY_WATCH_DEBOUNCE_MS);
    }

    expect(refresh).toHaveBeenCalledTimes(1);
    finishRefresh();
    await vi.advanceTimersByTimeAsync(0);
    expect(refresh).toHaveBeenCalledTimes(2);
    finishRefresh();
    await vi.advanceTimersByTimeAsync(GALLERY_WATCH_DEBOUNCE_MS * 2);
    expect(refresh).toHaveBeenCalledTimes(2);
  });

  it('lets the first scan wait until the watch is registered', async () => {
    let registered: () => void = () => {};

    vi.mocked(invoke).mockReturnValue(new Promise<void>((resolve) => {
      registered = resolve;
    }));
    const { watcher } = await mountWatcher(() => ['/pictures']);
    const onRegistered = vi.fn();
    void watcher.whenWatching('/pictures').then(onRegistered);

    await vi.advanceTimersByTimeAsync(0);
    expect(onRegistered).not.toHaveBeenCalled();

    registered();
    await vi.advanceTimersByTimeAsync(0);
    expect(onRegistered).toHaveBeenCalledTimes(1);
  });

  it('releases a watch that was left before it was registered', async () => {
    const scope = effectScope();
    scope.run(() => useGalleryWatcher(() => ['/pictures'], vi.fn()));
    scope.stop();
    await vi.advanceTimersByTimeAsync(0);

    expect(calls('unwatch_directory')).toEqual([{ path: '/pictures' }]);
    expect(subscribers).toHaveLength(0);
  });
});
