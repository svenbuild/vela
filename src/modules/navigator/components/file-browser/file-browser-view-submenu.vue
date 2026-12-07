<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import { useI18n } from 'vue-i18n';
import {
  ArrowUpDownIcon,
  LayersIcon,
  LayoutListIcon,
  RefreshCwIcon,
} from '@lucide/vue';
import {
  ContextMenuItem,
  ContextMenuRadioGroup,
  ContextMenuRadioItem,
  ContextMenuSub,
  ContextMenuSubContent,
  ContextMenuSubTrigger,
} from '@/components/ui/context-menu';
import CommandBarSortItems from '@/modules/command-bar/command-bar-sort-items.vue';
import { useNavigatorFolderViewOptions } from '@/modules/navigator/composables/use-navigator-folder-view-options';

/** View, Sort by, Group by and Refresh of the folder, for the context menu of the empty space. */
const props = defineProps<{
  path: string;
}>();

const emit = defineEmits<{
  refresh: [];
}>();

const { t } = useI18n();
const { applied, groupingOptions, setGrouping, setLayout } = useNavigatorFolderViewOptions(() => props.path);
</script>

<template>
  <ContextMenuSub>
    <ContextMenuSubTrigger>
      <LayoutListIcon :size="16" />
      <span>{{ t('vela.commandBar.view') }}</span>
    </ContextMenuSubTrigger>
    <ContextMenuSubContent>
      <ContextMenuRadioGroup
        :model-value="applied.layout"
        @update:model-value="setLayout"
      >
        <ContextMenuRadioItem
          value="list"
        >
          {{ t('list') }}
        </ContextMenuRadioItem>
        <ContextMenuRadioItem
          value="grid"
        >
          {{ t('grid') }}
        </ContextMenuRadioItem>
      </ContextMenuRadioGroup>
    </ContextMenuSubContent>
  </ContextMenuSub>
  <ContextMenuSub>
    <ContextMenuSubTrigger>
      <ArrowUpDownIcon :size="16" />
      <span>{{ t('settings.navigator.sortBy') }}</span>
    </ContextMenuSubTrigger>
    <ContextMenuSubContent>
      <CommandBarSortItems
        :path="path"
        is-context-menu
      />
    </ContextMenuSubContent>
  </ContextMenuSub>
  <ContextMenuSub>
    <ContextMenuSubTrigger>
      <LayersIcon :size="16" />
      <span>{{ t('settings.navigator.grouping') }}</span>
    </ContextMenuSubTrigger>
    <ContextMenuSubContent>
      <ContextMenuRadioGroup
        :model-value="applied.grouping"
        @update:model-value="setGrouping"
      >
        <ContextMenuRadioItem
          v-for="option in groupingOptions"
          :key="option.value"
          :value="option.value"
        >
          {{ option.label }}
        </ContextMenuRadioItem>
      </ContextMenuRadioGroup>
    </ContextMenuSubContent>
  </ContextMenuSub>
  <ContextMenuItem @select="emit('refresh')">
    <RefreshCwIcon :size="16" />
    <span>{{ t('fileBrowser.refresh') }}</span>
  </ContextMenuItem>
</template>
