<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import {
  computed, ref, shallowRef, watch, type ComponentPublicInstance,
} from 'vue';
import type { DirEntry } from '@/types/dir-entry';
import type { Tab } from '@/types/workspaces';
import type { NavigatorViewMode } from '@/types/user-settings';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { getPathDisplayName } from '@/utils/normalize-path';
import { isDriveListVirtualPath } from '@/utils/virtual-path-constants';
import { provideFileBrowserContext } from './composables/use-file-browser-context';
import { closeAllTooltips } from '@/components/ui/tooltip/tooltip-close-signal';
import type { FileBrowserTabState } from './composables/use-file-browser-tab';
import FileBrowserTab from './file-browser-tab.vue';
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
import ArchiveOptionsDialog from './archive-options-dialog.vue';

const props = withDefaults(defineProps<{
  tab?: Tab;
  viewMode?: NavigatorViewMode;
  hideToolbar?: boolean;
  hideStatusBar?: boolean;
  entryDescription?: (entry: DirEntry) => string | undefined;
  isActivePane?: boolean;
  isSplitView?: boolean;
  isBottomLeftPane?: boolean;
  entryFilter?: (entry: DirEntry) => boolean;
  interceptFileOpen?: boolean;
  showFolderActions?: boolean;
}>(), {
  tab: undefined,
  viewMode: undefined,
  entryDescription: undefined,
  isActivePane: undefined,
  isSplitView: false,
  isBottomLeftPane: true,
  entryFilter: undefined,
  interceptFileOpen: false,
  showFolderActions: false,
});

const emit = defineEmits<{
  'update:selectedEntries': [entries: DirEntry[]];
  'update:selectedDetails': [entries: DirEntry[]];
  'update:currentDirEntry': [entry: DirEntry | null];
  'openEntry': [entry: DirEntry];
  /** What the pages call. Every tab has its own, so a caller that waits stays with its tab. */
  'tabRef': [tab: InstanceType<typeof FileBrowserTab> | null];
}>();

const fileBrowserRef = ref<HTMLElement | null>(null);

// The state of the shown tab. FileBrowserTab creates it and is replaced when another tab is shown.
const fb = shallowRef<FileBrowserTabState>();
// The toolbar and the scroll area with the list header stay when another tab is shown, everything else is
// built anew. A new key also replaces these two.
const frameKey = ref(0);
let scrollViewport: Element | ComponentPublicInstance | null = null;

function setRootElement(element: Element | ComponentPublicInstance | null) {
  fileBrowserRef.value = element as HTMLElement | null;

  if (element && fb.value) {
    fb.value.rootElement.value = fileBrowserRef.value;
  }
}

function setScrollViewportRef(element: Element | ComponentPublicInstance | null) {
  scrollViewport = element;
  fb.value?.setScrollViewportRef(element);
}

function showTab(next: FileBrowserTabState) {
  const previous = fb.value;
  const root = fileBrowserRef.value;
  fb.value = next;

  if (!previous || !root) {
    return;
  }

  next.rootElement.value = root;
  // Also ends the delay of a tooltip that has not opened yet.
  closeAllTooltips();

  // An open menu or popover and a pressed mouse button belong to the tab that was left.
  if (root.querySelector('[data-state$="open"], :active')) {
    frameKey.value += 1;
    return;
  }

  // Now, while the page is unchanged: later this would force a layout of its own.
  for (const element of root.querySelectorAll('.file-browser__scroll-area-viewport, .file-browser-list-view__header-scroll')) {
    element.scrollTop = 0;
    element.scrollLeft = 0;
  }

  // The size is known before the first render, unless the old tab's side by side columns stretch the content.
  if (previous.virtualScrollAxis.value === 'y') {
    next.setScrollViewportRef(scrollViewport);
  }
}

watch(fb, () => {
  fb.value?.setScrollViewportRef(scrollViewport);

  // A new view has no focus.
  const focusedElement = document.activeElement;

  if (focusedElement instanceof HTMLElement && fileBrowserRef.value?.contains(focusedElement)) {
    focusedElement.blur();
  }
}, { flush: 'post' });

const externalClipboardContext = useExternalClipboardContext();
const userSettingsStore = useUserSettingsStore();
const showStatusBar = computed(() => !props.hideStatusBar && userSettingsStore.userSettings.appearance.layout.statusBar);

const reserveExternalClipboardFootprint = computed(() => showStatusBar.value
  && props.isBottomLeftPane);

const footerStyle = computed(() => {
  const footprintPx = reserveExternalClipboardFootprint.value
    ? (externalClipboardContext?.restFootprintPx.value ?? 0)
    : 0;

  return footprintPx > 0
    ? { '--external-clipboard-footprint': `${footprintPx}px` }
    : undefined;
});

provideFileBrowserContext(fb);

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
</script>

<template>
  <div
    :ref="setRootElement"
    class="file-browser"
    :class="{ 'file-browser--inactive-pane': props.isActivePane === false }"
  >
    <FileBrowserTab
      :key="props.tab?.id"
      :ref="tab => emit('tabRef', tab as InstanceType<typeof FileBrowserTab> | null)"
      :tab="props.tab"
      :view-mode="props.viewMode"
      :is-active-pane="props.isActivePane"
      :entry-description="props.entryDescription"
      :entry-filter="props.entryFilter"
      :intercept-file-open="props.interceptFileOpen"
      @created="showTab"
      @update:selected-entries="entries => emit('update:selectedEntries', entries)"
      @update:selected-details="entries => emit('update:selectedDetails', entries)"
      @update:current-dir-entry="entry => emit('update:currentDirEntry', entry)"
      @open-entry="entry => emit('openEntry', entry)"
    />

    <FileBrowserToolbar
      v-if="fb && !hideToolbar"
      :key="frameKey"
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
      @open-address-editor="fb.openAddressBarEditor('path')"
      @create-new-directory="fb.openNewItemDialog('directory')"
      @create-new-file="fb.openNewItemDialog('file')"
      @open-filter="fb.focusFilter"
    />
    <FileBrowserFilterBar
      v-if="fb?.isFilterOpen.value"
      :key="fb.tabId"
      v-model:filter-query="fb.filterQuery.value"
      v-model:include-subfolders="fb.includeSubfolders.value"
      v-model:search-this-pc="fb.searchThisPc.value"
      :can-include-subfolders="!isDriveListVirtualPath(fb.currentPath.value)"
      :focus-input="fb.shouldFocusFilterInput.value"
      :select-on-focus="userSettingsStore.userSettings.navigator.rememberLastSearch"
      :folder-name="getPathDisplayName(fb.currentPath.value) || fb.currentPath.value"
      @close="fb.closeFilter"
      @focus-list="focusSelectedEntry"
      @filter-input-focused="fb.clearFilterInputFocusRequest"
    />
    <FileBrowserContent
      v-if="fb"
      :key="frameKey"
      :view-mode="fb.viewMode.value"
      :set-scroll-viewport-ref="setScrollViewportRef"
      @wheel="fb.handleContentWheel"
    />

    <div
      v-if="fb"
      :key="fb.tabId"
      class="file-browser__tab"
    >
      <AddressBarEditorDialog
        :ref="fb.addressBarEditorRef"
        :current-path="fb.pathInput.value"
        :current-dir-contents="fb.dirContents.value"
        @open-directory="fb.navigateToPath"
        @open-file="fb.openFile"
        @reveal="fb.revealAddressBarEntry"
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
        :folder-entries="fb.batchRenameFolderEntries.value"
        :fold-case="fb.batchRenameFoldsCase.value"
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
          v-if="fb.isCrossPaneTarget.value"
          class="cross-pane-drop-overlay"
        />
      </Transition>

      <FileBrowserInboundDragOverlay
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
        :open="fb.permanentDeleteConfirm.isOpen.value"
        :entries="fb.permanentDeleteConfirm.pendingEntries.value"
        @update:open="fb.permanentDeleteConfirm.handleOpenChange"
        @confirm="fb.permanentDeleteConfirm.handleConfirm"
      />

      <ArchiveOptionsDialog
        :open="fb.showArchiveOptions.value"
        :needs-password="fb.archiveNeedsPassword.value"
        :needs-encoding="fb.archiveNeedsEncoding.value"
        :detected-encoding="fb.archiveDetectedEncoding.value"
        @update:open="(open: boolean) => { if (!open) fb!.onArchiveOptionsCancelled() }"
        @confirm="fb.onArchiveOptionsConfirmed"
      />
    </div>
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

/* Only groups what is built anew for every tab; its parts lie directly in the file browser */
.file-browser__tab {
  display: contents;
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
