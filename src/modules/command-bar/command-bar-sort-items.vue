<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { LayersIcon } from '@lucide/vue';
import {
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
} from '@/components/ui/dropdown-menu';
import {
  ContextMenuRadioGroup,
  ContextMenuRadioItem,
  ContextMenuSeparator,
} from '@/components/ui/context-menu';
import { useNavigatorFolderViewOptions } from '@/modules/navigator/composables/use-navigator-folder-view-options';
import {
  getFileBrowserListColumnLabel,
  getNavigatorSortColumnChangePatch,
  getNavigatorSortSettingsForLayout,
  getResolvedNavigatorSortColumn,
  isListSortColumn,
} from '@/modules/navigator/components/file-browser/utils/file-browser-sort-columns';
import { getViewModeLayout } from '@/modules/navigator/components/file-browser/utils/file-browser-view-modes';
import { isNavigatorFolderOrder, NAVIGATOR_FOLDER_ORDERS, type ListSortColumn } from '@/types/user-settings';

const props = defineProps<{
  path: string;
  isContextMenu?: boolean;
}>();

const menu = computed(() => (props.isContextMenu
  ? {
      group: ContextMenuRadioGroup,
      item: ContextMenuRadioItem,
      separator: ContextMenuSeparator,
    }
  : {
      group: DropdownMenuRadioGroup,
      item: DropdownMenuRadioItem,
      separator: DropdownMenuSeparator,
    }));

// The dropdown stays open while options are changed; the context menu closes like the Explorer's.
function keepMenuOpen(event: Event) {
  if (!props.isContextMenu) {
    event.preventDefault();
  }
}

const SORT_COLUMNS: ListSortColumn[] = ['name', 'modified', 'kind', 'size', 'created'];

const { t } = useI18n();
const {
  applied,
  groupingOptions,
  persistFolderPatch,
  setGrouping,
} = useNavigatorFolderViewOptions(() => props.path);

const layout = computed(() => getViewModeLayout(applied.value.viewMode));
const sortColumn = computed(() => getResolvedNavigatorSortColumn(applied.value, layout.value) ?? 'name');
const sortDirection = computed(() => getNavigatorSortSettingsForLayout(applied.value, layout.value).direction);

async function setSortColumn(value: unknown) {
  if (typeof value !== 'string' || !isListSortColumn(value)) {
    return;
  }

  await persistFolderPatch(getNavigatorSortColumnChangePatch(applied.value, layout.value, value));
}

async function setSortDirection(value: unknown) {
  if (value !== 'asc' && value !== 'desc') {
    return;
  }

  await persistFolderPatch(
    layout.value === 'grid' ? { gridSortDirection: value } : { listSortDirection: value },
  );
}

async function setFolderOrder(value: unknown) {
  if (isNavigatorFolderOrder(value)) {
    await persistFolderPatch({ folderOrder: value });
  }
}
</script>

<template>
  <component
    :is="menu.group"
    :model-value="sortColumn"
    @update:model-value="setSortColumn"
  >
    <component
      :is="menu.item"
      v-for="column in SORT_COLUMNS"
      :key="column"
      :value="column"
      @select="keepMenuOpen"
    >
      {{ getFileBrowserListColumnLabel(t, column) }}
    </component>
  </component>
  <component
    :is="menu.separator"
  />
  <component
    :is="menu.group"
    :model-value="sortDirection"
    @update:model-value="setSortDirection"
  >
    <component
      :is="menu.item"
      value="asc"
      @select="keepMenuOpen"
    >
      {{ t('settings.navigator.sortAscending') }}
    </component>
    <component
      :is="menu.item"
      value="desc"
      @select="keepMenuOpen"
    >
      {{ t('settings.navigator.sortDescending') }}
    </component>
  </component>
  <component
    :is="menu.separator"
  />
  <component
    :is="menu.group"
    :model-value="applied.folderOrder"
    @update:model-value="setFolderOrder"
  >
    <component
      :is="menu.item"
      v-for="folderOrder in NAVIGATOR_FOLDER_ORDERS"
      :key="folderOrder"
      :value="folderOrder"
      @select="keepMenuOpen"
    >
      {{ t(`settings.navigator.folderOrders.${folderOrder}`) }}
    </component>
  </component>
  <template v-if="!isContextMenu">
    <DropdownMenuSeparator />
    <DropdownMenuSub>
      <DropdownMenuSubTrigger>
        <LayersIcon class="vela-icon" />
        {{ t('settings.navigator.grouping') }}
      </DropdownMenuSubTrigger>
      <DropdownMenuSubContent>
        <DropdownMenuRadioGroup
          :model-value="applied.grouping"
          @update:model-value="setGrouping"
        >
          <DropdownMenuRadioItem
            v-for="option in groupingOptions"
            :key="option.value"
            :value="option.value"
            @select.prevent
          >
            {{ option.label }}
          </DropdownMenuRadioItem>
        </DropdownMenuRadioGroup>
      </DropdownMenuSubContent>
    </DropdownMenuSub>
  </template>
</template>
