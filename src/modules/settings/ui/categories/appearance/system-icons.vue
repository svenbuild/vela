<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { BaseCombobox } from '@/components/base';
import { SettingsItem } from '@/modules/settings';
import { usePlatformStore } from '@/stores/runtime/platform';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { ImageIcon } from '@lucide/vue';
import {
  BUILTIN_NAVIGATOR_ICON_THEME_IDS,
  normalizeNavigatorIconThemeId,
  type NavigatorIconThemeOption,
} from '@/types/icon-theme';

const userSettingsStore = useUserSettingsStore();
const platformStore = usePlatformStore();
const { t } = useI18n();

const themeOptions = computed<NavigatorIconThemeOption[]>(() => [
  {
    id: BUILTIN_NAVIGATOR_ICON_THEME_IDS.default,
    label: t('terminal.defaultLabel'),
  },
  {
    id: BUILTIN_NAVIGATOR_ICON_THEME_IDS.system,
    label: t('system'),
  },
]);

const fileThemeOptions = computed<NavigatorIconThemeOption[]>(() => platformStore.isWindows
  ? [...themeOptions.value, {
      id: BUILTIN_NAVIGATOR_ICON_THEME_IDS.mixed,
      label: t('settings.navigator.iconThemeMixed'),
    }]
  : themeOptions.value);

function getIconThemeOption(iconThemeId: string, options: NavigatorIconThemeOption[]): NavigatorIconThemeOption {
  const selectedId = normalizeNavigatorIconThemeId(iconThemeId);
  return options.find(option => option.id === selectedId) ?? options[0];
}

const selectedFolderIconTheme = computed({
  get: () => {
    return getIconThemeOption(userSettingsStore.userSettings.navigator.folderIconTheme, themeOptions.value);
  },
  set: (option: NavigatorIconThemeOption | null) => {
    if (option) {
      userSettingsStore.set('navigator.folderIconTheme', option.id);
    }
  },
});

const selectedFileIconTheme = computed({
  get: () => {
    return getIconThemeOption(userSettingsStore.userSettings.navigator.fileIconTheme, fileThemeOptions.value);
  },
  set: (option: NavigatorIconThemeOption | null) => {
    if (option) {
      userSettingsStore.set('navigator.fileIconTheme', option.id);
    }
  },
});
</script>

<template>
  <SettingsItem
    :title="t('settings.navigator.systemIcons')"
    :icon="ImageIcon"
  >
    <template #nested>
      <div class="system-icons-settings">
        <div class="system-icons-settings__row">
          <span class="system-icons-settings__label">{{ t('settings.navigator.systemIconsDirectories') }}</span>
          <BaseCombobox
            v-model="selectedFolderIconTheme"
            :options="themeOptions"
            by="id"
            display-key="label"
            :search-placeholder="t('search')"
            :empty-text="t('noData')"
          />
        </div>

        <div class="system-icons-settings__row">
          <span class="system-icons-settings__label">{{ t('settings.navigator.systemIconsFiles') }}</span>
          <BaseCombobox
            v-model="selectedFileIconTheme"
            :options="fileThemeOptions"
            by="id"
            display-key="label"
            :search-placeholder="t('search')"
            :empty-text="t('noData')"
          />
        </div>
      </div>
    </template>
  </SettingsItem>
</template>

<style scoped>
.system-icons-settings {
  display: flex;
  width: 100%;
  flex-direction: column;
  gap: 4px;
}

.system-icons-settings__row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 1rem;
}

.system-icons-settings__label {
  flex-shrink: 0;
  color: hsl(var(--foreground));
  font-size: 0.875rem;
}

</style>
