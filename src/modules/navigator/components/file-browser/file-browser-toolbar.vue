<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { getPathDisplayName } from '@/utils/normalize-path';
import FileBrowserToolbarAddressBar from './file-browser-toolbar-address-bar.vue';
import FileBrowserToolbarNavButtons from './file-browser-toolbar-nav-buttons.vue';
import FileBrowserToolbarFilter from './file-browser-toolbar-filter.vue';
import FileBrowserToolbarCreateButton from './file-browser-toolbar-create-button.vue';
import FileBrowserPaneOptionsMenu from './file-browser-pane-options-menu.vue';

withDefaults(defineProps<{
  pathInput: string;
  filterQuery: string;
  canGoBack: boolean;
  canGoForward: boolean;
  canGoUp: boolean;
  isLoading: boolean;
  isFilterOpen: boolean;
  focusFilterInput: boolean;
  isSplitView?: boolean;
  folderActionsPath?: string;
}>(), {
  isSplitView: false,
  folderActionsPath: undefined,
});

const emit = defineEmits<{
  (event: 'update:pathInput', value: string): void;
  (event: 'update:filterQuery', value: string): void;
  (event: 'update:isFilterOpen', value: boolean): void;
  (event: 'goBack'): void;
  (event: 'goForward'): void;
  (event: 'goUp'): void;
  (event: 'goHome'): void;
  (event: 'refresh'): void;
  (event: 'submitPath'): void;
  (event: 'navigateTo', path: string): void;
  (event: 'openFile', path: string): void;
  (event: 'openAddressEditor'): void;
  (event: 'createNewDirectory'): void;
  (event: 'createNewFile'): void;
  (event: 'filterInputFocused'): void;
}>();

function handleAddressBarNavigate(path: string) {
  emit('update:pathInput', path);
  emit('navigateTo', path);
}
</script>

<template>
  <div class="file-browser-toolbar">
    <div
      class="file-browser-toolbar__layout"
      :class="{ 'file-browser-toolbar__layout--split-view': isSplitView }"
    >
      <FileBrowserToolbarNavButtons
        :can-go-back="canGoBack"
        :can-go-forward="canGoForward"
        :can-go-up="canGoUp"
        :is-loading="isLoading"
        @go-back="emit('goBack')"
        @go-forward="emit('goForward')"
        @go-up="emit('goUp')"
        @go-home="emit('goHome')"
        @refresh="emit('refresh')"
        @create-new-directory="emit('createNewDirectory')"
        @create-new-file="emit('createNewFile')"
      />

      <FileBrowserToolbarAddressBar
        class="file-browser-toolbar__address-bar"
        :current-path="pathInput"
        @navigate="handleAddressBarNavigate"
        @open-file="emit('openFile', $event)"
        @edit="emit('openAddressEditor')"
      />

      <div class="file-browser-toolbar__actions">
        <!-- Windows without the command bar (the file dialog) keep New and the view options here -->
        <FileBrowserToolbarCreateButton
          v-if="folderActionsPath !== undefined"
          @create-new-directory="emit('createNewDirectory')"
          @create-new-file="emit('createNewFile')"
        />
        <FileBrowserToolbarFilter
          :filter-query="filterQuery"
          :is-filter-open="isFilterOpen"
          :focus-input="focusFilterInput"
          :folder-name="getPathDisplayName(pathInput) || pathInput"
          @update:filter-query="emit('update:filterQuery', $event)"
          @update:is-filter-open="emit('update:isFilterOpen', $event)"
          @filter-input-focused="emit('filterInputFocused')"
        />
        <FileBrowserPaneOptionsMenu
          v-if="folderActionsPath !== undefined"
          :path="folderActionsPath"
        />
      </div>
    </div>
  </div>
</template>

<style scoped>
.file-browser-toolbar {
  position: relative;
  z-index: 10;
  container-type: inline-size;
}

.file-browser-toolbar__layout {
  display: flex;
  height: var(--vela-navrow);
  align-items: center;
  padding: 0 var(--vela-space-3);
  gap: var(--vela-space-2);
}

.file-browser-toolbar__address-bar {
  min-width: var(--vela-toolbar-address-min);
  flex: 1 1 0;
  margin-inline-start: var(--vela-space-2);
}

.file-browser-toolbar__actions {
  display: flex;
  min-width: var(--vela-toolbar-actions-min);
  flex: 0 1 var(--vela-toolbar-actions-width);
  align-items: center;
  margin-inline-start: var(--vela-space-2);
}

@container (width < 300px) {
  .file-browser-toolbar__layout {
    height: auto;
    min-height: var(--vela-navrow);
    flex-wrap: wrap;
    gap: var(--vela-space-2);
  }

  .file-browser-toolbar__address-bar {
    flex-basis: 100%;
    order: 2;
  }

  .file-browser-toolbar__actions {
    margin-inline-start: auto;
  }
}
</style>
