<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import type { DirEntry } from '@/types/dir-entry';
import type { Tab } from '@/types/workspaces';
import type { NavigatorViewMode } from '@/types/user-settings';
import { getScrollRestorationKey } from '@/stores/runtime/scroll-restoration';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { canonicalizePath, getPathDisplayName } from '@/utils/normalize-path';
import { shouldFoldPathCaseForComparison } from '@/utils/path-comparison-volume-cache';
import { useFileBrowser } from './composables/use-file-browser';
import { useOpenCopiedPath } from './composables/use-open-copied-path';
import { provideFileBrowserContext } from './composables/use-file-browser-context';
import FileBrowserContent from './file-browser-content.vue';
import FileBrowserToolbar from './file-browser-toolbar.vue';
import FileBrowserFilterBar from './file-browser-filter-bar.vue';
import FileBrowserStatusBar from './file-browser-status-bar.vue';
import FileBrowserTypeaheadHint from './file-browser-typeahead-hint.vue';
import { useExternalClipboardContext } from '@/modules/navigator/components/clipboard-toolbar/external-clipboard-context';
import FileBrowserInlineRename from './file-browser-inline-rename.vue';
import FileBrowserBatchRenameDialog from './file-browser-batch-rename-dialog.vue';
import FileBrowserOpenWithDialog from './file-browser-open-with-dialog.vue';
import FileBrowserInboundDragOverlay from './file-browser-inbound-drag-overlay.vue';
import FileBrowserConflictDialog from './file-browser-conflict-dialog.vue';
import FileBrowserTopLevelConflictDialog from './file-browser-top-level-conflict-dialog.vue';
import PermanentDeleteConfirmDialog from './permanent-delete-confirm-dialog.vue';
import AddressBarEditorDialog from './address-bar-editor-dialog.vue';
import type { AddressBarEditorMode } from './address-bar-editor-utils';
import ArchiveOptionsDialog, { type ArchiveOptions } from './archive-options-dialog.vue';
import {
  consumeViewModeWheel,
  createPendingViewModeRequest,
  createViewModeWheelState,
  stepNavigatorViewMode,
} from './utils/file-browser-view-modes';
import { persistNavigatorOptions } from '@/modules/navigator/utils/persist-navigator-folder-settings';

const props = withDefaults(defineProps<{
  tab?: Tab;
  viewMode?: NavigatorViewMode;
  externalEntries?: DirEntry[];
  basePath?: string;
  hideToolbar?: boolean;
  hideStatusBar?: boolean;
  entryDescription?: (entry: DirEntry) => string | undefined;
  trackRelativeTime?: boolean;
  isActivePane?: boolean;
  isSplitView?: boolean;
  isBottomLeftPane?: boolean;
  entryFilter?: (entry: DirEntry) => boolean;
  interceptFileOpen?: boolean;
  showFolderActions?: boolean;
}>(), {
  tab: undefined,
  viewMode: undefined,
  externalEntries: undefined,
  basePath: undefined,
  entryDescription: undefined,
  trackRelativeTime: true,
  isActivePane: undefined,
  isSplitView: false,
  isBottomLeftPane: true,
  entryFilter: undefined,
  interceptFileOpen: false,
  showFolderActions: false,
});

const emit = defineEmits<{
  'update:selectedEntries': [entries: DirEntry[]];
  'update:currentDirEntry': [entry: DirEntry | null];
  'openEntry': [entry: DirEntry];
}>();

const fileBrowserRef = ref<HTMLElement | null>(null);
const addressBarEditorRef = ref<InstanceType<typeof AddressBarEditorDialog> | null>(null);

function getScrollStateKey(): string | undefined {
  return props.tab ? getScrollRestorationKey('navigator', props.tab.id) : undefined;
}

const fb = useFileBrowser({
  tab: () => props.tab,
  viewMode: () => props.viewMode,
  externalEntries: props.externalEntries ? () => props.externalEntries! : undefined,
  basePath: props.basePath !== undefined ? () => props.basePath! : undefined,
  onSelectedEntriesChange: entries => emit('update:selectedEntries', entries),
  onCurrentDirEntryChange: entry => emit('update:currentDirEntry', entry),
  onOpenEntry: entry => emit('openEntry', entry),
  componentRef: fileBrowserRef,
  isActivePane: () => props.isActivePane ?? true,
  entryDescription: props.entryDescription,
  scrollStateKey: getScrollStateKey,
  entryFilter: () => props.entryFilter,
  interceptFileOpen: props.interceptFileOpen,
});

// Subfolder search results are what the pane lists.
const batchRenameFolderEntries = computed(() => (fb.folderSearch?.results.value ?? fb.dirContents.value)?.entries ?? []);
const batchRenameFoldsCase = computed(() =>
  shouldFoldPathCaseForComparison(canonicalizePath(fb.currentPath.value)),
);

const externalClipboardContext = useExternalClipboardContext();
const userSettingsStore = useUserSettingsStore();
const showStatusBar = computed(() => !props.hideStatusBar && userSettingsStore.userSettings.appearance.layout.statusBar);

const reserveExternalClipboardFootprint = computed(() => !fb.isExternalMode
  && showStatusBar.value
  && props.isBottomLeftPane);

const footerStyle = computed(() => {
  const footprintPx = reserveExternalClipboardFootprint.value
    ? (externalClipboardContext?.restFootprintPx.value ?? 0)
    : 0;

  return footprintPx > 0
    ? { '--external-clipboard-footprint': `${footprintPx}px` }
    : undefined;
});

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

  if (!props.viewMode || fb.isExternalMode || !fb.currentPath.value) {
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

const permanentDeleteIsOpen = fb.permanentDeleteConfirm.isOpen;
const permanentDeletePendingEntries = fb.permanentDeleteConfirm.pendingEntries;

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

const { openCopiedPath } = useOpenCopiedPath({
  openDirectory: fb.navigateToPath,
  openFile: fb.openFile,
});

function openAddressBarEditor(mode: AddressBarEditorMode) {
  addressBarEditorRef.value?.open(mode);
}

async function revealAddressBarEntry(parentPath: string, entryPath: string) {
  fb.armFocusRevealStaleRestoreGuard();
  fb.requestFocusEntryAfterRefresh(parentPath, entryPath);
  await fb.navigateToPath(parentPath);
}

provideFileBrowserContext({
  grouping: fb.grouping,
  entries: fb.entries,
  directoryEntryCount: computed(() => fb.dirContents.value?.total_count ?? 0),
  currentPath: fb.currentPath,
  isLoading: fb.isLoading,
  isLinkMetadataLoading: fb.isLinkMetadataLoading,
  isDirectoryEmpty: fb.isDirectoryEmpty,
  error: fb.error,
  selectedEntries: fb.selectedEntries,
  isEntrySelected: fb.isEntrySelected,
  contextMenu: fb.contextMenu,
  getImageThumbnail: fb.getImageThumbnail,
  shouldShowImageThumbnailFallback: fb.shouldShowImageThumbnailFallback,
  cancelImageThumbnail: fb.cancelImageThumbnail,
  getVideoThumbnail: fb.getVideoThumbnail,
  cancelVideoThumbnail: fb.cancelVideoThumbnail,
  setEntriesContainerRef: fb.setEntriesContainerRef,
  setScrollViewportRef: fb.setScrollViewportRef,
  handleVirtualScroll: fb.handleVirtualScroll,
  virtualRows: fb.virtualRows,
  visibleVirtualRows: fb.visibleVirtualRows,
  activeGridSectionRow: fb.activeGridSectionRow,
  virtualTotalSize: fb.virtualTotalSize,
  virtualOffsetY: fb.virtualOffsetY,
  virtualSpacerStyle: fb.virtualSpacerStyle,
  virtualWindowStyle: fb.virtualWindowStyle,
  virtualGridMetrics: fb.virtualGridMetrics,
  virtualScrollAxis: fb.virtualScrollAxis,
  handleVirtualWheel: fb.handleVirtualWheel,
  onEntryMouseDown: fb.onEntryMouseDown,
  onEntryMouseUp: fb.onEntryMouseUp,
  handleEntriesContainerPointerDown: fb.handleEntriesContainerPointerDown,
  increaseFileViewGaps: fb.increaseFileViewGaps,
  handleEntryFocus: fb.handleEntryFocus,
  handleEntryContextMenu: fb.handleEntryContextMenu,
  handleBackgroundContextMenu: fb.handleBackgroundContextMenu,
  closeContextMenu: fb.closeContextMenu,
  onContextMenuAction: fb.onContextMenuAction,
  openProperties: fb.openProperties,
  createLinksForEntries: fb.createLinksForEntries,
  openOpenWithDialog: fb.openOpenWithDialog,
  openNewItemDialog: fb.openNewItemDialog,
  navigateToHome: fb.navigateToHome,
  navigateToPath: fb.navigateToPath,
  refresh: fb.refresh,
  requestFocusEntryAfterRefresh: fb.requestFocusEntryAfterRefresh,
  entryDescription: fb.entryDescription,
  requestArchiveOptions,
  requestConflictResolution: (loadConflicts, describeError) =>
    fb.showConflictDialog('copy', loadConflicts, describeError),
});

// Hands the keyboard from the filter bar to the list: the selected entry, else the first one.
function focusSelectedEntry() {
  const root = fileBrowserRef.value;
  const entry = root?.querySelector<HTMLElement>('[data-entry-path][data-selected]')
    ?? root?.querySelector<HTMLElement>('[data-entry-path]');

  if (entry) {
    entry.focus({ preventScroll: true });
  }
  else {
    (document.activeElement as HTMLElement | null)?.blur();
  }
}

defineExpose({
  rootElement: fileBrowserRef,
  isFilterOpen: fb.isFilterOpen,
  filterQuery: fb.filterQuery,
  includeSubfolders: fb.includeSubfolders,
  typeaheadQuery: fb.typeaheadQuery,
  currentPath: fb.currentPath,
  selectedEntries: fb.selectedEntries,
  toggleFilter: fb.toggleFilter,
  focusFilter: fb.focusFilter,
  focusSubfolderSearch: fb.focusSubfolderSearch,
  openFilter: fb.openFilter,
  closeFilter: fb.closeFilter,
  navigateToPath: fb.navigateToPath,
  openAddressBarEditor,
  openCopiedPath,
  openFile: fb.openFile,
  clearSelection: fb.clearSelection,
  selectAll: fb.selectAll,
  requestFocusEntryAfterRefresh: fb.requestFocusEntryAfterRefresh,
  armFocusRevealStaleRestoreGuard: fb.armFocusRevealStaleRestoreGuard,
  getFocusedEntryRect: fb.getFocusedEntryRect,
  selectEntryNearestTo: fb.selectEntryNearestTo,
  navigateUp: fb.navigateUp,
  navigateDown: fb.navigateDown,
  navigateLeft: fb.navigateLeft,
  navigateRight: fb.navigateRight,
  navigateFirst: fb.navigateFirst,
  navigateLast: fb.navigateLast,
  openSelected: fb.openSelected,
  goBack: fb.goBack,
  goForward: fb.goForward,
  navigateToParent: fb.navigateToParent,
  openNewItemDialog: fb.openNewItemDialog,
  copyItems: fb.copyItems,
  cutItems: fb.cutItems,
  pasteItems: fb.pasteItems,
  transferItems: fb.transferItems,
  deleteItems: fb.deleteItems,
  startRename: fb.startRename,
  startBatchRename: fb.startBatchRename,
  quickView: fb.quickView,
  printEntry: fb.printEntry,
  openProperties: fb.openProperties,
  performSelectionAction: fb.performSelectionAction,
  refresh: fb.refresh,
});
</script>

<template>
  <div
    ref="fileBrowserRef"
    class="file-browser"
    :class="{ 'file-browser--inactive-pane': props.isActivePane === false }"
  >
    <FileBrowserToolbar
      v-if="!hideToolbar"
      v-model:path-input="fb.pathInput.value"
      :is-filter-open="fb.isFilterOpen.value"
      :can-go-back="fb.canGoBack.value"
      :can-go-forward="fb.canGoForward.value"
      :can-go-up="!!fb.parentPath.value"
      :is-loading="fb.isLoading.value || fb.isRefreshing.value"
      :is-searching="fb.folderSearch?.isRunning.value"
      :is-split-view="props.isSplitView"
      :folder-actions-path="props.showFolderActions ? fb.currentPath.value : undefined"
      @go-back="fb.goBack"
      @go-forward="fb.goForward"
      @go-up="fb.navigateToParent"
      @go-home="fb.navigateToHome"
      @refresh="fb.refresh"
      @stop-search="fb.folderSearch?.stop()"
      @submit-path="fb.handlePathSubmit"
      @navigate-to="fb.navigateToPath"
      @open-file="fb.openFile"
      @open-address-editor="openAddressBarEditor('path')"
      @create-new-directory="fb.openNewItemDialog('directory')"
      @create-new-file="fb.openNewItemDialog('file')"
      @open-filter="fb.focusFilter"
    />
    <FileBrowserFilterBar
      v-if="fb.isFilterOpen.value"
      v-model:filter-query="fb.filterQuery.value"
      v-model:include-subfolders="fb.includeSubfolders.value"
      :focus-input="fb.shouldFocusFilterInput.value"
      :folder-name="getPathDisplayName(fb.currentPath.value) || fb.currentPath.value"
      @close="fb.closeFilter"
      @focus-list="focusSelectedEntry"
      @filter-input-focused="fb.clearFilterInputFocusRequest"
    />
    <AddressBarEditorDialog
      ref="addressBarEditorRef"
      :current-path="fb.pathInput.value"
      :current-dir-contents="fb.dirContents.value"
      @open-directory="fb.navigateToPath"
      @open-file="fb.openFile"
      @reveal="revealAddressBarEntry"
    />

    <FileBrowserContent
      :view-mode="props.viewMode"
      :track-relative-time="props.trackRelativeTime"
      @wheel="handleContentWheel"
    />

    <FileBrowserTypeaheadHint
      v-if="!showStatusBar && fb.typeaheadQuery.value"
      class="file-browser__typeahead-hint"
      :query="fb.typeaheadQuery.value"
      :miss="fb.typeaheadMiss.value"
    />

    <div
      v-if="showStatusBar"
      class="file-browser__footer"
      :style="footerStyle"
    >
      <FileBrowserStatusBar
        :dir-contents="fb.dirContents.value"
        :filtered-count="fb.entries.value.length"
        :selected-count="fb.selectedEntries.value.length"
        :selected-entries="fb.selectedEntries.value"
        :is-split-view="props.isSplitView"
        :is-active-pane="props.isActivePane ?? true"
        :typeahead-query="fb.typeaheadQuery.value"
        :typeahead-miss="fb.typeaheadMiss.value"
        :folder-search="fb.folderSearch?.isActive.value
          ? { state: fb.folderSearch.state.value, scanned: fb.folderSearch.scanned.value }
          : undefined"
        class="file-browser__status-bar"
        @select-all="fb.selectAll"
        @deselect-all="fb.clearSelection"
        @remove-from-selection="fb.removeFromSelection"
        @load-more-results="fb.folderSearch?.loadMore()"
      />
    </div>

    <FileBrowserInlineRename
      :entry="fb.renameState.value.entry"
      :root="fileBrowserRef"
      :confirm="fb.confirmRename"
      @cancel="fb.cancelRename"
    />

    <FileBrowserBatchRenameDialog
      :entries="fb.batchRenameEntries.value"
      :folder-entries="batchRenameFolderEntries"
      :fold-case="batchRenameFoldsCase"
      @apply="fb.applyBatchRename"
      @cancel="fb.closeBatchRename"
    />

    <FileBrowserOpenWithDialog
      v-model:open="fb.openWithState.value.isOpen"
      :entries="fb.openWithState.value.entries"
      @close="fb.closeOpenWithDialog"
    />

    <Transition name="cross-pane-drop-overlay">
      <div
        v-if="fb.isCrossPaneTarget.value && !fb.isExternalMode"
        class="cross-pane-drop-overlay"
      />
    </Transition>

    <FileBrowserInboundDragOverlay
      v-if="!fb.isExternalMode"
      :is-active="fb.isExternalDragActive.value"
      :item-count="fb.externalDragItemCount.value"
      :operation-type="fb.externalDragOperationType.value"
      :targeting-entry="fb.isTargetingEntry.value"
    />

    <FileBrowserConflictDialog
      v-model:open="fb.conflictDialogState.value.isOpen"
      :conflicts="fb.conflictDialogState.value.conflicts"
      :operation-type="fb.conflictDialogState.value.operationType || 'copy'"
      :is-checking-conflicts="fb.conflictDialogState.value.isCheckingConflicts"
      @resolve="fb.handleConflictResolution"
      @cancel="fb.handleConflictCancel"
    />

    <FileBrowserTopLevelConflictDialog
      v-model:open="fb.topLevelNameConflictDialogState.value.isOpen"
      :conflicts="fb.topLevelNameConflictDialogState.value.conflicts"
      @rename="fb.handleTopLevelNameConflictRename"
      @merge="fb.handleTopLevelNameConflictMerge"
      @cancel="fb.handleTopLevelNameConflictCancel"
    />

    <PermanentDeleteConfirmDialog
      :open="permanentDeleteIsOpen"
      :entries="permanentDeletePendingEntries"
      @update:open="fb.permanentDeleteConfirm.handleOpenChange"
      @confirm="fb.permanentDeleteConfirm.handleConfirm"
    />

    <ArchiveOptionsDialog
      :open="showArchiveOptions"
      :needs-password="archiveNeedsPassword"
      :needs-encoding="archiveNeedsEncoding"
      :detected-encoding="archiveDetectedEncoding"
      @update:open="(open: boolean) => { if (!open) onArchiveOptionsCancelled() }"
      @confirm="onArchiveOptionsConfirmed"
    />
  </div>
</template>
<style scoped>
.file-browser {
  position: relative;
  display: flex;
  overflow: hidden;
  height: 100%;
  flex-direction: column;
}

/* Lists without a status line show the typeahead hint in their bottom left corner. */
.file-browser__typeahead-hint {
  position: absolute;
  z-index: 5;
  bottom: var(--vela-space-4);
  left: var(--vela-space-4);
  padding: 2px var(--vela-space-4);
  border: var(--vela-border) solid currentcolor;
  background: var(--vela-bg);
  font: var(--vela-label)/1.4 var(--vela-font-mono);
  letter-spacing: var(--vela-label-track);
  pointer-events: none;
  text-transform: uppercase;
}

/* Selection in a pane without focus turns from the white pill into an s3 pill */
.file-browser--inactive-pane {
  --file-browser-selected-bg: var(--vela-selected-dim);
  --file-browser-selected-ink: var(--vela-fg);
}

/* The files of a pane without focus are dimmed; toolbar and status line stay readable */
.file-browser > .file-browser__content {
  transition: filter var(--vela-dur) var(--vela-ease);
}

.file-browser--inactive-pane > .file-browser__content {
  filter: brightness(0.6);
}

.file-browser__footer {
  display: flex;
  flex-shrink: 0;
  align-items: flex-end;
  padding-inline-start: min(var(--external-clipboard-footprint, 0px), 100%);
}

.file-browser__status-bar {
  min-width: 0;
  flex: 1;
}

.cross-pane-drop-overlay {
  position: absolute;
  z-index: 80;
  border: var(--vela-border) dashed var(--vela-grey);
  border-radius: var(--vela-r-panel);
  inset: 0;
  pointer-events: none;
}

.cross-pane-drop-overlay-enter-active {
  transition: opacity 0.15s ease-out;
}

.cross-pane-drop-overlay-leave-active {
  transition: opacity 0.1s ease-in;
}

.cross-pane-drop-overlay-enter-from,
.cross-pane-drop-overlay-leave-to {
  opacity: 0;
}
</style>
