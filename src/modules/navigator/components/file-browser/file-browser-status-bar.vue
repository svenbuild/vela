<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed, ref, watch, nextTick } from 'vue';
import { useI18n } from 'vue-i18n';
import {
  EyeIcon,
  CheckCheckIcon,
  XIcon,
  MenuIcon,
  EllipsisVerticalIcon,
} from '@lucide/vue';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { ScrollArea } from '@/components/ui/scroll-area';
import { useDirSizesStore } from '@/stores/runtime/dir-sizes';
import {
  Popover,
  PopoverContent,
} from '@/components/ui/popover';
import { PopoverAnchor } from 'reka-ui';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import type { DirContents, DirEntry } from '@/types/dir-entry';
import type { ContextMenuAction } from './types';
import FileBrowserActionsMenu from './file-browser-actions-menu.vue';
import FileBrowserTypeaheadHint from './file-browser-typeahead-hint.vue';
import { useFileBrowserContext } from './composables/use-file-browser-context';
import { formatBytes } from './utils';
import type { LinkCreationKind } from '@/utils/link-operations';
import type { FolderSearchState } from './composables/use-folder-search';

const MAX_VISIBLE_ITEMS = 100;

const props = withDefaults(defineProps<{
  dirContents: DirContents | null;
  filteredCount: number;
  selectedCount?: number;
  selectedEntries?: DirEntry[];
  isSplitView?: boolean;
  isActivePane?: boolean;
  typeaheadQuery?: string;
  typeaheadMiss?: boolean;
  /** Set while the filter shows subfolder results. */
  folderSearch?: {
    state: FolderSearchState;
    scanned: number;
  };
}>(), {
  selectedCount: undefined,
  selectedEntries: undefined,
  isSplitView: false,
  isActivePane: false,
  typeaheadQuery: '',
  typeaheadMiss: false,
  folderSearch: undefined,
});

const emit = defineEmits<{
  selectAll: [];
  deselectAll: [];
  removeFromSelection: [entry: DirEntry];
  loadMoreResults: [];
}>();

const { t } = useI18n();
const ctx = useFileBrowserContext();

const dirSizesStore = useDirSizesStore();

const showItemsPopoverOpen = ref(false);

// Why the open archive cannot be changed (RAR, inside another archive, encrypted).
const archiveReadOnlyText = computed(() => {
  const reason = props.dirContents?.archive?.read_only;
  return reason ? t(`fileBrowser.archive.readOnly.${reason}`) : null;
});
const itemsFilterQuery = ref('');
const selectedItemsMenuOpen = ref(false);
const collapsedActionsMenuOpen = ref(false);

const totalCount = computed(() => props.dirContents?.entries.length ?? 0);

const isFiltered = computed(() => props.filteredCount !== totalCount.value);
const hiddenCount = computed(() => Math.max(totalCount.value - props.filteredCount, 0));
const hasSelection = computed(() => (props.selectedCount ?? 0) > 0);

const selectedEntriesArray = computed(() => props.selectedEntries ?? []);

const selectionStats = computed(() => {
  const entries = selectedEntriesArray.value;
  if (entries.length === 0) return null;

  let totalSize = 0;
  let fileCount = 0;
  let dirCount = 0;
  let hasUnknownSize = false;

  for (const entry of entries) {
    if (entry.is_file) {
      fileCount++;
      totalSize += entry.size;
    }
    else if (entry.is_dir) {
      dirCount++;
      const dirSizeInfo = dirSizesStore.getSize(entry.path);

      if (dirSizeInfo && dirSizeInfo.status === 'Complete') {
        totalSize += dirSizeInfo.size;
      }
      else {
        hasUnknownSize = true;
      }
    }
  }

  return {
    totalSize,
    fileCount,
    dirCount,
    hasUnknownSize,
  };
});

const selectionSizeDisplay = computed(() => {
  if (!selectionStats.value) return null;

  const { totalSize, fileCount, dirCount, hasUnknownSize } = selectionStats.value;

  const parts = [];

  if (fileCount > 0) {
    parts.push(t('fileBrowser.fileCount', { count: fileCount }));
  }

  if (dirCount > 0) {
    parts.push(t('fileBrowser.directoryCount', { count: dirCount }));
  }

  const countStr = parts.join(', ');

  const sizeStr = hasUnknownSize ? null : formatBytes(totalSize);

  return {
    sizeStr,
    countStr,
  };
});

const filteredSelectedEntries = computed(() => {
  if (!itemsFilterQuery.value) {
    return selectedEntriesArray.value;
  }

  const query = itemsFilterQuery.value.toLowerCase();
  return selectedEntriesArray.value.filter(entry =>
    entry.name.toLowerCase().includes(query)
    || entry.path.toLowerCase().includes(query),
  );
});

const displayedEntries = computed(() => {
  return filteredSelectedEntries.value.slice(0, MAX_VISIBLE_ITEMS);
});

const showItemsHeader = computed(() => {
  const total = selectedEntriesArray.value.length;
  const matched = filteredSelectedEntries.value.length;
  const displayed = Math.min(matched, MAX_VISIBLE_ITEMS);

  if (itemsFilterQuery.value) {
    return t('fileBrowser.matchedNOfItems', {
      matched,
      total,
    });
  }

  if (total > MAX_VISIBLE_ITEMS) {
    const hidden = Math.max(total - displayed, 0);

    return t('fileBrowser.showingNOfItems', {
      hidden,
      total,
    });
  }

  return null;
});

watch(showItemsPopoverOpen, (isOpen) => {
  if (!isOpen) {
    itemsFilterQuery.value = '';
  }
});

watch(() => props.selectedEntries?.length, (length) => {
  if (length === 0) {
    showItemsPopoverOpen.value = false;
  }
});

function removeItem(entry: DirEntry) {
  emit('removeFromSelection', entry);
}

function openCollapsedPopover() {
  nextTick(() => {
    setTimeout(() => {
      showItemsPopoverOpen.value = true;
    }, 200);
  });
}

function applyContextMenuState() {
  const entries = selectedEntriesArray.value;
  ctx.contextMenu.value = {
    targetEntry: entries[0] ?? null,
    selectedEntries: [...entries],
  };
}

function closeActionMenus() {
  selectedItemsMenuOpen.value = false;
  collapsedActionsMenuOpen.value = false;
}

function handleAction(action: ContextMenuAction) {
  closeActionMenus();
  applyContextMenuState();

  if (action === 'create-file' || action === 'create-directory') {
    const targetPaths = selectedEntriesArray.value
      .filter(entry => entry.is_dir)
      .map(entry => entry.path);
    ctx.openNewItemDialog(action === 'create-file' ? 'file' : 'directory', targetPaths);
    return;
  }

  ctx.onContextMenuAction(action);
}

function handleOpenCustomDialog() {
  closeActionMenus();
  applyContextMenuState();
  ctx.openOpenWithDialog(ctx.contextMenu.value.selectedEntries);
}

async function handleCreateLink(linkKind: LinkCreationKind) {
  closeActionMenus();
  applyContextMenuState();
  await ctx.createLinksForEntries(ctx.contextMenu.value.selectedEntries, linkKind, ctx.currentPath.value);
}
</script>

<template>
  <div
    class="file-browser-status-bar"
    :class="{ 'file-browser-status-bar--searching': folderSearch }"
  >
    <div class="file-browser-status-bar__main">
      <span
        v-if="folderSearch"
        class="file-browser-status-bar__search"
      >
        <span>
          {{ folderSearch.state === 'paused'
            ? t('fileBrowser.folderSearch.moreResults', { count: filteredCount })
            : t('fileBrowser.folderSearch.results', { count: filteredCount }) }}
        </span>
        <span
          v-if="folderSearch.state === 'searching'"
          class="file-browser-status-bar__search-progress"
        >
          <span class="file-browser-status-bar__separator">·</span>
          {{ t('fileBrowser.folderSearch.searching', { count: folderSearch.scanned.toLocaleString() }) }}
        </span>
        <span v-else-if="folderSearch.state === 'stopped'">
          <span class="file-browser-status-bar__separator">·</span>
          {{ t('fileBrowser.folderSearch.stopped') }}
        </span>
        <Button
          v-if="folderSearch.state === 'paused'"
          variant="ghost"
          size="sm"
          class="file-browser-status-bar__button"
          @click="emit('loadMoreResults')"
        >
          {{ t('fileBrowser.folderSearch.loadMore') }}
        </Button>
        <span
          v-if="hasSelection"
          class="file-browser-status-bar__separator"
        >·</span>
      </span>
      <template v-if="hasSelection">
        <span class="file-browser-status-bar__selected-count">
          <span>{{ t('fileBrowser.selectedItems', { count: selectedCount }) }}</span>
          <template v-if="selectionSizeDisplay">
            <span class="file-browser-status-bar__separator">·</span>
            <span class="file-browser-status-bar__size-info">
              <template v-if="selectionSizeDisplay.sizeStr">
                {{ selectionSizeDisplay.sizeStr }}
                <span
                  v-if="selectionSizeDisplay.countStr"
                  class="file-browser-status-bar__count-detail"
                >({{ selectionSizeDisplay.countStr }})</span>
              </template>
              <template v-else>
                {{ selectionSizeDisplay.countStr }}
              </template>
            </span>
          </template>
        </span>
        <Popover v-model:open="showItemsPopoverOpen">
          <PopoverAnchor as-child>
            <div class="file-browser-status-bar__actions">
              <div class="file-browser-status-bar__actions--expanded">
                <Button
                  variant="ghost"
                  size="sm"
                  class="file-browser-status-bar__button"
                  :title="t('showItems')"
                  @click="showItemsPopoverOpen = true"
                >
                  <EyeIcon :size="14" />
                  <span class="file-browser-status-bar__button-text">{{ t('showItems') }}</span>
                </Button>

                <Button
                  variant="ghost"
                  size="sm"
                  class="file-browser-status-bar__button"
                  :title="t('shortcuts.selectAllItemsInCurrentDirectory')"
                  @click="emit('selectAll')"
                >
                  <CheckCheckIcon :size="14" />
                  <span class="file-browser-status-bar__button-text">{{ t('fileBrowser.selectAll') }}</span>
                </Button>

                <Button
                  variant="ghost"
                  size="sm"
                  class="file-browser-status-bar__button"
                  :title="t('fileBrowser.deselectAll')"
                  @click="emit('deselectAll')"
                >
                  <XIcon :size="14" />
                  <span class="file-browser-status-bar__button-text">{{ t('fileBrowser.deselectAll') }}</span>
                </Button>

                <DropdownMenu v-model:open="selectedItemsMenuOpen">
                  <DropdownMenuTrigger as-child>
                    <Button
                      variant="ghost"
                      size="sm"
                      class="file-browser-status-bar__button"
                      :title="t('menu')"
                    >
                      <MenuIcon :size="14" />
                      <span class="file-browser-status-bar__button-text">{{ t('menu') }}</span>
                    </Button>
                  </DropdownMenuTrigger>
                  <DropdownMenuContent
                    align="end"
                    side="top"
                    class="file-browser-status-bar__menu"
                  >
                    <FileBrowserActionsMenu
                      :selected-entries="selectedEntriesArray"
                      :menu-item-component="DropdownMenuItem"
                      :menu-separator-component="DropdownMenuSeparator"
                      @action="handleAction"
                      @create-link="handleCreateLink"
                      @open-custom-dialog="handleOpenCustomDialog"
                    />
                  </DropdownMenuContent>
                </DropdownMenu>
              </div>

              <div class="file-browser-status-bar__actions--collapsed">
                <DropdownMenu v-model:open="collapsedActionsMenuOpen">
                  <DropdownMenuTrigger as-child>
                    <Button
                      variant="ghost"
                      size="sm"
                      class="file-browser-status-bar__button"
                      :title="t('actions')"
                    >
                      <EllipsisVerticalIcon :size="16" />
                    </Button>
                  </DropdownMenuTrigger>
                  <DropdownMenuContent
                    align="end"
                    side="top"
                    class="file-browser-status-bar__dropdown"
                  >
                    <DropdownMenuItem @click="openCollapsedPopover">
                      <EyeIcon :size="14" />
                      {{ t('showItems') }}
                    </DropdownMenuItem>
                    <DropdownMenuItem @click="emit('selectAll')">
                      <CheckCheckIcon :size="14" />
                      {{ t('fileBrowser.selectAll') }}
                    </DropdownMenuItem>
                    <DropdownMenuItem @click="emit('deselectAll')">
                      <XIcon :size="14" />
                      {{ t('fileBrowser.deselectAll') }}
                    </DropdownMenuItem>
                    <DropdownMenuSeparator />
                    <FileBrowserActionsMenu
                      :selected-entries="selectedEntriesArray"
                      :menu-item-component="DropdownMenuItem"
                      :menu-separator-component="DropdownMenuSeparator"
                      @action="handleAction"
                      @create-link="handleCreateLink"
                      @open-custom-dialog="handleOpenCustomDialog"
                    />
                  </DropdownMenuContent>
                </DropdownMenu>
              </div>
            </div>
          </PopoverAnchor>
          <PopoverContent
            align="start"
            side="top"
            class="file-browser-status-bar__popover"
          >
            <div class="file-browser-status-bar__popover-content">
              <div class="file-browser-status-bar__filter-wrapper">
                <Input
                  v-model="itemsFilterQuery"
                  :placeholder="t('filter.filter')"
                  class="file-browser-status-bar__filter-input"
                />
              </div>
              <div
                v-if="showItemsHeader"
                class="file-browser-status-bar__items-header"
              >
                {{ showItemsHeader }}
              </div>
              <ScrollArea class="file-browser-status-bar__scroll-area">
                <div class="file-browser-status-bar__items-list">
                  <div
                    v-for="entry in displayedEntries"
                    :key="entry.path"
                    class="file-browser-status-bar__item"
                  >
                    <div class="file-browser-status-bar__item-info">
                      <span class="file-browser-status-bar__item-name">{{ entry.name }}</span>
                      <span class="file-browser-status-bar__item-path">{{ entry.path }}</span>
                    </div>
                    <Button
                      variant="ghost"
                      size="icon"
                      class="file-browser-status-bar__item-remove"
                      :title="t('fileBrowser.removeFromSelection')"
                      @click="removeItem(entry)"
                    >
                      <XIcon :size="18" />
                    </Button>
                  </div>
                  <div
                    v-if="displayedEntries.length === 0"
                    class="file-browser-status-bar__no-items"
                  >
                    {{ t('fileBrowser.noMatchingItems') }}
                  </div>
                </div>
              </ScrollArea>
            </div>
          </PopoverContent>
        </Popover>
      </template>
      <template v-else-if="!folderSearch">
        <span v-if="isFiltered">
          {{ t('fileBrowser.showingFiltered', { hidden: hiddenCount, total: totalCount }) }}
        </span>
        <span v-else>
          {{ t('fileBrowser.itemsTotal', { count: totalCount }) }}
        </span>
      </template>
      <FileBrowserTypeaheadHint
        v-if="typeaheadQuery"
        :query="typeaheadQuery"
        :miss="typeaheadMiss"
      />
      <span
        v-if="archiveReadOnlyText"
        class="file-browser-status-bar__read-only"
      >
        {{ archiveReadOnlyText }}
      </span>
    </div>
  </div>
</template>

<style scoped>
.file-browser-status-bar {
  display: flex;
  height: var(--vela-statusbar);
  flex-shrink: 0;
  align-items: center;
  padding: 0 var(--vela-space-6);
  color: var(--vela-grey);
  container-type: inline-size;
  font: var(--vela-label)/1 var(--vela-font-mono);
  gap: var(--vela-space-4);
  letter-spacing: var(--vela-label-track);
  text-transform: uppercase;
  white-space: nowrap;
}

.file-browser-status-bar__main {
  display: flex;
  min-width: 0;
  flex: 1;
  align-items: center;
  justify-content: space-between;
  gap: var(--vela-space-4);
}

.file-browser-status-bar__selected-count {
  display: flex;
  overflow: hidden;
  min-width: 0;
  align-items: center;
  gap: var(--vela-space-2);
}

.file-browser-status-bar__selected-count > * {
  flex-shrink: 0;
}

/* The size gives way first when the bar is narrow; the buttons always stay visible. */
.file-browser-status-bar__selected-count > .file-browser-status-bar__size-info {
  overflow: hidden;
  min-width: 0;
  flex-shrink: 1;
  text-overflow: ellipsis;
}

.file-browser-status-bar__search {
  display: flex;
  overflow: hidden;
  min-width: 0;
  align-items: center;
  gap: var(--vela-space-2);
}

.file-browser-status-bar__search > * {
  flex-shrink: 0;
}

/* "searching, 151,895 checked" gives way first when the bar is narrow. */
.file-browser-status-bar__search > .file-browser-status-bar__search-progress {
  overflow: hidden;
  min-width: 0;
  flex-shrink: 1;
  text-overflow: ellipsis;
}

.file-browser-status-bar__separator {
  color: var(--vela-grey);
}

.file-browser-status-bar__read-only {
  overflow: hidden;
  min-width: 0;
  text-overflow: ellipsis;
}

.file-browser-status-bar__size-info {
  font-weight: 400;
}

.file-browser-status-bar__count-detail {
  color: hsl(var(--muted-foreground));
  font-weight: 400;
}

.file-browser-status-bar__actions {
  display: flex;
  flex-shrink: 0;
  align-items: center;
  gap: var(--vela-space-2);
}

.file-browser-status-bar__actions--expanded {
  display: flex;
  align-items: center;
  gap: var(--vela-space-2);
}

.file-browser-status-bar__actions--collapsed {
  display: none;
}

.file-browser-status-bar__button {
  height: var(--vela-statusbtn);
  padding: 0 var(--vela-space-4);
  color: var(--vela-grey);
  font-size: var(--vela-label);
  gap: var(--vela-space-2);
}

.file-browser-status-bar__button-text {
  display: none;
}

@container (width >= 600px) {
  .file-browser-status-bar__button-text {
    display: inline;
  }
}

/* The search status needs the room: the actions keep only their icons (and their titles). */
.file-browser-status-bar--searching .file-browser-status-bar__actions .file-browser-status-bar__button-text {
  display: none;
}

@container (width < 480px) {
  .file-browser-status-bar__count-detail {
    display: none;
  }
}

@container (width < 400px) {
  .file-browser-status-bar__actions--expanded {
    display: none;
  }

  .file-browser-status-bar__actions--collapsed {
    display: flex;
  }
}

.file-browser-status-bar__dropdown {
  min-width: 180px;
}

.file-browser-status-bar__popover {
  width: 320px;
  padding: 0;
}

.file-browser-status-bar__popover-content {
  display: flex;
  flex-direction: column;
  gap: var(--vela-space-4);
}

.file-browser-status-bar__filter-input {
  width: 100%;
}

.file-browser-status-bar__items-header {
  padding: var(--vela-space-2) var(--vela-space-5);
  color: hsl(var(--muted-foreground));
  font-size: var(--vela-text-xs);
}

.file-browser-status-bar__scroll-area {
  height: 200px;
}

.file-browser-status-bar__scroll-area :deep(.vela-ui-scroll-area-scrollbar) {
  inset-inline-end: -6px;
}

.file-browser-status-bar__items-list {
  display: flex;
  flex-direction: column;
  margin: var(--vela-space-4);
  gap: var(--vela-space-1);
}

.file-browser-status-bar__item {
  display: flex;
  align-items: stretch;
  border-radius: var(--vela-space-2);
  gap: var(--vela-space-4);
}

.file-browser-status-bar__item:hover {
  background-color: hsl(var(--secondary));
}

.file-browser-status-bar__item-info {
  display: flex;
  overflow: hidden;
  min-width: 0;
  flex: 1;
  flex-direction: column;
  justify-content: center;
  padding: var(--vela-space-3) 0 var(--vela-space-3) var(--vela-space-4);
  gap: var(--vela-space-1);
}

.file-browser-status-bar__item-name {
  overflow: hidden;
  font-size: var(--vela-text-md);
  font-weight: 500;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.file-browser-status-bar__item-path {
  overflow: hidden;
  color: hsl(var(--muted-foreground));
  font-size: var(--vela-text-xs);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.file-browser-status-bar__item-remove {
  flex-shrink: 0;
  align-self: stretch;
}

.file-browser-status-bar__no-items {
  padding: var(--vela-space-6);
  color: hsl(var(--muted-foreground));
  font-size: var(--vela-text-sm);
  text-align: center;
}

.file-browser-status-bar__menu {
  min-width: 250px;
  max-width: 300px;
  padding: var(--vela-space-4);
}
</style>

<style>
.file-browser-status-bar__item .file-browser-status-bar__item-remove.vela-ui-button.vela-ui-button--size-icon {
  width: 36px;
  height: auto;
  min-height: 100%;
  border-radius: 0 var(--vela-space-2) var(--vela-space-2) 0;
}
</style>
