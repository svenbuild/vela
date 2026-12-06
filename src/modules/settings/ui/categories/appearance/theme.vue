<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { SunMoonIcon } from '@lucide/vue';
import { Switch } from '@/components/ui/switch';
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { SettingsItem } from '@/modules/settings';
import { BUILTIN_THEME_IDS, normalizeThemeSelection } from '@/modules/themes/registry';
import { glyphPalette } from '@/modules/glyph-palette';
import { applyPresetColors, matchesPreset, THEME_PRESETS, type ThemePreset } from '@/modules/appearance';
import { useAppearanceSettings } from '@/modules/settings/composables/use-appearance-settings';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import type { Theme } from '@/types/user-settings';
import AppearanceRow from './appearance-row.vue';
import ResetButton from './reset-button.vue';

const userSettingsStore = useUserSettingsStore();
const { appearance, setAppearance } = useAppearanceSettings();
const { t } = useI18n();

const themeNameKeys: Record<Theme, string> = {
  dark: 'settings.homeBannerEffects.theme.themeTypeRadio.dark',
  light: 'settings.homeBannerEffects.theme.themeTypeRadio.light',
  system: 'system',
};

// While the Glyph palette is live it decides light or dark, so the theme choice has no effect
const isGlyphLive = computed(() => appearance.value.glyphPalette && glyphPalette.value !== null);
const selectedTheme = computed(() => normalizeThemeSelection(userSettingsStore.userSettings.theme));

const glyphHint = computed(() => {
  if (!appearance.value.glyphPalette) {
    return t('settings.appearance.glyphOff');
  }

  return glyphPalette.value ? t('settings.appearance.glyphLive') : t('settings.appearance.glyphMissing');
});

const activePresetId = computed(() => {
  if (isGlyphLive.value) {
    return null;
  }

  const base = selectedTheme.value === 'light' ? 'light' : 'dark';
  return THEME_PRESETS.find(preset => preset.base === base && matchesPreset(appearance.value.tokens, preset))?.id ?? null;
});

function presetName(preset: ThemePreset) {
  return preset.name ?? t(themeNameKeys[preset.base]);
}

function setTheme(theme: string | number) {
  void userSettingsStore.set('theme', normalizeThemeSelection(String(theme)));
}

function setGlyphPalette(enabled: boolean) {
  void setAppearance({ glyphPalette: enabled });
}

async function applyPreset(preset: ThemePreset) {
  await setAppearance({
    glyphPalette: false,
    tokens: applyPresetColors(appearance.value.tokens, preset),
  });
  await userSettingsStore.set('theme', preset.base);
}

async function reset() {
  await setAppearance({ glyphPalette: true });
  await userSettingsStore.set('theme', 'dark');
}
</script>

<template>
  <SettingsItem
    :title="t('settings.homeBannerEffects.theme.title')"
    :description="t('settings.appearance.themeDescription')"
    :icon="SunMoonIcon"
  >
    <ResetButton @click="reset" />

    <template #nested>
      <AppearanceRow
        :label="t('settings.appearance.glyphPalette')"
        :hint="glyphHint"
      >
        <Switch
          :model-value="appearance.glyphPalette"
          @update:model-value="setGlyphPalette"
        />
      </AppearanceRow>

      <AppearanceRow
        :label="t('settings.appearance.lightOrDark')"
        :hint="isGlyphLive ? t('settings.appearance.glyphDecidesTheme') : undefined"
      >
        <button
          v-if="isGlyphLive"
          type="button"
          class="vela-track-button theme-settings__glyph-off"
          @click="setGlyphPalette(false)"
        >
          {{ t('settings.appearance.turnGlyphOff') }}
        </button>
        <Tabs
          :model-value="selectedTheme"
          @update:model-value="setTheme"
        >
          <TabsList>
            <TabsTrigger
              v-for="themeId in BUILTIN_THEME_IDS"
              :key="themeId"
              :value="themeId"
              :disabled="isGlyphLive"
            >
              {{ t(themeNameKeys[themeId]) }}
            </TabsTrigger>
          </TabsList>
        </Tabs>
      </AppearanceRow>

      <AppearanceRow :label="t('settings.appearance.presets')">
        <div class="theme-settings__presets">
          <button
            v-for="preset in THEME_PRESETS"
            :key="preset.id"
            type="button"
            class="theme-settings__preset"
            :class="{ 'theme-settings__preset--on': activePresetId === preset.id }"
            :data-preset="preset.id"
            @click="applyPreset(preset)"
          >
            <span class="theme-settings__swatch">
              <i
                v-for="(color, index) in preset.swatch"
                :key="index"
                :style="{ backgroundColor: color }"
              />
            </span>
            {{ presetName(preset) }}
          </button>
        </div>
      </AppearanceRow>
    </template>
  </SettingsItem>
</template>

<style scoped>
.theme-settings__glyph-off {
  background-color: var(--vela-s2);
}

.theme-settings__presets {
  display: flex;
  max-width: 560px;
  flex-wrap: wrap;
  justify-content: flex-end;
  gap: var(--vela-space-3);
}

.theme-settings__preset {
  display: inline-flex;
  height: var(--vela-control);
  align-items: center;
  padding: 0 var(--vela-pad-pill) 0 var(--vela-space-3);
  border: none;
  border-radius: var(--vela-r-pill);
  background-color: var(--vela-s2);
  color: var(--vela-fg);
  font-size: var(--vela-text-sm);
  gap: var(--vela-space-4);
  transition: background-color var(--vela-dur-out) var(--vela-ease), color var(--vela-dur-out) var(--vela-ease);
}

.theme-settings__preset:hover {
  background-color: var(--vela-s3);
  transition-duration: 0s;
}

.theme-settings__preset--on,
.theme-settings__preset--on:hover {
  background-color: var(--vela-fg);
  color: var(--vela-ink);
}

.theme-settings__swatch {
  display: flex;
  overflow: hidden;
  border: var(--vela-border) solid var(--vela-s3);
  border-radius: var(--vela-r-pill);
}

.theme-settings__swatch > i {
  width: var(--vela-space-3);
  height: var(--vela-icon);
}
</style>
