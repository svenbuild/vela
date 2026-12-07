<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import { computed, ref } from 'vue';
import { useI18n } from 'vue-i18n';
import { FolderCogIcon, RotateCcwIcon } from '@lucide/vue';
import { Button } from '@/components/ui/button';
import { Switch } from '@/components/ui/switch';
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs';
import {
  Select,
  SelectContent,
  SelectItem,
  SelectItemText,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select';
import { SettingsItem } from '@/modules/settings';
import DashboardConfirmDialog from '@/modules/dashboard/components/dashboard-confirm-dialog.vue';
import NavigatorLayoutSortControls from '@/modules/navigator/components/navigator-toolbar-actions/navigator-layout-sort-controls.vue';
import { getViewModeLayout, NAVIGATOR_VIEW_MODE_OPTIONS } from '@/modules/navigator/components/file-browser/utils/file-browser-view-modes';
import { NAVIGATOR_GROUPING_OPTIONS } from '@/modules/navigator/utils/navigator-grouping-options';
import {
  clearAllNavigatorFolderSettings,
  persistNavigatorOptions,
} from '@/modules/navigator/utils/persist-navigator-folder-settings';
import {
  createNavigatorFolderSettingsSnapshot,
  type NavigatorFolderSettingsPatch,
} from '@/modules/navigator/utils/resolve-navigator-folder-settings';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import {
  isNavigatorFolderOrder,
  isNavigatorGrouping,
  isNavigatorViewMode,
  NAVIGATOR_FOLDER_ORDERS,
} from '@/types/user-settings';
import AppearanceRow from './appearance-row.vue';

const { t } = useI18n();
const userSettingsStore = useUserSettingsStore();

// The global navigator settings are the view of every folder without its own settings.
const defaults = computed(() => createNavigatorFolderSettingsSnapshot(userSettingsStore.userSettings.navigator));
const sortLayout = computed(() => getViewModeLayout(defaults.value.viewMode) ?? 'list');
const folderCount = computed(() => Object.keys(userSettingsStore.userSettings.navigator.folderSettings ?? {}).length);
const isResetDialogOpen = ref(false);

function setDefaults(patch: NavigatorFolderSettingsPatch) {
  return persistNavigatorOptions('global', patch);
}

function setViewMode(value: unknown) {
  if (isNavigatorViewMode(value)) {
    return setDefaults({ viewMode: value });
  }
}

function setGrouping(value: unknown) {
  if (isNavigatorGrouping(value)) {
    return setDefaults({ grouping: value });
  }
}

function setFolderOrder(value: unknown) {
  if (isNavigatorFolderOrder(value)) {
    return setDefaults({ folderOrder: value });
  }
}
</script>

<template>
  <SettingsItem
    :title="t('settings.navigator.defaultFolderView')"
    :description="t('settings.navigator.defaultFolderViewDescription')"
    :icon="FolderCogIcon"
  >
    <template #nested>
      <AppearanceRow :label="t('settings.navigator.navigatorViewLayout')">
        <Select
          :model-value="defaults.viewMode"
          @update:model-value="setViewMode"
        >
          <SelectTrigger class="default-folder-view__select">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem
              v-for="option in NAVIGATOR_VIEW_MODE_OPTIONS"
              :key="option.value"
              :value="option.value"
            >
              <SelectItemText>{{ t(option.labelKey) }}</SelectItemText>
            </SelectItem>
          </SelectContent>
        </Select>
      </AppearanceRow>

      <AppearanceRow :label="t('settings.navigator.sortBy')">
        <NavigatorLayoutSortControls
          :sort-layout="sortLayout"
          :sort-source="defaults"
          @persist="setDefaults"
        />
      </AppearanceRow>

      <AppearanceRow :label="t('settings.navigator.folderOrder')">
        <Tabs
          :model-value="defaults.folderOrder"
          @update:model-value="setFolderOrder"
        >
          <TabsList>
            <TabsTrigger
              v-for="folderOrder in NAVIGATOR_FOLDER_ORDERS"
              :key="folderOrder"
              :value="folderOrder"
            >
              {{ t(`settings.navigator.folderOrders.${folderOrder}`) }}
            </TabsTrigger>
          </TabsList>
        </Tabs>
      </AppearanceRow>

      <AppearanceRow :label="t('settings.navigator.grouping')">
        <Select
          :model-value="defaults.grouping"
          @update:model-value="setGrouping"
        >
          <SelectTrigger class="default-folder-view__select">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem
              v-for="option in NAVIGATOR_GROUPING_OPTIONS"
              :key="option.value"
              :value="option.value"
            >
              <SelectItemText>{{ t(option.labelKey) }}</SelectItemText>
            </SelectItem>
          </SelectContent>
        </Select>
      </AppearanceRow>

      <AppearanceRow :label="t('filter.showHiddenItems')">
        <Switch
          :model-value="defaults.showHiddenFiles"
          @update:model-value="setDefaults({ showHiddenFiles: $event })"
        />
      </AppearanceRow>

      <AppearanceRow
        :label="t('settings.navigator.resetAllFolders')"
        :hint="t('settings.navigator.foldersWithOwnView', { count: folderCount })"
      >
        <Button
          variant="outline"
          size="sm"
          :disabled="folderCount === 0"
          @click="isResetDialogOpen = true"
        >
          <RotateCcwIcon class="vela-icon" />
          {{ t('reset') }}
        </Button>
      </AppearanceRow>

      <DashboardConfirmDialog
        v-model:open="isResetDialogOpen"
        :title="t('settings.navigator.resetAllFolders')"
        :description="t('settings.navigator.resetAllFoldersDescription')"
        :confirm-label="t('reset')"
        @confirm="clearAllNavigatorFolderSettings"
      />
    </template>
  </SettingsItem>
</template>

<style scoped>
.default-folder-view__select {
  min-width: 160px;
}
</style>
