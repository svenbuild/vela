// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { Channel, invoke } from '@tauri-apps/api/core';
import {
  computed, onScopeDispose, ref, shallowRef, watch, type Ref,
} from 'vue';
import type { DirEntry } from '@/types/dir-entry';
import { fromDirEntryTable, type DirEntryTable } from '@/utils/dir-entry-table';
import uniqueId from '@/utils/unique-id';
import { useDirSizesStore } from '@/stores/runtime/dir-sizes';
import { useWorkspacesStore } from '@/stores/storage/workspaces';
import { recordLifetimeStat } from '@/stores/storage/lifetime-stats-hooks';
import { createMovedPathResolver, remapDirEntries, remapDirEntry } from '@/utils/file-operation-paths';
import { createParentPathLookup, isSameOrDescendantPath, toNativePathSeparators } from '@/utils/normalize-path';
import { parseQuickSearchQuery } from '../utils/file-browser-quick-search-query';
import { createFileBrowserQuickSearchMatcher } from '../utils/file-browser-entry-quick-search';

export const FOLDER_SEARCH_DELAY_MS = 150;
export const FOLDER_SEARCH_PAGE_SIZE = 10_000;

type FolderSearchBatch = {
  entries: DirEntry[] | DirEntryTable;
  scanned: number;
  done: boolean;
};

/**
 * The folder of a result below `root`, like `Firma/2026`; none for a result directly in `root`.
 * A This PC result (no `root`) shows its whole folder, like `/etc` or `C:/Windows`.
 */
export function getFolderSearchResultFolder(root: string | null, path: string): string | undefined {
  if (root === null) {
    const folder = path.slice(0, path.lastIndexOf('/'));
    return toNativePathSeparators(folder === '' || folder.endsWith(':') ? `${folder}/` : folder);
  }

  const base = root.endsWith('/') ? root : `${root}/`;
  const relative = path.startsWith(base) ? path.slice(base.length) : path;
  const slash = relative.lastIndexOf('/');
  return slash > 0 ? toNativePathSeparators(relative.slice(0, slash)) : undefined;
}

/**
 * A column prefix without a value, like `size:` from the column buttons, or with only an
 * operator, like `size:>`, searches nothing yet.
 */
export function hasSearchText(query: string): boolean {
  const parsed = parseQuickSearchQuery(query);
  return parsed.property === null ? parsed.value !== '' : !/^[\s<>=!]*$/.test(parsed.value);
}

export type FolderSearchState = 'idle' | 'searching' | 'paused' | 'stopped' | 'done';

/**
 * "Include subfolders" in the filter bar: searches `root` and everything below it while the
 * query is set; with "This PC", the whole system drive instead. Each change cancels the running search and starts a new one after a short pause.
 * The Rust walker sends matches in batches; at every 10,000 results it pauses until Load more.
 */
export function useFolderSearch(options: {
  root: Ref<string>;
  query: Ref<string>;
  focusRequested?: Ref<boolean>;
  enabled: Ref<boolean>;
  thisPc: Ref<boolean>;
}) {
  const dirSizesStore = useDirSizesStore();
  const workspacesStore = useWorkspacesStore();
  const searchId = uniqueId();
  const results = shallowRef<{ entries: DirEntry[] } | null>(null);
  const state = ref<FolderSearchState>('idle');
  const scanned = ref(0);
  let generation = 0;
  let resultLimit = FOLDER_SEARCH_PAGE_SIZE;
  let found: DirEntry[] = [];
  let walkDone = false;
  let startTimer: ReturnType<typeof setTimeout> | undefined;

  const isActive = computed(() => results.value !== null);
  const isRunning = computed(() => state.value === 'searching');

  // Batches of an older search still in flight are dropped by their generation.
  function forgetRunning() {
    clearTimeout(startTimer);
    generation += 1;
  }

  function cancelRunning() {
    forgetRunning();

    if (state.value === 'searching' || state.value === 'paused') {
      void invoke('cancel_folder_search', { searchId });
      state.value = 'stopped';
    }
  }

  // The walker sends a few batches more before the pause reaches it; the list shows only up to
  // the limit and keeps the rest for Load more.
  function showFound() {
    results.value = { entries: found.length > resultLimit ? found.slice(0, resultLimit) : found };

    if (walkDone && found.length <= resultLimit) {
      state.value = 'done';
    }
    else if (found.length >= resultLimit) {
      if (state.value === 'searching' && !walkDone) {
        void invoke('set_folder_search_paused', {
          searchId,
          paused: true,
        });
      }

      state.value = 'paused';
    }
  }

  // Renames, moves and deletes made in Vela update the results, so no result points to an old path.
  function updateFound(entries: DirEntry[] | null) {
    if (entries && results.value) {
      found = entries;
      results.value = { entries: found.length > resultLimit ? found.slice(0, resultLimit) : found };
    }
  }

  watch(() => workspacesStore.lastRenamedPath, (renamed) => {
    if (renamed) {
      updateFound(remapDirEntries(found, renamed.oldPath, renamed.newPath));
    }
  });

  watch(() => workspacesStore.lastMovedPaths, (movedPaths) => {
    if (!movedPaths) {
      return;
    }

    const resolve = createMovedPathResolver(movedPaths);
    updateFound(found.flatMap((entry) => {
      const newPath = resolve(entry.path);

      if (!newPath) {
        return [entry];
      }

      const staysInSearch = options.thisPc.value || isSameOrDescendantPath(newPath, options.root.value);
      return staysInSearch ? [remapDirEntry(entry, entry.path, newPath)] : [];
    }));
  });

  watch(() => workspacesStore.lastDeletedPaths, (deletedPaths) => {
    if (deletedPaths) {
      const deletedLookup = createParentPathLookup(deletedPaths);
      updateFound(found.filter(entry => !deletedLookup.isSameOrInside(entry.path)));
    }
  });

  // Starting under the same id cancels the previous walk in Rust, so no cancel call is sent
  // here: it could arrive after the start and cancel the new search.
  function start() {
    forgetRunning();
    const thisGeneration = generation;
    const trimmed = options.query.value.trim();
    const parsed = parseQuickSearchQuery(trimmed);
    // A column prefix needs every entry's details, so Rust sends all entries and the column filter
    // of the folder view picks the matches here. A name only needs the text.
    const nameQuery = parsed.property === null ? trimmed : parsed.property === 'name' ? parsed.value.trim() : null;
    const matches = nameQuery === null ? createFileBrowserQuickSearchMatcher(trimmed, dirSizesStore) : null;
    found = [];
    walkDone = false;

    // One search session counts once, however often the text changes.
    if (!results.value) {
      recordLifetimeStat({ kind: 'search' });
    }

    results.value = { entries: found };
    scanned.value = 0;
    state.value = 'searching';
    resultLimit = FOLDER_SEARCH_PAGE_SIZE;

    const onBatch = new Channel<FolderSearchBatch>();

    onBatch.onmessage = (batch) => {
      if (thisGeneration !== generation) {
        return;
      }

      for (const entry of fromDirEntryTable(batch.entries)) {
        // A folder size may still be calculated: the folder stays, and the list filter, which
        // updates with the sizes, decides whether it shows.
        if (!matches || matches(entry) || (entry.is_dir && parsed.property === 'size')) {
          found.push(entry);
        }
      }

      scanned.value = batch.scanned;
      walkDone = batch.done;
      showFound();
    };

    void invoke('start_folder_search', {
      searchId,
      root: options.root.value,
      query: nameQuery,
      // An items: filter needs the item count of each folder before it can match.
      itemCounts: parsed.property === 'items',
      thisPc: options.thisPc.value,
      onBatch,
    }).catch(() => {
      if (thisGeneration === generation) {
        state.value = 'stopped';
      }
    });
  }

  function scheduleStart() {
    cancelRunning();
    startTimer = setTimeout(start, FOLDER_SEARCH_DELAY_MS);
  }

  /** Stops the walk and keeps the results found so far. */
  function stop() {
    if (state.value !== 'searching' && state.value !== 'paused') {
      return false;
    }

    cancelRunning();
    return true;
  }

  /** Lets a search paused at the result limit find the next 10,000. */
  function loadMore() {
    if (state.value !== 'paused') {
      return;
    }

    resultLimit += FOLDER_SEARCH_PAGE_SIZE;

    if (!walkDone) {
      state.value = 'searching';
      void invoke('set_folder_search_paused', {
        searchId,
        paused: false,
      });
    }

    showFound();
  }

  function end() {
    cancelRunning();
    results.value = null;
    scanned.value = 0;
    state.value = 'idle';
  }

  watch(
    () => [options.enabled.value, options.thisPc.value, options.root.value, options.query.value.trim()] as const,
    ([enabled, , , query], [wasEnabled, , , previousQuery]) => {
      if (!enabled || !hasSearchText(query)) {
        end();
      }
      else if (!wasEnabled && !previousQuery && options.focusRequested?.value) {
        // A restored search is already complete. Only typing needs a pause.
        start();
      }
      else {
        scheduleStart();
      }
    },
  );

  onScopeDispose(end);

  return {
    results,
    state,
    scanned,
    isActive,
    isRunning,
    stop,
    loadMore,
    restart: start,
  };
}

export type FolderSearch = ReturnType<typeof useFolderSearch>;
