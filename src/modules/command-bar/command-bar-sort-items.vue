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

/** The sort column and direction of a folder, shown in the Sort menu and the More menu. */
const props = defineProps<{
  path: string;
}>();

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
  <DropdownMenuRadioGroup
    :model-value="sortColumn"
    @update:model-value="setSortColumn"
  >
    <DropdownMenuRadioItem
      v-for="column in SORT_COLUMNS"
      :key="column"
      :value="column"
      @select.prevent
    >
      {{ getFileBrowserListColumnLabel(t, column) }}
    </DropdownMenuRadioItem>
  </DropdownMenuRadioGroup>
  <DropdownMenuSeparator />
  <DropdownMenuRadioGroup
    :model-value="sortDirection"
    @update:model-value="setSortDirection"
  >
    <DropdownMenuRadioItem
      value="asc"
      @select.prevent
    >
      {{ t('settings.navigator.sortAscending') }}
    </DropdownMenuRadioItem>
    <DropdownMenuRadioItem
      value="desc"
      @select.prevent
    >
      {{ t('settings.navigator.sortDescending') }}
    </DropdownMenuRadioItem>
  </DropdownMenuRadioGroup>
</template>
