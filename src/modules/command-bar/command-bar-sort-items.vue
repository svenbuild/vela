<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import {
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
} from '@/components/ui/dropdown-menu';
import {
  ContextMenuRadioGroup,
  ContextMenuRadioItem,
  ContextMenuSeparator,
} from '@/components/ui/context-menu';
import { useNavigatorFolderSettings } from '@/modules/navigator/composables/use-navigator-folder-settings';
import { persistNavigatorOptions } from '@/modules/navigator/utils/persist-navigator-folder-settings';
import {
  getFileBrowserListColumnLabel,
  getNavigatorSortColumnChangePatch,
  getNavigatorSortSettingsForLayout,
  getResolvedNavigatorSortColumn,
  isListSortColumn,
} from '@/modules/navigator/components/file-browser/utils/file-browser-sort-columns';
import type { ListSortColumn, ListSortDirection } from '@/types/user-settings';

/** The sort column and direction of a folder, shown in the Sort menu, the More menu and the folder context menu. */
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
const { applied } = useNavigatorFolderSettings(() => props.path);

const sortColumn = computed(() => getResolvedNavigatorSortColumn(applied.value, applied.value.layout) ?? 'name');
const sortDirection = computed(() => getNavigatorSortSettingsForLayout(applied.value, applied.value.layout).direction);

async function setSortColumn(value: unknown) {
  if (typeof value !== 'string' || !isListSortColumn(value)) {
    return;
  }

  await persistNavigatorOptions(
    { folder: props.path },
    getNavigatorSortColumnChangePatch(applied.value, applied.value.layout, value),
  );
}

async function setSortDirection(value: unknown) {
  if (value !== 'asc' && value !== 'desc') {
    return;
  }

  const direction: ListSortDirection = value;
  await persistNavigatorOptions(
    { folder: props.path },
    applied.value.layout === 'grid' ? { gridSortDirection: direction } : { listSortDirection: direction },
  );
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
</template>
