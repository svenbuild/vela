// SPDX-License-Identifier: GPL-3.0-or-later

import { onScopeDispose, watch } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { dirChangeListenerReady, subscribeDirChange } from '@/modules/navigator/utils/dir-change-listener';
import type { DirChangePayload } from '@/modules/navigator/constants/dir-watcher';
import { normalizePathForComparison } from '@/utils/file-operation-paths';
import normalizePath from '@/utils/normalize-path';
import { getRunningGalleryScan } from '../utils/gallery-listing';

export const GALLERY_WATCH_DEBOUNCE_MS = 1000;
export const GALLERY_WATCH_READY_TIMEOUT_MS = 1500;

interface SourceWatch {
  source: string;
  active: boolean;
  registered: boolean;
  pending: boolean;
  registrationLate: boolean;
  ready: Promise<void>;
  released: Promise<void>;
  release: () => void;
  unsubscribe?: () => void;
  timer?: ReturnType<typeof setTimeout>;
  lastEventAt: number;
  refreshing: boolean;
  queued: boolean;
}

/**
 * Watches the root folder of every Gallery source while the page is open and calls `refresh(source)`
 * after the changes stopped for a moment. A scan that is already running is never cancelled:
 * its result is used when it started after the last change, otherwise one more refresh follows it.
 * The directory watcher is not recursive, so changes in sub folders are only found by Refresh.
 */
export function useGalleryWatcher(
  sources: () => readonly string[],
  refresh: (source: string) => Promise<unknown>,
) {
  const watches = new Map<string, SourceWatch>();

  function isForSource(payload: DirChangePayload, sourceKey: string) {
    // A batched event has no changed path; it only counts when this folder itself was watched
    return Boolean(payload.changedPath)
      || normalizePathForComparison(payload.watchedPath) === normalizePathForComparison(sourceKey);
  }

  // The timer callback owns its handle and clears it; a newer change replaces the timer
  function scheduleFlush(state: SourceWatch) {
    clearTimeout(state.timer);
    const timer = setTimeout(() => {
      if (state.timer === timer) state.timer = undefined;

      void flush(state);
    }, GALLERY_WATCH_DEBOUNCE_MS);
    state.timer = timer;
  }

  function noteChange(state: SourceWatch) {
    state.lastEventAt = performance.now();
    scheduleFlush(state);
  }

  async function refreshWhenIdle(state: SourceWatch) {
    let scan = getRunningGalleryScan(state.source);

    while (scan) {
      if (scan.startedAt > state.lastEventAt) {
        state.queued = false;
        return;
      }

      await scan.listing.catch(() => {});

      if (!state.active) return;

      scan = getRunningGalleryScan(state.source);
    }

    // A newer change has its own timer, which starts the next scan
    if (!state.active || state.timer !== undefined) return;

    state.queued = false;
    await refresh(state.source);
  }

  async function flush(state: SourceWatch) {
    if (!state.active) return;

    if (state.refreshing) {
      state.queued = true;
      return;
    }

    state.refreshing = true;

    try {
      await refreshWhenIdle(state);
    }
    catch (error) {
      console.error('Failed to refresh Gallery folder:', error);
    }

    state.refreshing = false;

    if (state.queued) {
      state.queued = false;

      // Newer changes already wait for their own timer, which honors the latest deadline
      if (state.active && state.timer === undefined) void flush(state);
    }
  }

  async function register(key: string, state: SourceWatch) {
    try {
      // Listen first, so a change right after the watch starts is not lost
      state.unsubscribe = subscribeDirChange({
        getWatchedPath: () => key,
        onChange: (payload) => {
          if (isForSource(payload, key)) noteChange(state);
        },
      });
      await dirChangeListenerReady();

      if (!state.active) return;

      await invoke('watch_directory', { path: key });
    }
    catch (error) {
      console.error('Failed to watch Gallery folder:', error);
      state.unsubscribe?.();
      state.unsubscribe = undefined;
      return;
    }

    state.registered = true;

    if (!state.active) {
      void invoke('unwatch_directory', { path: key }).catch(() => {});
      return;
    }

    // The first scan did not wait for this, so look once for changes made meanwhile
    if (state.registrationLate) noteChange(state);
  }

  function start(key: string, source: string) {
    let release: () => void = () => {};

    const state: SourceWatch = {
      source,
      active: true,
      registered: false,
      pending: true,
      registrationLate: false,
      ready: Promise.resolve(),
      released: new Promise<void>((resolve) => {
        release = resolve;
      }),
      release,
      lastEventAt: 0,
      refreshing: false,
      queued: false,
    };
    watches.set(key, state);
    state.ready = register(key, state).finally(() => {
      state.pending = false;
    });
  }

  function stop(key: string) {
    const state = watches.get(key);
    watches.delete(key);

    if (!state) return;

    state.active = false;
    clearTimeout(state.timer);
    state.timer = undefined;
    state.unsubscribe?.();
    state.unsubscribe = undefined;
    state.release();

    if (state.registered) {
      void invoke('unwatch_directory', { path: key }).catch(() => {});
    }
  }

  watch(sources, (paths) => {
    const wanted = new Map(paths.map(source => [normalizePath(source), source]));

    for (const key of [...watches.keys()]) {
      if (!wanted.has(key)) stop(key);
    }

    for (const [key, source] of wanted) {
      if (!watches.has(key)) start(key, source);
    }
  }, { immediate: true });

  onScopeDispose(() => {
    for (const key of [...watches.keys()]) stop(key);
  });

  /** Resolves when the source is watched, was left, or after the timeout (a late watch then triggers one catch-up refresh). */
  function whenWatching(source: string, timeoutMs = GALLERY_WATCH_READY_TIMEOUT_MS) {
    const state = watches.get(normalizePath(source));

    if (!state?.pending) return Promise.resolve();

    return new Promise<void>((resolve) => {
      const timer = setTimeout(() => {
        state.registrationLate = true;
        resolve();
      }, timeoutMs);

      function settle() {
        clearTimeout(timer);
        resolve();
      }

      void state.ready.then(settle);
      void state.released.then(settle);
    });
  }

  return { whenWatching };
}
