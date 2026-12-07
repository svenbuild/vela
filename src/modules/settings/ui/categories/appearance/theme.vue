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
import { THEME_PRESETS, type ThemePreset } from '@/modules/appearance';
import { useAppearanceSettings } from '@/modules/settings/composables/use-appearance-settings';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import type { Theme } from '@/types/user-settings';
import AppearanceRow from './appearance-row.vue';
import ResetButton from './reset-button.vue';

const userSettingsStore = useUserSettingsStore();
const { appearance, isGlyphLive, setAppearance } = useAppearanceSettings();
const { t } = useI18n();

const themeNameKeys: Record<Theme, string> = {
  dark: 'settings.homeBannerEffects.theme.themeTypeRadio.dark',
  light: 'settings.homeBannerEffects.theme.themeTypeRadio.light',
  system: 'system',
};

const selectedTheme = computed(() => normalizeThemeSelection(userSettingsStore.userSettings.theme));

const glyphHint = computed(() => {
  if (!appearance.value.glyphPalette) {
    return t('settings.appearance.glyphOff');
  }

  return glyphPalette.value ? t('settings.appearance.glyphLive') : t('settings.appearance.glyphMissing');
});

// A scheme preset fixes its own light or dark, so the Light / Dark / System tabs show none then
const themeTab = computed(() => (appearance.value.preset ? '' : selectedTheme.value));

function isActive(preset: ThemePreset) {
  if (isGlyphLive.value) {
    return false;
  }

  if (appearance.value.preset) {
    return preset.scheme === appearance.value.preset;
  }

  return preset.scheme === '' && preset.base === selectedTheme.value;
}

function presetName(preset: ThemePreset) {
  return preset.name ?? t(themeNameKeys[preset.base]);
}

// Preset and theme in one write, theme last: both apply before the first await, so one transition.
// The theme also reaches other windows (an open file dialog) through the theme-changed event.
function setThemeSource(values: {
  glyphPalette?: boolean;
  preset: string;
  theme: Theme;
}) {
  return userSettingsStore.setMany([
    ...(values.glyphPalette === undefined
      ? []
      : [{
          key: 'appearance.glyphPalette' as const,
          value: values.glyphPalette,
        }]),
    {
      key: 'appearance.preset',
      value: values.preset,
    },
    {
      key: 'theme',
      value: values.theme,
    },
  ]);
}

function setTheme(theme: string | number) {
  void setThemeSource({
    preset: '',
    theme: normalizeThemeSelection(String(theme)),
  });
}

function setGlyphPalette(enabled: boolean) {
  void setAppearance({ glyphPalette: enabled });
}

function applyPreset(preset: ThemePreset) {
  void setThemeSource({
    glyphPalette: false,
    preset: preset.scheme,
    theme: preset.base,
  });
}

function reset() {
  void setThemeSource({
    glyphPalette: true,
    preset: '',
    theme: 'dark',
  });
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
          :model-value="themeTab"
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
            :key="preset.scheme || preset.base"
            type="button"
            class="theme-settings__preset"
            :class="{ 'theme-settings__preset--on': isActive(preset) }"
            :data-preset="preset.scheme || preset.base"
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
