// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { computed, onUnmounted, ref, watch } from 'vue';
import type { DirEntry } from '@/types/dir-entry';
import type { Tab } from '@/types/workspaces';
import type { NavigatorViewMode } from '@/types/user-settings';
import { getScrollRestorationKey } from '@/stores/runtime/scroll-restoration';
import { canonicalizePath } from '@/utils/normalize-path';
import { shouldFoldPathCaseForComparison } from '@/utils/path-comparison-volume-cache';
import { persistNavigatorOptions } from '@/modules/navigator/utils/persist-navigator-folder-settings';
import type AddressBarEditorDialog from '../address-bar-editor-dialog.vue';
import type { AddressBarEditorMode } from '../address-bar-editor-utils';
import type { ArchiveOptions } from '../archive-options-dialog.vue';
import { useFileBrowser } from './use-file-browser';
import type { FileBrowserContext } from './use-file-browser-context';
import { useOpenCopiedPath } from './use-open-copied-path';
import {
  consumeViewModeWheel,
  createPendingViewModeRequest,
  createViewModeWheelState,
  stepNavigatorViewMode,
} from '../utils/file-browser-view-modes';

export interface FileBrowserTabProps {
  tab?: Tab;
  viewMode?: NavigatorViewMode;
  isActivePane?: boolean;
  entryFilter?: (entry: DirEntry) => boolean;
  interceptFileOpen?: boolean;
  /** Hidden files show whatever the folder settings say. */
  showHidden?: boolean;
}

/**
 * Everything a pane keeps for the tab it shows: listing, selection, filter, search, dialogs, watchers and
 * timers. FileBrowserTab runs it once per tab.
 */
export function useFileBrowserTab(props: FileBrowserTabProps, handlers: {
  onSelectedEntriesChange: (entries: DirEntry[]) => void;
  onSelectedDetailsChange: (entries: DirEntry[]) => void;
  onCurrentDirEntryChange: (entry: DirEntry | null) => void;
  onOpenEntry: (entry: DirEntry) => void;
}) {
  const rootElement = ref<HTMLElement | null>(null);

  const fb = useFileBrowser({
    ...handlers,
    tab: () => props.tab,
    viewMode: () => props.viewMode,
    componentRef: rootElement,
    isActivePane: () => props.isActivePane ?? true,
    scrollStateKey: () => props.tab ? getScrollRestorationKey('navigator', props.tab.id) : undefined,
    entryFilter: () => props.entryFilter,
    interceptFileOpen: props.interceptFileOpen,
    showHidden: () => props.showHidden ?? false,
  });

  // Subfolder search results are what the pane lists.
  const batchRenameFolderEntries = computed(() => (fb.folderSearch?.results.value ?? fb.dirContents.value)?.entries ?? []);
  const batchRenameFoldsCase = computed(() =>
    shouldFoldPathCaseForComparison(canonicalizePath(fb.currentPath.value)),
  );

  // Ctrl + mouse wheel steps through the view modes of this folder.
  const viewModeWheel = createViewModeWheelState();
  const pendingViewMode = createPendingViewModeRequest();

  watch(() => fb.currentPath.value, () => {
    viewModeWheel.delta = 0;
    pendingViewMode.reset();
  });

  function handleContentWheel(event: WheelEvent) {
    if (!event.ctrlKey) {
      fb.handleVirtualWheel(event);
      return;
    }

    if (!props.viewMode || !fb.currentPath.value) {
      return;
    }

    event.preventDefault();

    const direction = consumeViewModeWheel(viewModeWheel, event);

    if (!direction) {
      return;
    }

    const currentViewMode = pendingViewMode.viewMode ?? props.viewMode;
    const nextViewMode = stepNavigatorViewMode(currentViewMode, direction);

    if (nextViewMode !== currentViewMode) {
      pendingViewMode.track(
        nextViewMode,
        persistNavigatorOptions({ folder: fb.currentPath.value }, { viewMode: nextViewMode }),
      );
    }
  }

  const showArchiveOptions = ref(false);
  const archiveNeedsPassword = ref(false);
  const archiveNeedsEncoding = ref(false);
  const archiveDetectedEncoding = ref<string | undefined>(undefined);
  const archiveOptionsResolver = ref<((options: ArchiveOptions | null) => void) | null>(null);

  function requestArchiveOptions(
    needsPassword = false,
    needsEncoding = false,
    detectedEncoding?: string,
  ): Promise<ArchiveOptions | null> {
    archiveNeedsPassword.value = needsPassword;
    archiveNeedsEncoding.value = needsEncoding;
    archiveDetectedEncoding.value = detectedEncoding;
    showArchiveOptions.value = true;
    return new Promise((resolve) => {
      archiveOptionsResolver.value = resolve;
    });
  }

  function onArchiveOptionsConfirmed(options: ArchiveOptions) {
    showArchiveOptions.value = false;
    const resolve = archiveOptionsResolver.value;
    archiveOptionsResolver.value = null;
    resolve?.(options);
  }

  function onArchiveOptionsCancelled() {
    showArchiveOptions.value = false;
    const resolve = archiveOptionsResolver.value;
    archiveOptionsResolver.value = null;
    resolve?.(null);
  }

  const addressBarEditorRef = ref<InstanceType<typeof AddressBarEditorDialog> | null>(null);

  function openAddressBarEditor(mode: AddressBarEditorMode) {
    addressBarEditorRef.value?.open(mode);
  }

  const { openCopiedPath } = useOpenCopiedPath({
    openDirectory: fb.navigateToPath,
    openFile: fb.openFile,
  });

  async function revealAddressBarEntry(parentPath: string, entryPath: string) {
    fb.armFocusRevealStaleRestoreGuard();
    fb.requestFocusEntryAfterRefresh(parentPath, entryPath);
    await fb.navigateToPath(parentPath);
  }

  const context = {
    directoryEntryCount: computed(() => fb.dirContents.value?.total_count ?? 0),
    requestArchiveOptions,
    requestConflictResolution: (loadConflicts, describeError) =>
      fb.showConflictDialog('copy', loadConflicts, describeError),
  } satisfies Partial<FileBrowserContext>;

  // The elements stay on the screen for the next tab. Whatever this tab still runs must not touch them.
  onUnmounted(() => {
    rootElement.value = null;
    fb.setScrollViewportRef(null);
  });

  return {
    ...fb,
    ...context,
    tabId: props.tab?.id,
    rootElement,
    viewMode: computed(() => props.viewMode),
    batchRenameFolderEntries,
    batchRenameFoldsCase,
    handleContentWheel,
    showArchiveOptions,
    archiveNeedsPassword,
    archiveNeedsEncoding,
    archiveDetectedEncoding,
    onArchiveOptionsConfirmed,
    onArchiveOptionsCancelled,
    addressBarEditorRef,
    openAddressBarEditor,
    openCopiedPath,
    revealAddressBarEntry,
  };
}

export type FileBrowserTabState = ReturnType<typeof useFileBrowserTab>;
