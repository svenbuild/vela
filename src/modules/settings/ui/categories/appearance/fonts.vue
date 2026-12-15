<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { ref, computed, onMounted } from 'vue';
import { useI18n } from 'vue-i18n';
import { TypeIcon, RefreshCwIcon } from '@lucide/vue';
import { getSystemFonts } from 'tauri-plugin-system-fonts-api';
import { BaseCombobox } from '@/components/base';
import { Slider } from '@/components/ui/slider';
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { SettingsItem } from '@/modules/settings';
import { DENSITIES, FONT_ROLES } from '@/modules/appearance';
import { useAppearanceSettings } from '@/modules/settings/composables/use-appearance-settings';
import type { AppearanceDensity, AppearanceFonts } from '@/types/user-settings';
import AppearanceRow from './appearance-row.vue';
import ResetButton from './reset-button.vue';

type FontOption = {
  name: string;
  value: string;
  /** Each font is shown in itself, so the list is a preview */
  style: { fontFamily: string };
};

function fontStyle(family: string) {
  return { fontFamily: `"${family}", var(--vela-font-ui, sans-serif)` };
}

const BUNDLED_FONTS: Record<keyof AppearanceFonts, string> = {
  display: 'Doto',
  ui: 'Space Grotesk',
  mono: 'Space Mono',
};

const { appearance, setAppearance, resetAppearance, useSlider } = useAppearanceSettings();
const { t } = useI18n();
const fontSize = useSlider('fontSize');

const systemFonts = ref<string[]>([]);
const isFetchingFonts = ref(false);

async function fetchSystemFonts() {
  isFetchingFonts.value = true;

  try {
    const fonts = await getSystemFonts();
    systemFonts.value = [...new Set(fonts.map(font => font.name))].sort((first, second) => first.localeCompare(second));
  }
  catch {
    systemFonts.value = [];
  }
  finally {
    isFetchingFonts.value = false;
  }
}

function fontOptions(role: keyof AppearanceFonts): FontOption[] {
  const current = appearance.value.fonts[role];
  const names = current && !systemFonts.value.includes(current) ? [current, ...systemFonts.value] : systemFonts.value;

  return [
    {
      name: t('settings.appearance.bundledFont', { font: BUNDLED_FONTS[role] }),
      value: '',
      style: fontStyle(BUNDLED_FONTS[role]),
    },
    ...names.map(name => ({
      name,
      value: name,
      style: fontStyle(name),
    })),
  ];
}

const optionsByRole = computed(() => Object.fromEntries(FONT_ROLES.map(role => [role, fontOptions(role)])) as Record<keyof AppearanceFonts, FontOption[]>);

function selectedFont(role: keyof AppearanceFonts) {
  return optionsByRole.value[role].find(option => option.value === appearance.value.fonts[role]);
}

function setFont(role: keyof AppearanceFonts, option: { value?: unknown } | null) {
  if (option && typeof option.value === 'string') {
    void setAppearance({
      fonts: {
        ...appearance.value.fonts,
        [role]: option.value,
      },
    });
  }
}

function setDensity(density: string | number) {
  void setAppearance({ density: density as AppearanceDensity });
}

onMounted(fetchSystemFonts);
</script>

<template>
  <SettingsItem
    :title="t('settings.appearance.textAndDensity')"
    :icon="TypeIcon"
  >
    <ResetButton @click="resetAppearance(['fonts', 'fontSize', 'density'])" />

    <template #nested>
      <AppearanceRow
        v-for="role in FONT_ROLES"
        :key="role"
        :label="t(`settings.appearance.fontRoles.${role}`)"
        :hint="t(`settings.appearance.fontRoleHints.${role}`)"
      >
        <BaseCombobox
          :model-value="selectedFont(role)"
          :options="optionsByRole[role]"
          by="value"
          trigger-width="240px"
          :search-placeholder="t('search')"
          :empty-text="t('noData')"
          @update:model-value="setFont(role, $event)"
        />
      </AppearanceRow>

      <AppearanceRow :label="t('settings.fonts.reFetchSystemFonts')">
        <button
          type="button"
          class="vela-icon-button vela-icon-button--round"
          :disabled="isFetchingFonts"
          :aria-label="t('settings.fonts.reFetchSystemFonts')"
          @click="fetchSystemFonts"
        >
          <RefreshCwIcon class="vela-icon" />
        </button>
      </AppearanceRow>

      <AppearanceRow :label="t('settings.appearance.textSize', { n: appearance.fontSize })">
        <Slider
          v-model="fontSize.model.value"
          :min="fontSize.range.min"
          :max="fontSize.range.max"
          :step="fontSize.range.step"
          @value-commit="fontSize.commit"
        />
      </AppearanceRow>

      <AppearanceRow
        :label="t('settings.appearance.density')"
        :hint="t('settings.appearance.densityHint')"
      >
        <Tabs
          :model-value="appearance.density"
          @update:model-value="setDensity"
        >
          <TabsList>
            <TabsTrigger
              v-for="density in DENSITIES"
              :key="density"
              :value="density"
            >
              {{ t(`settings.appearance.densities.${density}`) }}
            </TabsTrigger>
          </TabsList>
        </Tabs>
      </AppearanceRow>
    </template>
  </SettingsItem>
</template>
