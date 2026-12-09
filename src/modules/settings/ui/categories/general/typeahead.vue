<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { TextCursorInputIcon } from '@lucide/vue';
import {
  Select,
  SelectContent,
  SelectItem,
  SelectItemText,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select';
import { SettingsItem } from '@/modules/settings';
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
          <Select
            v-model="selectedMode"
            by="value"
          >
            <SelectTrigger class="typeahead-settings__select-trigger">
              <SelectValue>
                {{ selectedMode?.name }}
              </SelectValue>
            </SelectTrigger>
            <SelectContent>
              <SelectItem
                v-for="option in modeOptions"
                :key="option.value"
                :value="option"
              >
                <SelectItemText>
                  {{ option.name }}
                </SelectItemText>
              </SelectItem>
            </SelectContent>
          </Select>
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
          <Select
            v-model="selectedDelay"
            by="value"
          >
            <SelectTrigger class="typeahead-settings__select-trigger">
              <SelectValue>
                {{ selectedDelay?.name }}
              </SelectValue>
            </SelectTrigger>
            <SelectContent>
              <SelectItem
                v-for="option in delayOptions"
                :key="option.value"
                :value="option"
              >
                <SelectItemText>
                  {{ option.name }}
                </SelectItemText>
              </SelectItem>
            </SelectContent>
          </Select>
        </div>
      </div>
    </template>
  </SettingsItem>
</template>

<style scoped>
.typeahead-settings {
  display: flex;
  width: 100%;
  flex-direction: column;
  gap: 1rem;
}

.typeahead-settings__row {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-start;
  justify-content: space-between;
  gap: 1rem 2rem;
}

.typeahead-settings__copy {
  display: flex;
  min-width: min(100%, 16rem);
  flex: 1 1 12rem;
  flex-direction: column;
}

.typeahead-settings__label {
  color: hsl(var(--foreground));
  font-size: 0.875rem;
}

.typeahead-settings__description {
  margin: 0;
  color: hsl(var(--muted-foreground));
  font-size: 0.875rem;
  line-height: 1.4;
}

.typeahead-settings__select-trigger {
  width: 180px;
}
</style>
