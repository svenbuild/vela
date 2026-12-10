<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import FileBrowserToolbarAddressBar from './file-browser-toolbar-address-bar.vue';
import FileBrowserToolbarNavButtons from './file-browser-toolbar-nav-buttons.vue';
import FileBrowserToolbarFilter from './file-browser-toolbar-filter.vue';
import FileBrowserToolbarCreateButton from './file-browser-toolbar-create-button.vue';
import FileBrowserPaneOptionsMenu from './file-browser-pane-options-menu.vue';

withDefaults(defineProps<{
  pathInput: string;
  canGoBack: boolean;
  canGoForward: boolean;
  canGoUp: boolean;
  isLoading: boolean;
  isSearching?: boolean;
  isFilterOpen: boolean;
  isSplitView?: boolean;
  folderActionsPath?: string;
}>(), {
  isSplitView: false,
  isSearching: false,
  folderActionsPath: undefined,
});

const emit = defineEmits<{
  (event: 'update:pathInput', value: string): void;
  (event: 'openFilter'): void;
  (event: 'goBack'): void;
  (event: 'goForward'): void;
  (event: 'goUp'): void;
  (event: 'goHome'): void;
  (event: 'refresh'): void;
  (event: 'stopSearch'): void;
  (event: 'submitPath'): void;
  (event: 'navigateTo', path: string): void;
  (event: 'openFile', path: string): void;
  (event: 'openAddressEditor'): void;
  (event: 'createNewDirectory'): void;
  (event: 'createNewFile'): void;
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
        :is-searching="isSearching"
        @go-back="emit('goBack')"
        @go-forward="emit('goForward')"
        @go-up="emit('goUp')"
        @go-home="emit('goHome')"
        @refresh="emit('refresh')"
        @stop-search="emit('stopSearch')"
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
          :is-filter-open="isFilterOpen"
          @open-filter="emit('openFilter')"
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
  flex: 0 0 auto;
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
