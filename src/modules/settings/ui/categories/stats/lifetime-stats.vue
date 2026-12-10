<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import { ref } from 'vue';
import { useI18n } from 'vue-i18n';
import { ChartNoAxesColumnIcon, RotateCcwIcon } from '@lucide/vue';
import { Button } from '@/components/ui/button';
import { Switch } from '@/components/ui/switch';
import { SettingsItem } from '@/modules/settings';
import DashboardConfirmDialog from '@/modules/dashboard/components/dashboard-confirm-dialog.vue';
import { useLifetimeStatsStore } from '@/stores/storage/lifetime-stats';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import AppearanceRow from '../appearance/appearance-row.vue';

const { t } = useI18n();
const userSettingsStore = useUserSettingsStore();
const lifetimeStatsStore = useLifetimeStatsStore();
const isResetDialogOpen = ref(false);
</script>

<template>
  <SettingsItem
    :title="t('settings.stats.lifetime.title')"
    :description="t('settings.stats.lifetime.description')"
    :icon="ChartNoAxesColumnIcon"
  >
    <template #nested>
      <AppearanceRow :label="t('settings.stats.lifetime.track')">
        <Switch
          :model-value="userSettingsStore.userSettings.stats.trackLifetime"
          @update:model-value="userSettingsStore.set('stats.trackLifetime', $event)"
        />
      </AppearanceRow>

      <AppearanceRow :label="t('settings.stats.lifetime.reset')">
        <Button
          variant="outline"
          size="sm"
          @click="isResetDialogOpen = true"
        >
          <RotateCcwIcon class="vela-icon" />
          {{ t('reset') }}
        </Button>
      </AppearanceRow>

      <DashboardConfirmDialog
        v-model:open="isResetDialogOpen"
        :title="t('settings.stats.lifetime.reset')"
        :description="t('settings.stats.lifetime.resetDescription')"
        :confirm-label="t('reset')"
        @confirm="lifetimeStatsStore.reset()"
      />
    </template>
  </SettingsItem>
</template>
