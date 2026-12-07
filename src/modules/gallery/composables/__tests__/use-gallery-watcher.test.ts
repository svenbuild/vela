// SPDX-License-Identifier: GPL-3.0-or-later

import {
  afterEach, beforeEach, describe, expect, it, vi,
} from 'vitest';
import { effectScope, nextTick, ref } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import type { DirChangeSubscriber } from '@/modules/navigator/utils/dir-change-listener';

const { subscribers, runningScan, listenerReady } = vi.hoisted(() => ({
  subscribers: [] as DirChangeSubscriber[],
  listenerReady: { current: Promise.resolve() as Promise<void> },
  runningScan: {
    current: undefined as {
      startedAt: number;
      listing: Promise<unknown>;
    } | undefined,
  },
}));

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@/modules/navigator/utils/dir-change-listener', () => ({
  dirChangeListenerReady: () => listenerReady.current,
  subscribeDirChange: (subscriber: DirChangeSubscriber) => {
    subscribers.push(subscriber);
    return () => subscribers.splice(subscribers.indexOf(subscriber), 1);
  },
}));
vi.mock('../../utils/gallery-listing', () => ({ getRunningGalleryScan: () => runningScan.current }));

import { GALLERY_WATCH_DEBOUNCE_MS, GALLERY_WATCH_READY_TIMEOUT_MS, useGalleryWatcher } from '../use-gallery-watcher';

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
    listenerReady.current = Promise.resolve();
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
      startedAt: performance.now(),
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
      startedAt: performance.now(),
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

  it('does nothing after the page was left while waiting for a running scan', async () => {
    const { scope, refresh } = await mountWatcher(() => ['/pictures']);

    let finishScan: () => void = () => {};

    runningScan.current = {
      startedAt: performance.now(),
      listing: new Promise<void>((resolve) => {
        finishScan = resolve;
      }),
    };

    await vi.advanceTimersByTimeAsync(10);
    change(subscribers[0], '/pictures', '/pictures/a.jpg');
    await vi.advanceTimersByTimeAsync(GALLERY_WATCH_DEBOUNCE_MS);

    scope.stop();
    runningScan.current = undefined;
    finishScan();
    await vi.advanceTimersByTimeAsync(GALLERY_WATCH_DEBOUNCE_MS * 2);
    expect(refresh).not.toHaveBeenCalled();
  });

  it('keeps the timer of newer changes when a queued refresh runs, so leaving the page clears it', async () => {
    let finishRefresh: () => void = () => {};

    const refresh = vi.fn(() => new Promise<void>((resolve) => {
      finishRefresh = resolve;
    }));
    const { scope } = await mountWatcher(() => ['/pictures'], refresh);

    change(subscribers[0], '/pictures', '/pictures/a.jpg');
    await vi.advanceTimersByTimeAsync(GALLERY_WATCH_DEBOUNCE_MS);
    change(subscribers[0], '/pictures', '/pictures/b.jpg');
    await vi.advanceTimersByTimeAsync(GALLERY_WATCH_DEBOUNCE_MS);
    change(subscribers[0], '/pictures', '/pictures/c.jpg');
    finishRefresh();
    await vi.advanceTimersByTimeAsync(0);
    expect(refresh).toHaveBeenCalledTimes(1);

    scope.stop();
    await vi.advanceTimersByTimeAsync(GALLERY_WATCH_DEBOUNCE_MS * 3);
    expect(refresh).toHaveBeenCalledTimes(1);
  });

  it('starts the follow-up refresh at the deadline of the latest change', async () => {
    let finishRefresh: () => void = () => {};

    const refresh = vi.fn(() => new Promise<void>((resolve) => {
      finishRefresh = resolve;
    }));
    await mountWatcher(() => ['/pictures'], refresh);

    change(subscribers[0], '/pictures', '/pictures/a.jpg');
    await vi.advanceTimersByTimeAsync(GALLERY_WATCH_DEBOUNCE_MS);
    change(subscribers[0], '/pictures', '/pictures/b.jpg');
    await vi.advanceTimersByTimeAsync(GALLERY_WATCH_DEBOUNCE_MS);
    await vi.advanceTimersByTimeAsync(GALLERY_WATCH_DEBOUNCE_MS / 2);
    change(subscribers[0], '/pictures', '/pictures/c.jpg');
    finishRefresh();
    await vi.advanceTimersByTimeAsync(GALLERY_WATCH_DEBOUNCE_MS - 1);
    expect(refresh).toHaveBeenCalledTimes(1);

    await vi.advanceTimersByTimeAsync(1);
    expect(refresh).toHaveBeenCalledTimes(2);
    finishRefresh();
    await vi.advanceTimersByTimeAsync(GALLERY_WATCH_DEBOUNCE_MS * 2);
    expect(refresh).toHaveBeenCalledTimes(2);
  });

  it('lets the first scan go on after the timeout and looks once for missed changes when the watch is late', async () => {
    let registered: () => void = () => {};

    vi.mocked(invoke).mockReturnValue(new Promise<void>((resolve) => {
      registered = resolve;
    }));
    const { watcher, refresh } = await mountWatcher(() => ['/pictures']);
    const onReady = vi.fn();
    void watcher.whenWatching('/pictures').then(onReady);

    await vi.advanceTimersByTimeAsync(GALLERY_WATCH_READY_TIMEOUT_MS - 1);
    expect(onReady).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(onReady).toHaveBeenCalledTimes(1);

    registered();
    await vi.advanceTimersByTimeAsync(GALLERY_WATCH_DEBOUNCE_MS);
    expect(refresh.mock.calls).toEqual([['/pictures']]);
  });

  it('needs no catch-up refresh when the watch was ready in time', async () => {
    const { watcher, refresh } = await mountWatcher(() => ['/pictures']);

    await watcher.whenWatching('/pictures');
    await vi.advanceTimersByTimeAsync(GALLERY_WATCH_READY_TIMEOUT_MS + GALLERY_WATCH_DEBOUNCE_MS);
    expect(refresh).not.toHaveBeenCalled();
  });

  it('settles the readiness when the source is left and releases a watch that completes later', async () => {
    let registered: () => void = () => {};

    vi.mocked(invoke).mockReturnValue(new Promise<void>((resolve) => {
      registered = resolve;
    }));
    const { scope, watcher } = await mountWatcher(() => ['/pictures']);
    const onReady = vi.fn();
    void watcher.whenWatching('/pictures').then(onReady);

    scope.stop();
    await vi.advanceTimersByTimeAsync(0);
    expect(onReady).toHaveBeenCalledTimes(1);
    expect(calls('unwatch_directory')).toEqual([]);

    registered();
    await vi.advanceTimersByTimeAsync(0);
    expect(calls('unwatch_directory')).toEqual([{ path: '/pictures' }]);
  });

  it('settles the readiness when the watch fails and sends no unwatch', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {});
    vi.mocked(invoke).mockRejectedValue(new Error('no such folder'));
    const { scope, watcher } = await mountWatcher(() => ['/pictures']);
    const onReady = vi.fn();
    void watcher.whenWatching('/pictures').then(onReady);
    await vi.advanceTimersByTimeAsync(0);

    expect(onReady).toHaveBeenCalledTimes(1);
    expect(subscribers).toHaveLength(0);

    scope.stop();
    await vi.advanceTimersByTimeAsync(0);
    expect(calls('unwatch_directory')).toEqual([]);
  });

  it('lets a newer change start the scan after waiting for a running scan', async () => {
    const { refresh } = await mountWatcher(() => ['/pictures']);

    let finishScan: () => void = () => {};

    runningScan.current = {
      startedAt: performance.now(),
      listing: new Promise<void>((resolve) => {
        finishScan = resolve;
      }),
    };

    await vi.advanceTimersByTimeAsync(10);
    change(subscribers[0], '/pictures', '/pictures/a.jpg');
    await vi.advanceTimersByTimeAsync(GALLERY_WATCH_DEBOUNCE_MS);
    change(subscribers[0], '/pictures', '/pictures/b.jpg');

    runningScan.current = undefined;
    finishScan();
    await vi.advanceTimersByTimeAsync(GALLERY_WATCH_DEBOUNCE_MS - 1);
    expect(refresh).not.toHaveBeenCalled();

    await vi.advanceTimersByTimeAsync(1);
    expect(refresh).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(GALLERY_WATCH_DEBOUNCE_MS * 2);
    expect(refresh).toHaveBeenCalledTimes(1);
  });

  it('does not start the watch when the source was left while the listener registered', async () => {
    let listening: () => void = () => {};

    listenerReady.current = new Promise<void>((resolve) => {
      listening = resolve;
    });
    const { scope } = await mountWatcher(() => ['/pictures']);

    scope.stop();
    listening();
    await vi.advanceTimersByTimeAsync(0);

    expect(calls('watch_directory')).toEqual([]);
    expect(calls('unwatch_directory')).toEqual([]);
  });

  it('treats the source as not live when the listener could not be registered', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {});
    listenerReady.current = Promise.reject(new Error('no listener'));
    const { watcher } = await mountWatcher(() => ['/pictures']);

    expect(calls('watch_directory')).toEqual([]);
    expect(subscribers).toHaveLength(0);
    await expect(watcher.whenWatching('/pictures')).resolves.toBeUndefined();
  });

  it('adds no readiness handlers once the registration is over', async () => {
    const { watcher } = await mountWatcher(() => ['/pictures']);

    await watcher.whenWatching('/pictures');
    void watcher.whenWatching('/pictures');
    expect(vi.getTimerCount()).toBe(0);
  });
});
