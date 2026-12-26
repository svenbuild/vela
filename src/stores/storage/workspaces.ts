// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { invalidateGalleryListings } from '@/modules/gallery/utils/gallery-listing';
import { invoke } from '@tauri-apps/api/core';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { LazyStore } from '@tauri-apps/plugin-store';
import { defineStore } from 'pinia';
import {
  ref,
  reactive,
  watch,
  computed,
  markRaw,
  toRaw,
} from 'vue';
import { useDebounceFn } from '@vueuse/core';
import { useI18n } from 'vue-i18n';
import router from '@/router';
import { toast, ToastStatic } from '@/components/ui/toaster';
import { useNavigatorStore } from '@/stores/runtime/navigator';
import { useUserPathsStore } from '@/stores/storage/user-paths';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { UI_CONSTANTS } from '@/constants';
import clone from '@/utils/clone';
import {
  arePathsEquivalent,
  createMovedPathResolver,
  remapDirEntries,
  replacePathPrefix,
} from '@/utils/file-operation-paths';
import normalizePath, { canonicalizePath, getParentDirectory, getPathDisplayName } from '@/utils/normalize-path';
import {
  isDriveListVirtualPath,
  resolveDirEntry,
  resolveDirectoryContents,
} from '@/utils/virtual-locations';
import { getPathReadTimeoutMs } from '@/utils/path-slowness';
import {
  createDefaultDirectoryResolveInput,
  resolveDefaultDirectory,
} from '@/utils/resolve-default-directory';
import uniqueId from '@/utils/unique-id';
import type { MovedPathPair } from '@/stores/runtime/clipboard';
import type { DirEntry } from '@/types/dir-entry';
import { readDirWithTimeout } from '@/utils/read-dir';
import type {
  Pane,
  PaneSide,
  Tab,
  Workspace,
} from '@/types/workspaces';
import type { ComputedRef } from 'vue';
import {
  migrateWorkspacesStorage,
  parseStoredWorkspaces,
  readStoredWorkspaces,
  serializeWorkspaces,
  writeStoredWorkspaces,
  WORKSPACES_SCHEMA_VERSION,
} from '@/stores/schemas/workspaces';
import {
  addPaneSplit,
  canAddPane,
  closePane as closePaneInWorkspace,
  createPane,
  findPane,
  findPaneOfTab,
  getActiveTab,
  getOrderedPanes,
  mergeAllPanes,
  moveTab as moveTabInWorkspace,
  moveTabToSplit as moveTabToSplitInWorkspace,
  removeTab,
  setSplitSizes as setSplitSizesInLayout,
  type PaneState,
} from './pane-layout';
import {
  canUseStartupStorageFastPath,
  getStartupStorageFile,
  getStartupStorageRecord,
  isStartupStorageFileUnreadable,
  type StartupStorageFileBootstrap,
} from './utils/startup-storage-bootstrap';
import { isSecondaryWebviewWindow } from '@/utils/main-webview-window';

type ClosedTabHistoryEntry = {
  tab: Tab;
  paneId: string;
  index: number;
};

// Back/Forward history of a tab. It is kept here because a file browser is rebuilt when the layout changes.
export type TabHistory = {
  paths: string[];
  index: number;
};

type CurrentTabPathNavigationRequest = {
  tabId: string;
  path: string;
};

const CLOSED_TAB_HISTORY_LIMIT = 20;
const LAUNCH_REVEAL_TIMEOUT_MS = 5000;

export const useWorkspacesStore = defineStore('workspaces', () => {
  const { t } = useI18n();
  const userPathsStore = useUserPathsStore();
  const userSettingsStore = useUserSettingsStore();
  const navigatorStore = useNavigatorStore();

  const workspacesStorage = ref<LazyStore | null>(null);
  const isInitialized = ref(false);
  const workspaces = ref<Workspace[]>(createDefaultWorkspaces());
  const pendingLaunchRevealQueue = ref<Array<{
    parentPath: string;
    entryPaths: string[];
    expiresAt: number;
  }>>([]);
  let launchRevealTimer: ReturnType<typeof setTimeout> | undefined;
  const closedTabHistory = ref<ClosedTabHistoryEntry[]>([]);
  const currentTabPathNavigationRequest = ref<CurrentTabPathNavigationRequest | null>(null);
  const tabHistories = new Map<string, TabHistory>();

  const currentWorkspace: ComputedRef<Workspace | null> = computed(() => (
    workspaces.value?.find(workspace => workspace.isCurrent) || null
  ));

  const panes: ComputedRef<Pane[]> = computed(() => (
    currentWorkspace.value ? getOrderedPanes(currentWorkspace.value) : []
  ));

  const paneCount: ComputedRef<number> = computed(() => currentWorkspace.value?.panes.length ?? 0);

  const canSplitPane: ComputedRef<boolean> = computed(() => (
    !!currentWorkspace.value && canAddPane(currentWorkspace.value)
  ));

  const canClosePane: ComputedRef<boolean> = computed(() => paneCount.value > 1);

  const focusedPane: ComputedRef<Pane | null> = computed(() => {
    const workspace = currentWorkspace.value;

    if (!workspace) {
      return null;
    }

    return findPane(workspace, workspace.focusedPaneId) ?? workspace.panes[0] ?? null;
  });

  const currentTab: ComputedRef<Tab | null> = computed(() => getActiveTab(focusedPane.value));

  const tabs: ComputedRef<Tab[]> = computed(() => (
    currentWorkspace.value?.panes.flatMap(pane => pane.tabs) || []
  ));

  watch(() => currentWorkspace.value?.panes.length, (value) => {
    if (value === 0) {
      preloadDefaultTab();
    }
  });

  function createDefaultWorkspaces(): Workspace[] {
    return [
      {
        id: 0,
        isPrimary: true,
        isCurrent: true,
        name: 'primary',
        actions: [],
        panes: [],
        layout: null,
        focusedPaneId: '',
      },
    ];
  }

  async function createNewTab(path?: string): Promise<Tab> {
    const tabPath = path || await resolveDefaultDirectory({
      ...createDefaultDirectoryResolveInput(
        userSettingsStore.userSettings.navigator?.defaultDirectory,
        userPathsStore.userPaths.homeDir,
      ),
      pathExists: candidatePath => invoke<boolean>('path_exists', { path: candidatePath }),
    });
    const tabName = getPathDisplayName(tabPath) || tabPath;

    return {
      id: uniqueId(),
      name: tabName,
      path: tabPath,
      type: 'directory',
      filterQuery: '',
      dirEntries: [],
      selectedDirEntries: [],
    };
  }

  function resetWorkspaceToTab(workspace: Workspace, tab: Tab) {
    const pane = createPane([tab]);
    workspace.panes = [pane];
    workspace.layout = {
      type: 'pane',
      paneId: pane.id,
    };
    workspace.focusedPaneId = pane.id;
  }

  async function preloadDefaultTab() {
    const tab = await addNewTab();

    if (tab) {
      await activateTab(tab);
    }
  }

  // The listing can hold 100,000 entries. Entries are never changed in place, so copies share them
  // instead of cloning each one.
  function cloneTabWithEntries(tab: Tab, dirEntries: DirEntry[], selectedDirEntries: DirEntry[]): Tab {
    return {
      ...clone({
        ...tab,
        dirEntries: [],
        selectedDirEntries: [],
      }),
      id: uniqueId(),
      dirEntries,
      selectedDirEntries,
    };
  }

  function createClosedTabSnapshot(tab: Tab): Tab {
    return cloneTabWithEntries(tab, [], []);
  }

  // A closed tab is discarded, so its Back/Forward history goes too. A restored tab gets a new id.
  function recordClosedTab(tab: Tab, paneId: string, index: number) {
    tabHistories.delete(tab.id);
    closedTabHistory.value.push({
      tab: createClosedTabSnapshot(tab),
      paneId,
      index,
    });

    const overflowCount = closedTabHistory.value.length - CLOSED_TAB_HISTORY_LIMIT;

    if (overflowCount > 0) {
      closedTabHistory.value.splice(0, overflowCount);
    }
  }

  function recordClosedPaneTabs(pane: Pane) {
    pane.tabs.forEach((tab, index) => recordClosedTab(tab, pane.id, index));
  }

  function updateTabPath(tab: Tab, path: string) {
    tab.path = path;
    tab.name = getPathDisplayName(path) || path;
  }

  // Works on the raw arrays so cached listings do not turn into arrays of proxies
  function remapEntries(entries: DirEntry[], oldPath: string, newPath: string): DirEntry[] | null {
    return remapDirEntries(toRaw(entries), oldPath, newPath);
  }

  function remapTabEntries(tab: Tab, oldPath: string, newPath: string) {
    const dirEntries = remapEntries(tab.dirEntries, oldPath, newPath);
    const selectedDirEntries = remapEntries(tab.selectedDirEntries, oldPath, newPath);

    if (dirEntries) {
      tab.dirEntries = dirEntries;
    }

    if (selectedDirEntries) {
      tab.selectedDirEntries = selectedDirEntries;
    }
  }

  function updateTabPathAfterRename(tab: Tab, oldPath: string, newPath: string) {
    const updatedPath = replacePathPrefix(tab.path, oldPath, newPath);

    if (updatedPath !== null) {
      updateTabPath(tab, updatedPath);
    }

    remapTabEntries(tab, oldPath, newPath);
  }

  function updateTabPathAfterMove(tab: Tab, resolveMovedPath: (path: string) => string | null) {
    const previousPath = tab.path;
    const updatedPath = resolveMovedPath(previousPath);

    if (updatedPath === null) {
      return;
    }

    updateTabPath(tab, updatedPath);
    remapTabEntries(tab, previousPath, updatedPath);
  }

  function isPathAffectedByDeletedPath(path: string, deletedPath: string): boolean {
    return path === deletedPath || path.startsWith(deletedPath + '/');
  }

  /** A tab inside a deleted folder goes to the folder that held it, like Explorer. */
  function updateTabPathAfterDelete(tab: Tab, deletedPaths: string[]) {
    const outermostDeletedPath = deletedPaths
      .filter(deletedPath => isPathAffectedByDeletedPath(tab.path, deletedPath))
      .sort((left, right) => left.length - right.length)[0];

    if (outermostDeletedPath) {
      updateTabPath(tab, getParentDirectory(outermostDeletedPath));
    }
  }

  function forEachKnownTab(callback: (tab: Tab) => void) {
    for (const workspace of workspaces.value) {
      for (const pane of workspace.panes) {
        pane.tabs.forEach(callback);
      }
    }

    closedTabHistory.value.forEach(entry => callback(entry.tab));
  }

  function getTabHistory(tabId: string): TabHistory {
    let history = tabHistories.get(tabId);

    if (!history) {
      history = reactive({
        paths: [],
        index: -1,
      });
      tabHistories.set(tabId, history);
    }

    return history;
  }

  function showToast(title: string, description?: string) {
    toast.custom(markRaw(ToastStatic), {
      componentProps: {
        data: description === undefined
          ? { title }
          : {
              title,
              description,
            },
      },
      duration: 2000,
    });
  }

  async function closeTab(tab: Tab) {
    const workspace = currentWorkspace.value;
    const pane = workspace ? findPaneOfTab(workspace, tab.id) : null;

    if (!workspace || !pane) {
      return;
    }

    if (tabs.value.length <= 1) {
      await closeAllTabs();
      return;
    }

    const index = pane.tabs.findIndex(paneTab => paneTab.id === tab.id);
    recordClosedTab(tab, pane.id, index);
    removeTab(workspace, tab.id);
  }

  async function closeAllTabs() {
    const workspace = currentWorkspace.value;

    if (!workspace) {
      return;
    }

    const behavior = userSettingsStore.userSettings.navigator?.lastTabCloseBehavior ?? 'createDefaultTab';

    if (behavior === 'closeWindow') {
      // A further window closes; the main window hides to the tray
      if (isSecondaryWebviewWindow()) {
        void getCurrentWindow().close();
      }
      else {
        void getCurrentWindow().hide();
      }

      return;
    }

    getOrderedPanes(workspace).forEach(recordClosedPaneTabs);
    const newTab = await createNewTab();
    resetWorkspaceToTab(workspace, newTab);
    await activateTab(newTab);

    if (behavior === 'navigateToHomePage') {
      await router.push({ name: 'home' });
      return;
    }

    showToast(t('tabs.defaultTabOpened'));
  }

  function closeOtherTabs(keepTab: Tab) {
    const workspace = currentWorkspace.value;
    const pane = workspace ? findPaneOfTab(workspace, keepTab.id) : null;

    if (!pane) {
      return;
    }

    pane.tabs.forEach((tab, index) => {
      if (tab.id !== keepTab.id) {
        recordClosedTab(tab, pane.id, index);
      }
    });
    pane.tabs = [keepTab];
    pane.activeTabId = keepTab.id;
  }

  function tabPathDedupKey(path: string): string {
    const normalizedPath = canonicalizePath(path);
    return /^[A-Za-z]:/.test(normalizedPath) ? normalizedPath.toLowerCase() : normalizedPath;
  }

  function getDuplicatePathTabs(pane: Pane): Tab[] {
    const seenKeys = new Set<string>();

    return pane.tabs.filter((tab) => {
      const key = tabPathDedupKey(tab.path);

      if (seenKeys.has(key)) {
        return true;
      }

      seenKeys.add(key);
      return false;
    });
  }

  function hasDuplicatePathTabs(paneId: string): boolean {
    const pane = currentWorkspace.value ? findPane(currentWorkspace.value, paneId) : null;
    return !!pane && getDuplicatePathTabs(pane).length > 0;
  }

  async function closeDuplicatePathTabs(paneId: string) {
    const pane = currentWorkspace.value ? findPane(currentWorkspace.value, paneId) : null;

    for (const tab of pane ? getDuplicatePathTabs(pane) : []) {
      await closeTab(tab);
    }
  }

  async function addNewTab(path?: string, paneId?: string): Promise<Tab | null> {
    const workspace = currentWorkspace.value;

    if (!workspace) {
      return null;
    }

    const newTab = await createNewTab(path);
    const pane = (paneId ? findPane(workspace, paneId) : null) ?? focusedPane.value;

    if (pane) {
      pane.tabs.push(newTab);
    }
    else {
      resetWorkspaceToTab(workspace, newTab);
    }

    return newTab;
  }

  async function openNewTab(path?: string, options?: {
    activate?: boolean;
    paneId?: string;
    onActivated?: () => void;
  }) {
    const newTab = await addNewTab(path, options?.paneId);

    if (newTab && options?.activate !== false) {
      await activateTab(newTab, { onActivated: options?.onActivated });
    }
  }

  async function openPathInCurrentTab(path: string) {
    const tab = currentTab.value;

    if (!tab) {
      await openNewTab(path);
      return;
    }

    currentTabPathNavigationRequest.value = normalizePath(tab.path) === normalizePath(path)
      ? null
      : {
          tabId: tab.id,
          path,
        };
    updateTabPath(tab, path);
    tab.dirEntries = [];
    tab.selectedDirEntries = [];
    tab.filterQuery = '';
    await loadCurrentTab();
  }

  function consumeCurrentTabPathNavigationRequest(tabId: string, path: string): boolean {
    const request = currentTabPathNavigationRequest.value;

    if (
      !request
      || request.tabId !== tabId
      || normalizePath(request.path) !== normalizePath(path)
    ) {
      return false;
    }

    currentTabPathNavigationRequest.value = null;
    return true;
  }

  async function restoreLastClosedTab(): Promise<boolean> {
    const workspace = currentWorkspace.value;
    const historyEntry = workspace ? closedTabHistory.value.pop() : undefined;

    if (!workspace || !historyEntry) {
      showToast(t('tabs.noClosedTabsToRestore'));
      return false;
    }

    const restoredTab = createClosedTabSnapshot(historyEntry.tab);
    const pane = findPane(workspace, historyEntry.paneId) ?? focusedPane.value;

    if (pane) {
      const index = Math.min(Math.max(historyEntry.index, 0), pane.tabs.length);
      pane.tabs.splice(index, 0, restoredTab);
    }
    else {
      resetWorkspaceToTab(workspace, restoredTab);
    }

    await activateTab(restoredTab);
    showToast(t('tabs.closedTabRestored'), restoredTab.path);
    return true;
  }

  async function switchToAdjacentTab(direction: 'next' | 'previous'): Promise<boolean> {
    const pane = focusedPane.value;

    if (!pane) {
      return false;
    }

    if (pane.tabs.length < 2) {
      return true;
    }

    const currentIndex = Math.max(pane.tabs.findIndex(tab => tab.id === pane.activeTabId), 0);
    const offset = direction === 'next' ? 1 : -1;
    const nextTab = pane.tabs[(currentIndex + offset + pane.tabs.length) % pane.tabs.length];
    await activateTab(nextTab);
    return true;
  }

  // Prefers the focused tab, then a tab in the focused pane, then the first match in pane order.
  /** `onActivated` runs as soon as the tab is the current one, before its folder is listed. */
  async function openOrFocusTab(path: string, options: { onActivated?: () => void } = {}) {
    function hasPath(tab: Tab | null | undefined) {
      return !!tab && arePathsEquivalent(tab.path, path);
    }

    const existingTab = [
      currentTab.value,
      ...(focusedPane.value?.tabs ?? []),
      ...panes.value.flatMap(pane => pane.tabs),
    ].find(hasPath);

    if (existingTab) {
      await activateTab(existingTab, options);
    }
    else {
      await openNewTab(path, options);
    }
  }

  function focusPane(paneId: string) {
    const workspace = currentWorkspace.value;

    if (workspace && findPane(workspace, paneId)) {
      workspace.focusedPaneId = paneId;
    }
  }

  async function loadTabDirEntries(tab: Tab, options: { timeoutMs?: number } = {}) {
    if (tab.type !== 'directory') {
      return;
    }

    const requestedPath = normalizePath(tab.path);
    const dirEntries = await getDirEntries({
      path: tab.path,
      timeoutMs: options.timeoutMs,
    });

    if (tab.type === 'directory' && normalizePath(tab.path) === requestedPath) {
      tab.dirEntries = dirEntries;
    }
  }

  async function activateTab(tab: Tab, options: {
    dirEntryTimeoutMs?: number;
    onActivated?: () => void;
  } = {}) {
    const workspace = currentWorkspace.value;
    const pane = workspace ? findPaneOfTab(workspace, tab.id) : null;

    if (!workspace || !pane) {
      throw Error('Could not open tab: Tab doesn\'t exist');
    }

    pane.activeTabId = tab.id;
    workspace.focusedPaneId = pane.id;
    options.onActivated?.();
    await loadTabDirEntries(tab, { timeoutMs: options.dirEntryTimeoutMs });
    void updateInfoPanel(tab, options);
  }

  async function updateInfoPanel(tab: Tab, options: { dirEntryTimeoutMs?: number } = {}) {
    const dirEntry = await getDirEntry({
      path: tab.path,
      timeoutMs: options.dirEntryTimeoutMs,
    });
    await navigatorStore.updateInfoPanel(dirEntry);
  }

  async function getDirEntry(params: {
    path: string | null;
    timeoutMs?: number;
  }): Promise<DirEntry | null> {
    if (!params.path) {
      return null;
    }

    const effectiveTimeoutMs = params.timeoutMs ?? getPathReadTimeoutMs(params.path);
    return resolveDirEntry(params.path, effectiveTimeoutMs);
  }

  async function getDirEntries(params: {
    path: string;
    timeoutMs?: number;
  }): Promise<DirEntry[]> {
    try {
      if (isDriveListVirtualPath(params.path)) {
        const dirContents = await resolveDirectoryContents(params.path);
        return dirContents.entries;
      }

      const effectiveTimeoutMs = params.timeoutMs ?? getPathReadTimeoutMs(params.path);
      const dirContents = await readDirWithTimeout(params.path, effectiveTimeoutMs, {
        includeShortcutTargets: false,
        includeHardLinkCounts: false,
        includeItemCounts: false,
        // Only shown until the file browser of the tab has read the folder itself.
        fromDirectory: true,
      });
      return dirContents.entries;
    }
    catch (error) {
      const errorMessage = error instanceof Error ? error.message : String(error);
      console.warn(`Failed to preload directory entries for ${params.path}: ${errorMessage}`);
      return [];
    }
  }

  async function loadCurrentTab(options: { dirEntryTimeoutMs?: number } = {}) {
    if (currentTab.value) {
      await activateTab(currentTab.value, options);
    }
  }

  function createTabCopy(tab: Tab): Tab {
    return cloneTabWithEntries(tab, [...toRaw(tab.dirEntries)], [...toRaw(tab.selectedDirEntries)]);
  }

  // The new pane opens the folder of the source tab (default: the active tab) and gets the focus.
  function splitPane(side: PaneSide, paneId?: string, tab?: Tab): boolean {
    const workspace = currentWorkspace.value;
    const sourcePane = workspace ? findPane(workspace, paneId ?? workspace.focusedPaneId) : null;
    const sourceTab = tab ?? getActiveTab(sourcePane);

    if (!workspace || !sourcePane || !sourceTab) {
      return false;
    }

    return addPaneSplit(workspace, sourcePane.id, side, createPane([createTabCopy(sourceTab)]));
  }

  async function openPathInNewPane(path: string): Promise<boolean> {
    const workspace = currentWorkspace.value;
    const pane = focusedPane.value;

    if (!workspace || !pane || !canSplitPane.value) {
      return false;
    }

    const tab = await createNewTab(path);
    return currentWorkspace.value === workspace
      && addPaneSplit(workspace, pane.id, 'right', createPane([tab]));
  }

  function closePane(paneId?: string): boolean {
    const workspace = currentWorkspace.value;

    if (!workspace) {
      return false;
    }

    return closePaneInWorkspace(workspace, paneId ?? workspace.focusedPaneId);
  }

  // One pane: split it to the right. More panes: merge all tabs into the focused pane.
  function toggleSplitView(): boolean {
    const workspace = currentWorkspace.value;

    if (!workspace) {
      return false;
    }

    if (workspace.panes.length > 1) {
      return mergeAllPanes(workspace, workspace.focusedPaneId);
    }

    return splitPane('right');
  }

  function moveTab(tabId: string, targetPaneId: string, index: number): boolean {
    const workspace = currentWorkspace.value;
    return workspace ? moveTabInWorkspace(workspace, tabId, targetPaneId, index) : false;
  }

  function moveTabToSplit(tabId: string, targetPaneId: string, side: PaneSide): boolean {
    const workspace = currentWorkspace.value;
    return workspace ? moveTabToSplitInWorkspace(workspace, tabId, targetPaneId, side) : false;
  }

  function setSplitSizes(splitId: string, childIds: string[], sizes: number[]) {
    setSplitSizesInLayout(currentWorkspace.value?.layout ?? null, splitId, childIds, sizes);
  }

  // Puts another pane layout into the current workspace, for example a saved project view. The
  // replaced tabs do not go to the closed-tab history, so their Back/Forward histories are dropped.
  async function replacePanes(
    paneState: PaneState,
    options: { waitForListing?: boolean } = {},
  ): Promise<boolean> {
    const workspace = currentWorkspace.value;

    if (!workspace || !paneState.layout || paneState.panes.length === 0) {
      return false;
    }

    tabs.value.forEach(tab => tabHistories.delete(tab.id));
    currentTabPathNavigationRequest.value = null;
    workspace.panes = paneState.panes;
    workspace.layout = paneState.layout;
    workspace.focusedPaneId = paneState.focusedPaneId;
    const listing = loadCurrentTab();

    if (options.waitForListing === false) {
      listing.catch(error => console.error('Failed to list the current tab:', error));
    }
    else {
      await listing;
    }

    return true;
  }

  const lastRenamedPath = ref<{
    oldPath: string;
    newPath: string;
  } | null>(null);
  const pathRenameEpoch = ref(0);
  const lastMovedPaths = ref<MovedPathPair[] | null>(null);
  const lastDeletedPaths = ref<string[] | null>(null);
  const lastModifiedDirectoryPaths = ref<string[] | null>(null);

  function handleDirectoryContentsChanged(directoryPaths: string[], includeDescendantSources = false) {
    invalidateGalleryListings(directoryPaths, includeDescendantSources);
    lastModifiedDirectoryPaths.value = directoryPaths;
  }

  // Histories are updated here for every tab, also for tabs whose file browser is not shown.
  function updateTabHistoryPaths(resolvePath: (path: string) => string | null) {
    tabHistories.forEach((history) => {
      history.paths = history.paths.map(path => resolvePath(path) ?? path);
    });
  }

  function handlePathRenamed(oldPath: string, newPath: string) {
    invalidateGalleryListings([oldPath, newPath], true);
    forEachKnownTab(tab => updateTabPathAfterRename(tab, oldPath, newPath));
    updateTabHistoryPaths(path => replacePathPrefix(path, oldPath, newPath));
    pathRenameEpoch.value += 1;
    lastRenamedPath.value = {
      oldPath,
      newPath,
    };
  }

  function handlePathsMoved(movedPaths: MovedPathPair[]) {
    invalidateGalleryListings(movedPaths.flatMap(({ from, to }) => [from, to]), true);
    const resolveMovedPath = createMovedPathResolver(movedPaths);
    forEachKnownTab(tab => updateTabPathAfterMove(tab, resolveMovedPath));
    updateTabHistoryPaths(resolveMovedPath);
    pathRenameEpoch.value += 1;
    lastMovedPaths.value = movedPaths;
  }

  function handlePathsDeleted(paths: string[]) {
    invalidateGalleryListings(paths, true);
    forEachKnownTab(tab => updateTabPathAfterDelete(tab, paths));
    lastDeletedPaths.value = paths;
  }

  function initStorage(bootstrapFile?: StartupStorageFileBootstrap) {
    if (isStartupStorageFileUnreadable(bootstrapFile)) {
      return;
    }

    workspacesStorage.value ??= new LazyStore(userPathsStore.customPaths.appUserDataWorkspacesPath);
  }

  async function loadWorkspaces() {
    try {
      return applyLoadedWorkspaces(workspacesStorage.value ? await readStoredWorkspaces(workspacesStorage.value) : null);
    }
    catch (error) {
      console.error('Failed to load workspaces:', error);
      return false;
    }
  }

  const persistedWorkspaces = computed(() => serializeWorkspaces(workspaces.value));

  // The tabs as the file holds them, so a start does not write them again. Null while not known.
  let storedWorkspacesJson: string | null = null;
  let saveQueue = Promise.resolve();

  /** Saves run one after another, so the last one always sees what the file holds. */
  function saveWorkspaces(): Promise<void> {
    saveQueue = saveQueue.then(writeChangedWorkspaces);
    return saveQueue;
  }

  async function writeChangedWorkspaces() {
    try {
      const workspacesJson = JSON.stringify(persistedWorkspaces.value);

      if (!workspacesStorage.value || !isInitialized.value || workspacesJson === storedWorkspacesJson) {
        return;
      }

      storedWorkspacesJson = null;
      // Exactly what was compared: the layout can change while it is written.
      await writeStoredWorkspaces(workspacesStorage.value, JSON.parse(workspacesJson));
      storedWorkspacesJson = workspacesJson;
    }
    catch (error) {
      console.error('Failed to save workspaces:', error);
    }
  }

  const debouncedSaveWorkspaces = useDebounceFn(saveWorkspaces, UI_CONSTANTS.WORKSPACE_SAVE_DEBOUNCE_MS);

  watch(
    persistedWorkspaces,
    () => {
      debouncedSaveWorkspaces();
    },
    { deep: true },
  );

  function applyLoadedWorkspaces(storedWorkspaces: Workspace[] | null): boolean {
    if (!storedWorkspaces) {
      return false;
    }

    workspaces.value = storedWorkspaces;
    storedWorkspacesJson = JSON.stringify(persistedWorkspaces.value);
    return true;
  }

  function loadWorkspacesFromBootstrap(bootstrapFile?: StartupStorageFileBootstrap): boolean | null {
    if (!canUseStartupStorageFastPath(bootstrapFile, WORKSPACES_SCHEMA_VERSION)) {
      return null;
    }

    const bootstrapRecord = getStartupStorageRecord(bootstrapFile);

    if (!bootstrapRecord) {
      return false;
    }

    return applyLoadedWorkspaces(parseStoredWorkspaces(bootstrapRecord));
  }

  async function init(
    bootstrapFile?: StartupStorageFileBootstrap,
    options?: {
      loadInitialTab?: boolean;
      /** False in a further window: it starts with one tab and never writes the saved tabs. */
      persist?: boolean;
    },
  ) {
    try {
      if (options?.persist === false) {
        await preloadDefaultTab();
        isInitialized.value = true;

        if (options.loadInitialTab !== false) {
          await loadCurrentTab();
        }

        return;
      }

      const resolvedBootstrapFile = bootstrapFile ?? await getStartupStorageFile('workspaces');
      initStorage(resolvedBootstrapFile);

      let loaded = loadWorkspacesFromBootstrap(resolvedBootstrapFile);

      if (loaded === null) {
        if (workspacesStorage.value) {
          await migrateWorkspacesStorage(workspacesStorage.value);
        }

        loaded = await loadWorkspaces();
      }

      if (!loaded) {
        await preloadDefaultTab();
      }

      isInitialized.value = true;

      if (options?.loadInitialTab !== false) {
        await loadCurrentTab();
      }
    }
    catch (error) {
      console.error('Failed to initialize workspaces:', error);
      isInitialized.value = true;
    }
  }

  function clearPendingLaunchReveals() {
    clearTimeout(launchRevealTimer);
    pendingLaunchRevealQueue.value = [];
  }

  function setPendingLaunchReveal(parentPath: string, entryPath: string | string[]) {
    pendingLaunchRevealQueue.value.push({
      parentPath: normalizePath(parentPath),
      entryPaths: [entryPath].flat().map(path => normalizePath(path)),
      expiresAt: Date.now() + LAUNCH_REVEAL_TIMEOUT_MS,
    });
    clearTimeout(launchRevealTimer);
    launchRevealTimer = setTimeout(clearPendingLaunchReveals, LAUNCH_REVEAL_TIMEOUT_MS);
  }

  function takePendingLaunchReveal(parentPath: string) {
    const index = pendingLaunchRevealQueue.value.findIndex(reveal => (
      reveal.expiresAt > Date.now() && arePathsEquivalent(reveal.parentPath, parentPath)
    ));

    if (index !== -1) {
      return pendingLaunchRevealQueue.value.splice(index, 1)[0];
    }
  }

  return {
    saveWorkspaces,
    workspaces,
    currentWorkspace,
    panes,
    paneCount,
    canSplitPane,
    canClosePane,
    focusedPane,
    tabs,
    currentTab,
    closedTabHistory,
    getTabHistory,
    pendingLaunchRevealQueue,
    init,
    addNewTab,
    openNewTab,
    openPathInCurrentTab,
    consumeCurrentTabPathNavigationRequest,
    restoreLastClosedTab,
    switchToAdjacentTab,
    openOrFocusTab,
    getDirEntry,
    loadCurrentTab,
    activateTab,
    closeTab,
    closeAllTabs,
    closeOtherTabs,
    closeDuplicatePathTabs,
    hasDuplicatePathTabs,
    focusPane,
    splitPane,
    openPathInNewPane,
    closePane,
    toggleSplitView,
    moveTab,
    moveTabToSplit,
    setSplitSizes,
    replacePanes,
    clearPendingLaunchReveals,
    setPendingLaunchReveal,
    takePendingLaunchReveal,
    lastRenamedPath,
    pathRenameEpoch,
    handlePathRenamed,
    lastDeletedPaths,
    handlePathsMoved,
    lastMovedPaths,
    handlePathsDeleted,
    lastModifiedDirectoryPaths,
    handleDirectoryContentsChanged,
  };
});
