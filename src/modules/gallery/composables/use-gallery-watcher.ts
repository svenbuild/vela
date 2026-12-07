// SPDX-License-Identifier: GPL-3.0-or-later

import { onScopeDispose, watch } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { subscribeDirChange } from '@/modules/navigator/utils/dir-change-listener';
import type { DirChangePayload } from '@/modules/navigator/constants/dir-watcher';
import { normalizePathForComparison } from '@/utils/file-operation-paths';
import normalizePath from '@/utils/normalize-path';
import { getRunningGalleryScan } from '../utils/gallery-listing';

export const GALLERY_WATCH_DEBOUNCE_MS = 1000;

interface SourceWatch {
  source: string;
  active: boolean;
  ready: Promise<void>;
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

    state.queued = false;
    await refresh(state.source);
  }

  async function flush(state: SourceWatch) {
    state.timer = undefined;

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

    if (state.active && state.queued) {
      state.queued = false;
      void flush(state);
    }
  }

  function start(key: string, source: string) {
    const state: SourceWatch = {
      source,
      active: true,
      ready: Promise.resolve(),
      lastEventAt: 0,
      refreshing: false,
      queued: false,
    };
    watches.set(key, state);

    state.ready = invoke('watch_directory', { path: key }).then(() => {
      if (!state.active) {
        void invoke('unwatch_directory', { path: key }).catch(() => {});
        return;
      }

      state.unsubscribe = subscribeDirChange({
        getWatchedPath: () => key,
        onChange: (payload) => {
          if (!isForSource(payload, key)) return;

          state.lastEventAt = Date.now();
          clearTimeout(state.timer);
          state.timer = setTimeout(() => void flush(state), GALLERY_WATCH_DEBOUNCE_MS);
        },
      });
    }).catch((error) => {
      console.error('Failed to watch Gallery folder:', error);
    });
  }

  function stop(key: string) {
    const state = watches.get(key);
    watches.delete(key);

    if (!state) return;

    state.active = false;
    clearTimeout(state.timer);

    if (state.unsubscribe) {
      state.unsubscribe();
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

  /** Resolves when the source is watched (or the watcher could not start). */
  function whenWatching(source: string) {
    return watches.get(normalizePath(source))?.ready ?? Promise.resolve();
  }

  return { whenWatching };
}
