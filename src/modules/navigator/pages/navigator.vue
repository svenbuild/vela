<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import {
  computed,
  markRaw,
  provide,
  ref,
  onMounted,
  onUnmounted,
  watch,
  type Ref,
} from 'vue';
import { useI18n } from 'vue-i18n';
import { ResizablePanelGroup, ResizablePanel, ResizableHandle } from '@/components/ui/resizable';
import { NavigatorPanes } from '@/modules/navigator/components/pane-layout';
import { findPaneInDirection, getActiveTab } from '@/stores/storage/pane-layout';
import { useWorkspacesStore } from '@/stores/storage/workspaces';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { useClipboardStore } from '@/stores/runtime/clipboard';
import { useDismissalLayerStore } from '@/stores/runtime/dismissal-layer';
import { useGlobalSearchStore } from '@/stores/runtime/global-search';
import { useShortcutsStore, getSelectedTextForCopy, getViewModeShortcutId } from '@/stores/runtime/shortcuts';
import { persistNavigatorOptions } from '@/modules/navigator/utils/persist-navigator-folder-settings';
import { NAVIGATOR_VIEW_MODES, type NavigatorViewMode } from '@/types/user-settings';
import { toast, ToastStatic } from '@/components/ui/toaster';
import {
  getVirtualLocationActionContext,
  resolveDuplicateCurrentTabShortcutTarget,
} from '@/utils/virtual-location-action-target';
import { blurFocusedDirEntry } from '@/modules/navigator/utils/blur-focused-dir-entry';
import { useTerminalsStore } from '@/stores/runtime/terminals';
import { useDirSizesStore } from '@/stores/runtime/dir-sizes';
import { useNavigatorSelectionStore } from '@/stores/runtime/navigator-selection';
import { usePlatformStore } from '@/stores/runtime/platform';
import { prefetchShellMenu } from '@/modules/navigator/components/file-browser/utils/shell-menu';
import { useUndoHistoryStore } from '@/stores/runtime/undo-history';
import { FileBrowser } from '@/modules/navigator/components/file-browser';
import { isFileBrowserEmptyAreaClickTarget } from '@/modules/navigator/components/file-browser/utils/file-browser-empty-area-click-target';
import type { AddressBarEditorMode } from '@/modules/navigator/components/file-browser/address-bar-editor-utils';
import type { ContextMenuAction } from '@/modules/navigator/components/file-browser/types';
import FileBrowserConflictDialog from '@/modules/navigator/components/file-browser/file-browser-conflict-dialog.vue';
import FileBrowserTopLevelConflictDialog from '@/modules/navigator/components/file-browser/file-browser-top-level-conflict-dialog.vue';
import FileBrowserDragOverlay from '@/modules/navigator/components/file-browser/file-browser-drag-overlay.vue';
import {
  useActiveFileBrowserDragState,
  type DragOperationType,
} from '@/modules/navigator/components/file-browser/composables/use-file-browser-drag';
import { provideFileBrowserInternalDropHandler } from '@/modules/navigator/components/file-browser/composables/use-file-browser-internal-drop';
import { InfoPanel, InfoPanelDrawer } from '@/modules/navigator/components/info-panel';
import { useInfoPanelLayout } from '@/modules/navigator/components/info-panel/composables/use-info-panel-layout';
import { useInfoPanelVisibility } from '@/modules/navigator/components/info-panel/composables/use-info-panel-visibility';
import { NavigatorToolbarActions } from '@/modules/navigator/components/navigator-toolbar-actions';
import { NavigationPanelFrame } from '@/modules/navigator/components/navigation-panel';
import { addNetworkLocationDialogOpen } from '@/modules/navigator/components/navigation-panel/network-connections';
import MountDialog from '@/modules/home/components/mount-dialog.vue';
import {
  navigationPanelLayoutKey,
  useNavigationPanelLayout,
} from '@/modules/navigator/components/navigation-panel/composables/use-navigation-panel-layout';
import {
  ClipboardToolbar,
  ExternalClipboardWidget,
  provideExternalClipboardContext,
  type ExternalClipboardPasteTarget,
} from '@/modules/navigator/components/clipboard-toolbar';
import { isFileBrowserFilterTypingInProgress } from '@/modules/navigator/components/file-browser/composables/use-file-browser-filter';
import { GlobalSearchView } from '@/modules/global-search';
import type { DirEntry } from '@/types/dir-entry';
import type { PaneLayoutNode, PaneSide, Tab } from '@/types/workspaces';

import { useIsSmallScreen } from '@/composables/use-responsive-query';
import { useFileDropOperation } from '@/composables/use-file-drop-operation';
import { provideNavigatorImageThumbnails } from '@/modules/navigator/composables/use-navigator-image-thumbnails';
import {
  hasBlockingDismissalLayersForNavigatorShortcuts,
  hasBlockingRekaDismissableLayersForNavigatorShortcuts,
  isExtendSelectionShortcutEvent,
  isNavigatorNavigationControlFocused,
} from '@/modules/navigator/utils/navigator-shortcut-guards';
import { isFileListTypingBlocked } from '@/modules/navigator/components/file-browser/utils/file-browser-key-target';
import { arePathsEquivalent, getParentPath } from '@/utils/file-operation-paths';
import {
  createLinkedPaneSyncQueueState,
  drainLinkedPaneSyncQueue,
  getLinkedPaneNavigationTarget,
  queueLinkedPaneNavigation,
} from '@/modules/navigator/utils/linked-split-sync';
import { getNavigatorPaneSwitchTarget, getTransferTargetPaneId } from '@/modules/navigator/utils/navigator-pane-switch';
import { getFocusedPanePastePath } from '@/modules/navigator/utils/navigator-paste-target';
import { getPathDisplayName, toNativePathSeparators } from '@/utils/normalize-path';

type FileBrowserInstance = InstanceType<typeof FileBrowser> & {
  rootElement?: HTMLElement | null;
  filterQuery?: string;
  isFilterOpen?: boolean;
  currentPath?: string;
  selectedEntries?: Ref<DirEntry[]> | DirEntry[];
  focusFilter?: () => void;
  openAddressBarEditor?: (mode: AddressBarEditorMode) => void;
  openCopiedPath?: () => Promise<boolean>;
  navigateToPath?: (path: string) => Promise<void>;
  openFile?: (path: string) => Promise<void>;
  refresh?: () => void | Promise<void>;
  requestFocusEntryAfterRefresh?: (parentDirectoryPath: string, entryPath: string | string[], expiresAt?: number) => void;
  startRename?: (entry: DirEntry) => void;
  startBatchRename?: (entries: DirEntry[]) => void;
  getFocusedEntryRect?: () => DOMRect | null;
  selectEntryNearestTo?: (sourceRect: DOMRect | null) => Promise<void>;
  navigateUp?: (extendSelection?: boolean) => void;
  navigateDown?: (extendSelection?: boolean) => void;
  navigateLeft?: (extendSelection?: boolean) => void;
  navigateRight?: (extendSelection?: boolean) => void;
  openSelected?: () => void;
  goBack?: () => void | Promise<void>;
  goForward?: () => void | Promise<void>;
  navigateToParent?: () => void | Promise<void>;
  openNewItemDialog?: (type: 'file' | 'directory') => void;
  printEntry?: (entry?: DirEntry) => Promise<void>;
  openProperties?: (entries: DirEntry[]) => Promise<void>;
  performSelectionAction?: (action: ContextMenuAction) => void;
};

type GlobalSearchViewInstance = InstanceType<typeof GlobalSearchView> & {
  getActiveFileBrowser?: () => FileBrowserInstance | undefined;
  clearSelections?: () => void;
};

const workspacesStore = useWorkspacesStore();
const userSettingsStore = useUserSettingsStore();
const clipboardStore = useClipboardStore();
const dismissalLayerStore = useDismissalLayerStore();
const globalSearchStore = useGlobalSearchStore();
const shortcutsStore = useShortcutsStore();
const undoHistoryStore = useUndoHistoryStore();
const terminalsStore = useTerminalsStore();
const dirSizesStore = useDirSizesStore();
provideNavigatorImageThumbnails();
const navigatorSelectionStore = useNavigatorSelectionStore();
const platformStore = usePlatformStore();
const { t } = useI18n();
const activeFileBrowserDragState = useActiveFileBrowserDragState();
const {
  conflictDialogState: internalDropConflictDialogState,
  handleConflictResolution: handleInternalDropConflictResolution,
  handleConflictCancel: handleInternalDropConflictCancel,
  topLevelNameConflictDialogState: internalDropTopLevelNameConflictDialogState,
  handleTopLevelNameConflictRename: handleInternalDropTopLevelNameConflictRename,
  handleTopLevelNameConflictMerge: handleInternalDropTopLevelNameConflictMerge,
  handleTopLevelNameConflictCancel: handleInternalDropTopLevelNameConflictCancel,
  performDrop: performInternalDrop,
} = useFileDropOperation();

async function handleInternalDrop(
  items: DirEntry[],
  destinationPath: string,
  operation: DragOperationType,
): Promise<boolean> {
  const didTransferAnyItem = await performInternalDrop(
    items.map(item => item.path),
    destinationPath,
    operation,
  );

  if (!didTransferAnyItem) {
    return false;
  }

  const pathsToRefresh = new Set<string>([destinationPath]);

  if (operation === 'move') {
    for (const item of items) {
      pathsToRefresh.add(getParentPath(item.path));
    }
  }

  await refreshFileBrowsersAtPaths([...pathsToRefresh]);
  return true;
}

provideFileBrowserInternalDropHandler(async (items, destinationPath, operation) => {
  await handleInternalDrop(items, destinationPath, operation);
});

const TEXT_COPY_PREVIEW_MAX_LENGTH = 400;

function truncateTextCopyPreview(text: string): string {
  if (text.length <= TEXT_COPY_PREVIEW_MAX_LENGTH) {
    return text;
  }

  return `${text.slice(0, TEXT_COPY_PREVIEW_MAX_LENGTH)}…`;
}

function getDirectoryDirEntryFromTab(tab: Tab | null | undefined): DirEntry | null {
  if (!tab?.path) {
    return null;
  }

  return {
    name: getPathDisplayName(tab.path) || tab.path,
    path: tab.path,
    is_dir: true,
    is_file: false,
    is_hidden: false,
    is_symlink: false,
    size: 0,
    created_time: 0,
    modified_time: 0,
    accessed_time: 0,
    item_count: tab.dirEntries.length > 0 ? tab.dirEntries.length : null,
    ext: null,
    mime: null,
  };
}

const paneRefsMap = ref<Map<string, FileBrowserInstance>>(new Map());
const globalSearchViewRef = ref<GlobalSearchViewInstance | null>(null);
const isSearchSelectionActive = ref(false);
const {
  layoutSizingKey: infoPanelLayoutSizingKey,
  setInfoPanelWidthPanelRef,
  handleInfoPanelWidthHandleDragging,
  showInfoPanelAnimated,
  hideInfoPanelAnimated,
  isInfoPanelVisibilityAnimating,
  infoPanelWidthDefault,
  infoPanelLayout,
  clearPanelRefs,
} = useInfoPanelLayout();

const navigationPanelLayout = useNavigationPanelLayout();
const navigationPanelFrameRef = ref<InstanceType<typeof NavigationPanelFrame> | null>(null);
provide(navigationPanelLayoutKey, navigationPanelLayout);
const isSmallScreen = useIsSmallScreen();
const {
  showInfoPanel,
  infoPanelSlideVisible,
  handleToggleInfoPanel,
} = useInfoPanelVisibility({
  isSmallScreen,
  showInfoPanelAnimated,
  hideInfoPanelAnimated,
  isInfoPanelVisibilityAnimating,
});
// Small windows show the details in a bottom drawer, so they keep the stored side pane setting.
const isInfoDrawerOpen = ref(false);
const isDetailsShown = computed(() => (isSmallScreen.value ? isInfoDrawerOpen.value : showInfoPanel.value));

async function handleToggleDetails() {
  if (isSmallScreen.value) {
    isInfoDrawerOpen.value = !isInfoDrawerOpen.value;
    return;
  }

  await handleToggleInfoPanel();
}

const infoPanelDefaultSize = ref(showInfoPanel.value ? infoPanelWidthDefault.value : 0);

function syncInfoPanelDefaultSize() {
  infoPanelDefaultSize.value = showInfoPanel.value ? infoPanelWidthDefault.value : 0;
}

watch(infoPanelLayoutSizingKey, () => {
  syncInfoPanelDefaultSize();
}, { flush: 'sync' });

watch(isSmallScreen, (smallScreen) => {
  if (smallScreen) {
    return;
  }

  isInfoDrawerOpen.value = false;

  syncInfoPanelDefaultSize();
}, { flush: 'sync' });

const isInfoPanelHandleCollapsed = computed(() => {
  if (isInfoPanelVisibilityAnimating.value) {
    return !infoPanelSlideVisible.value;
  }

  return !showInfoPanel.value;
});

const infoPanelTransitionStyle = {
  '--info-panel-visibility-transition-ms': `${infoPanelLayout.SIZE_TRANSITION_MS}ms`,
  '--info-panel-visibility-transition-easing': infoPanelLayout.VISIBILITY_TRANSITION_EASING,
};
const selectedEntries = ref<DirEntry[]>([]);

watch(selectedEntries, (entries) => {
  navigatorSelectionStore.setSelectedDirEntries(entries);

  if (platformStore.isWindows) {
    prefetchShellMenu(entries);
  }
}, { deep: true });

const currentDirEntry = ref<DirEntry | null>(
  getDirectoryDirEntryFromTab(workspacesStore.currentTab),
);

const focusedPaneId = computed(() => workspacesStore.focusedPane?.id ?? null);
const previousFocusedPaneId = ref<string | null>(null);

watch(focusedPaneId, (_, previousPaneId) => {
  if (previousPaneId) {
    previousFocusedPaneId.value = previousPaneId;
  }
});

// The latest folder entry of every pane, so the info panel keeps its metadata when a pane gets the focus.
const paneDirEntries = new Map<string, DirEntry | null>();

watch(() => workspacesStore.currentWorkspace?.panes.map(pane => pane.id), (paneIds) => {
  const existingPaneIds = new Set(paneIds ?? []);

  for (const paneId of paneRefsMap.value.keys()) {
    if (!existingPaneIds.has(paneId)) {
      paneRefsMap.value.delete(paneId);
    }
  }

  for (const paneId of paneDirEntries.keys()) {
    if (!existingPaneIds.has(paneId)) {
      paneDirEntries.delete(paneId);
    }
  }
});

// The info panel and the selection follow the focused pane and its active tab.
// A pane keeps its selection when it gets the focus; a tab switch starts with none.
watch(
  () => [focusedPaneId.value, workspacesStore.currentTab?.id] as const,
  ([paneId], [previousPaneId]) => {
    const tab = workspacesStore.currentTab;
    const pane = paneId && paneId !== previousPaneId ? paneRefsMap.value.get(paneId) : undefined;
    const paneShowsTab = !!pane?.currentPath && !!tab && arePathsEquivalent(pane.currentPath, tab.path);
    const paneDirEntry = paneId ? paneDirEntries.get(paneId) : null;
    selectedEntries.value = pane && paneShowsTab ? readPaneSelectedEntries(pane) : [];
    currentDirEntry.value = paneDirEntry && tab && arePathsEquivalent(paneDirEntry.path, tab.path)
      ? paneDirEntry
      : getDirectoryDirEntryFromTab(tab);
  },
);

const infoPanelEntry = computed(() => {
  if (selectedEntries.value.length > 0) {
    return selectedEntries.value[selectedEntries.value.length - 1];
  }

  return currentDirEntry.value;
});

const isSplitView = computed(() => workspacesStore.paneCount > 1);

// Global search shows next to the focused pane only; the layout itself stays untouched.
const visibleLayout = computed<PaneLayoutNode | null>(() => {
  const layout = workspacesStore.currentWorkspace?.layout ?? null;

  if (globalSearchStore.isOpen && focusedPaneId.value) {
    return {
      type: 'pane',
      paneId: focusedPaneId.value,
    };
  }

  return layout;
});

const navigationPanelPath = computed(() => {
  const tab = workspacesStore.currentTab;
  return tab?.type === 'directory' ? tab.path : '';
});

const trackNavigatorRelativeTime = computed(() => !globalSearchStore.isOpen);

const currentActivePath = computed(() => {
  return currentDirEntry.value?.path;
});

// The toolbar shows this destination and the Paste action uses it.
const singlePanePastePath = computed(() => getFocusedPanePastePath(
  currentActivePath.value,
  selectedEntries.value,
  isSearchSelectionActive.value,
));

// Paste to a given pane is offered for a two-pane split. With more panes, or while
// global search hides the other pane, paste goes to the focused pane.
const panePasteTargets = computed(() => {
  if (workspacesStore.paneCount !== 2 || globalSearchStore.isOpen) {
    return [];
  }

  return workspacesStore.panes.map((pane, paneIndex) => ({
    paneIndex,
    path: getActiveTab(pane)?.path,
  }));
});

const externalClipboardPasteTargets = computed<ExternalClipboardPasteTarget[]>(() => {
  if (panePasteTargets.value.length === 0) {
    return [{
      paneIndex: null,
      path: singlePanePastePath.value,
    }];
  }

  return panePasteTargets.value;
});

async function copyClipboardImageTo(destinationPath: string) {
  const result = await clipboardStore.pasteSystemClipboardImage(destinationPath);

  if (!result.success) {
    if (result.error) {
      toast.error(result.error);
    }

    return;
  }

  await dirSizesStore.refreshSizesAfterCopyMove([], destinationPath, [destinationPath]);
  await refreshFileBrowsersAtPaths([destinationPath]);
}

const externalClipboardRestFootprintPx = ref(0);

provideExternalClipboardContext({
  pasteTargets: externalClipboardPasteTargets,
  restFootprintPx: externalClipboardRestFootprintPx,
  pasteClipboard: paneIndex => paneIndex === null ? handlePasteShortcut() : handlePasteToPane(paneIndex),
  transferEntriesTo: (entries, destinationPath, operation) => handleInternalDrop(entries, destinationPath, operation),
  copyClipboardImageTo,
});

watch(() => globalSearchStore.isOpen, (isOpen) => {
  if (!isOpen && isSearchSelectionActive.value) {
    isSearchSelectionActive.value = false;
    selectedEntries.value = [];
  }
});

// A ShowItems or launch reveal is applied by the focused pane once it shows the parent folder.
watch(
  () => [
    workspacesStore.pendingLaunchRevealQueue,
    getNavigatorPaneRef()?.currentPath,
  ] as const,
  applyPendingLaunchReveal,
  {
    deep: true,
    flush: 'post',
  },
);

const splitViewMode = computed(() => userSettingsStore.userSettings.navigator.splitViewMode);

const isLinkedMode = computed(() => splitViewMode.value === 'linked' && isSplitView.value);

const linkedPaneSyncQueue = createLinkedPaneSyncQueueState();

// Linked mode: a folder selected in the first pane opens in the second pane.
function syncLinkedPane(entries: DirEntry[], paneId: string) {
  const targetPath = getLinkedPaneNavigationTarget(
    entries,
    paneId,
    workspacesStore.panes[0]?.id ?? null,
    workspacesStore.paneCount,
  );
  const secondPane = workspacesStore.panes[1];
  const secondTab = getActiveTab(secondPane);

  if (!targetPath || !secondPane || !secondTab) {
    return;
  }

  queueLinkedPaneNavigation(
    linkedPaneSyncQueue,
    {
      path: targetPath,
      paneId: secondPane.id,
      tabId: secondTab.id,
    },
    () => drainLinkedPaneSyncQueue(linkedPaneSyncQueue, (navigation) => {
      const pane = workspacesStore.panes[1];
      const isSameTarget = pane?.id === navigation.paneId && getActiveTab(pane)?.id === navigation.tabId;
      return isSameTarget ? paneRefsMap.value.get(pane.id)?.navigateToPath : undefined;
    }),
  );
}

async function handleNavigationPanelNavigate(path: string) {
  try {
    await getNavigatorPaneRef()?.navigateToPath?.(path);
  }
  catch (caughtError: unknown) {
    console.error('Failed to open directory from navigation panel:', caughtError);
  }
}

function handleSelectionChange(entries: DirEntry[], paneId: string) {
  if (isLinkedMode.value) {
    syncLinkedPane(entries, paneId);
  }

  if (entries.length > 0) {
    isSearchSelectionActive.value = false;
    globalSearchViewRef.value?.clearSelections?.();
    workspacesStore.focusPane(paneId);
    selectedEntries.value = entries;

    paneRefsMap.value.forEach((pane, otherPaneId) => {
      if (otherPaneId !== paneId) {
        pane.clearSelection();
      }
    });
  }
  else if (!isSearchSelectionActive.value && paneId === focusedPaneId.value) {
    selectedEntries.value = [];
  }
}

function handleSearchSelectionChange(entries: DirEntry[]) {
  if (entries.length > 0) {
    isSearchSelectionActive.value = true;
    selectedEntries.value = entries;

    paneRefsMap.value.forEach(pane => pane.clearSelection());
  }
  else {
    isSearchSelectionActive.value = false;
    selectedEntries.value = [];
  }
}

function handleCurrentDirChange(entry: DirEntry | null, paneId: string) {
  paneDirEntries.set(paneId, entry);

  if (paneId === focusedPaneId.value) {
    currentDirEntry.value = entry;
  }
}

function handlePaneFocus(paneId: string) {
  workspacesStore.focusPane(paneId);
}

function handlePaneEmptyAreaPointerDown(paneId: string, event: PointerEvent) {
  if (event.button !== 0 || !isFileBrowserEmptyAreaClickTarget(event.target)) {
    return;
  }

  handlePaneFocus(paneId);
}

function setPaneRef(element: FileBrowserInstance | null, paneId: string) {
  if (element) {
    paneRefsMap.value.set(paneId, element);
  }
  else {
    paneRefsMap.value.delete(paneId);
  }
}

async function refreshFileBrowsersAtPaths(directoryPaths: string[]) {
  if (directoryPaths.length === 0) {
    return;
  }

  const seenPanes = new Set<FileBrowserInstance>();
  const refreshTasks: Promise<unknown>[] = [];

  function scheduleRefresh(pane: FileBrowserInstance | null | undefined) {
    if (!pane?.refresh || !pane.currentPath) {
      return;
    }

    const matchesPath = directoryPaths.some(directoryPath =>
      arePathsEquivalent(pane.currentPath!, directoryPath),
    );

    if (!matchesPath || seenPanes.has(pane)) {
      return;
    }

    seenPanes.add(pane);
    refreshTasks.push(
      Promise.resolve(pane.refresh()).catch((error: unknown) => {
        console.error('File browser refresh failed:', error);
      }),
    );
  }

  for (const pane of paneRefsMap.value.values()) {
    scheduleRefresh(pane);
  }

  await Promise.all(refreshTasks);
}

function getNavigatorPaneRef(): FileBrowserInstance | undefined {
  const paneId = focusedPaneId.value;
  return (paneId ? paneRefsMap.value.get(paneId) : undefined) ?? paneRefsMap.value.values().next().value;
}

function applyPendingLaunchReveal() {
  const pane = getNavigatorPaneRef();

  if (!pane?.currentPath || !pane.requestFocusEntryAfterRefresh) {
    return;
  }

  const reveal = workspacesStore.takePendingLaunchReveal(pane.currentPath);

  if (reveal) {
    pane.requestFocusEntryAfterRefresh(reveal.parentPath, reveal.entryPaths, reveal.expiresAt);
  }
}

function getActivePaneRef(): FileBrowserInstance | undefined {
  if (isSearchSelectionActive.value && globalSearchStore.isOpen) {
    const searchFileBrowser = globalSearchViewRef.value?.getActiveFileBrowser?.();

    if (searchFileBrowser) {
      return searchFileBrowser;
    }
  }

  return getNavigatorPaneRef();
}

function readPaneSelectedEntries(pane: FileBrowserInstance): DirEntry[] {
  const paneSelection = pane.selectedEntries as Ref<DirEntry[]> | DirEntry[] | undefined;

  if (!paneSelection) {
    return [];
  }

  if (Array.isArray(paneSelection)) {
    return [...paneSelection];
  }

  return [...paneSelection.value];
}

function getActivePaneSelectedEntries(): DirEntry[] {
  const pane = getActivePaneRef();

  if (pane) {
    return readPaneSelectedEntries(pane);
  }

  return selectedEntries.value;
}

function getNavigatorActionContext(currentDirectoryPath?: string) {
  return getVirtualLocationActionContext(
    getActivePaneSelectedEntries(),
    currentDirectoryPath ?? getActiveCurrentPath(),
  );
}

function getFocusedTabFallbackPath(): string | undefined {
  return workspacesStore.currentTab?.path;
}

function getActiveCurrentPath(): string | undefined {
  const pane = getActivePaneRef();

  if (pane?.currentPath) {
    return pane.currentPath;
  }

  return getFocusedTabFallbackPath();
}

async function handleGlobalSearchOpenEntry(entry: DirEntry) {
  const pane = getNavigatorPaneRef();
  if (!pane) return;

  if (entry.is_dir && pane.navigateToPath) {
    await pane.navigateToPath(entry.path);
  }
  else if (entry.is_file && pane.openFile) {
    await pane.openFile(entry.path);
  }
}

function handleFilterShortcut() {
  getActivePaneRef()?.focusFilter?.();
}

function handleSubfolderSearchShortcut() {
  getActivePaneRef()?.focusSubfolderSearch?.();
}

function openAddressBarEditor(mode: AddressBarEditorMode): boolean {
  const pane = getNavigatorPaneRef();

  if (!pane?.openAddressBarEditor) {
    return false;
  }

  pane.openAddressBarEditor(mode);
  return true;
}

async function handleReloadShortcut() {
  const pane = getActivePaneRef();

  if (pane?.refresh) {
    await pane.refresh();
  }
}

function handleCopyShortcut() {
  const selectedText = getSelectedTextForCopy();

  if (selectedText !== null) {
    void navigator.clipboard.writeText(selectedText).then(() => {
      toast.custom(markRaw(ToastStatic), {
        componentProps: {
          data: {
            title: t('notifications.copied'),
            description: truncateTextCopyPreview(selectedText),
          },
        },
        duration: 2000,
      });
    }).catch((error) => {
      console.error('Failed to copy selected text:', error);
    });
    return true;
  }

  const pane = getActivePaneRef();
  if (!pane) return;

  const activePaneSelection = getActivePaneSelectedEntries();

  if (activePaneSelection.length > 0) {
    pane.copyItems(activePaneSelection);
  }

  return true;
}

async function handleCopyCurrentDirectoryPathShortcut() {
  const currentPath = getActiveCurrentPath();
  const actionContext = getNavigatorActionContext(currentPath);

  if (actionContext.isBrowsingVirtualLocations) {
    if (actionContext.actionTargetEntries.length === 0) {
      return false;
    }

    try {
      await navigator.clipboard.writeText(actionContext.actionTargetPathsText);
      toast.custom(markRaw(ToastStatic), {
        componentProps: {
          data: {
            title: t('dialogs.localShareManagerDialog.addressCopiedToClipboard'),
            description: actionContext.actionTargetPathsText,
          },
        },
        duration: 2000,
      });
      return true;
    }
    catch (error) {
      console.error('Failed to copy selected path:', error);
      return false;
    }
  }

  if (!currentPath) {
    return false;
  }

  const pathText = toNativePathSeparators(currentPath);

  try {
    await navigator.clipboard.writeText(pathText);
    toast.custom(markRaw(ToastStatic), {
      componentProps: {
        data: {
          title: t('dialogs.localShareManagerDialog.addressCopiedToClipboard'),
          description: pathText,
        },
      },
      duration: 2000,
    });
    return true;
  }
  catch (error) {
    console.error('Failed to copy current directory path:', error);
    return false;
  }
}

function handleCutShortcut() {
  if (getSelectedTextForCopy() !== null) {
    return false;
  }

  const pane = getActivePaneRef();
  if (!pane) return;

  const activePaneSelection = getActivePaneSelectedEntries();

  if (activePaneSelection.length > 0) {
    pane.cutItems(activePaneSelection);
  }

  return true;
}

async function handlePasteShortcut() {
  const pane = getNavigatorPaneRef();
  const pasteTargetPath = singlePanePastePath.value;

  if (!pane || !pasteTargetPath) {
    return;
  }

  await pane.pasteItems(pasteTargetPath);
}

async function handlePasteToPane(paneIndex: number) {
  const target = workspacesStore.panes[paneIndex];
  const tab = getActiveTab(target);
  const pane = target ? paneRefsMap.value.get(target.id) : undefined;

  if (!tab || !pane) {
    return;
  }

  await pane.pasteItems(tab.path);
}

function getTransferTarget() {
  if (globalSearchStore.isOpen) {
    return null;
  }

  const targetPaneId = getTransferTargetPaneId(
    workspacesStore.panes.map(pane => pane.id),
    focusedPaneId.value,
    previousFocusedPaneId.value,
  );
  const targetTab = getActiveTab(workspacesStore.panes.find(pane => pane.id === targetPaneId));
  const targetPane = targetPaneId ? paneRefsMap.value.get(targetPaneId) : undefined;

  return targetTab?.type === 'directory' && targetPane
    ? {
        pane: targetPane,
        path: targetTab.path,
      }
    : null;
}

// A held key repeats, so a running transfer blocks the next one.
let isTransferToOtherPaneRunning = false;

async function handleTransferToOtherPane(operation: 'copy' | 'move', event?: KeyboardEvent | MouseEvent) {
  const target = getTransferTarget();
  const entries = getActivePaneSelectedEntries();

  if (!target || entries.length === 0 || isTransferToOtherPaneRunning || (event instanceof KeyboardEvent && event.repeat)) {
    return false;
  }

  isTransferToOtherPaneRunning = true;

  try {
    await target.pane.transferItems(entries, target.path, operation);
  }
  finally {
    isTransferToOtherPaneRunning = false;
  }

  return true;
}

function handleSelectAllShortcut() {
  const pane = getActivePaneRef();

  if (pane) {
    pane.selectAll();
  }
}

async function handleDeleteShortcut() {
  const pane = getActivePaneRef();
  if (!pane) return;

  const activePaneSelection = getActivePaneSelectedEntries();

  if (activePaneSelection.length > 0) {
    await pane.deleteItems(activePaneSelection, true);
  }
}

async function handleDeletePermanentlyShortcut() {
  const pane = getActivePaneRef();
  if (!pane) return;

  const activePaneSelection = getActivePaneSelectedEntries();

  if (activePaneSelection.length > 0) {
    await pane.deleteItems(activePaneSelection, false);
  }
}

function clearAllSelections() {
  selectedEntries.value = [];
  paneRefsMap.value.forEach((pane) => {
    pane.clearSelection();
  });
}

function handleEscapeKey(): boolean {
  // The typed typeahead text goes first, also before the folder filter popover, but not during a
  // drag or while a text field or menu takes the key.
  if (
    !dismissalLayerStore.hasLayerOfType('drag')
    && !isFileListTypingBlocked()
    && dismissalLayerStore.dismissLayerOfType('typeahead')
  ) {
    return true;
  }

  const hasRekaDismissableLayers = document.querySelectorAll('[data-dismissable-layer]').length > 0;

  if (hasRekaDismissableLayers) {
    return false;
  }

  if (dismissalLayerStore.hasLayers) {
    return dismissalLayerStore.dismissTopLayer();
  }

  if (clipboardStore.hasItems) {
    clipboardStore.discardClipboard();
    return true;
  }

  if (selectedEntries.value.length > 0) {
    clearAllSelections();
    return true;
  }

  if (globalSearchStore.isOpen) {
    globalSearchStore.close();
    return true;
  }

  return false;
}

function hasSelectedItems(): boolean {
  return getActivePaneSelectedEntries().length > 0;
}

async function handleQuickViewShortcut(event?: KeyboardEvent | MouseEvent) {
  if (isNavigationPanelFocused()) {
    return false;
  }

  const pane = getActivePaneRef();

  // A plain space belongs to the active pane's typed typeahead text or to its type-to-filter
  // query that is still being typed.
  if (
    event instanceof KeyboardEvent
    && event.key === ' '
    && !event.ctrlKey
    && (
      pane?.typeaheadQuery
      || (pane?.isFilterOpen && isFileBrowserFilterTypingInProgress(userSettingsStore.userSettings.navigator.typeaheadResetDelayMs))
    )
  ) {
    return false;
  }

  const activePaneSelection = getActivePaneSelectedEntries();

  if (pane && activePaneSelection.length > 0) {
    const lastSelected = activePaneSelection[activePaneSelection.length - 1];

    if (lastSelected.is_file) {
      await pane.quickView(lastSelected);
    }
  }
}

async function handlePrintShortcut() {
  const pane = getActivePaneRef();
  const activePaneSelection = getActivePaneSelectedEntries();

  if (pane && activePaneSelection.length > 0) {
    const lastSelected = activePaneSelection[activePaneSelection.length - 1];

    if (lastSelected.is_file) {
      await pane.printEntry?.(lastSelected);
    }
  }
}

async function handlePropertiesShortcut() {
  const pane = getActivePaneRef();
  const activePaneSelection = getActivePaneSelectedEntries();

  if (pane && activePaneSelection.length > 0) {
    await pane.openProperties?.(activePaneSelection);
  }
}

async function openTerminalWithOptions(asAdmin: boolean) {
  blurFocusedDirEntry();
  const actionContext = getNavigatorActionContext();

  if (!actionContext.actionDirectoryPath) {
    return;
  }

  await terminalsStore.openConfiguredTerminal(actionContext.actionDirectoryPath, asAdmin);
}

async function handleOpenNewTabShortcut() {
  await workspacesStore.openNewTab();
}

async function handleDuplicateCurrentTabShortcut() {
  const currentPath = getActiveCurrentPath();
  const target = resolveDuplicateCurrentTabShortcutTarget(
    currentPath,
    getNavigatorActionContext(currentPath),
  );

  if (!target) {
    return;
  }

  switch (target.kind) {
    case 'open-selection':
      getActivePaneRef()?.performSelectionAction?.('open-in-new-tab');
      return;
    case 'clone-path':
      await workspacesStore.openNewTab(target.path);
      return;

    default: {
      const exhaustiveCheck: never = target;
      return exhaustiveCheck;
    }
  }
}

async function handleCloseCurrentTabShortcut() {
  const tab = workspacesStore.currentTab;

  if (tab) {
    await workspacesStore.closeTab(tab);
  }
}

async function handleRestoreLastClosedTabShortcut() {
  return workspacesStore.restoreLastClosedTab();
}

async function handleSwitchToNextTabShortcut() {
  return workspacesStore.switchToAdjacentTab('next');
}

async function handleSwitchToPreviousTabShortcut() {
  return workspacesStore.switchToAdjacentTab('previous');
}

async function handleOpenTerminalShortcut() {
  await openTerminalWithOptions(false);
}

async function handleOpenTerminalAdminShortcut() {
  await openTerminalWithOptions(true);
}

function isNavigationPanelFocused(): boolean {
  return navigationPanelFrameRef.value?.containsFocus() ?? false;
}

function blurNavigationPanel() {
  if (isNavigationPanelFocused() && document.activeElement instanceof HTMLElement) {
    document.activeElement.blur();
  }
}

function getFocusedItemRect(): DOMRect | null {
  if (isNavigationPanelFocused()) {
    return document.activeElement?.getBoundingClientRect() ?? null;
  }

  return getNavigatorPaneRef()?.getFocusedEntryRect?.() ?? null;
}

function switchToPane(paneId: string): boolean {
  const targetPane = paneRefsMap.value.get(paneId);

  if (!targetPane) return false;

  const sourceRect = getFocusedItemRect();
  blurNavigationPanel();
  workspacesStore.focusPane(paneId);

  paneRefsMap.value.forEach((pane, otherPaneId) => {
    if (otherPaneId !== paneId) {
      pane.clearSelection();
    }
  });

  targetPane.selectEntryNearestTo?.(sourceRect);
  return true;
}

function switchToNavigationPanel(): boolean {
  clearAllSelections();
  navigationPanelFrameRef.value?.focus();
  return true;
}

function switchToAdjacentPane(side: PaneSide): boolean {
  const workspace = workspacesStore.currentWorkspace;
  const isPanelFocused = isNavigationPanelFocused();
  const target = getNavigatorPaneSwitchTarget({
    side,
    targetPaneId: workspace && !isPanelFocused
      ? findPaneInDirection(workspace.layout, workspace.focusedPaneId, side)
      : null,
    firstPaneId: workspacesStore.panes[0]?.id ?? null,
    isNavigationPanelOpen: navigationPanelLayout.navigationPanelSlideVisible.value,
    isNavigationPanelFocused: isPanelFocused,
  });

  if (!target) return false;

  return target.kind === 'navigation-panel'
    ? switchToNavigationPanel()
    : switchToPane(target.paneId);
}

function callActivePaneMethod(method: keyof Pick<
  FileBrowserInstance,
  'navigateUp' | 'navigateDown' | 'navigateLeft' | 'navigateRight' | 'openSelected' | 'goBack' | 'goForward' | 'navigateToParent' | 'openCopiedPath'
>): boolean {
  if (hasBlockingDismissalLayersForNavigatorShortcuts()) return false;

  if (hasBlockingRekaDismissableLayersForNavigatorShortcuts()) return false;

  const pane = getActivePaneRef();

  if (pane?.[method]) {
    pane[method]!();
    return true;
  }

  return false;
}

function callActivePaneNavigate(
  method: 'navigateUp' | 'navigateDown' | 'navigateLeft' | 'navigateRight' | 'navigateFirst' | 'navigateLast',
  event?: KeyboardEvent | MouseEvent,
): boolean {
  if (isNavigatorNavigationControlFocused(navigationPanelFrameRef.value)) return false;

  if (hasBlockingDismissalLayersForNavigatorShortcuts()) return false;

  if (hasBlockingRekaDismissableLayersForNavigatorShortcuts()) return false;

  const pane = getActivePaneRef();

  if (pane?.[method]) {
    pane[method]!(isExtendSelectionShortcutEvent(event));
    return true;
  }

  return false;
}

function handleOpenSelectedShortcut(): boolean {
  if (isNavigationPanelFocused()) return false;

  return callActivePaneMethod('openSelected');
}

function handleNavigateHistoryBackShortcut(): boolean {
  return callActivePaneMethod('goBack');
}

function handleNavigateHistoryForwardShortcut(): boolean {
  return callActivePaneMethod('goForward');
}

function handleGoUpDirectoryShortcut(): boolean {
  return callActivePaneMethod('navigateToParent');
}

// The layer guards only apply to the keyboard. The command bar's New menu calls this without an
// event while its own dropdown is still open.
function handleCreateNewItemShortcut(type: 'file' | 'directory', event?: KeyboardEvent | MouseEvent): boolean {
  if (event && (globalSearchStore.isOpen
    || hasBlockingDismissalLayersForNavigatorShortcuts()
    || hasBlockingRekaDismissableLayersForNavigatorShortcuts())) {
    return false;
  }

  const pane = getNavigatorPaneRef();

  if (pane?.openNewItemDialog) {
    pane.openNewItemDialog(type);
    return true;
  }

  return false;
}

function registerShortcutHandlers() {
  shortcutsStore.registerHandler('toggleAddressBar', () => openAddressBarEditor('path'));
  shortcutsStore.registerHandler('openEntry', () => openAddressBarEditor('entry'));
  shortcutsStore.registerHandler('toggleFilter', handleFilterShortcut);
  shortcutsStore.registerHandler('searchSubfolders', handleSubfolderSearchShortcut);
  shortcutsStore.registerHandler('reloadCurrentDirectory', handleReloadShortcut);
  shortcutsStore.registerHandler('createNewFile', event => handleCreateNewItemShortcut('file', event));
  shortcutsStore.registerHandler('createNewDirectory', event => handleCreateNewItemShortcut('directory', event));
  shortcutsStore.registerHandler('copyCurrentDirectoryPath', handleCopyCurrentDirectoryPathShortcut);
  shortcutsStore.registerHandler('openCopiedPath', () => callActivePaneMethod('openCopiedPath'));
  shortcutsStore.registerHandler('copy', handleCopyShortcut);
  shortcutsStore.registerHandler('cut', handleCutShortcut);
  shortcutsStore.registerHandler('paste', handlePasteShortcut);
  shortcutsStore.registerHandler('selectAll', handleSelectAllShortcut);
  shortcutsStore.registerHandler('delete', handleDeleteShortcut, { checkItemSelected: hasSelectedItems });
  shortcutsStore.registerHandler('deletePermanently', handleDeletePermanentlyShortcut, { checkItemSelected: hasSelectedItems });
  shortcutsStore.registerHandler('rename', () => {
    const pane = getActivePaneRef();
    const activePaneSelection = getActivePaneSelectedEntries();

    if (pane && activePaneSelection.length > 1) {
      pane.startBatchRename?.(activePaneSelection);
    }
    else if (pane && activePaneSelection.length > 0) {
      pane.startRename?.(activePaneSelection[0]);
    }
  }, { checkItemSelected: hasSelectedItems });
  shortcutsStore.registerHandler('undo', () => void undoHistoryStore.undo());
  shortcutsStore.registerHandler('redo', () => void undoHistoryStore.redo());
  shortcutsStore.registerHandler('escape', handleEscapeKey);
  shortcutsStore.registerHandler('quickView', handleQuickViewShortcut, { checkItemSelected: hasSelectedItems });
  shortcutsStore.registerHandler('print', handlePrintShortcut, { checkItemSelected: hasSelectedItems });
  shortcutsStore.registerHandler('properties', handlePropertiesShortcut, { checkItemSelected: hasSelectedItems });
  shortcutsStore.registerHandler('openNewTab', handleOpenNewTabShortcut);
  shortcutsStore.registerHandler('duplicateCurrentTab', handleDuplicateCurrentTabShortcut);
  shortcutsStore.registerHandler('closeCurrentTab', handleCloseCurrentTabShortcut);
  shortcutsStore.registerHandler('restoreLastClosedTab', handleRestoreLastClosedTabShortcut);
  shortcutsStore.registerHandler('switchToNextTab', handleSwitchToNextTabShortcut);
  shortcutsStore.registerHandler('switchToPreviousTab', handleSwitchToPreviousTabShortcut);
  shortcutsStore.registerHandler('openTerminal', handleOpenTerminalShortcut);
  shortcutsStore.registerHandler('openTerminalAdmin', handleOpenTerminalAdminShortcut);
  shortcutsStore.registerHandler('navigateUp', event => callActivePaneNavigate('navigateUp', event));
  shortcutsStore.registerHandler('navigateDown', event => callActivePaneNavigate('navigateDown', event));
  shortcutsStore.registerHandler('navigateLeft', event => callActivePaneNavigate('navigateLeft', event));
  shortcutsStore.registerHandler('navigateRight', event => callActivePaneNavigate('navigateRight', event));
  shortcutsStore.registerHandler('navigateFirst', event => callActivePaneNavigate('navigateFirst', event));
  shortcutsStore.registerHandler('navigateLast', event => callActivePaneNavigate('navigateLast', event));
  shortcutsStore.registerHandler('openSelected', handleOpenSelectedShortcut, { checkItemSelected: hasSelectedItems });
  shortcutsStore.registerHandler('navigateHistoryBack', handleNavigateHistoryBackShortcut);
  shortcutsStore.registerHandler('navigateHistoryForward', handleNavigateHistoryForwardShortcut);
  shortcutsStore.registerHandler('goUpDirectory', handleGoUpDirectoryShortcut);
  shortcutsStore.registerHandler('switchToLeftPane', () => switchToAdjacentPane('left'));
  shortcutsStore.registerHandler('switchToRightPane', () => switchToAdjacentPane('right'));
  shortcutsStore.registerHandler('switchToUpperPane', () => switchToAdjacentPane('top'));
  shortcutsStore.registerHandler('switchToLowerPane', () => switchToAdjacentPane('bottom'));
  shortcutsStore.registerHandler('toggleSplitView', () => workspacesStore.toggleSplitView());
  shortcutsStore.registerHandler('splitPaneRight', () => workspacesStore.splitPane('right'));
  shortcutsStore.registerHandler('splitPaneDown', () => workspacesStore.splitPane('bottom'));
  shortcutsStore.registerHandler('closePane', () => workspacesStore.closePane());
  shortcutsStore.registerHandler('copyToOtherPane', event => handleTransferToOtherPane('copy', event), {
    checkItemSelected: hasSelectedItems,
    isAvailable: () => getTransferTarget() !== null,
  });
  shortcutsStore.registerHandler('moveToOtherPane', event => handleTransferToOtherPane('move', event), {
    checkItemSelected: hasSelectedItems,
    isAvailable: () => getTransferTarget() !== null,
  });
  shortcutsStore.registerHandler('toggleNavigationPanel', navigationPanelLayout.toggleNavigationPanel);
  shortcutsStore.registerHandler('toggleInfoPanel', handleToggleDetails);

  for (const viewMode of NAVIGATOR_VIEW_MODES) {
    shortcutsStore.registerHandler(getViewModeShortcutId(viewMode), () => setCurrentFolderViewMode(viewMode), {
      isAvailable: canSetViewMode,
    });
  }
}

// Search results have no folder view mode.
function canSetViewMode(): boolean {
  return !globalSearchStore.isOpen;
}

// Same guards as the other pane shortcuts: not while search results, a menu or a dialog has the keys.
function setCurrentFolderViewMode(viewMode: NavigatorViewMode): boolean {
  if (
    !canSetViewMode()
    || hasBlockingDismissalLayersForNavigatorShortcuts()
    || hasBlockingRekaDismissableLayersForNavigatorShortcuts()
  ) {
    return false;
  }

  const folderPath = getNavigatorPaneRef()?.currentPath;

  if (!folderPath) {
    return false;
  }

  // Whether the mode already applies is checked in the settings write queue, so the last of quick presses wins.
  void persistNavigatorOptions({ folder: folderPath }, { viewMode });
  return true;
}

onMounted(() => {
  registerShortcutHandlers();
  dirSizesStore.recoverActiveCalculations();
});

onUnmounted(() => {
  navigatorSelectionStore.setSelectedDirEntries([]);
  clearPanelRefs();
  navigationPanelLayout.disposeNavigationPanelLayout();
});
</script>

<template>
  <NavigatorToolbarActions
    :is-split-view="isSplitView"
    :show-info-panel="isDetailsShown"
    :is-global-search-open="globalSearchStore.isOpen"
    @toggle-split-view="workspacesStore.toggleSplitView()"
    @toggle-info-panel="handleToggleDetails"
  />
  <div class="navigator-page">
    <div class="navigator-page__main">
      <InfoPanelDrawer
        v-model:open="isInfoDrawerOpen"
        :selected-entry="infoPanelEntry"
        :is-current-dir="selectedEntries.length === 0 && !!currentDirEntry"
      />
      <MountDialog
        v-model:open="addNetworkLocationDialogOpen"
        network-only
      />
      <div
        v-if="!isSmallScreen"
        class="navigator-page__workspace"
        :style="infoPanelTransitionStyle"
      >
        <NavigationPanelFrame
          ref="navigationPanelFrameRef"
          :active-path="navigationPanelPath"
          @navigate="handleNavigationPanelNavigate"
        />
        <ResizablePanelGroup
          :key="`info-panel-width-${infoPanelLayoutSizingKey}`"
          direction="horizontal"
          class="navigator-page__main-resizable"
          :class="{
            'navigator-page__main-resizable--info-panel-closed': isInfoPanelHandleCollapsed,
          }"
        >
          <ResizablePanel
            :order="1"
            :default-size="100"
            :min-size="infoPanelLayout.MAIN_MIN_WIDTH_PERCENT"
          >
            <div class="navigator-page__panes-wrapper">
              <div class="navigator-page__panes-container">
                <GlobalSearchView
                  ref="globalSearchViewRef"
                  v-show="globalSearchStore.isOpen"
                  class="navigator-page__search-panel"
                  @close="globalSearchStore.close()"
                  @open-entry="handleGlobalSearchOpenEntry"
                  @update:selected-entries="handleSearchSelectionChange"
                />
                <NavigatorPanes
                  v-if="visibleLayout"
                  :layout="visibleLayout"
                  :track-relative-time="trackNavigatorRelativeTime"
                  @pane-ref="(element, paneId) => setPaneRef(element as FileBrowserInstance | null, paneId)"
                  @pane-focus="handlePaneFocus"
                  @pane-empty-area-pointerdown="handlePaneEmptyAreaPointerDown"
                  @update:selected-entries="handleSelectionChange"
                  @update:current-dir-entry="handleCurrentDirChange"
                />
                <ExternalClipboardWidget v-if="!globalSearchStore.isOpen" />
              </div>
              <ClipboardToolbar
                :current-path="singlePanePastePath"
                :is-split-view="panePasteTargets.length > 0"
                :pane1-path="panePasteTargets[0]?.path"
                :pane2-path="panePasteTargets[1]?.path"
                @paste="handlePasteShortcut"
                @paste-to-pane="handlePasteToPane"
              />
              <FileBrowserDragOverlay
                :is-active="activeFileBrowserDragState.isActive"
                :item-count="activeFileBrowserDragState.items.length"
                :operation-type="activeFileBrowserDragState.operationType"
                :is-operation-locked="activeFileBrowserDragState.isOperationLocked"
                :cursor-x="activeFileBrowserDragState.cursorX"
                :cursor-y="activeFileBrowserDragState.cursorY"
              />
              <FileBrowserConflictDialog
                v-model:open="internalDropConflictDialogState.isOpen"
                :conflicts="internalDropConflictDialogState.conflicts"
                :operation-type="internalDropConflictDialogState.operationType"
                :is-checking-conflicts="internalDropConflictDialogState.isCheckingConflicts"
                @resolve="handleInternalDropConflictResolution"
                @cancel="handleInternalDropConflictCancel"
              />
              <FileBrowserTopLevelConflictDialog
                v-model:open="internalDropTopLevelNameConflictDialogState.isOpen"
                :conflicts="internalDropTopLevelNameConflictDialogState.conflicts"
                @rename="handleInternalDropTopLevelNameConflictRename"
                @merge="handleInternalDropTopLevelNameConflictMerge"
                @cancel="handleInternalDropTopLevelNameConflictCancel"
              />
            </div>
          </ResizablePanel>
          <ResizableHandle
            class="navigator-page__info-panel-handle"
            :class="{ 'navigator-page__info-panel-handle--collapsed': isInfoPanelHandleCollapsed }"
            with-handle
            @dragging="handleInfoPanelWidthHandleDragging"
          />
          <ResizablePanel
            :ref="setInfoPanelWidthPanelRef"
            class="navigator-page__info-panel"
            :order="2"
            :default-size="infoPanelDefaultSize"
            collapsible
            :collapsed-size="0"
            size-unit="px"
            :min-size="0"
            :max-size="infoPanelLayout.MAX_WIDTH_PX"
          >
            <div
              class="navigator-page__info-panel-slide"
              :class="{ 'navigator-page__info-panel-slide--visible': infoPanelSlideVisible }"
              :style="{
                ...infoPanelTransitionStyle,
                '--info-panel-content-min-width': `${infoPanelLayout.MIN_WIDTH_PX}px`,
              }"
            >
              <InfoPanel
                :selected-entry="infoPanelEntry"
                :is-current-dir="selectedEntries.length === 0 && !!currentDirEntry"
              />
            </div>
          </ResizablePanel>
        </ResizablePanelGroup>
      </div>
      <div
        v-else
        class="navigator-page__panes-wrapper"
      >
        <NavigationPanelFrame
          ref="navigationPanelFrameRef"
          compact
          :active-path="navigationPanelPath"
          @navigate="handleNavigationPanelNavigate"
        />
        <div class="navigator-page__panes-container">
          <GlobalSearchView
            ref="globalSearchViewRef"
            v-show="globalSearchStore.isOpen"
            class="navigator-page__search-panel"
            @close="globalSearchStore.close()"
            @open-entry="handleGlobalSearchOpenEntry"
            @update:selected-entries="handleSearchSelectionChange"
          />
          <NavigatorPanes
            v-if="visibleLayout"
            :layout="visibleLayout"
            :track-relative-time="trackNavigatorRelativeTime"
            @pane-ref="(element, paneId) => setPaneRef(element as FileBrowserInstance | null, paneId)"
            @pane-focus="handlePaneFocus"
            @pane-empty-area-pointerdown="handlePaneEmptyAreaPointerDown"
            @update:selected-entries="handleSelectionChange"
            @update:current-dir-entry="handleCurrentDirChange"
          />
          <ExternalClipboardWidget v-if="!globalSearchStore.isOpen" />
        </div>
        <ClipboardToolbar
          :current-path="singlePanePastePath"
          :is-split-view="panePasteTargets.length > 0"
          :pane1-path="panePasteTargets[0]?.path"
          :pane2-path="panePasteTargets[1]?.path"
          @paste="handlePasteShortcut"
          @paste-to-pane="handlePasteToPane"
        />
        <FileBrowserDragOverlay
          :is-active="activeFileBrowserDragState.isActive"
          :item-count="activeFileBrowserDragState.items.length"
          :operation-type="activeFileBrowserDragState.operationType"
          :is-operation-locked="activeFileBrowserDragState.isOperationLocked"
          :cursor-x="activeFileBrowserDragState.cursorX"
          :cursor-y="activeFileBrowserDragState.cursorY"
        />
        <FileBrowserConflictDialog
          v-model:open="internalDropConflictDialogState.isOpen"
          :conflicts="internalDropConflictDialogState.conflicts"
          :operation-type="internalDropConflictDialogState.operationType"
          :is-checking-conflicts="internalDropConflictDialogState.isCheckingConflicts"
          @resolve="handleInternalDropConflictResolution"
          @cancel="handleInternalDropConflictCancel"
        />
        <FileBrowserTopLevelConflictDialog
          v-model:open="internalDropTopLevelNameConflictDialogState.isOpen"
          :conflicts="internalDropTopLevelNameConflictDialogState.conflicts"
          @rename="handleInternalDropTopLevelNameConflictRename"
          @merge="handleInternalDropTopLevelNameConflictMerge"
          @cancel="handleInternalDropTopLevelNameConflictCancel"
        />
      </div>
    </div>
  </div>
</template>

<style scoped>
.navigator-page {
  display: flex;
  overflow: hidden;
  width: 100%;
  height: 100%;
  flex-direction: column;
  color: var(--vela-fg);
}

.navigator-page__main {
  display: flex;
  overflow: hidden;
  flex: 1;
  flex-direction: column;
  gap: var(--vela-space-3);
}

.navigator-page__workspace {
  --navigator-workspace-gap: var(--vela-gap);

  display: flex;
  overflow: hidden;
  min-width: 0;
  min-height: 0;
  flex: 1;
  gap: var(--navigator-workspace-gap);
}

.navigator-page__main-resizable {
  overflow: hidden;
  min-width: 0;
  min-height: 0;
  flex: 1;
  gap: var(--navigator-workspace-gap);
  transition: gap var(--info-panel-visibility-transition-ms) var(--info-panel-visibility-transition-easing);
}

.navigator-page__main-resizable--info-panel-closed :deep(.navigator-page__info-panel),
.navigator-page__main-resizable--info-panel-closed :deep(.navigator-page__info-panel-handle) {
  margin-inline-start: calc(-1 * var(--navigator-workspace-gap));
}

.navigator-page__main-resizable :deep(.navigator-page__info-panel-handle) {
  overflow: visible;
  min-width: 0;
  max-width: 16px;
  flex-shrink: 0;
  background-color: transparent;
  opacity: 1;
  transition:
    max-width var(--info-panel-visibility-transition-ms) var(--info-panel-visibility-transition-easing),
    margin-inline var(--info-panel-visibility-transition-ms) var(--info-panel-visibility-transition-easing),
    opacity var(--info-panel-visibility-transition-ms) var(--info-panel-visibility-transition-easing);
}

.navigator-page__main-resizable :deep(.navigator-page__info-panel-handle--collapsed) {
  overflow: hidden;
  max-width: 0;
  opacity: 0;
  pointer-events: none;
}

.navigator-page__main-resizable :deep(.navigator-page__info-panel) {
  transition: margin-inline var(--info-panel-visibility-transition-ms) var(--info-panel-visibility-transition-easing);
}

.navigator-page__main-resizable :deep([data-panel]) {
  display: flex;
  overflow: hidden;
  min-width: 0;
  min-height: 0;
  flex-direction: column;
}

.navigator-page__info-panel-slide {
  overflow: hidden;
  width: 100%;
  min-width: 0;
  height: 100%;
  transform: translateX(100%);
  transition: transform var(--info-panel-visibility-transition-ms) var(--info-panel-visibility-transition-easing);
}

.navigator-page__info-panel-slide--visible {
  transform: translateX(0);
}

.navigator-page__panes-wrapper {
  display: flex;
  overflow: hidden;
  width: 100%;
  min-width: 0;
  height: 100%;
  min-height: 0;
  flex: 1;
  flex-direction: column;
}

.navigator-page__panes-container {
  position: relative;
  display: flex;
  overflow: hidden;
  min-width: 0;
  flex: 1;
  gap: var(--vela-gap);
}

.navigator-page__search-panel {
  min-width: var(--vela-pane-min-width);
  flex: 1;
}
</style>
