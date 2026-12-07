// SPDX-License-Identifier: GPL-3.0-or-later

import {
  afterEach, beforeEach, describe, expect, it, vi,
} from 'vitest';
import { effectScope, nextTick, ref } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import type { DirChangeSubscriber } from '@/modules/navigator/utils/dir-change-listener';

const { subscribers, invalidate } = vi.hoisted(() => ({
  subscribers: [] as DirChangeSubscriber[],
  invalidate: vi.fn(),
}));

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@/modules/navigator/utils/dir-change-listener', () => ({
  subscribeDirChange: (subscriber: DirChangeSubscriber) => {
    subscribers.push(subscriber);
    return () => subscribers.splice(subscribers.indexOf(subscriber), 1);
  },
}));
vi.mock('../../utils/gallery-listing', () => ({ invalidateGalleryListings: invalidate }));

import { GALLERY_WATCH_DEBOUNCE_MS, useGalleryWatcher } from '../use-gallery-watcher';

function calls(name: string) {
  return vi.mocked(invoke).mock.calls.filter(([command]) => command === name).map(([, args]) => args);
}

describe('Gallery watcher', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    subscribers.length = 0;
    invalidate.mockReset();
    vi.mocked(invoke).mockReset().mockResolvedValue(undefined);
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('watches the source roots, invalidates once after a burst and releases on leave', async () => {
    const sources = ref(['/pictures', '/wallpapers']);
    const scope = effectScope();
    scope.run(() => useGalleryWatcher(() => sources.value));
    await vi.advanceTimersByTimeAsync(0);

    expect(calls('watch_directory')).toEqual([{ path: '/pictures' }, { path: '/wallpapers' }]);
    expect(subscribers).toHaveLength(2);

    const pictures = subscribers[0];
    const payload = {
      watchedPath: '/pictures',
      changedPath: '',
      kind: 'change',
    };
    pictures.onChange(payload);
    pictures.onChange(payload);
    await vi.advanceTimersByTimeAsync(GALLERY_WATCH_DEBOUNCE_MS - 1);
    expect(invalidate).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(invalidate).toHaveBeenCalledTimes(1);
    expect(invalidate).toHaveBeenCalledWith(['/pictures']);

    sources.value = ['/pictures'];
    await nextTick();
    expect(calls('unwatch_directory')).toEqual([{ path: '/wallpapers' }]);

    scope.stop();
    expect(calls('unwatch_directory')).toEqual([{ path: '/wallpapers' }, { path: '/pictures' }]);
    expect(subscribers).toHaveLength(0);
  });

  it('releases a watch that was left before it was registered', async () => {
    const scope = effectScope();
    scope.run(() => useGalleryWatcher(() => ['/pictures']));
    scope.stop();
    await vi.advanceTimersByTimeAsync(0);

    expect(calls('unwatch_directory')).toEqual([{ path: '/pictures' }]);
    expect(subscribers).toHaveLength(0);
  });
});
