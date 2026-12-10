// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  ref, computed, nextTick, toRef, onUnmounted, watch,
} from 'vue';
import type { Ref, ComputedRef, ComponentPublicInstance } from 'vue';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { useDismissalLayerStore } from '@/stores/runtime/dismissal-layer';
import { useQuickViewStore } from '@/stores/runtime/quick-view';
import { useGlobalSearchStore } from '@/stores/runtime/global-search';
import { useWorkspacesStore } from '@/stores/storage/workspaces';
import { NAVIGATOR_LIST_INLINE_SCROLL_NAMESPACE, getScrollRestorationKey, useScrollRestorationStore } from '@/stores/runtime/scroll-restoration';
import { usePlatformStore } from '@/stores/runtime/platform';
import { getNavigableParentPath } from '@/utils/virtual-locations';
import { useScrollRestoration } from '@/composables/use-scroll-restoration';
import { useTextDirection } from '@/composables/use-text-direction';
import type { DirEntry, DirContents } from '@/types/dir-entry';
import type { NavigatorGrouping } from '@/types/user-settings';
import type { Tab } from '@/types/workspaces';
import { useFileBrowserNavigation } from './use-file-browser-navigation';
import { useFileBrowserSelection } from './use-file-browser-selection';
import { useFileBrowserEntries } from './use-file-browser-entries';
import { useFileBrowserFilter, watchFilterFirstMatch } from './use-file-browser-filter';
import { getFolderSearchResultFolder, useFolderSearch, type FolderSearch } from './use-folder-search';
import { useFileBrowserTypeahead } from './use-file-browser-typeahead';
import { useFileBrowserFocus } from './use-file-browser-focus';
import { useFileBrowserDialogs } from './use-file-browser-dialogs';
import { useFileBrowserActions } from './use-file-browser-actions';
import { useFileBrowserKeyboardNavigation } from './use-file-browser-keyboard-navigation';
import { useFileBrowserFolderMemory } from './use-file-browser-folder-memory';
import { useFileBrowserLifecycle } from './use-file-browser-lifecycle';
import { useFileBrowserLinkMetadata } from './use-file-browser-link-metadata';
import { useFileBrowserItemCounts } from './use-file-browser-item-counts';
import { useFileBrowserDirSizes } from './use-file-browser-dir-sizes';
import { parseQuickSearchQuery } from '../utils/file-browser-quick-search-query';
import { useFileBrowserDrag } from './use-file-browser-drag';
import { useFileBrowserInternalDropHandler } from './use-file-browser-internal-drop';
import { useFileBrowserExternalDrop } from './use-file-browser-external-drop';
import { useFileBrowserVirtualLayout } from './use-file-browser-virtual-layout';
import { useFileBrowserBoxSelection } from './use-file-browser-box-selection';
import { useNavigatorImageThumbnails } from '@/modules/navigator/composables/use-navigator-image-thumbnails';
import { useVideoThumbnails } from './use-video-thumbnails';
import { getFileBrowserEntryOrder } from '../file-browser-entry-groups';
import { findNearestRectIndex } from '../utils/nearest-rect';
import { isKeyForFileList } from '../utils/file-browser-key-target';
import { getVirtualRowEntries } from '../utils/file-browser-virtual-rows';
import {
  getNavigatorSortSettingsForLayout,
  type NavigatorSortSource,
} from '@/modules/navigator/components/file-browser/utils/file-browser-sort-columns';
import { resolveNavigatorFolderSettings } from '@/modules/navigator/utils/resolve-navigator-folder-settings';
import { getViewModeLayout } from '@/modules/navigator/components/file-browser/utils/file-browser-view-modes';
import type { NavigatorViewMode } from '@/types/user-settings';

function createNavigatorSortSettingsComputed(
  getSource: () => NavigatorSortSource,
  layout: () => 'list' | 'grid' | undefined,
) {
  return computed(() => getNavigatorSortSettingsForLayout(getSource(), layout()));
}

function shouldApplyNavigatorSort(layout: 'list' | 'grid' | undefined) {
  return layout === 'list' || layout === 'grid';
}

function getLayoutGetter(options: UseFileBrowserOptions) {
  return () => getViewModeLayout(options.viewMode());
}

export interface UseFileBrowserOptions {
  tab: () => Tab | undefined;
  viewMode: () => NavigatorViewMode | undefined;
  externalEntries?: () => DirEntry[];
  basePath?: () => string;
  onSelectedEntriesChange: (entries: DirEntry[]) => void;
  onCurrentDirEntryChange: (entry: DirEntry | null) => void;
  onOpenEntry: (entry: DirEntry) => void;
  componentRef: Ref<HTMLElement | null>;
  isDefaultPane?: boolean;
  isActivePane?: () => boolean;
  entryDescription?: (entry: DirEntry) => string | undefined;
  scrollStateKey?: () => string | undefined;
  entryFilter?: () => ((entry: DirEntry) => boolean) | undefined;
  interceptFileOpen?: boolean;
}

interface DataSource {
  entries: ComputedRef<DirEntry[]>;
  grouping: ComputedRef<NavigatorGrouping>;
  currentPath: ComputedRef<string>;
  isDirectoryEmpty: ComputedRef<boolean>;
  dirContents: Ref<DirContents | null>;
  isLoading: Ref<boolean>;
  isRefreshing: Ref<boolean>;
  error: Ref<string | null>;
  pathInput: Ref<string>;
  canGoBack: Ref<boolean> | ComputedRef<boolean>;
  canGoForward: Ref<boolean>;
  parentPath: ComputedRef<string | null> | Ref<string | null>;
  navigateToPath: (path: string) => Promise<void>;
  navigateToEntry: (entry: DirEntry) => Promise<void>;
  navigateToParent: () => Promise<void>;
  navigateToHome: () => Promise<void>;
  goBack: () => void;
  goForward: () => void;
  refresh: () => void;
  handlePathSubmit: () => Promise<void>;
  openFile: (path: string) => Promise<void>;
  openFiles: (paths: string[]) => Promise<void>;
  silentRefresh: (directorySignalBefore?: readonly string[] | null) => void;
  filterQuery: Ref<string>;
  includeSubfolders: Ref<boolean>;
  /** The search behind "Include subfolders"; none in external mode. */
  folderSearch: FolderSearch | null;
  isFilterOpen: Ref<boolean>;
  shouldFocusFilterInput: Ref<boolean>;
  toggleFilter: () => void;
  openFilter: () => void;
  focusFilter: () => void;
  focusSubfolderSearch: () => void;
  clearFilterInputFocusRequest: () => void;
  closeFilter: () => void;
}

function setupNavigationDataSource(
  options: UseFileBrowserOptions,
  onNavigationCleanup: (targetPath: string) => void,
): DataSource {
  const userSettingsStore = useUserSettingsStore();
  const dismissalLayerStore = useDismissalLayerStore();
  const globalSearchStore = useGlobalSearchStore();
  const workspacesStore = useWorkspacesStore();

  const navigation = useFileBrowserNavigation(
    options.tab,
    dirEntry => options.onCurrentDirEntryChange(dirEntry),
    onNavigationCleanup,
  );

  const filter = useFileBrowserFilter({
    dismissalLayerStore,
    globalSearchStore,
    currentPath: navigation.currentPath,
    componentRef: options.componentRef,
    isDefaultPane: options.isDefaultPane ?? true,
    isActivePane: options.isActivePane,
    isTypeToFilter: () => userSettingsStore.userSettings.navigator.typeaheadMode === 'filter',
    typingPauseMs: () => userSettingsStore.userSettings.navigator.typeaheadResetDelayMs,
    onEscape: () => folderSearch.stop(),
  });
  const folderSearch = useFolderSearch({
    root: navigation.currentPath,
    query: filter.filterQuery,
    enabled: computed(() => filter.isFilterOpen.value && filter.includeSubfolders.value),
  });
  const listedContents = computed(() => folderSearch.results.value ?? navigation.dirContents.value);

  const appliedFolderSettings = computed(() => resolveNavigatorFolderSettings(
    userSettingsStore.userSettings.navigator,
    navigation.currentPath.value,
  ));
  const grouping = computed(() => appliedFolderSettings.value.grouping);
  // The subfolder search always shows hidden entries.
  const showHiddenFiles = computed(() => folderSearch.isActive.value || appliedFolderSettings.value.showHiddenFiles);
  const layout = getLayoutGetter(options);
  const sortSettings = createNavigatorSortSettingsComputed(
    () => appliedFolderSettings.value,
    layout,
  );
  const sortColumn = computed(() => sortSettings.value.column);
  const sortDirection = computed(() => sortSettings.value.direction);
  const folderOrder = computed(() => appliedFolderSettings.value.folderOrder);
  const applySort = computed(() => shouldApplyNavigatorSort(layout()));
  const {
    entries: filteredEntries,
    isDirectoryEmpty: filteredIsDirectoryEmpty,
  } = useFileBrowserEntries(
    listedContents,
    filter.filterQuery,
    showHiddenFiles,
    sortColumn,
    sortDirection,
    folderOrder,
    applySort,
  );

  const tabRef = toRef(options.tab);

  useFileBrowserLifecycle({
    tabRef,
    currentPath: navigation.currentPath,
    readDir: navigation.readDir,
    init: navigation.init,
    shouldAddExternalPathToHistory: workspacesStore.consumeCurrentTabPathNavigationRequest,
  });

  return {
    entries: computed(() => {
      const entryFilter = options.entryFilter?.();
      return entryFilter ? filteredEntries.value.filter(entryFilter) : filteredEntries.value;
    }),
    grouping,
    currentPath: computed(() => navigation.currentPath.value),
    isDirectoryEmpty: computed(() => !folderSearch.isActive.value && filteredIsDirectoryEmpty.value),
    dirContents: navigation.dirContents,
    isLoading: navigation.isLoading,
    isRefreshing: navigation.isRefreshing,
    error: navigation.error,
    pathInput: navigation.pathInput,
    // Back first ends a subfolder search and shows the folder again.
    canGoBack: computed(() => folderSearch.isActive.value || navigation.canGoBack.value),
    canGoForward: navigation.canGoForward,
    parentPath: navigation.parentPath,
    navigateToPath: navigation.navigateToPath,
    navigateToEntry: navigation.navigateToEntry,
    navigateToParent: navigation.navigateToParent,
    navigateToHome: navigation.navigateToHome,
    goBack: () => {
      if (folderSearch.isActive.value) {
        filter.closeFilter();
      }
      else {
        navigation.goBack();
      }
    },
    goForward: navigation.goForward,
    refresh: () => folderSearch.isActive.value ? folderSearch.restart() : navigation.refresh(),
    handlePathSubmit: navigation.handlePathSubmit,
    openFile: navigation.openFile,
    openFiles: navigation.openFiles,
    silentRefresh: navigation.silentRefresh,
    filterQuery: filter.filterQuery,
    includeSubfolders: filter.includeSubfolders,
    folderSearch,
    isFilterOpen: filter.isFilterOpen,
    shouldFocusFilterInput: filter.shouldFocusFilterInput,
    toggleFilter: filter.toggleFilter,
    openFilter: filter.openFilter,
    focusFilter: filter.focusFilter,
    focusSubfolderSearch: filter.focusSubfolderSearch,
    clearFilterInputFocusRequest: filter.clearFilterInputFocusRequest,
    closeFilter: filter.closeFilter,
  };
}

function setupExternalDataSource(options: UseFileBrowserOptions): DataSource {
  const globalSearchStore = useGlobalSearchStore();
  const userSettingsStore = useUserSettingsStore();
  const getEntries = options.externalEntries ?? (() => []);
  const getBasePath = options.basePath ?? (() => '');

  const externalDirContents = computed(() => ({ entries: getEntries() }));
  const grouping = computed(() => resolveNavigatorFolderSettings(
    userSettingsStore.userSettings.navigator,
    getBasePath(),
  ).grouping);
  const showAllEntries = computed(() => true);
  const emptyFilterQuery = ref('');
  const layout = getLayoutGetter(options);
  const sortSettings = createNavigatorSortSettingsComputed(
    () => userSettingsStore.userSettings.navigator,
    layout,
  );
  const sortColumn = computed(() => sortSettings.value.column);
  const sortDirection = computed(() => sortSettings.value.direction);
  const folderOrder = computed(() => userSettingsStore.userSettings.navigator.folderOrder);
  const applySort = computed(() => shouldApplyNavigatorSort(layout()));
  const {
    entries: sortedEntries,
    isDirectoryEmpty,
  } = useFileBrowserEntries(
    externalDirContents,
    emptyFilterQuery,
    showAllEntries,
    sortColumn,
    sortDirection,
    folderOrder,
    applySort,
  );

  return {
    entries: sortedEntries,
    grouping,
    currentPath: computed(() => getBasePath()),
    isDirectoryEmpty,
    dirContents: ref(null),
    isLoading: ref(false),
    isRefreshing: ref(false),
    error: ref(null),
    pathInput: ref(''),
    canGoBack: ref(false),
    canGoForward: ref(false),
    parentPath: ref(null),
    navigateToPath: async () => {},
    navigateToEntry: async () => {},
    navigateToParent: async () => {},
    navigateToHome: async () => {},
    goBack: () => {},
    goForward: () => {},
    refresh: () => {},
    handlePathSubmit: async () => {},
    openFile: async () => {},
    openFiles: async () => {},
    silentRefresh: () => {
      globalSearchStore.search();
    },
    filterQuery: ref(''),
    includeSubfolders: ref(false),
    folderSearch: null,
    isFilterOpen: ref(false),
    shouldFocusFilterInput: ref(false),
    toggleFilter: () => {},
    openFilter: () => {},
    focusFilter: () => {},
    focusSubfolderSearch: () => {},
    clearFilterInputFocusRequest: () => {},
    closeFilter: () => {},
  };
}

export function useFileBrowser(options: UseFileBrowserOptions) {
  const isExternalMode = !!options.externalEntries;
  const quickViewStore = useQuickViewStore();
  const internalDropHandler = useFileBrowserInternalDropHandler();
  const userSettingsStore = useUserSettingsStore();
  const enableBoxSelection = computed(
    () => userSettingsStore.userSettings.navigator.enableBoxSelection,
  );
  const increaseFileViewGaps = computed(
    () => userSettingsStore.userSettings.navigator.increaseFileViewGaps,
  );
  const layout = getLayoutGetter(options);

  const scrollFolderPath = ref('');
  const dataSource = isExternalMode
    ? setupExternalDataSource(options)
    : setupNavigationDataSource(options, (targetPath) => {
        folderMemory?.rememberSelection();
        // The loading view replaces the list before the path changes, so the old folder keeps its scroll position.
        scrollFolderPath.value = targetPath;
        selection.clearSelection();
        selection.resetMouseState();
        boxSelection.stopBoxSelection();
      });
  const visualEntries = computed(() => dataSource.entries.value);
  const grouping = dataSource.grouping;

  let openPropertiesForSelection: (entries: DirEntry[]) => void = () => {};

  async function openEntry(entry: DirEntry) {
    if (isExternalMode) {
      options.onOpenEntry(entry);
      return;
    }

    if (entry.is_dir) {
      await dataSource.navigateToEntry(entry);
    }
    else if (options.interceptFileOpen) {
      options.onOpenEntry(entry);
    }
    else {
      await dataSource.openFile(entry.path);
    }
  }

  async function openEntries(entries: DirEntry[]) {
    const opensFilesTogether = entries.length > 1
      && !isExternalMode
      && !options.interceptFileOpen
      && entries.every(entry => !entry.is_dir);

    if (opensFilesTogether) {
      await dataSource.openFiles(entries.map(entry => entry.path));
    }
    else if (entries[0]) {
      await openEntry(entries[0]);
    }
  }

  const selection = useFileBrowserSelection(
    visualEntries,
    dataSource.currentPath,
    selectedItems => options.onSelectedEntriesChange(selectedItems),
    openEntry,
    (entries) => {
      openPropertiesForSelection(entries);
    },
    dataSource.silentRefresh,
    () => grouping.value,
  );

  // The selection keeps only what the pane lists: the folder, or the subfolder search results
  // while a search runs. Starting or ending a search drops what the other list showed.
  watch(() => dataSource.folderSearch?.results.value ?? dataSource.dirContents.value, (contents) => {
    if (contents) {
      selection.keepListedSelection(contents.entries);
    }
  });

  const { isRtl } = useTextDirection();

  // Subfolder results show the folder they are in under the name.
  function entryDescription(entry: DirEntry): string | undefined {
    return options.entryDescription?.(entry)
      ?? (dataSource.folderSearch?.isActive.value
        ? getFolderSearchResultFolder(dataSource.currentPath.value, entry.path)
        : undefined);
  }

  const virtualLayout = useFileBrowserVirtualLayout({
    entries: visualEntries,
    viewMode: options.viewMode,
    entryDescription,
    increaseFileViewGaps: () => increaseFileViewGaps.value,
    grouping: () => grouping.value,
    isRtl: () => isRtl.value,
  });

  // Each folder of a tab keeps its own scroll position, so coming back restores it.
  function getFolderScrollStateKey(folderPath: string): string | undefined {
    const tabScrollStateKey = options.scrollStateKey?.();
    return tabScrollStateKey && !isExternalMode
      ? getScrollRestorationKey(tabScrollStateKey, folderPath)
      : tabScrollStateKey;
  }

  watch(dataSource.currentPath, (path) => {
    scrollFolderPath.value = path;
  }, { immediate: true });
  const scrollStateKey = computed(() => getFolderScrollStateKey(scrollFolderPath.value));

  const { cancelPendingRestore: cancelPendingScrollRestore } = useScrollRestoration({
    stateKey: scrollStateKey,
    scrollContainerRef: virtualLayout.scrollViewportRef,
    setScrollTop: virtualLayout.setScrollTop,
    setScrollInline: virtualLayout.setScrollInline,
    inlineStateNamespace: () => virtualLayout.scrollAxis.value === 'x'
      ? NAVIGATOR_LIST_INLINE_SCROLL_NAMESPACE
      : undefined,
    restoreTriggers: [dataSource.isLoading, virtualLayout.totalSize],
    isLayoutSettled: () => !dataSource.isLoading.value,
  });

  const linkMetadata = useFileBrowserLinkMetadata({
    enabled: !isExternalMode,
    currentPath: dataSource.currentPath,
    // Sorting by count also covers subfolder search results.
    directoryEntries: computed(() => (dataSource.folderSearch?.results.value ?? dataSource.dirContents.value)?.entries ?? []),
    visibleRows: virtualLayout.visibleRows,
    layout,
  });
  useFileBrowserItemCounts({
    enabled: !isExternalMode,
    currentPath: dataSource.currentPath,
    directoryEntries: computed(() => dataSource.dirContents.value?.entries ?? []),
    visibleRows: virtualLayout.visibleRows,
    layout,
    viewShowsItemCounts: () => options.viewMode() === 'tiles',
  });
  useFileBrowserDirSizes({
    enabled: !isExternalMode,
    // Folder sizes are only walked where Details shows the Size column. Sorting uses the listed sizes.
    active: () => layout() === 'list' && userSettingsStore.userSettings.navigator.listColumnVisibility.size,
    currentPath: dataSource.currentPath,
    dirContents: dataSource.dirContents,
    // A size: filter hides folders whose size is not known yet, so the listed folders are sized
    // and can still match.
    displayEntries: computed(() => parseQuickSearchQuery(dataSource.filterQuery.value).property === 'size'
      ? (dataSource.folderSearch?.results.value ?? dataSource.dirContents.value)?.entries ?? []
      : visualEntries.value),
    visibleRows: virtualLayout.visibleRows,
  });

  const { entriesContainerRef, setEntriesContainerRef: setFocusEntriesContainerRef } = useFileBrowserFocus({
    entries: visualEntries,
    pendingFocusRequest: selection.pendingFocusRequest,
    currentPath: dataSource.currentPath,
    selectEntryByPath: selection.selectEntryByPath,
    clearPendingFocusRequest: selection.clearPendingFocusRequest,
    scrollToPath: virtualLayout.scrollToPath,
  });

  function setEntriesContainerRef(element: Element | ComponentPublicInstance | null) {
    setFocusEntriesContainerRef(element);
    virtualLayout.scheduleViewportSizeUpdate();
  }

  const videoThumbnails = !isExternalMode
    ? useVideoThumbnails()
    : {
        getVideoThumbnail: () => undefined,
        cancelVideoThumbnail: () => undefined,
        clearThumbnails: () => undefined,
      };
  const imageThumbnails = !isExternalMode
    ? useNavigatorImageThumbnails()
    : {
        getImageThumbnail: () => undefined,
        shouldShowImageThumbnailFallback: () => true,
        cancelImageThumbnail: () => undefined,
        clearThumbnails: () => undefined,
      };

  const dialogs = useFileBrowserDialogs({
    createNewItem: selection.createNewItem,
  });

  const drag = useFileBrowserDrag({
    selectedEntries: selection.selectedEntries,
    currentPath: dataSource.currentPath,
    componentRef: options.componentRef,
    isEntrySelected: selection.isEntrySelected,
    replaceSelection: selection.replaceSelection,
    entriesContainerRef,
    disableBackgroundDrop: isExternalMode,
    fallbackDropHandler: internalDropHandler,
    onDrop: async (items, destinationPath, operation) => {
      await selection.handleExternalDrop(
        items.map(item => item.path),
        destinationPath,
        operation,
      );
    },
  });

  const boxSelection = useFileBrowserBoxSelection({
    enabled: enableBoxSelection,
    viewMode: options.viewMode,
    paneElementRef: options.componentRef,
    scrollViewportRef: virtualLayout.scrollViewportRef,
    entriesContainerRef,
    viewportWidth: virtualLayout.viewportWidth,
    virtualContentOffset: virtualLayout.virtualContentOffset,
    scrollTop: virtualLayout.scrollTop,
    virtualRows: virtualLayout.rows,
    scrollAxis: virtualLayout.scrollAxis,
    isRtl: virtualLayout.isRtl,
    increaseFileViewGaps,
    getSelectedEntries: () => selection.selectedEntries.value,
    applySelection: selection.setSelection,
    clearSelection: selection.clearSelection,
    isFileDragActive: drag.isDragging,
  });

  const externalDrop = useFileBrowserExternalDrop({
    componentRef: options.componentRef,
    currentPath: dataSource.currentPath,
    entriesContainerRef,
    disableBackgroundDrop: isExternalMode,
    onDrop: (sourcePaths, targetPath, operation) => selection.handleExternalDrop(sourcePaths, targetPath, operation),
    onUrlDrop: (urls, targetPath) => {
      selection.handleExternalUrlDrop(urls, targetPath);
    },
  });

  const actions = useFileBrowserActions({
    contextMenu: selection.contextMenu,
    selectedEntries: selection.selectedEntries,
    visibleEntries: visualEntries,
    quickViewStore,
    handleContextMenuAction: selection.handleContextMenuAction,
    openEntries,
    openOpenWithDialog: dialogs.openOpenWithDialog,
    handleEntryMouseDown: selection.handleEntryMouseDown,
    handleEntryMouseUp: selection.handleEntryMouseUp,
    handleDragMouseDown: drag.handleDragMouseDown,
    isDragging: drag.isDragging,
  });

  openPropertiesForSelection = (entries) => {
    void actions.openProperties(entries);
  };

  // List view: the entries run down the columns.
  function columnsFlowDown(): boolean {
    return layout() === 'grid' && virtualLayout.gridMetrics.value.flow === 'down';
  }

  const keyboardNav = useFileBrowserKeyboardNavigation({
    orderedEntries: selection.orderedEntries,
    orderedEntryIndexByPath: selection.orderedEntryIndexByPath,
    selectedEntries: selection.selectedEntries,
    lastSelectedEntry: selection.lastSelectedEntry,
    focusedEntry: selection.focusedEntry,
    layout,
    columnsFlowDown,
    isRtl: () => virtualLayout.isRtl.value,
    selectEntry: entry => selection.setSelection([entry]),
    selectRange: selection.selectRange,
    clearPendingFocusRequest: selection.clearPendingFocusRequest,
    cancelPendingScrollRestore,
    scrollToPath: virtualLayout.scrollToPath,
    getEntryElement: virtualLayout.getEntryElement,
    getGridNavigationEntry: virtualLayout.getGridNavigationEntry,
    goBack: dataSource.goBack,
    arrowsChangeFolder: () => !isExternalMode && (layout() === 'list' || columnsFlowDown()),
    goUp: () => void dataSource.navigateToParent(),
    openEntries,
    entriesContainerRef,
  });

  const scrollRestorationStore = useScrollRestorationStore();
  const platformStore = usePlatformStore();
  const folderMemory = isExternalMode
    ? null
    : useFileBrowserFolderMemory({
        tabId: () => options.tab()?.id,
        currentPath: dataSource.currentPath,
        dirContents: dataSource.dirContents,
        selectedEntries: selection.selectedEntries,
        focusedEntry: selection.focusedEntry,
        pendingFocusRequest: selection.pendingFocusRequest,
        selectEntriesByPaths: selection.selectEntriesByPaths,
        requestFocusEntryAfterRefresh: selection.requestFocusEntryAfterRefresh,
        cancelPendingScrollRestore,
        getParentPath: path => getNavigableParentPath(path, platformStore.currentPlatform),
        forgetFolder: (folderPath) => {
          const folderScrollStateKey = getFolderScrollStateKey(folderPath);

          if (folderScrollStateKey) {
            scrollRestorationStore.deleteScrollState(folderScrollStateKey);
          }
        },
      });

  function getFirstEntry(entries: DirEntry[]): DirEntry | undefined {
    return getFileBrowserEntryOrder(entries, grouping.value)[0];
  }

  function getFocusedEntryRect(): DOMRect | null {
    const focusedEntry = keyboardNav.getFocusedEntry();
    const element = focusedEntry ? virtualLayout.getEntryElement(focusedEntry.path) : null;
    return element?.getBoundingClientRect() ?? null;
  }

  function getVisibleEntryRects() {
    const viewport = virtualLayout.scrollViewportRef.value;

    if (!viewport) {
      return [];
    }

    const viewportRect = viewport.getBoundingClientRect();

    return getVirtualRowEntries(virtualLayout.visibleRows.value).flatMap((entry) => {
      const rect = virtualLayout.getEntryElement(entry.path)?.getBoundingClientRect();

      if (!rect) {
        return [];
      }

      const centerY = rect.top + rect.height / 2;

      return centerY >= viewportRect.top && centerY <= viewportRect.bottom
        ? [{
            entry,
            rect,
          }]
        : [];
    });
  }

  function getEntryNearestTo(sourceRect: DOMRect | null): DirEntry | undefined {
    if (sourceRect) {
      const candidates = getVisibleEntryRects();
      const nearestIndex = findNearestRectIndex(candidates.map(candidate => candidate.rect), sourceRect);

      if (nearestIndex >= 0) {
        return candidates[nearestIndex].entry;
      }
    }

    return getFirstEntry(visualEntries.value);
  }

  async function selectEntryNearestTo(sourceRect: DOMRect | null) {
    const entry = getEntryNearestTo(sourceRect);

    if (entry) {
      await selectAndRevealEntry(entry);
    }
  }

  async function selectAndRevealEntry(entry: DirEntry) {
    keyboardNav.cancelPendingNavigation();
    selection.selectEntryByPath(entry.path);
    await virtualLayout.scrollToPath(entry.path, 'nearest', (element) => {
      element.focus({ preventScroll: true });
    });
  }

  const typeahead = useFileBrowserTypeahead({
    // Search results have no folder filter, so they always jump.
    isEnabled: () => isExternalMode || userSettingsStore.userSettings.navigator.typeaheadMode === 'jump',
    resetDelayMs: () => userSettingsStore.userSettings.navigator.typeaheadResetDelayMs,
    orderedEntries: () => selection.orderedEntries.value,
    currentEntry: keyboardNav.getFocusedEntry,
    selectEntry: entry => void selectAndRevealEntry(entry),
    // Search results have no active pane either: only focus inside the list counts there.
    isKeyForThisList: () => isKeyForFileList(
      options.componentRef.value,
      !isExternalMode && (options.isActivePane?.() ?? (options.isDefaultPane ?? true)),
    ),
    rootElement: () => options.componentRef.value,
    currentPath: dataSource.currentPath,
    dismissalLayerStore: useDismissalLayerStore(),
  });

  function handleVirtualScroll(event: Event) {
    virtualLayout.handleScroll(event);

    if (externalDrop.isExternalDragActive.value) {
      externalDrop.refreshDropTargets();
    }
  }

  async function applyFilteredFirstEntrySelection(entries: DirEntry[], isCancelled: () => boolean) {
    await nextTick();

    if (isCancelled()) {
      return;
    }

    const firstEntry = getFirstEntry(entries);

    if (!firstEntry) {
      selection.clearSelection();
      return;
    }

    selection.selectEntryByPath(firstEntry.path);
    await virtualLayout.scrollToPath(firstEntry.path);
  }

  watchFilterFirstMatch({
    filterQuery: dataSource.filterQuery,
    entries: visualEntries,
    hasPendingFocusRequest: () => selection.pendingFocusRequest.value != null,
    selectFirstMatch: applyFilteredFirstEntrySelection,
  });

  // Subfolder results stream in: the first batch of a new search selects the first result once;
  // later batches and file operations never move the selection.
  let isFirstResultPending = false;

  // A new search starts with an empty result list.
  watch(() => dataSource.folderSearch?.results.value, (results) => {
    if (results?.entries.length === 0) {
      isFirstResultPending = true;
    }
  });

  watch(visualEntries, (entries, _oldEntries, onCleanup) => {
    let isCancelled = false;

    onCleanup(() => {
      isCancelled = true;
    });

    if (!isFirstResultPending || !dataSource.folderSearch?.isActive.value || entries.length === 0
      || selection.pendingFocusRequest.value != null) {
      return;
    }

    isFirstResultPending = false;
    applyFilteredFirstEntrySelection(entries, () => isCancelled);
  });

  if (!isExternalMode) {
    onUnmounted(() => {
      imageThumbnails.clearThumbnails();
      videoThumbnails.clearThumbnails();
    });

    watch(dataSource.currentPath, () => {
      imageThumbnails.clearThumbnails();
      videoThumbnails.clearThumbnails();
    });
  }

  return {
    isExternalMode,

    grouping,
    entries: visualEntries,
    currentPath: dataSource.currentPath,
    isDirectoryEmpty: dataSource.isDirectoryEmpty,
    dirContents: dataSource.dirContents,
    isLoading: dataSource.isLoading,
    isLinkMetadataLoading: linkMetadata.isLinkMetadataLoading,
    isRefreshing: dataSource.isRefreshing,
    error: dataSource.error,

    pathInput: dataSource.pathInput,
    canGoBack: dataSource.canGoBack,
    canGoForward: dataSource.canGoForward,
    parentPath: dataSource.parentPath,
    navigateToPath: dataSource.navigateToPath,
    navigateToParent: dataSource.navigateToParent,
    navigateToHome: dataSource.navigateToHome,
    goBack: dataSource.goBack,
    goForward: dataSource.goForward,
    refresh: dataSource.refresh,
    handlePathSubmit: dataSource.handlePathSubmit,
    openFile: dataSource.openFile,

    filterQuery: dataSource.filterQuery,
    includeSubfolders: dataSource.includeSubfolders,
    folderSearch: dataSource.folderSearch,
    entryDescription,
    isFilterOpen: dataSource.isFilterOpen,
    shouldFocusFilterInput: dataSource.shouldFocusFilterInput,
    toggleFilter: dataSource.toggleFilter,
    openFilter: dataSource.openFilter,
    focusFilter: dataSource.focusFilter,
    focusSubfolderSearch: dataSource.focusSubfolderSearch,
    clearFilterInputFocusRequest: dataSource.clearFilterInputFocusRequest,
    closeFilter: dataSource.closeFilter,

    typeaheadQuery: typeahead.typeaheadQuery,
    typeaheadMiss: typeahead.typeaheadMiss,

    selectedEntries: selection.selectedEntries,
    contextMenu: selection.contextMenu,
    renameState: selection.renameState,
    isEntrySelected: selection.isEntrySelected,
    clearSelection: selection.clearSelection,
    selectAll: selection.selectAll,
    selectEntryByPath: selection.selectEntryByPath,
    requestFocusEntryAfterRefresh: selection.requestFocusEntryAfterRefresh,
    armFocusRevealStaleRestoreGuard: selection.armFocusRevealStaleRestoreGuard,
    removeFromSelection: selection.removeFromSelection,
    handleEntryFocus: selection.handleEntryFocus,
    handleEntryContextMenu: selection.handleEntryContextMenu,
    handleBackgroundContextMenu: selection.handleBackgroundContextMenu,
    closeContextMenu: selection.closeContextMenu,
    copyItems: selection.copyItems,
    cutItems: selection.cutItems,
    createLinksForEntries: selection.createLinksForEntries,
    pasteItems: selection.pasteItems,
    transferItems: selection.transferItems,
    deleteItems: selection.deleteItems,
    startRename: selection.startRename,
    cancelRename: selection.cancelRename,
    confirmRename: selection.confirmRename,
    batchRenameEntries: selection.batchRenameEntries,
    startBatchRename: selection.startBatchRename,
    closeBatchRename: selection.closeBatchRename,
    applyBatchRename: selection.applyBatchRename,
    conflictDialogState: selection.conflictDialogState,
    showConflictDialog: selection.showConflictDialog,
    handleConflictResolution: selection.handleConflictResolution,
    handleConflictCancel: selection.handleConflictCancel,
    topLevelNameConflictDialogState: selection.topLevelNameConflictDialogState,
    handleTopLevelNameConflictRename: selection.handleTopLevelNameConflictRename,
    handleTopLevelNameConflictMerge: selection.handleTopLevelNameConflictMerge,
    handleTopLevelNameConflictCancel: selection.handleTopLevelNameConflictCancel,
    permanentDeleteConfirm: selection.permanentDeleteConfirm,

    getImageThumbnail: imageThumbnails.getImageThumbnail,
    shouldShowImageThumbnailFallback: imageThumbnails.shouldShowImageThumbnailFallback,
    cancelImageThumbnail: imageThumbnails.cancelImageThumbnail,
    getVideoThumbnail: videoThumbnails.getVideoThumbnail,
    cancelVideoThumbnail: videoThumbnails.cancelVideoThumbnail,
    entriesContainerRef,
    setEntriesContainerRef,
    setScrollViewportRef: virtualLayout.setScrollViewportRef,
    handleVirtualScroll,
    virtualRows: virtualLayout.rows,
    visibleVirtualRows: virtualLayout.visibleRows,
    activeGridSectionRow: virtualLayout.activeGridSectionRow,
    virtualTotalSize: virtualLayout.totalSize,
    virtualOffsetY: virtualLayout.offsetY,
    virtualSpacerStyle: virtualLayout.spacerStyle,
    virtualWindowStyle: virtualLayout.windowStyle,
    virtualGridMetrics: virtualLayout.gridMetrics,
    virtualScrollAxis: virtualLayout.scrollAxis,
    handleVirtualWheel: virtualLayout.handleWheel,

    openWithState: dialogs.openWithState,
    openOpenWithDialog: dialogs.openOpenWithDialog,
    closeOpenWithDialog: dialogs.closeOpenWithDialog,
    openNewItemDialog: dialogs.openNewItemDialog,

    isDragging: drag.isDragging,
    dragItems: drag.dragItems,
    dragOperationType: drag.operationType,
    dragCursorX: drag.cursorX,
    dragCursorY: drag.cursorY,
    isCrossPaneTarget: drag.isCrossPaneTarget,

    isExternalDragActive: externalDrop.isExternalDragActive,
    externalDragItemCount: externalDrop.externalDragItemCount,
    externalDragOperationType: externalDrop.externalDragOperationType,
    isTargetingEntry: externalDrop.isTargetingEntry,

    onContextMenuAction: actions.onContextMenuAction,
    onEntryMouseDown: actions.onEntryMouseDown,
    onEntryMouseUp: actions.onEntryMouseUp,
    handleEntriesContainerPointerDown: boxSelection.handleEntriesContainerPointerDown,
    increaseFileViewGaps,

    quickView: actions.quickView,
    printEntry: actions.printEntry,
    openProperties: actions.openProperties,
    performSelectionAction: selection.performSelectionAction,
    getFocusedEntryRect,
    selectEntryNearestTo,

    navigateUp: keyboardNav.navigateUp,
    navigateDown: keyboardNav.navigateDown,
    navigateLeft: keyboardNav.navigateLeft,
    navigateRight: keyboardNav.navigateRight,
    navigateFirst: (extendSelection?: boolean) => keyboardNav.navigateBoundary('start', extendSelection),
    navigateLast: (extendSelection?: boolean) => keyboardNav.navigateBoundary('end', extendSelection),
    openSelected: keyboardNav.openSelected,
  };
}
