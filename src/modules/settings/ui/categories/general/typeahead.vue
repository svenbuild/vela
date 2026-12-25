<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { TextCursorInputIcon } from '@lucide/vue';
import { SettingsItem } from '@/modules/settings';
import SettingsSelect from '@/modules/settings/ui/settings-select.vue';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import type { NavigatorTypeaheadMode } from '@/types/user-settings';

const RESET_DELAY_OPTIONS_MS = [500, 1000, 1500, 2000, 3000, 5000];
const MODES: NavigatorTypeaheadMode[] = ['jump', 'filter'];

const { t, locale } = useI18n();
const userSettingsStore = useUserSettingsStore();

const modeOptions = computed(() => MODES.map(mode => ({
  name: t(`settings.general.typeahead.modes.${mode}`),
  value: mode,
})));

const selectedMode = computed({
  get: () => modeOptions.value.find(option => option.value === userSettingsStore.userSettings.navigator.typeaheadMode),
  set: (option) => {
    if (option) {
      void userSettingsStore.set('navigator.typeaheadMode', option.value);
    }
  },
});

const delayOptions = computed(() => {
  const formatSeconds = new Intl.NumberFormat(locale.value);

  return RESET_DELAY_OPTIONS_MS.map(delayMs => ({
    name: t('settings.general.typeahead.delayOption', { seconds: formatSeconds.format(delayMs / 1000) }),
    value: delayMs,
  }));
});

const selectedDelay = computed({
  get: () => delayOptions.value.find(option => option.value === userSettingsStore.userSettings.navigator.typeaheadResetDelayMs),
  set: (option) => {
    if (option) {
      void userSettingsStore.set('navigator.typeaheadResetDelayMs', option.value);
    }
  },
});
</script>

<template>
  <SettingsItem
    :title="t('settings.general.typeahead.title')"
    :icon="TextCursorInputIcon"
  >
    <template #nested>
      <div class="typeahead-settings">
        <div class="typeahead-settings__row">
          <div class="typeahead-settings__copy">
            <span class="typeahead-settings__label">
              {{ t('settings.general.typeahead.mode') }}
            </span>
            <p class="typeahead-settings__description">
              {{ t('settings.general.typeahead.modeDescription') }}
            </p>
          </div>
          <SettingsSelect
            v-model="selectedMode"
            :options="modeOptions"
            class="typeahead-settings__select-trigger"
            style="width: 180px;"
          />
        </div>

        <div class="typeahead-settings__row">
          <div class="typeahead-settings__copy">
            <span class="typeahead-settings__label">
              {{ t('settings.general.typeahead.delay') }}
            </span>
            <p class="typeahead-settings__description">
              {{ t('settings.general.typeahead.delayDescription') }}
            </p>
          </div>
          <SettingsSelect
            v-model="selectedDelay"
            :options="delayOptions"
            class="typeahead-settings__select-trigger"
            style="width: 180px;"
          />
        </div>
      </div>
    </template>
  </SettingsItem>
</template>

<style scoped src="../setting-rows.css"></style>
