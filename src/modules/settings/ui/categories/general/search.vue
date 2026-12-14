<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import { SearchIcon } from '@lucide/vue';
import { useI18n } from 'vue-i18n';
import { Switch } from '@/components/ui/switch';
import { SettingsItem } from '@/modules/settings';
import { useUserSettingsStore } from '@/stores/storage/user-settings';

const { t } = useI18n();
const userSettingsStore = useUserSettingsStore();
</script>

<template>
  <SettingsItem
    :title="t('search')"
    :icon="SearchIcon"
  >
    <template #nested>
      <div class="search-setting">
        <label for="remember-last-search">
          {{ t('settings.general.rememberLastSearch') }}
        </label>
        <p id="remember-last-search-description">
          {{ t('settings.general.rememberLastSearchDescription') }}
        </p>
      </div>
      <Switch
        id="remember-last-search"
        aria-describedby="remember-last-search-description"
        :model-value="userSettingsStore.userSettings.navigator.rememberLastSearch"
        @update:model-value="userSettingsStore.set('navigator.rememberLastSearch', $event)"
      />
    </template>
  </SettingsItem>
</template>

<style scoped>
.search-setting {
  flex: 1 1 16rem;
  font-size: var(--vela-text-md);
}

.search-setting p {
  margin: 0;
  color: var(--vela-grey);
  font-size: var(--vela-text-sm);
  line-height: 1.4;
}
</style>
