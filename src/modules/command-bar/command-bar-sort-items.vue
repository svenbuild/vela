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
import { useNavigatorFolderSettings } from '@/modules/navigator/composables/use-navigator-folder-settings';
import { persistNavigatorOptions } from '@/modules/navigator/utils/persist-navigator-folder-settings';
import {
  getFileBrowserListColumnLabel,
  getNavigatorSortColumnChangePatch,
  getNavigatorSortSettingsForLayout,
  getResolvedNavigatorSortColumn,
  isListSortColumn,
} from '@/modules/navigator/components/file-browser/utils/file-browser-sort-columns';
import { getViewModeLayout } from '@/modules/navigator/components/file-browser/utils/file-browser-view-modes';
import { NAVIGATOR_GROUPING_OPTIONS } from '@/modules/navigator/utils/navigator-grouping-options';
import {
  isNavigatorGrouping,
  type ListSortColumn,
  type ListSortDirection,
} from '@/types/user-settings';

/** The sort column, direction and grouping of a folder, shown in the Sort menu and the More menu. */
const props = defineProps<{
  path: string;
}>();

const SORT_COLUMNS: ListSortColumn[] = ['name', 'modified', 'kind', 'size', 'created'];

const { t } = useI18n();
const { applied } = useNavigatorFolderSettings(() => props.path);

const layout = computed(() => getViewModeLayout(applied.value.viewMode));
const sortColumn = computed(() => getResolvedNavigatorSortColumn(applied.value, layout.value) ?? 'name');
const sortDirection = computed(() => getNavigatorSortSettingsForLayout(applied.value, layout.value).direction);

async function setSortColumn(value: unknown) {
  if (typeof value !== 'string' || !isListSortColumn(value)) {
    return;
  }

  await persistNavigatorOptions(
    { folder: props.path },
    getNavigatorSortColumnChangePatch(applied.value, layout.value, value),
  );
}

async function setSortDirection(value: unknown) {
  if (value !== 'asc' && value !== 'desc') {
    return;
  }

  const direction: ListSortDirection = value;
  await persistNavigatorOptions(
    { folder: props.path },
    layout.value === 'grid' ? { gridSortDirection: direction } : { listSortDirection: direction },
  );
}

async function setGrouping(value: unknown) {
  if (!isNavigatorGrouping(value)) {
    return;
  }

  await persistNavigatorOptions({ folder: props.path }, { grouping: value });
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
          v-for="option in NAVIGATOR_GROUPING_OPTIONS"
          :key="option.value"
          :value="option.value"
          @select.prevent
        >
          {{ t(option.labelKey) }}
        </DropdownMenuRadioItem>
      </DropdownMenuRadioGroup>
    </DropdownMenuSubContent>
  </DropdownMenuSub>
</template>
