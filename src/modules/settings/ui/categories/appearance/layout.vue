<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import { useI18n } from 'vue-i18n';
import { LayoutDashboardIcon } from '@lucide/vue';
import { Switch } from '@/components/ui/switch';
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { SettingsItem } from '@/modules/settings';
import { createDefaultAppearance, ICON_STROKES, NAV_PANE_PLACEMENTS } from '@/modules/appearance';
import { useAppearanceSettings } from '@/modules/settings/composables/use-appearance-settings';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import type { AppearanceIconStroke, AppearanceSettings, NavPanePlacement } from '@/types/user-settings';
import AppearanceRow from './appearance-row.vue';
import ResetButton from './reset-button.vue';

const userSettingsStore = useUserSettingsStore();
const { appearance, setAppearance, resetDetailsPane } = useAppearanceSettings();
const { t } = useI18n();

const bars = ['commandBar', 'statusBar'] as const;

function setLayout(values: Partial<AppearanceSettings['layout']>) {
  void setAppearance({
    layout: {
      ...appearance.value.layout,
      ...values,
    },
  });
}

async function reset() {
  const defaults = createDefaultAppearance();
  await setAppearance({
    layout: defaults.layout,
    iconStroke: defaults.iconStroke,
    typeColors: defaults.typeColors,
  });
  await resetDetailsPane();
}
</script>

<template>
  <SettingsItem
    :title="t('settings.appearance.layout')"
    :icon="LayoutDashboardIcon"
  >
    <ResetButton @click="reset" />

    <template #nested>
      <AppearanceRow :label="t('settings.appearance.navPane')">
        <Tabs
          :model-value="appearance.layout.navPane"
          @update:model-value="setLayout({ navPane: $event as NavPanePlacement })"
        >
          <TabsList>
            <TabsTrigger
              v-for="placement in NAV_PANE_PLACEMENTS"
              :key="placement"
              :value="placement"
            >
              {{ t(`settings.appearance.navPanePlacements.${placement}`) }}
            </TabsTrigger>
          </TabsList>
        </Tabs>
      </AppearanceRow>

      <AppearanceRow
        v-for="bar in bars"
        :key="bar"
        :label="t(`settings.appearance.${bar}`)"
      >
        <Switch
          :model-value="appearance.layout[bar]"
          @update:model-value="setLayout({ [bar]: $event })"
        />
      </AppearanceRow>

      <AppearanceRow :label="t('settings.appearance.detailsPane')">
        <Switch
          :model-value="userSettingsStore.userSettings.navigator.infoPanel.show"
          @update:model-value="userSettingsStore.set('navigator.infoPanel.show', $event)"
        />
      </AppearanceRow>

      <AppearanceRow :label="t('settings.appearance.iconStroke')">
        <Tabs
          :model-value="appearance.iconStroke"
          @update:model-value="setAppearance({ iconStroke: $event as AppearanceIconStroke })"
        >
          <TabsList>
            <TabsTrigger
              v-for="stroke in ICON_STROKES"
              :key="stroke"
              :value="stroke"
            >
              {{ t(`settings.appearance.iconStrokes.${stroke}`) }}
            </TabsTrigger>
          </TabsList>
        </Tabs>
      </AppearanceRow>

      <AppearanceRow :label="t('settings.appearance.typeColors')">
        <Switch
          :model-value="appearance.typeColors"
          @update:model-value="setAppearance({ typeColors: $event })"
        />
      </AppearanceRow>
    </template>
  </SettingsItem>
</template>
