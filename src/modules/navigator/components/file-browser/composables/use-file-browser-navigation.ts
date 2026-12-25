// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  ref,
  shallowRef,
  toRaw,
  computed,
  watch,
  nextTick,
  onUnmounted,
  reactive,
  toRef,
} from 'vue';
import { useDocumentVisibility } from '@vueuse/core';
import { invoke } from '@tauri-apps/api/core';
import { homeDir } from '@tauri-apps/api/path';
import { openPathsDefault } from '@/utils/open-path-default';
import type { DirEntry, DirContents, ReadDirOptions } from '@/types/dir-entry';
import type { Tab } from '@/types/workspaces';
import { useWorkspacesStore, type TabHistory } from '@/stores/storage/workspaces';
import { useUserStatsStore } from '@/stores/storage/user-stats';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { useUserPathsStore } from '@/stores/storage/user-paths';
import { useLinkMetadataStore } from '@/stores/runtime/link-metadata';
import { useItemCountsStore } from '@/stores/runtime/item-counts';
import { usePlatformStore } from '@/stores/runtime/platform';
import {
  arePathsEquivalent,
  createMovedPathResolver,
  remapDirEntries,
  replacePathPrefix,
} from '@/utils/file-operation-paths';
import normalizePath, { getPathDisplayName } from '@/utils/normalize-path';
import { resolveNavigableItemTarget } from '@/utils/resolve-navigable-item-target';
import {
  buildVirtualDirectoryFromDrives,
  getNavigableParentPath,
  getNavigationPath,
  isVirtualDirectoryPath,
  isVirtualLocationPath,
  resolveDirectoryContents,
  getLocationsEntriesDisplaySignature,
} from '@/utils/virtual-locations';
import { sharedDrives } from '@/modules/home/composables/use-drives';
import { getFileBrowserSortReadDirOptions } from '@/modules/navigator/components/file-browser/utils/file-browser-sort-columns';
import { resolveNavigatorFolderSettings } from '@/modules/navigator/utils/resolve-navigator-folder-settings';
import { getViewModeLayout } from '@/modules/navigator/components/file-browser/utils/file-browser-view-modes';
import {
  createDefaultDirectoryResolveInput,
  resolveDefaultDirectory,
} from '@/utils/resolve-default-directory';
import {
  DIR_WATCHER_DEBOUNCE_MS,
  DIR_WATCHER_FIRST_DELAY_MS,
  DIR_WATCHER_HIDDEN_PAUSE_MS,
  DIR_WATCHER_HUNG_READ_MS,
  DIR_WATCHER_MAX_PAUSE_MS,
  type DirChangePayload,
} from '@/modules/navigator/constants/dir-watcher';
import { subscribeDirChange } from '@/modules/navigator/utils/dir-change-listener';
import { translateArchiveErrorMessage } from '@/utils/translate-archive-error-message';

const DIRECTORY_DWELL_TIME_MS = 3000;
const WATCHER_OPERATION_TIMEOUT_MS = 5000;

function dirWatcherDiagEnabled(): boolean {
  return import.meta.env.DEV && localStorage.getItem('VELA_DIR_WATCHER_DIAG') === '1';
}

function logDirWatcherDiag(message: string, details?: Record<string, unknown>) {
  if (!dirWatcherDiagEnabled()) {
    return;
  }

  if (details) {
    console.debug(`[dir-watcher-diag] ${message}`, details);
    return;
  }

  console.debug(`[dir-watcher-diag] ${message}`);
}

function buildDirContentsFromEntries(path: string, entries: DirEntry[]): DirContents {
  let totalCount = 0;

  for (const entry of entries) {
    if (entry.is_dir || entry.is_file) {
      totalCount += 1;
    }
  }

  return {
    path,
    entries,
    total_count: totalCount,
    opened_directory_times: {
      modified_time: 0,
      accessed_time: 0,
      created_time: 0,
    },
  };
}

export function useFileBrowserNavigation(
  tab: () => Tab | undefined,
  onFolderShown?: (dirEntry: DirEntry | null) => void,
  onSelectionClear?: (targetPath: string) => void,
  onEntriesUpdated?: (entriesByPath: ReadonlyMap<string, DirEntry>) => void,
  /** The rows must stay in place now, for example under a name field or a drag. */
  isListHeld?: () => boolean,
) {
  const workspacesStore = useWorkspacesStore();
  const userStatsStore = useUserStatsStore();
  const userSettingsStore = useUserSettingsStore();
  const userPathsStore = useUserPathsStore();
  const linkMetadataStore = useLinkMetadataStore();
  const itemCountsStore = useItemCountsStore();
  const platformStore = usePlatformStore();
  const documentVisibility = useDocumentVisibility();
  let preserveSelectionForPath: string | null = null;
  let consumedChildRenameToken: string | null = null;

  function getParentOfPath(path: string): string | null {
    return getNavigableParentPath(path, platformStore.currentPlatform);
  }

  async function directoryPathExists(path: string): Promise<boolean> {
    if (isVirtualDirectoryPath(getNavigationPath(path))) {
      return true;
    }

    try {
      await invoke('check_readable_dir', { path });
      return true;
    }
    catch {
      return false;
    }
  }

  const currentPath = ref('');
  // Shallow: a listing can hold 100k entries, which must not become reactive proxies.
  const dirContents = shallowRef<DirContents | null>(null);
  /** Counts the finished reads that were shown; a list from the cache does not count. */
  const shownReadCount = ref(0);
  const isLoading = ref(false);
  const isRefreshing = ref(false);
  const error = ref<string | null>(null);
  // The history belongs to the tab, so it survives when the layout rebuilds this file browser.
  const tabId = tab()?.id;
  const tabHistory = tabId
    ? workspacesStore.getTabHistory(tabId)
    : reactive<TabHistory>({
        paths: [],
        index: -1,
      });
  const history = toRef(tabHistory, 'paths');
  const historyIndex = toRef(tabHistory, 'index');
  const pathInput = ref('');
  let pendingDirectoryRecordTimer: ReturnType<typeof setTimeout> | null = null;
  let pendingDirectoryPath: string | null = null;

  let watchedPath: string | null = null;
  let unsubscribeDirChange: (() => void) | null = null;
  let watcherRefreshTimer: ReturnType<typeof setTimeout> | null = null;
  let watcherRefreshReadyAt = 0;
  let runningRead: symbol | null = null;
  // Set for a read after a change on disk. A read the user asked for can only be replaced by the user.
  let automaticReadStartedAt: number | null = null;
  let hungReadMs = DIR_WATCHER_HUNG_READ_MS;
  let shownAt = -1;
  let failedRead: {
    path: string;
    addToHistory: boolean;
    historyIndex?: number;
  } | null = null;
  let watcherValidationTimer: ReturnType<typeof setTimeout> | null = null;
  let watcherOperation = Promise.resolve();
  let startedWatcherOperations = 0;
  let readGeneration = 0;
  let silentRefreshGeneration = 0;
  let isDisposed = false;
  // Orders folder reads and watcher events: a read that starts after an event already shows its change.
  let changeOrder = 0;
  let lastDirChangeOrder = 0;
  // The shown listing: when its read started, and whether that read also dropped the cached link data and item counts.
  let shownReadOrder = 0;
  let shownReadInvalidatedMetadata = false;
  // The last folder signal that made the watch below read the shown folder again, and that folder.
  let handledDirectorySignal: readonly string[] | null = null;
  let handledDirectorySignalPath = '';

  function createReadDirOptions(path = currentPath.value): ReadDirOptions {
    const appliedFolderSettings = resolveNavigatorFolderSettings(
      userSettingsStore.userSettings.navigator,
      path,
    );

    return getFileBrowserSortReadDirOptions(
      appliedFolderSettings,
      getViewModeLayout(appliedFolderSettings.viewMode),
    );
  }

  function getReadDirOptionsSignature(options: ReadDirOptions): string {
    return [
      options.includeShortcutTargets ? 'shortcuts' : '',
      options.includeHardLinkCounts ? 'hard-links' : '',
      options.includeItemCounts ? 'items' : '',
      options.includeHiddenItemCounts ? 'hidden-item-counts' : '',
    ].join(':');
  }

  function shouldRefreshForReadDirOptions(options: ReadDirOptions): boolean {
    return Boolean(
      options.includeShortcutTargets
      || options.includeHardLinkCounts
      || options.includeItemCounts,
    );
  }

  function primeDirectoryMetadataCaches(contents: DirContents, options: ReadDirOptions): void {
    if (options.includeItemCounts) {
      itemCountsStore.primeItemCounts(contents.entries, {
        includeHiddenFiles: options.includeHiddenItemCounts ?? true,
      });
    }

    if (options.includeShortcutTargets || options.includeHardLinkCounts) {
      linkMetadataStore.primeMetadata(contents.entries, options);
    }
  }

  function invalidateDirectoryLinkMetadata(contents: DirContents): void {
    linkMetadataStore.invalidate(contents.entries.map(entry => entry.path));
  }

  function invalidateDirectoryItemCounts(contents: DirContents): void {
    itemCountsStore.invalidate(contents.entries.map(entry => entry.path));
  }

  function cancelPendingDirectoryRecord() {
    if (pendingDirectoryRecordTimer) {
      clearTimeout(pendingDirectoryRecordTimer);
      pendingDirectoryRecordTimer = null;
      pendingDirectoryPath = null;
    }
  }

  function schedulePendingDirectoryRecord(path: string) {
    cancelPendingDirectoryRecord();
    pendingDirectoryPath = path;
    pendingDirectoryRecordTimer = setTimeout(() => {
      if (pendingDirectoryPath === path) {
        userStatsStore.recordItemOpen(path, false);
      }

      pendingDirectoryRecordTimer = null;
      pendingDirectoryPath = null;
    }, DIRECTORY_DWELL_TIME_MS);
  }

  function enqueueWatcherOperation(operation: () => Promise<void>): Promise<void> {
    function run() {
      startedWatcherOperations += 1;
      return operation();
    }

    const result = watcherOperation.then(run, run);
    // A watch on an unresponsive network share can hang forever; the next operation must not wait for it.
    watcherOperation = Promise.race([
      result,
      new Promise(resolve => setTimeout(resolve, WATCHER_OPERATION_TIMEOUT_MS)),
    ]).then(() => {}, () => {});
    return result;
  }

  // The first change after a quiet time shows soon, steady changes only now and then. A waiting
  // refresh is not put off by more changes, or the list would stay old while a program writes.
  function scheduleWatcherRefresh() {
    const delay = Math.max(DIR_WATCHER_FIRST_DELAY_MS, watcherRefreshReadyAt - performance.now());
    watcherRefreshTimer ??= setTimeout(refreshAfterDirChange, delay);
  }

  // A full read that started after the last event already shows its change.
  function isLastDirChangeShown() {
    return shownReadInvalidatedMetadata && shownReadOrder > lastDirChangeOrder;
  }

  async function refreshAfterDirChange() {
    watcherRefreshTimer = null;
    const path = watchedPath;

    if (!currentPath.value || path !== currentPath.value || isLastDirChangeShown()) {
      return;
    }

    const startedAt = performance.now();

    if (runningRead && automaticReadStartedAt !== null && startedAt - automaticReadStartedAt >= hungReadMs) {
      // Twice as long next time, so a folder that is only very slow gets shown.
      runningRead = null;
      hungReadMs *= 2;
    }

    // The older result of a running read could replace a newer one. New rows would move the
    // renamed item away from under its name field, or another folder under a dragged file.
    if (runningRead || isListHeld?.() || startedAt < watcherRefreshReadyAt) {
      scheduleWatcherRefresh();
      return;
    }

    const startingReadGeneration = readGeneration;
    const hungReadTimer = setTimeout(() => {
      if (watchedPath === path && readGeneration === startingReadGeneration) {
        scheduleWatcherRefresh();
      }
    }, hungReadMs);
    await silentRefresh(undefined, true);
    clearTimeout(hungReadTimer);

    if (isDisposed || watchedPath !== path) {
      return;
    }

    const endedAt = performance.now();
    let pause = Math.min(Math.max(DIR_WATCHER_DEBOUNCE_MS, (endedAt - startedAt) * 5), DIR_WATCHER_MAX_PAUSE_MS);

    if (documentVisibility.value === 'hidden') {
      pause = DIR_WATCHER_HIDDEN_PAUSE_MS;
    }
    else if (shownAt >= startedAt) {
      // Shown during this read: a change that came meanwhile must not wait.
      pause = 0;
    }

    watcherRefreshReadyAt = endedAt + pause;

    // The result was dropped, for example because of a rename somewhere else.
    if (!isLastDirChangeShown()) {
      scheduleWatcherRefresh();
    }
  }

  // A waiting timer means that a change is not shown yet.
  watch(documentVisibility, (visibility) => {
    if (visibility !== 'visible') {
      return;
    }

    shownAt = performance.now();
    watcherRefreshReadyAt = 0;

    if (watcherRefreshTimer) {
      clearTimeout(watcherRefreshTimer);
      void refreshAfterDirChange();
    }
  });

  // A change in the watched folder refreshes it; a change of the folder or a parent checks that it still exists.
  function handleDirChange(payload: DirChangePayload) {
    if (payload.watchedPath === watchedPath) {
      lastDirChangeOrder = ++changeOrder;
      scheduleWatcherRefresh();
    }
    else if (currentPath.value) {
      if (watcherValidationTimer) {
        clearTimeout(watcherValidationTimer);
      }

      watcherValidationTimer = setTimeout(() => {
        validateCurrentPath();
        watcherValidationTimer = null;
      }, DIR_WATCHER_DEBOUNCE_MS);
    }
  }

  function startWatching(path: string): Promise<void> {
    const normalizedPath = normalizePath(path);

    return enqueueWatcherOperation(async () => {
      const operationNumber = startedWatcherOperations;

      if (isDisposed || normalizePath(currentPath.value) !== normalizedPath) {
        return;
      }

      if (watchedPath === normalizedPath) {
        logDirWatcherDiag('startWatching skipped already watching', { path: normalizedPath });
        return;
      }

      logDirWatcherDiag('startWatching begin', {
        path: normalizedPath,
        previousPath: watchedPath,
      });

      await stopWatchingImmediately();

      if (isDisposed || normalizePath(currentPath.value) !== normalizedPath) {
        return;
      }

      try {
        await invoke('watch_directory', { path: normalizedPath });

        // A watch that timed out in the queue and finished late must not replace a newer one.
        if (isDisposed
          || operationNumber !== startedWatcherOperations
          || normalizePath(currentPath.value) !== normalizedPath) {
          await invoke('unwatch_directory', { path: normalizedPath });
          return;
        }

        watchedPath = normalizedPath;

        logDirWatcherDiag('startWatching complete', { path: normalizedPath });

        unsubscribeDirChange ??= subscribeDirChange({
          getWatchedPath: () => watchedPath,
          onChange: handleDirChange,
        });
      }
      catch (error) {
        console.error('[dir-watcher-diag] Failed to start directory watcher:', error);
      }
    });
  }

  async function stopWatchingImmediately(): Promise<void> {
    watcherRefreshReadyAt = 0;

    if (watcherRefreshTimer) {
      clearTimeout(watcherRefreshTimer);
      watcherRefreshTimer = null;
    }

    if (watcherValidationTimer) {
      clearTimeout(watcherValidationTimer);
      watcherValidationTimer = null;
    }

    if (watchedPath) {
      const pathToStop = watchedPath;
      // Cleared first, so a stop that answers late cannot clear a newer watch.
      watchedPath = null;
      logDirWatcherDiag('stopWatching begin', { path: pathToStop });

      try {
        await invoke('unwatch_directory', { path: pathToStop });
        logDirWatcherDiag('stopWatching complete', { path: pathToStop });
      }
      catch (error) {
        console.error('[dir-watcher-diag] Failed to stop directory watcher:', error);
      }
    }
  }

  function stopWatching(): Promise<void> {
    return enqueueWatcherOperation(stopWatchingImmediately);
  }

  watch(sharedDrives, () => {
    if (!isVirtualDirectoryPath(currentPath.value) || !dirContents.value) {
      return;
    }

    const displayedSignature = getLocationsEntriesDisplaySignature(dirContents.value.entries);
    const liveDirectory = buildVirtualDirectoryFromDrives(currentPath.value, sharedDrives.value);

    if (!liveDirectory) {
      return;
    }

    const liveSignature = getLocationsEntriesDisplaySignature(liveDirectory.entries);

    if (displayedSignature === liveSignature) {
      return;
    }

    void silentRefresh();
  }, { deep: true });

  onUnmounted(() => {
    isDisposed = true;
    readGeneration += 1;
    cancelPendingDirectoryRecord();
    stopWatching();

    unsubscribeDirChange?.();
    unsubscribeDirChange = null;
  });

  const canGoBack = computed(() => historyIndex.value > 0);
  const canGoForward = computed(() => historyIndex.value < history.value.length - 1);

  function getCachedDirContentsForPath(path: string): DirContents | null {
    const currentTab = tab();

    if (!currentTab || currentTab.type !== 'directory') {
      return null;
    }

    if (normalizePath(currentTab.path) !== path) {
      return null;
    }

    if (currentTab.dirEntries.length === 0) {
      return null;
    }

    // The tab lives in a reactive store; the listing must stay raw (see `dirContents`).
    return buildDirContentsFromEntries(path, toRaw(currentTab.dirEntries));
  }

  function addHistoryEntry(path: string): void {
    history.value.splice(historyIndex.value + 1);
    history.value.push(path);
    historyIndex.value = history.value.length - 1;
  }

  function applyDirectoryContents(
    result: DirContents,
    readOptions: ReadDirOptions,
    options: {
      addToHistory: boolean;
      historyIndex?: number;
      invalidateLinkMetadata: boolean;
      readOrder: number;
    },
  ): void {
    if (options.invalidateLinkMetadata) {
      invalidateDirectoryLinkMetadata(result);
      invalidateDirectoryItemCounts(result);
    }

    primeDirectoryMetadataCaches(result, readOptions);
    dirContents.value = result;
    shownReadCount.value += 1;
    hungReadMs = DIR_WATCHER_HUNG_READ_MS;
    shownReadOrder = options.readOrder;
    shownReadInvalidatedMetadata = options.invalidateLinkMetadata;
    currentPath.value = result.path;
    pathInput.value = result.path;

    const currentTab = tab();

    if (currentTab) {
      currentTab.path = result.path;
      currentTab.dirEntries = result.entries;

      currentTab.name = isVirtualLocationPath(result.path)
        ? result.path
        : (getPathDisplayName(result.path) || result.path);
    }

    if (options.addToHistory) {
      addHistoryEntry(result.path);
    }
    else if (options.historyIndex !== undefined) {
      historyIndex.value = options.historyIndex;
    }

    nextTick(() => {
      onFolderShown?.(currentDirEntry.value);
    });
  }

  function omitTemporaryRenameEntries(result: DirContents): DirContents {
    const entries = result.entries.filter(entry => !entry.name.startsWith('.vela-rename-'));

    if (entries.length === result.entries.length) {
      return result;
    }

    return {
      ...result,
      entries,
      total_count: entries.length,
    };
  }

  /** Replaces the entries of a `from_directory` listing whose size or times were out of date. */
  async function updateOutdatedEntries(shown: DirContents, options: ReadDirOptions, readAtMs: number): Promise<void> {
    const generation = readGeneration;
    const outdated = await invoke<DirEntry[]>('get_outdated_dir_entries', {
      path: shown.path,
      options,
      readAtMs,
    }).catch((error) => {
      console.error('Failed to look for outdated entries:', error);
      return [];
    });

    if (isDisposed || generation !== readGeneration || dirContents.value !== shown || outdated.length === 0) {
      return;
    }

    const currentByPath = new Map(outdated.map(entry => [entry.path, entry]));
    const entries = shown.entries.map(entry => currentByPath.get(entry.path) ?? entry);
    dirContents.value = {
      ...shown,
      entries,
    };

    onEntriesUpdated?.(currentByPath);
    const currentTab = tab();

    // Another folder can be on its way into this tab already.
    if (currentTab && normalizePath(currentTab.path) === normalizePath(shown.path)) {
      currentTab.dirEntries = entries;
    }
  }

  /**
   * Reads the shown folder again without the loading view.
   * `directorySignalBefore`: the folder signal from before the caller's operation. When that operation
   * signalled this folder, the watch on the signal has already started a newer read, so no second one starts.
   * `isAutomatic`: a change on disk asked for the read, so the Refresh button does not show it.
   */
  async function silentRefresh(directorySignalBefore?: readonly string[] | null, isAutomatic = false): Promise<void> {
    // Counts only refreshes that read: a skipped one must not drop the result of a running read.
    let requestGeneration = silentRefreshGeneration;
    const startingReadGeneration = readGeneration;
    const startingRenameEpoch = workspacesStore.pathRenameEpoch;
    const refreshPath = currentPath.value;
    const refreshTabId = tab()?.id;

    if (!refreshPath) {
      return;
    }

    function isStale(): boolean {
      const currentTab = tab();

      return isDisposed
        || requestGeneration !== silentRefreshGeneration
        || startingReadGeneration !== readGeneration
        || currentPath.value !== refreshPath
        || currentTab?.id !== refreshTabId
        || workspacesStore.pathRenameEpoch !== startingRenameEpoch
        || Boolean(currentTab && normalizePath(currentTab.path) !== normalizePath(refreshPath));
    }

    // Watchers of the signals an operation just sent run first. When one of them starts a read,
    // or a later refresh is asked for, this result would be dropped anyway, so no read starts.
    await nextTick();

    const latestDirectorySignal = workspacesStore.lastModifiedDirectoryPaths;

    if (
      isStale()
      || (
        directorySignalBefore !== undefined
        && latestDirectorySignal !== directorySignalBefore
        && latestDirectorySignal === handledDirectorySignal
        && handledDirectorySignalPath === refreshPath
      )
    ) {
      return;
    }

    requestGeneration = ++silentRefreshGeneration;
    isRefreshing.value = !isAutomatic;
    const read = runningRead = Symbol('read');
    automaticReadStartedAt = isAutomatic ? performance.now() : null;

    try {
      const readOptions = createReadDirOptions(refreshPath);
      const virtualDirectory = buildVirtualDirectoryFromDrives(refreshPath, sharedDrives.value);
      const readOrder = ++changeOrder;
      const result = virtualDirectory
        ? virtualDirectory
        : await resolveDirectoryContents(refreshPath, readOptions).catch(async (readError: unknown) => {
            if (!isAutomatic) {
              throw readError;
            }

            // A program can delete the folder and create it again.
            await new Promise(resolve => setTimeout(resolve, DIR_WATCHER_DEBOUNCE_MS));

            if (isStale()) {
              throw readError;
            }

            return resolveDirectoryContents(refreshPath, readOptions);
          });

      const currentTab = tab();

      if (isStale() || (isAutomatic && isListHeld?.())) {
        return;
      }

      const visibleResult = omitTemporaryRenameEntries(result);
      invalidateDirectoryLinkMetadata(visibleResult);
      invalidateDirectoryItemCounts(visibleResult);
      primeDirectoryMetadataCaches(visibleResult, readOptions);
      dirContents.value = visibleResult;
      shownReadCount.value += 1;
      hungReadMs = DIR_WATCHER_HUNG_READ_MS;
      shownReadOrder = readOrder;
      shownReadInvalidatedMetadata = true;

      if (currentTab) {
        currentTab.dirEntries = visibleResult.entries;
      }

      onFolderShown?.(currentDirEntry.value);
    }
    catch {
      if (isStale()) {
        return;
      }

      await navigateToNearestExistingAncestor();
    }
    finally {
      if (runningRead === read) {
        runningRead = null;
      }

      if (
        !isDisposed
        && requestGeneration === silentRefreshGeneration
        && startingReadGeneration === readGeneration
      ) {
        isRefreshing.value = false;
      }
    }
  }

  /**
   * Stops when another navigation started after `generation` (callers pass the one from before
   * their own check), and climbs on when a parent vanishes before its read.
   */
  async function navigateToNearestExistingAncestor(startingGeneration = readGeneration): Promise<void> {
    let generation = startingGeneration;
    // A newer refresh of this folder decides on its own whether the folder is gone.
    const refreshGeneration = silentRefreshGeneration;

    function isStale(): boolean {
      return isDisposed || readGeneration !== generation || silentRefreshGeneration !== refreshGeneration;
    }

    let pathToTry = getParentOfPath(currentPath.value);

    while (pathToTry) {
      const pathIsAccessible = await directoryPathExists(pathToTry);

      if (isStale()) {
        return;
      }

      if (pathIsAccessible) {
        await readDir(pathToTry);

        // readDir starts one read; a later one is newer navigation.
        if (isDisposed || readGeneration !== generation + 1 || !error.value) {
          return;
        }

        generation = readGeneration;
      }

      pathToTry = getParentOfPath(pathToTry);
    }

    if (!isStale()) {
      await navigateToDefaultDirectory(isStale);
    }
  }

  async function validateCurrentPath(): Promise<void> {
    if (!currentPath.value) return;

    const generation = readGeneration;
    const pathIsAccessible = await directoryPathExists(currentPath.value);

    if (!pathIsAccessible) {
      await navigateToNearestExistingAncestor(generation);
    }
  }

  const parentPath = computed(() => {
    if (!currentPath.value) return null;
    return getParentOfPath(currentPath.value);
  });

  const currentDirEntry = computed<DirEntry | null>(() => {
    if (!dirContents.value) return null;
    const name = getPathDisplayName(currentPath.value) || currentPath.value;
    const times = dirContents.value.opened_directory_times;
    return {
      name,
      path: currentPath.value,
      is_dir: true,
      is_file: false,
      is_hidden: false,
      is_symlink: false,
      size: 0,
      created_time: times.created_time,
      modified_time: times.modified_time,
      accessed_time: times.accessed_time,
      item_count: dirContents.value.entries.length,
      ext: null,
      mime: null,
    };
  });

  // historyIndex: the Back/Forward cursor to set once the folder is loaded.
  async function readDir(
    path: string,
    addToHistory = true,
    forceLoading = false,
    invalidateLinkMetadata = false,
    historyIndex?: number,
  ) {
    const requestGeneration = ++readGeneration;
    const normalizedPath = getNavigationPath(path);
    const preserveSelection = preserveSelectionForPath !== null
      && normalizePath(preserveSelectionForPath) === normalizedPath;
    const isNewDirectory = normalizedPath !== currentPath.value && !preserveSelection;
    const cachedContents = !forceLoading
      ? getCachedDirContentsForPath(normalizedPath)
      : null;

    if (cachedContents) {
      dirContents.value = cachedContents;
      shownReadOrder = 0;
      currentPath.value = cachedContents.path;
      pathInput.value = cachedContents.path;
      isLoading.value = false;
      isRefreshing.value = true;
    }
    else {
      isLoading.value = forceLoading || isNewDirectory || !dirContents.value;
    }

    error.value = null;
    const read = runningRead = Symbol('read');
    automaticReadStartedAt = null;

    if (!preserveSelection) {
      onSelectionClear?.(normalizedPath);
    }

    // Not awaited: a hanging watcher must not block the folder from loading.
    if (watchedPath && watchedPath !== normalizedPath) {
      logDirWatcherDiag('readDir stopping watcher before navigation', {
        from: watchedPath,
        to: normalizedPath,
      });
      void stopWatching();
    }

    try {
      logDirWatcherDiag('readDir loading directory', { path: normalizedPath });
      // The first look at a folder shows what Windows keeps in the folder itself, which takes a
      // fraction of the time. A folder that is already shown is read exactly, so its sizes do not
      // jump back.
      const readOptions = {
        ...createReadDirOptions(normalizedPath),
        fromDirectory: isNewDirectory && !cachedContents,
      };
      const readOrder = ++changeOrder;
      const readAtMs = Date.now();
      const result = await resolveDirectoryContents(normalizedPath, readOptions);

      if (isDisposed || requestGeneration !== readGeneration) {
        return;
      }

      applyDirectoryContents(result, readOptions, {
        addToHistory,
        historyIndex,
        invalidateLinkMetadata,
        readOrder,
      });

      isLoading.value = false;
      isRefreshing.value = false;

      // A change came during this read, and its own refresh was already shown before it.
      if (watchedPath === result.path && lastDirChangeOrder > readOrder) {
        scheduleWatcherRefresh();
      }

      if (result.from_directory) {
        void updateOutdatedEntries(result, readOptions, readAtMs);
      }

      // Archive folders are not watched; Vela refreshes them after its own changes.
      if (!isVirtualDirectoryPath(result.path) && !result.archive) {
        logDirWatcherDiag('readDir starting watcher after load', {
          path: result.path,
          entryCount: result.entries.length,
        });
        startWatching(result.path);
      }
    }
    catch (caughtError: unknown) {
      if (isDisposed || requestGeneration !== readGeneration) {
        return;
      }

      const errorMessage = caughtError instanceof Error ? caughtError.message : String(caughtError);
      error.value = translateArchiveErrorMessage(errorMessage);
      failedRead = {
        path: normalizedPath,
        addToHistory,
        historyIndex,
      };
      console.error(caughtError);
    }
    finally {
      if (runningRead === read) {
        runningRead = null;
      }

      if (!isDisposed && requestGeneration === readGeneration) {
        isLoading.value = false;
        isRefreshing.value = false;
      }
    }
  }

  function schedulePendingDirectoryRecordIfCurrent(path: string): void {
    if (!error.value && normalizePath(currentPath.value) === normalizePath(path)) {
      schedulePendingDirectoryRecord(path);
    }
  }

  async function navigateToPath(path: string) {
    cancelPendingDirectoryRecord();
    await readDir(path);
    schedulePendingDirectoryRecordIfCurrent(path);
  }

  async function navigateToEntry(entry: DirEntry) {
    if (entry.is_dir) {
      await navigateToPath(entry.path);
    }
  }

  async function navigateToParent() {
    if (!parentPath.value) {
      return;
    }

    const targetPath = parentPath.value;
    cancelPendingDirectoryRecord();
    await readDir(targetPath);
    schedulePendingDirectoryRecordIfCurrent(targetPath);
  }

  async function navigateToDefaultDirectory(isStale = () => false) {
    const defaultPath = await resolveDefaultDirectory({
      ...createDefaultDirectoryResolveInput(
        userSettingsStore.userSettings.navigator.defaultDirectory,
        userPathsStore.userPaths.homeDir || normalizePath(await homeDir()),
      ),
      pathExists: candidatePath => invoke<boolean>('path_exists', { path: candidatePath }),
    });

    if (!isStale()) {
      await navigateToPath(defaultPath);
    }
  }

  async function navigateToHome() {
    await navigateToPath(
      userPathsStore.userPaths.homeDir || normalizePath(await homeDir()),
    );
  }

  // The cursor moves only when the folder is loaded. A file browser rebuilt meanwhile still sees the
  // old cursor next to the old tab path, so it does not add a history entry and drop Forward.
  async function goToHistoryIndex(targetIndex: number) {
    cancelPendingDirectoryRecord();
    const targetPath = history.value[targetIndex];
    await readDir(targetPath, false, false, false, targetIndex);
    schedulePendingDirectoryRecordIfCurrent(targetPath);
  }

  async function goBack() {
    if (canGoBack.value) {
      await goToHistoryIndex(historyIndex.value - 1);
    }
  }

  async function goForward() {
    if (canGoForward.value) {
      await goToHistoryIndex(historyIndex.value + 1);
    }
  }

  async function refresh() {
    cancelPendingDirectoryRecord();

    if (currentPath.value) {
      await readDir(currentPath.value, false, true, true);
    }
  }

  /** Reads the folder of the error view again, which can be another one than the current folder. */
  async function retryFailedRead() {
    if (failedRead) {
      const { path, addToHistory, historyIndex } = failedRead;
      await readDir(path, addToHistory && path !== currentPath.value, true, true, historyIndex);
    }
  }

  async function openFiles(paths: string[]) {
    const navigableItemTargets = await Promise.all(
      paths.map(path => resolveNavigableItemTarget(path, true)),
    );
    const filePaths = navigableItemTargets
      .filter(navigableItemTarget => navigableItemTarget.opensAsFile)
      .map(navigableItemTarget => navigableItemTarget.targetPath);

    if (filePaths.length === 0) {
      if (navigableItemTargets[0]) {
        await navigateToPath(navigableItemTargets[0].targetPath);
      }

      return;
    }

    if (!await openPathsDefault(filePaths)) return;

    for (const filePath of filePaths) {
      userStatsStore.recordItemOpen(filePath, true, dirContents.value?.entries.find(entry => entry.path === filePath)?.modified_time);
    }
  }

  async function openFile(path: string) {
    await openFiles([path]);
  }

  /** Keeps the folder of a tab whose drive or share is not connected, so it opens again later. */
  async function handleUnreadableTabFolder(path: string, addToHistory: boolean) {
    const generation = readGeneration;
    const exists = await invoke<boolean | null>('path_exists_with_timeout', {
      path,
      directoryOnly: true,
    }).catch(() => false);

    if (isDisposed || generation !== readGeneration) {
      return;
    }

    if (exists !== null) {
      await navigateToDefaultDirectory();
      return;
    }

    currentPath.value = path;
    pathInput.value = path;

    if (addToHistory) {
      addHistoryEntry(path);
    }
  }

  async function init() {
    const currentTab = tab();

    if (currentTab?.path) {
      const isNewInHistory = !arePathsEquivalent(history.value[historyIndex.value] ?? '', currentTab.path);
      await readDir(currentTab.path, isNewInHistory);

      if (error.value) {
        await handleUnreadableTabFolder(getNavigationPath(currentTab.path), isNewInHistory);
      }
      else {
        schedulePendingDirectoryRecordIfCurrent(currentTab.path);
      }
    }
    else {
      await navigateToDefaultDirectory();
    }
  }

  function applyRenamedPathToVisibleEntries(oldPath: string, newPath: string) {
    if (!dirContents.value) {
      return;
    }

    const updatedDirectoryPath = replacePathPrefix(dirContents.value.path, oldPath, newPath);
    const entries = remapDirEntries(dirContents.value.entries, oldPath, newPath);

    // Unrelated listings keep their object, so sorting and grouping do not run again
    if (!entries && (updatedDirectoryPath ?? dirContents.value.path) === dirContents.value.path) {
      return;
    }

    dirContents.value = {
      ...dirContents.value,
      path: updatedDirectoryPath ?? dirContents.value.path,
      entries: entries ?? dirContents.value.entries,
    };
  }

  watch(() => workspacesStore.lastRenamedPath, async (renamed) => {
    if (!renamed || !currentPath.value) return;

    const pathBeforeRename = currentPath.value;
    applyRenamedPathToVisibleEntries(renamed.oldPath, renamed.newPath);

    const updatedPath = replacePathPrefix(pathBeforeRename, renamed.oldPath, renamed.newPath);

    if (!updatedPath || normalizePath(updatedPath) === normalizePath(pathBeforeRename)) {
      return;
    }

    preserveSelectionForPath = updatedPath;

    try {
      await readDir(updatedPath, false);
    }
    finally {
      preserveSelectionForPath = null;
    }
  });

  watch(() => workspacesStore.lastMovedPaths, async (movedPaths) => {
    if (!movedPaths || !currentPath.value) return;

    const updatedPath = createMovedPathResolver(movedPaths)(currentPath.value);

    if (updatedPath) {
      await readDir(updatedPath, false);
    }
  });

  watch(() => workspacesStore.lastDeletedPaths, async (deletedPaths) => {
    if (!deletedPaths || !currentPath.value) return;

    const isAffected = deletedPaths.some(deletedPath =>
      currentPath.value === deletedPath || currentPath.value.startsWith(deletedPath + '/'),
    );

    if (isAffected) {
      await navigateToNearestExistingAncestor();
    }
  });

  watch(() => workspacesStore.lastModifiedDirectoryPaths, async (modifiedPaths) => {
    if (!modifiedPaths || !currentPath.value) return;

    if (modifiedPaths.some(path => arePathsEquivalent(path, currentPath.value))) {
      const renamed = workspacesStore.lastRenamedPath;
      const renamedParent = renamed === null ? null : getParentOfPath(renamed.newPath);
      const renameToken = renamed === null
        ? null
        : `${renamed.oldPath}\0${renamed.newPath}`;
      // The refresh after a child rename would otherwise clear the selection that
      // was just remapped onto the new name. Preserve it for that one refresh.
      const preserveChildRename = renamed !== null
        && renamedParent !== null
        && renameToken !== consumedChildRenameToken
        && arePathsEquivalent(renamedParent, currentPath.value);

      if (preserveChildRename) {
        consumedChildRenameToken = renameToken;
        preserveSelectionForPath = currentPath.value;
      }

      try {
        handledDirectorySignal = modifiedPaths;
        handledDirectorySignalPath = currentPath.value;
        await readDir(currentPath.value, false, false, true);
      }
      finally {
        if (preserveChildRename) {
          preserveSelectionForPath = null;
        }
      }
    }
  });

  watch(
    () => createReadDirOptions(),
    (readOptions, previousReadOptions) => {
      if (!currentPath.value || !dirContents.value) {
        return;
      }

      if (
        shouldRefreshForReadDirOptions(readOptions)
        && getReadDirOptionsSignature(readOptions) !== getReadDirOptionsSignature(previousReadOptions)
      ) {
        void silentRefresh();
      }
    },
  );

  return {
    currentPath,
    dirContents,
    shownReadCount,
    isLoading,
    isRefreshing,
    error,
    pathInput,
    canGoBack,
    canGoForward,
    parentPath,
    readDir,
    silentRefresh,
    navigateToPath,
    navigateToEntry,
    navigateToParent,
    navigateToHome,
    goBack,
    goForward,
    refresh,
    retryFailedRead,
    openFile,
    openFiles,
    init,
  };
}
