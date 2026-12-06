<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import { useI18n } from 'vue-i18n';
import { SquareRoundCornerIcon } from '@lucide/vue';
import { Slider } from '@/components/ui/slider';
import { Switch } from '@/components/ui/switch';
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { SettingsItem } from '@/modules/settings';
import { BORDER_STYLES } from '@/modules/appearance';
import { useAppearanceSettings } from '@/modules/settings/composables/use-appearance-settings';
import type { AppearanceBorders } from '@/types/user-settings';
import AppearanceRow from './appearance-row.vue';
import ResetButton from './reset-button.vue';

const { appearance, setAppearance, resetAppearance, useSlider } = useAppearanceSettings();
const { t } = useI18n();

const sliders = [
  {
    key: 'corners',
    slider: useSlider('corners'),
    unit: '%',
  },
  {
    key: 'gap',
    slider: useSlider('gap'),
    unit: ' px',
  },
  {
    key: 'transparency',
    slider: useSlider('transparency'),
    unit: '%',
  },
  {
    key: 'blur',
    slider: useSlider('blur'),
    unit: ' px',
  },
] as const;

const animationSpeed = useSlider('animationSpeed');

function setBorders(borders: string | number) {
  void setAppearance({ borders: borders as AppearanceBorders });
}
</script>

<template>
  <SettingsItem
    :title="t('settings.appearance.shapeAndEffects')"
    :description="t('settings.appearance.effectsDescription')"
    :icon="SquareRoundCornerIcon"
  >
    <ResetButton @click="resetAppearance(['corners', 'gap', 'borders', 'transparency', 'blur', 'animations', 'animationSpeed'])" />

    <template #nested>
      <AppearanceRow
        v-for="{ key, slider, unit } in sliders"
        :key="key"
        :label="t(`settings.appearance.${key}`)"
        :hint="`${appearance[key]}${unit}`"
      >
        <Slider
          v-model="slider.model.value"
          :min="slider.range.min"
          :max="slider.range.max"
          :step="slider.range.step"
          @value-commit="slider.commit"
        />
      </AppearanceRow>

      <AppearanceRow :label="t('settings.appearance.borders')">
        <Tabs
          :model-value="appearance.borders"
          @update:model-value="setBorders"
        >
          <TabsList>
            <TabsTrigger
              v-for="borders in BORDER_STYLES"
              :key="borders"
              :value="borders"
            >
              {{ t(`settings.appearance.borderStyles.${borders}`) }}
            </TabsTrigger>
          </TabsList>
        </Tabs>
      </AppearanceRow>

      <AppearanceRow :label="t('settings.appearance.animations')">
        <Switch
          :model-value="appearance.animations"
          @update:model-value="setAppearance({ animations: $event })"
        />
      </AppearanceRow>

      <AppearanceRow
        :label="t('settings.appearance.animationSpeed')"
        :hint="`${appearance.animationSpeed}%`"
      >
        <Slider
          v-model="animationSpeed.model.value"
          :min="animationSpeed.range.min"
          :max="animationSpeed.range.max"
          :step="animationSpeed.range.step"
          :disabled="!appearance.animations"
          @value-commit="animationSpeed.commit"
        />
      </AppearanceRow>
    </template>
  </SettingsItem>
</template>
