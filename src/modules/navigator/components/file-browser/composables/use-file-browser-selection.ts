// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  computed, ref, markRaw, nextTick, shallowRef, watch, type Ref,
} from 'vue';
import { useI18n } from 'vue-i18n';
import { useRoute } from 'vue-router';
import { invoke } from '@tauri-apps/api/core';
import type { PendingFocusRequest } from './use-file-browser-focus';
import type { DirEntry } from '@/types/dir-entry';
import type { ContextMenuAction } from '@/modules/navigator/components/file-browser/types';
import { useWorkspacesStore } from '@/stores/storage/workspaces';
import { useUserStatsStore } from '@/stores/storage/user-stats';
import {
  useClipboardStore,
  type FileOperationResult,
} from '@/stores/runtime/clipboard';
import { useDirSizesStore } from '@/stores/runtime/dir-sizes';
import { useLinkMetadataStore } from '@/stores/runtime/link-metadata';
import { useDeleteJobsStore } from '@/stores/runtime/delete-jobs';
import { toast, ToastProgress, ToastStatic } from '@/components/ui/toaster';
import { recordRenamedPath, recordStrandedRename } from '@/composables/record-renamed-path';
import {
  applyRenames,
  createCreatedItemsEntry,
  createRenameEntry,
  createTrashEntry,
  showRenamedToast,
} from '@/composables/file-operation-undo';
import { useUndoHistoryStore } from '@/stores/runtime/undo-history';
import { describeFileOperationError } from '@/utils/file-operation-error';
import { showOperationToast } from '@/utils/operation-toast';
import { getUniqueItemName } from '@/utils/item-names';
import { shouldFoldPathCaseForComparison } from '@/utils/path-comparison-volume-cache';
import { recordDeletedPaths } from '@/composables/record-deleted-paths';
import { useLanShare } from '@/composables/use-lan-share';
import { useCopyMoveWithConflicts } from '@/composables/use-copy-move-with-conflicts';
import normalizePath, {
  canonicalizePath,
  getParentDirectory,
  joinPath,
  toNativePathSeparators,
} from '@/utils/normalize-path';
import { isDriveListVirtualPath } from '@/utils/virtual-locations';
import {
  arePathsEquivalent,
  getSharedSourceDirectory,
  isDestinationInsideAnySourceDirectory,
  normalizePathForComparison,
  remapDirEntry,
} from '@/utils/file-operation-paths';
import { getRenameConflictError, getSiblingNames } from '@/utils/rename-conflict';
import { useFileBrowserClickSelection } from '@/modules/navigator/components/file-browser/composables/use-file-browser-click-selection';
import { blurFocusedDirEntry } from '@/modules/navigator/utils/blur-focused-dir-entry';
import { createIndexedFileName, safeFileNameFromUrl } from '@/utils/remote-file';
import { basenameFromPath } from '@/utils/source-display-name';
import { usePermanentDeleteConfirm } from '@/composables/use-permanent-delete-confirm';
import { planDeleteJobs } from '@/utils/recycle-bin-delete';
import { usePlatformStore } from '@/stores/runtime/platform';
import { getContextMenuPasteTarget, isContextMenuActionVisible } from '@/modules/navigator/components/file-browser/utils/context-menu-action-visibility';
import { applyBackgroundContextMenu } from '@/modules/navigator/components/file-browser/utils/file-browser-background-context-menu';
import { resolveNavigableItemTarget } from '@/utils/resolve-navigable-item-target';
import type { NavigatorGrouping } from '@/types/user-settings';
import { createLinksAtDestination, type LinkCreationKind } from '@/utils/link-operations';
import type { DragOperationType } from '@/utils/file-drag';
import { getFileBrowserEntryOrder } from '../file-browser-entry-groups';
import {
  applyRangeSelection,
  getEntriesInInclusiveRange,
} from '../utils/file-browser-range-selection';
import { removeDriveForEntry } from '@/utils/disconnect-drive';
import { refreshDrives } from '@/modules/home/composables/use-drives';
import { getArchiveReadOnlyReason, isArchiveEntryPath, isArchiveFolderPath } from '@/utils/archive-browse';
import { createArchiveItem, deleteArchiveEntries, renameArchiveEntries, renameArchiveEntry } from '@/utils/archive-changes';
import { recordLifetimeStat } from '@/stores/storage/lifetime-stats-hooks';

export const FILE_BROWSER_REVEAL_STALE_FOCUS_GUARD_MS = 500;

export function useFileBrowserSelection(
  entriesRef: Ref<DirEntry[]>,
  currentPathRef: Ref<string>,
  onSelect: (entries: DirEntry[]) => void,
  onOpen: (entry: DirEntry) => void,
  onOpenProperties: (entries: DirEntry[]) => void,
  onRefresh: (directorySignalBefore?: readonly string[] | null) => void,
  grouping: () => NavigatorGrouping,
  /** The same selection with newer details; nothing was selected by it. */
  onSelectionDetails: (entries: DirEntry[]) => void,
  shownReadCount: Readonly<Ref<number>>,
) {
  const { t } = useI18n();
  const route = useRoute();
  const platformStore = usePlatformStore();
  const workspacesStore = useWorkspacesStore();
  const userStatsStore = useUserStatsStore();
  const clipboardStore = useClipboardStore();
  const dirSizesStore = useDirSizesStore();
  const linkMetadataStore = useLinkMetadataStore();
  const deleteJobsStore = useDeleteJobsStore();
  const undoHistoryStore = useUndoHistoryStore();
  const { startShare } = useLanShare();
  const permanentDeleteConfirm = usePermanentDeleteConfirm();
  const {
    performCopyMoveWithConflicts,
    conflictDialogState,
    showConflictDialog,
    handleConflictResolution,
    handleConflictCancel,
    topLevelNameConflictDialogState,
    handleTopLevelNameConflictRename,
    handleTopLevelNameConflictMerge,
    handleTopLevelNameConflictCancel,
  } = useCopyMoveWithConflicts();
  // Shallow: a selection can hold 100k entries, which must not become reactive proxies. The
  // entries and the lists are always replaced, never changed.
  const selectedEntries = shallowRef<DirEntry[]>([]);
  const lastSelectedEntry = shallowRef<DirEntry | null>(null);
  const focusedEntry = shallowRef<DirEntry | null>(null);

  const contextMenu = shallowRef({
    targetEntry: null as DirEntry | null,
    selectedEntries: [] as DirEntry[],
  });

  const renameState = ref({
    isActive: false,
    entry: null as DirEntry | null,
  });

  const pendingFocusRequest = ref<PendingFocusRequest | null>(null);
  const focusRevealStaleRestoreGuardUntil = ref(0);

  function clearPendingFocusRequest() {
    pendingFocusRequest.value = null;
  }

  function armFocusRevealStaleRestoreGuard(
    durationMs: number = FILE_BROWSER_REVEAL_STALE_FOCUS_GUARD_MS,
  ) {
    const until = performance.now() + durationMs;
    focusRevealStaleRestoreGuardUntil.value = Math.max(
      focusRevealStaleRestoreGuardUntil.value,
      until,
    );
  }

  function requestFocusEntryAfterRefresh(parentDirectoryPath: string, entryPath: string | string[], expiresAt?: number) {
    const [path, ...additionalPaths] = [entryPath].flat().map(value => normalizePath(value));

    if (path) {
      pendingFocusRequest.value = {
        type: 'path',
        targetPath: normalizePath(parentDirectoryPath),
        path,
        additionalPaths,
        expiresAt,
      };
    }
  }

  watch(() => workspacesStore.lastRenamedPath, (renamed) => {
    if (!renamed) {
      return;
    }

    const nextEntries = selectedEntries.value.map(entry => remapDirEntry(entry, renamed.oldPath, renamed.newPath));
    const selectionChanged = nextEntries.some((entry, index) => entry !== selectedEntries.value[index]);

    if (selectionChanged) {
      selectedEntries.value = nextEntries;
      lastSelectedEntry.value = lastSelectedEntry.value
        ? remapDirEntry(lastSelectedEntry.value, renamed.oldPath, renamed.newPath)
        : null;
      focusedEntry.value = focusedEntry.value
        ? remapDirEntry(focusedEntry.value, renamed.oldPath, renamed.newPath)
        : null;
      onSelect(selectedEntries.value);
    }

    if (arePathsEquivalent(getParentDirectory(renamed.oldPath), currentPathRef.value)) {
      requestFocusEntryAfterRefresh(currentPathRef.value, renamed.newPath);
    }
  }, { flush: 'sync' });

  function buildJoinedPath(parentPath: string, fileName: string): string {
    return joinPath(parentPath, fileName);
  }

  async function resolveAvailableDownloadPath(
    targetPath: string,
    fileName: string,
    reservedPaths: Set<string>,
  ): Promise<string> {
    let index = 0;

    while (true) {
      const candidateFileName = createIndexedFileName(fileName, index);
      const candidatePath = normalizePath(buildJoinedPath(targetPath, candidateFileName));

      if (reservedPaths.has(candidatePath)) {
        index += 1;
        continue;
      }

      const exists = await invoke<boolean>('path_exists', { path: candidatePath });

      if (!exists) {
        reservedPaths.add(candidatePath);
        return candidatePath;
      }

      index += 1;
    }
  }

  function clearSelection() {
    selectedEntries.value = [];
    lastSelectedEntry.value = null;
    focusedEntry.value = null;
    onSelect([]);
    blurFocusedDirEntry();
  }

  const selectedPaths = computed(() => new Set(selectedEntries.value.map(entry => entry.path)));
  // Only built for rows that are not selected under exactly the same path.
  const comparableSelectedPaths = computed(() => new Set(
    selectedEntries.value.map(entry => normalizePathForComparison(entry.path)),
  ));

  function isEntrySelected(entry: DirEntry): boolean {
    return selectedPaths.value.has(entry.path)
      || comparableSelectedPaths.value.has(normalizePathForComparison(entry.path));
  }

  // The display order (groups applied) and the position of every path in it, built once per listing
  // and shared with the arrow keys, so key repeat in a big folder does not rebuild or search it.
  const orderedEntries = computed(() => getFileBrowserEntryOrder(entriesRef.value, grouping()));
  const orderedEntryIndexByPath = computed(() => new Map(orderedEntries.value.map((entry, index) => [entry.path, index])));

  function selectRange(fromEntry: DirEntry, toEntry: DirEntry, additive = false) {
    const rangeEntries = getEntriesInInclusiveRange(orderedEntries.value, fromEntry, toEntry);

    if (rangeEntries.length === 0) {
      return;
    }

    selectedEntries.value = applyRangeSelection(selectedEntries.value, rangeEntries, additive);

    if (lastSelectedEntry.value == null) {
      lastSelectedEntry.value = fromEntry;
    }

    focusedEntry.value = toEntry;
    onSelect(selectedEntries.value);
  }

  function addToSelection(entry: DirEntry) {
    if (!isEntrySelected(entry)) {
      selectedEntries.value = [...selectedEntries.value, entry];
      lastSelectedEntry.value = entry;
      focusedEntry.value = entry;
      onSelect(selectedEntries.value);
    }
  }

  function removeFromSelection(entry: DirEntry) {
    selectedEntries.value = selectedEntries.value.filter(
      selectedEntry => !arePathsEquivalent(selectedEntry.path, entry.path),
    );

    if (lastSelectedEntry.value && arePathsEquivalent(lastSelectedEntry.value.path, entry.path)) {
      const lastEntry = selectedEntries.value.length > 0
        ? selectedEntries.value[selectedEntries.value.length - 1]
        : null;
      lastSelectedEntry.value = lastEntry;
    }

    if (focusedEntry.value && arePathsEquivalent(focusedEntry.value.path, entry.path)) {
      focusedEntry.value = lastSelectedEntry.value;
    }

    onSelect(selectedEntries.value);
  }

  function replaceSelection(entry: DirEntry) {
    selectedEntries.value = [entry];
    lastSelectedEntry.value = entry;
    focusedEntry.value = entry;
    onSelect(selectedEntries.value);
  }

  function setSelection(entries: DirEntry[]) {
    selectedEntries.value = [...entries];
    const lastEntry = selectedEntries.value.length > 0
      ? selectedEntries.value[selectedEntries.value.length - 1]
      : null;
    lastSelectedEntry.value = lastEntry;
    focusedEntry.value = lastEntry;
    onSelect(selectedEntries.value);

    if (entries.length === 0) {
      blurFocusedDirEntry();
    }
  }

  // A refresh can remove selected entries, for example when they were moved to another pane.
  function keepListedSelection(listedEntries: DirEntry[]) {
    if (selectedEntries.value.length === 0) {
      return;
    }

    const listedPaths = new Set(listedEntries.map(entry => entry.path));
    const keptEntries = selectedEntries.value.filter(entry => listedPaths.has(entry.path));

    if (keptEntries.length !== selectedEntries.value.length) {
      setSelection(keptEntries);
    }
  }

  /** Shows the new details of listed entries, for example their size, in the selection too. */
  function updateSelectedEntries(entriesByPath: ReadonlyMap<string, DirEntry>) {
    if (!selectedEntries.value.some(entry => entriesByPath.has(entry.path))) {
      return;
    }

    function getCurrent(entry: DirEntry): DirEntry {
      return entriesByPath.get(entry.path) ?? entry;
    }

    selectedEntries.value = selectedEntries.value.map(getCurrent);
    lastSelectedEntry.value = lastSelectedEntry.value && getCurrent(lastSelectedEntry.value);
    focusedEntry.value = focusedEntry.value && getCurrent(focusedEntry.value);
    contextMenu.value = {
      ...contextMenu.value,
      selectedEntries: contextMenu.value.selectedEntries.map(getCurrent),
    };
    onSelectionDetails(selectedEntries.value);
  }

  function selectEntryByPath(path: string, additionalPaths: string[] = []): boolean {
    // Most callers pass the listed path itself, which needs no normalizing of every entry.
    const comparablePath = normalizePathForComparison(path);
    const targetEntry = entriesRef.value.find(entry => entry.path === path)
      ?? entriesRef.value.find(entry => normalizePathForComparison(entry.path) === comparablePath);

    if (!targetEntry) {
      return false;
    }

    if (additionalPaths.length === 0) {
      setSelection([targetEntry]);
      return true;
    }

    const additional = new Set(additionalPaths.map(normalizePathForComparison));
    const additionalEntries = entriesRef.value.filter(
      entry => entry !== targetEntry && additional.has(normalizePathForComparison(entry.path)),
    );
    setSelection([...additionalEntries, targetEntry]);
    return true;
  }

  /** Selects the listed paths that still exist; the one listed last takes the focus. */
  function selectEntriesByPaths(paths: string[]): boolean {
    const order = new Map(paths.map((path, index) => [normalizePathForComparison(path), index]));
    const found = entriesRef.value.filter(entry => order.has(normalizePathForComparison(entry.path)));

    if (found.length === 0) {
      return false;
    }

    found.sort((first, second) => order.get(normalizePathForComparison(first.path))!
      - order.get(normalizePathForComparison(second.path))!);
    setSelection(found);
    return true;
  }

  const {
    mouseDownState,
    handleEntryMouseDown,
    handleEntryMouseUp,
    resetMouseState,
  } = useFileBrowserClickSelection({
    selectedEntries,
    lastSelectedEntry,
    isEntrySelected,
    selectRange,
    addToSelection,
    removeFromSelection,
    replaceSelection,
    clearSelection,
    onOpen,
    onRename: startRename,
    onOpenProperties,
    onMiddleClickOpenInNewTab: (entry) => {
      void openEntriesInNewTabs([entry]);
    },
    isWindows: platformStore.isWindows,
  });

  function handleEntryFocus(entry: DirEntry, event: FocusEvent) {
    if (pendingFocusRequest.value != null) {
      return;
    }

    if (
      performance.now() < focusRevealStaleRestoreGuardUntil.value
      && !isEntrySelected(entry)
    ) {
      return;
    }

    const target = event.currentTarget;

    if (!(target instanceof HTMLElement) || !target.matches(':focus-visible')) {
      return;
    }

    if (isEntrySelected(entry)) {
      focusedEntry.value = entry;
      return;
    }

    replaceSelection(entry);
  }

  function handleEntryContextMenu(entry: DirEntry) {
    const isEntryAlreadySelected = isEntrySelected(entry);

    if (!isEntryAlreadySelected) {
      replaceSelection(entry);
    }

    contextMenu.value = {
      targetEntry: entry,
      selectedEntries: [...selectedEntries.value],
    };
  }

  function handleBackgroundContextMenu() {
    contextMenu.value = applyBackgroundContextMenu({
      clearFileSelection: clearSelection,
      currentPath: currentPathRef.value,
    });
  }

  function closeContextMenu() {
    contextMenu.value = {
      ...contextMenu.value,
      targetEntry: null,
      selectedEntries: [],
    };
  }

  async function openEntriesInNewTabs(entries: DirEntry[]) {
    for (const entry of entries) {
      const navigableItemTarget = await resolveNavigableItemTarget(entry.path, entry.is_file);

      if (!navigableItemTarget.opensAsFile) {
        await workspacesStore.openNewTab(navigableItemTarget.targetPath, { activate: false });
      }
    }
  }

  function canPerformAction(action: ContextMenuAction, entries: DirEntry[]): boolean {
    return isContextMenuActionVisible(action, entries, {
      platform: platformStore.currentPlatform,
      canOpenTabs: route.name !== 'file-dialog',
    });
  }

  async function removeDriveEntry(entry: DirEntry, eject: boolean) {
    const result = await removeDriveForEntry(entry, eject);

    if (!result.success) {
      console.error('Failed to remove drive:', result.error);
    }

    try {
      await refreshDrives();
      onRefresh();
    }
    catch (refreshError) {
      console.error('Failed to refresh after drive disconnect:', refreshError);
    }
  }

  function copyItems(entries: DirEntry[]) {
    if (!canPerformAction('copy', entries)) {
      return;
    }

    clipboardStore.setClipboard('copy', entries);
  }

  function cutItems(entries: DirEntry[]) {
    if (!canPerformAction('cut', entries)) {
      return;
    }

    clipboardStore.setClipboard('move', entries);
  }

  async function createLinksForEntries(
    entries: DirEntry[],
    linkKind: LinkCreationKind,
    destinationPath?: string,
  ): Promise<boolean> {
    if (entries.length === 0) {
      return false;
    }

    if (!canPerformAction('link', entries)) {
      return false;
    }

    const targetPath = destinationPath || currentPathRef.value;

    if (isDestinationInsideAnySourceDirectory(
      targetPath,
      entries.map(entry => entry.path),
      entries.map(entry => entry.is_dir),
    )) {
      toast.custom(markRaw(ToastStatic), {
        componentProps: {
          data: {
            title: t('fileBrowser.createLinkFailed'),
            description: t('fileBrowser.cannotCreateLinkInsideItself'),
          },
        },
      });
      return false;
    }

    return await createLinksForPaths(entries.map(entry => entry.path), targetPath, linkKind);
  }

  async function createLinksForPaths(
    sourcePaths: string[],
    targetPath: string,
    linkKind: LinkCreationKind,
  ): Promise<boolean> {
    const shouldFocusCreatedLinks = targetPath === currentPathRef.value;
    const previousPaths = shouldFocusCreatedLinks
      ? new Set(entriesRef.value.map(entry => entry.path))
      : null;
    const result = await createLinksAtDestination(sourcePaths, targetPath, linkKind);

    if (result.createdPaths.length > 0) {
      dirSizesStore.invalidate([targetPath]);
      linkMetadataStore.invalidate([
        ...sourcePaths,
        ...result.createdPaths,
      ]);
      workspacesStore.handleDirectoryContentsChanged([targetPath]);

      if (shouldFocusCreatedLinks && previousPaths) {
        pendingFocusRequest.value = {
          type: 'diff',
          targetPath,
          previousPaths,
          readCountBefore: shownReadCount.value,
        };
      }

      onRefresh();
    }

    return result.success;
  }

  async function pasteItems(destinationPath?: string, verify = false): Promise<boolean> {
    const targetPath = destinationPath || currentPathRef.value;
    const previousPaths = targetPath === currentPathRef.value
      ? new Set(entriesRef.value.map(entry => entry.path))
      : null;
    const directorySignalBefore = workspacesStore.lastModifiedDirectoryPaths;
    // The signal of the paste starts the read that shows the finished files, maybe long before the paste ends.
    let readCountAtSignal: number | undefined;
    const stopSignalWatch = watch(() => workspacesStore.lastModifiedDirectoryPaths, () => {
      readCountAtSignal = shownReadCount.value;
    }, { flush: 'sync' });
    const result = await clipboardStore.pasteItems(targetPath, performCopyMoveWithConflicts, verify)
      .finally(stopSignalWatch);

    if (result.success && previousPaths) {
      pendingFocusRequest.value = {
        ...(result.path
          ? {
              type: 'path',
              path: result.path,
            }
          : {
              type: 'diff',
              previousPaths,
            }),
        targetPath,
        readCountBefore: readCountAtSignal ?? shownReadCount.value,
      };
    }

    if (result.success || result.copiedCount > 0) {
      onRefresh(directorySignalBefore);
    }

    return result.success;
  }

  async function handleExternalDrop(sourcePaths: string[], targetPath: string, operation: DragOperationType = 'copy'): Promise<boolean> {
    if (isDriveListVirtualPath(targetPath)) {
      return false;
    }

    if (operation === 'link') {
      // A link to an entry inside an archive, or a link inside one, would not work.
      if (isArchiveFolderPath(targetPath) || sourcePaths.some(isArchiveEntryPath)) {
        return false;
      }

      return await createLinksForPaths(sourcePaths, targetPath, platformStore.isWindows ? 'shortcut' : 'symlink');
    }

    const shouldFocusPaste = targetPath === currentPathRef.value;
    const previousPaths = shouldFocusPaste
      ? new Set(entriesRef.value.map(entry => entry.path))
      : null;
    const result = await performCopyMoveWithConflicts(sourcePaths, targetPath, operation);

    if (!result || result.cancelled) {
      return false;
    }

    if (result.copiedCount > 0) {
      const sourcesForSizes = sourcePaths.map((path, index) => ({
        path,
        is_dir: result.sourcePathIsDir[index] ?? false,
      }));
      await dirSizesStore.refreshSizesAfterCopyMove(sourcesForSizes, targetPath, [
        targetPath,
        currentPathRef.value,
      ]);
    }

    if (result.success) {
      if (shouldFocusPaste && previousPaths) {
        pendingFocusRequest.value = {
          type: 'diff',
          targetPath,
          previousPaths,
          readCountBefore: shownReadCount.value,
        };
      }

      onRefresh();
      return true;
    }

    if (result.copiedCount > 0) {
      onRefresh();
    }

    return false;
  }

  // Copy or move to another pane, with the same entry rules as Copy and Cut.
  async function transferItems(entries: DirEntry[], targetPath: string, operation: 'copy' | 'move'): Promise<boolean> {
    if (!canPerformAction(operation === 'copy' ? 'copy' : 'cut', entries)) {
      return false;
    }

    return await handleExternalDrop(entries.map(entry => entry.path), targetPath, operation);
  }

  async function handleExternalUrlDrop(urls: string[], targetPath: string): Promise<boolean> {
    if (urls.length === 0 || isArchiveFolderPath(targetPath)) {
      return false;
    }

    const shouldFocusPaste = targetPath === currentPathRef.value;
    const previousPaths = shouldFocusPaste
      ? new Set(entriesRef.value.map(entry => entry.path))
      : null;

    const toastData = ref({
      id: '' as string | number,
      title: t('notifications.copyingItems'),
      description: '',
      progress: 0,
      timer: 0,
      actionText: t('cancel'),
      cleanup: () => {},
      operationType: 'copy' as 'copy' | 'move' | 'delete' | '',
      itemCount: urls.length,
    });

    toastData.value.id = toast.custom(markRaw(ToastProgress), {
      componentProps: {
        data: toastData.value,
        onAction: () => {
          if (autoDismissTimeout) {
            clearTimeout(autoDismissTimeout);
            autoDismissTimeout = null;
          }

          toast.dismiss(toastData.value.id);
        },
      },
      duration: Infinity,
    });

    let autoDismissTimeout: ReturnType<typeof setTimeout> | null = null;
    let progressInterval: ReturnType<typeof setInterval> | null = setInterval(() => {
      if (toastData.value.progress < 90) {
        toastData.value.progress += 5;
      }
    }, 100);

    toastData.value.cleanup = () => {
      if (progressInterval) {
        clearInterval(progressInterval);
        progressInterval = null;
      }

      if (autoDismissTimeout) {
        clearTimeout(autoDismissTimeout);
        autoDismissTimeout = null;
      }
    };

    const downloadedPaths: string[] = [];
    let lastDownloadError = '';

    try {
      await invoke('ensure_directory', { directoryPath: targetPath });

      const reservedPaths = new Set<string>();

      for (const url of urls) {
        try {
          const destinationPath = await resolveAvailableDownloadPath(
            targetPath,
            safeFileNameFromUrl(url),
            reservedPaths,
          );
          const downloadedPath = await invoke<string>('download_url_to_path', {
            url,
            destPath: destinationPath,
          });
          downloadedPaths.push(normalizePath(downloadedPath));
        }
        catch (error) {
          lastDownloadError = String(error);
        }
      }

      if (downloadedPaths.length === 0) {
        throw new Error(lastDownloadError || t('fileBrowser.copyFailed'));
      }

      toastData.value.cleanup();
      toastData.value.progress = 100;
      toastData.value.title = t('notifications.copied');
      toastData.value.itemCount = downloadedPaths.length;
      toastData.value.actionText = '';
      toastData.value.description = downloadedPaths.length < urls.length ? lastDownloadError : '';

      dirSizesStore.invalidate([targetPath, currentPathRef.value]);

      if (shouldFocusPaste && previousPaths) {
        pendingFocusRequest.value = {
          type: 'diff',
          targetPath,
          previousPaths,
          readCountBefore: shownReadCount.value,
        };
      }

      onRefresh();

      autoDismissTimeout = setTimeout(() => {
        toast.dismiss(toastData.value.id);
      }, downloadedPaths.length < urls.length ? 5000 : 2500);

      return downloadedPaths.length === urls.length;
    }
    catch (error) {
      toastData.value.cleanup();
      toastData.value.title = t('fileBrowser.copyFailed');
      toastData.value.description = String(error);
      toastData.value.actionText = '';
      toastData.value.progress = 0;
      toastData.value.itemCount = 0;

      setTimeout(() => {
        toast.dismiss(toastData.value.id);
      }, 5000);

      return false;
    }
  }

  function startRename(entry: DirEntry) {
    if (!canPerformAction('rename', [entry])) {
      return;
    }

    renameState.value = {
      isActive: true,
      entry,
    };
  }

  function cancelRename() {
    renameState.value = {
      isActive: false,
      entry: null,
    };
  }

  async function confirmRename(newName: string): Promise<boolean> {
    if (!renameState.value.entry || !newName.trim()) {
      cancelRename();
      return false;
    }

    const entry = renameState.value.entry;
    const trimmedName = newName.trim();

    if (trimmedName === entry.name) {
      cancelRename();
      return true;
    }

    const conflictError = getRenameConflictError(
      getSiblingNames(entriesRef.value, entry.path),
      entry.name,
      trimmedName,
      getParentDirectory(entry.path),
    );

    if (conflictError) {
      toast.custom(markRaw(ToastStatic), {
        componentProps: {
          data: {
            title: t('notifications.failedToRenameItem'),
            description: conflictError,
          },
        },
      });
      return false;
    }

    if (isArchiveEntryPath(entry.path)) {
      const renamed = await renameArchiveEntry(entry.path, trimmedName);

      if (renamed) {
        cancelRename();
      }

      return renamed;
    }

    try {
      const result = await invoke<FileOperationResult>('rename_item', {
        sourcePath: entry.path,
        newName: trimmedName,
      });

      if (result.success) {
        const oldPath = entry.path;
        const newPath = joinPath(getParentDirectory(oldPath), trimmedName);

        recordLifetimeStat({ kind: 'rename' });
        showRenamedToast(oldPath, newPath);
        await recordRenamedPath(oldPath, newPath);
        cancelRename();
        return true;
      }
      else {
        await recordStrandedRename(result);
        toast.custom(markRaw(ToastStatic), {
          componentProps: {
            data: {
              title: t('notifications.failedToRenameItem'),
              description: describeFileOperationError(result.error || '', entry.path),
            },
          },
        });
        return false;
      }
    }
    catch (error) {
      toast.custom(markRaw(ToastStatic), {
        componentProps: {
          data: {
            title: t('notifications.failedToRenameItem'),
            description: describeFileOperationError(String(error), entry.path),
          },
        },
      });
      return false;
    }
  }

  const pendingRenamePath = ref<string | null>(null);

  // A new item appears in the listing after the refresh; its inline rename starts then.
  watch(entriesRef, (entries) => {
    const path = pendingRenamePath.value;
    const entry = path ? entries.find(directoryEntry => arePathsEquivalent(directoryEntry.path, path)) : undefined;

    if (entry) {
      pendingRenamePath.value = null;
      startRename(entry);
    }
  });

  watch(currentPathRef, () => {
    pendingRenamePath.value = null;
  });

  /** Creates a file or folder in place with a free default name, like Explorer. */
  async function createUniqueItem(directoryPath: string, itemType: 'directory' | 'file'): Promise<string | null> {
    const isDirectory = itemType === 'directory';
    const takenNames = directoryPath === currentPathRef.value
      ? entriesRef.value.map(entry => entry.name)
      : [];
    const foldCase = shouldFoldPathCaseForComparison(canonicalizePath(directoryPath));
    const defaultName = isDirectory ? t('newItem.folderName') : t('newItem.fileName');
    let lastError = '';

    // Hidden or just created items are not in the listing, so a taken name moves on to the next number.
    if (isArchiveFolderPath(directoryPath)) {
      const name = getUniqueItemName(defaultName, takenNames, {
        isDirectory,
        foldCase,
      });
      return await createArchiveItem(directoryPath, name, isDirectory);
    }

    for (let attempt = 0; attempt < 20; attempt++) {
      const name = getUniqueItemName(defaultName, takenNames, {
        isDirectory,
        foldCase,
      });
      const result = await invoke<FileOperationResult>('create_item', {
        directoryPath,
        name,
        isDirectory,
      });

      if (result.success) {
        if (isDirectory) {
          recordLifetimeStat({ kind: 'folderCreated' });
        }

        return joinPath(directoryPath, name);
      }

      lastError = result.error ?? '';

      // Only a taken name moves on to the next number; any other error stops right away.
      if (!lastError.startsWith('Path already exists: ')) {
        break;
      }

      takenNames.push(name);
    }

    throw new Error(lastError);
  }

  async function createNewItem(itemType: 'directory' | 'file', targetPaths?: string[]): Promise<boolean> {
    const directoryPaths = targetPaths && targetPaths.length > 0
      ? targetPaths
      : [currentPathRef.value];

    if (directoryPaths.some(directoryPath => isDriveListVirtualPath(directoryPath) || getArchiveReadOnlyReason(directoryPath) !== null)) {
      return false;
    }

    const createdPaths: string[] = [];

    try {
      for (const directoryPath of directoryPaths) {
        const createdPath = await createUniqueItem(directoryPath, itemType);

        if (!createdPath) {
          continue;
        }

        createdPaths.push(createdPath);
        dirSizesStore.invalidate([directoryPath]);

        if (directoryPath === currentPathRef.value) {
          pendingRenamePath.value = createdPath;
          pendingFocusRequest.value = {
            type: 'path',
            targetPath: currentPathRef.value,
            path: createdPath,
          };
        }
      }
    }
    catch (error) {
      toast.custom(markRaw(ToastStatic), {
        componentProps: {
          data: {
            title: itemType === 'directory'
              ? t('dialogs.newDirItemDialog.failedToCreateNewDirectory')
              : t('dialogs.newDirItemDialog.failedToCreateNewFile'),
            description: error instanceof Error ? error.message : String(error),
          },
        },
      });
    }

    const historyEntry = createCreatedItemsEntry(createdPaths.filter(path => !isArchiveEntryPath(path)));

    if (historyEntry) {
      undoHistoryStore.record(historyEntry);
    }

    if (createdPaths.length > 0) {
      onRefresh();
    }

    return createdPaths.length > 0;
  }

  const batchRenameEntries = shallowRef<DirEntry[]>([]);

  function startBatchRename(entries: DirEntry[]) {
    if (entries.length < 2) {
      if (entries[0]) {
        startRename(entries[0]);
      }

      return;
    }

    if (canPerformAction('rename', entries)) {
      batchRenameEntries.value = [...entries];
    }
  }

  function closeBatchRename() {
    batchRenameEntries.value = [];
  }

  async function applyBatchRename(newNames: string[]) {
    const renames = batchRenameEntries.value
      .map((entry, index) => ({
        from: entry.path,
        to: joinPath(getParentDirectory(entry.path), newNames[index]),
      }))
      .filter(rename => rename.from !== rename.to);
    closeBatchRename();

    if (renames.length === 0) {
      return;
    }

    if (isArchiveEntryPath(renames[0].from)) {
      await renameArchiveEntries(renames);
      return;
    }

    const directorySignalBefore = workspacesStore.lastModifiedDirectoryPaths;
    const { done, error } = await applyRenames(renames);

    if (done.length > 0) {
      showOperationToast({
        title: t('batchRename.renamedItems', { n: done.length }, done.length),
        history: createRenameEntry(done),
      });
    }

    if (error) {
      toast.custom(markRaw(ToastStatic), {
        componentProps: {
          data: {
            title: t('notifications.failedToRenameItem'),
            description: describeFileOperationError(error),
          },
        },
      });
    }

    onRefresh(directorySignalBefore);
  }

  function handleContextMenuAction(action: ContextMenuAction, entriesOverride?: DirEntry[]) {
    const entries = entriesOverride ?? contextMenu.value.selectedEntries;

    switch (action) {
      case 'rename':
        startBatchRename(entries);
        break;
      case 'copy':
        if (entries.length > 0) {
          copyItems(entries);
        }

        break;
      case 'cut':
        if (entries.length > 0) {
          cutItems(entries);
        }

        break;

      case 'paste': {
        pasteItems(getContextMenuPasteTarget(entries));
        break;
      }

      case 'delete':
        if (entries.length > 0) {
          deleteItems(entries, true);
        }

        break;
      case 'delete-permanently':
        if (entries.length > 0) {
          void deleteItems(entries, false);
        }

        break;
      case 'open-in-new-tab':
        if (entries.length > 0) {
          openEntriesInNewTabs(entries);
        }

        break;
      case 'toggle-favorite':
        if (entries.length > 0) {
          toggleFavorites(entries);
        }

        break;
      case 'copy-path':
        if (entries.length > 0) {
          const pathText = entries.map(entry => toNativePathSeparators(entry.path)).join('\n');
          navigator.clipboard.writeText(pathText).then(() => {
            toast.custom(markRaw(ToastStatic), {
              componentProps: {
                data: {
                  title: t('dialogs.localShareManagerDialog.addressCopiedToClipboard'),
                  description: pathText,
                },
              },
              duration: 2000,
            });
          }).catch((error) => {
            console.error('Failed to copy path:', error);
          });
        }

        break;
      case 'share':
        if (entries.length > 0 && canPerformAction('share', entries)) {
          startShare(entries);
        }

        break;
      case 'disconnect':
      case 'eject':
        if (entries.length === 1 && canPerformAction(action, entries)) {
          void removeDriveEntry(entries[0], action === 'eject');
        }

        break;
    }

    void nextTick(() => {
      closeContextMenu();
    });
  }

  async function toggleFavorites(entries: DirEntry[]) {
    const removed = await userStatsStore.toggleFavorites(entries.map(entry => ({
      path: entry.path,
      isFile: entry.is_file,
    })));

    const message = removed
      ? t('notifications.removedFromFavorites', entries.length)
      : t('notifications.addedToFavorites', entries.length);

    toast.custom(markRaw(ToastStatic), {
      componentProps: {
        data: {
          title: message,
          description: '',
        },
      },
    });
  }

  function selectAll() {
    selectedEntries.value = [...entriesRef.value];
    const lastEntry = selectedEntries.value.length > 0
      ? selectedEntries.value[selectedEntries.value.length - 1]
      : null;
    lastSelectedEntry.value = lastEntry;
    focusedEntry.value = lastEntry;
    onSelect(selectedEntries.value);
  }

  async function deleteItems(entries: DirEntry[], useTrash: boolean = true): Promise<boolean> {
    if (entries.length === 0) {
      return false;
    }

    const deleteAction: ContextMenuAction = useTrash ? 'delete' : 'delete-permanently';

    if (!canPerformAction(deleteAction, entries)) {
      return false;
    }

    // Archives have no trash; their entries are removed for good after asking.
    if (entries.some(entry => isArchiveEntryPath(entry.path))) {
      const deleted = await permanentDeleteConfirm.requestConfirm(entries)
        && await deleteArchiveEntries(entries.map(entry => entry.path));

      if (deleted) {
        clearSelection();
      }

      return deleted;
    }

    const jobs = await planDeleteJobs({
      entries,
      useTrash,
      requestPermanentConfirm: pendingEntries => permanentDeleteConfirm.requestConfirm(pendingEntries),
    });

    if (!jobs) {
      return false;
    }

    let allSucceeded = true;

    for (const job of jobs) {
      const sharedParentDirectory = getSharedSourceDirectory(job.paths);
      const displayPath = sharedParentDirectory
        ? basenameFromPath(sharedParentDirectory)
        : '';

      try {
        const result = await deleteJobsStore.startJob(job.paths, job.useTrash, {
          label: job.useTrash ? t('notifications.trashingItems') : t('notifications.deletingItems'),
          displayPath,
          getHistoryEntry: createTrashEntry,
        });

        if (result.deletedPaths.length > 0) {
          recordDeletedPaths(result.deletedPaths);
          dirSizesStore.invalidate([currentPathRef.value]);

          clearSelection();
          onRefresh();
        }

        if (!result.success || result.cancelled) {
          allSucceeded = false;
        }
      }
      catch (error) {
        allSucceeded = false;
        toast.custom(markRaw(ToastStatic), {
          componentProps: {
            data: {
              title: job.useTrash ? t('notifications.errorTrashItems') : t('notifications.errorDeleteItems'),
              description: String(error),
            },
          },
        });
      }
    }

    return allSucceeded;
  }

  function performSelectionAction(action: ContextMenuAction) {
    const entries = selectedEntries.value;

    if (entries.length === 0) {
      return;
    }

    if (!canPerformAction(action, entries)) {
      return;
    }

    handleContextMenuAction(action, entries);
  }

  return {
    selectedEntries,
    lastSelectedEntry,
    focusedEntry,
    mouseDownState,
    contextMenu,
    renameState,
    clearSelection,
    isEntrySelected,
    replaceSelection,
    setSelection,
    keepListedSelection,
    updateSelectedEntries,
    handleEntryMouseDown,
    handleEntryMouseUp,
    handleEntryFocus,
    handleEntryContextMenu,
    handleBackgroundContextMenu,
    closeContextMenu,
    handleContextMenuAction,
    performSelectionAction,
    resetMouseState,
    selectAll,
    selectRange,
    selectEntryByPath,
    selectEntriesByPaths,
    orderedEntries,
    orderedEntryIndexByPath,
    removeFromSelection,
    copyItems,
    cutItems,
    createLinksForEntries,
    pasteItems,
    handleExternalDrop,
    transferItems,
    handleExternalUrlDrop,
    deleteItems,
    startRename,
    cancelRename,
    confirmRename,
    createNewItem,
    batchRenameEntries,
    startBatchRename,
    closeBatchRename,
    applyBatchRename,
    pendingFocusRequest,
    clearPendingFocusRequest,
    requestFocusEntryAfterRefresh,
    armFocusRevealStaleRestoreGuard,
    conflictDialogState,
    showConflictDialog,
    handleConflictResolution,
    handleConflictCancel,
    topLevelNameConflictDialogState,
    handleTopLevelNameConflictRename,
    handleTopLevelNameConflictMerge,
    handleTopLevelNameConflictCancel,
    permanentDeleteConfirm,
  };
}
