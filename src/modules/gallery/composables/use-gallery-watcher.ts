// SPDX-License-Identifier: GPL-3.0-or-later

import { onScopeDispose, watch } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { subscribeDirChange } from '@/modules/navigator/utils/dir-change-listener';
import normalizePath from '@/utils/normalize-path';
import { invalidateGalleryListings } from '../utils/gallery-listing';

export const GALLERY_WATCH_DEBOUNCE_MS = 1000;

interface SourceWatch {
  active: boolean;
  unsubscribe?: () => void;
}

/**
 * Watches the root folder of every Gallery source while the page is open.
 * The directory watcher is not recursive, so changes in sub folders are only found by Refresh.
 */
export function useGalleryWatcher(sources: () => readonly string[]) {
  const watches = new Map<string, SourceWatch>();
  const changed = new Set<string>();
  let timer: ReturnType<typeof setTimeout> | undefined;

  function scheduleInvalidate(path: string) {
    changed.add(path);
    clearTimeout(timer);
    timer = setTimeout(() => {
      invalidateGalleryListings([...changed]);
      changed.clear();
    }, GALLERY_WATCH_DEBOUNCE_MS);
  }

  function start(path: string) {
    const sourceWatch: SourceWatch = { active: true };
    watches.set(path, sourceWatch);

    invoke('watch_directory', { path }).then(() => {
      if (sourceWatch.active) {
        sourceWatch.unsubscribe = subscribeDirChange({
          getWatchedPath: () => path,
          onChange: () => scheduleInvalidate(path),
        });
      }
      else {
        void invoke('unwatch_directory', { path }).catch(() => {});
      }
    }).catch((error) => {
      console.error('Failed to watch Gallery folder:', error);
    });
  }

  function stop(path: string) {
    const sourceWatch = watches.get(path);
    watches.delete(path);

    if (!sourceWatch) return;

    sourceWatch.active = false;

    if (sourceWatch.unsubscribe) {
      sourceWatch.unsubscribe();
      void invoke('unwatch_directory', { path }).catch(() => {});
    }
  }

  watch(sources, (paths) => {
    const wanted = new Set(paths.map(normalizePath));

    for (const path of [...watches.keys()]) {
      if (!wanted.has(path)) stop(path);
    }

    for (const path of wanted) {
      if (!watches.has(path)) start(path);
    }
  }, { immediate: true });

  onScopeDispose(() => {
    clearTimeout(timer);
    changed.clear();

    for (const path of [...watches.keys()]) stop(path);
  });
}
