<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { PaletteIcon, XIcon } from '@lucide/vue';
import { SettingsItem } from '@/modules/settings';
import { glyphPalette, parseColor, themeVersion } from '@/modules/glyph-palette';
import { COLOR_ROLE_TOKENS, withoutColors } from '@/modules/appearance';
import { useAppearanceSettings } from '@/modules/settings/composables/use-appearance-settings';
import ResetButton from './reset-button.vue';

const { appearance, setAppearance } = useAppearanceSettings();
const { t } = useI18n();

const tokens = computed(() => appearance.value.tokens);
const isGlyphLive = computed(() => appearance.value.glyphPalette && glyphPalette.value !== null);

// The colour each role shows now (theme, Glyph or own colour), for the swatch and the placeholder
const resolvedColors = computed(() => {
  void themeVersion.value;
  const style = getComputedStyle(document.documentElement);
  return Object.fromEntries(COLOR_ROLE_TOKENS.map(token => [token, toHex(style.getPropertyValue(token))]));
});

function toHex(value: string): string {
  const channels = parseColor(value);

  if (!channels) {
    return '#000000';
  }

  return `#${channels.slice(0, 3).map(channel => Math.round(channel * 255).toString(16).padStart(2, '0')).join('')}`.toUpperCase();
}

function roleLabel(token: string) {
  return t(`settings.appearance.colorRoles.${token.replace('--vela-', '')}`);
}

function setColor(token: string, value: string) {
  const next = { ...tokens.value };

  if (value.trim() === '') {
    delete next[token];
  }
  else if (parseColor(value)) {
    next[token] = value.trim();
  }
  else {
    return;
  }

  void setAppearance({ tokens: next });
}

function onTextChange(token: string, event: Event) {
  const input = event.target as HTMLInputElement;
  setColor(token, input.value);
  input.value = tokens.value[token] ?? '';
}

function reset() {
  void setAppearance({ tokens: withoutColors(tokens.value) });
}
</script>

<template>
  <SettingsItem
    :title="t('settings.appearance.colors')"
    :description="isGlyphLive ? t('settings.appearance.colorsOverGlyph') : t('settings.appearance.colorsDescription')"
    :icon="PaletteIcon"
  >
    <ResetButton @click="reset" />

    <template #nested>
      <div class="color-settings">
        <div
          v-for="token in COLOR_ROLE_TOKENS"
          :key="token"
          class="color-settings__role"
          :data-token="token"
        >
          <input
            type="color"
            class="color-settings__swatch"
            :value="resolvedColors[token]"
            :aria-label="roleLabel(token)"
            @change="setColor(token, ($event.target as HTMLInputElement).value)"
          >
          <span class="color-settings__label">{{ roleLabel(token) }}</span>
          <input
            class="color-settings__value"
            :value="tokens[token] ?? ''"
            :placeholder="resolvedColors[token]"
            spellcheck="false"
            @change="onTextChange(token, $event)"
          >
          <button
            v-if="tokens[token]"
            type="button"
            class="vela-icon-button vela-icon-button--grey"
            :aria-label="t('settings.appearance.useThemeColor')"
            :title="t('settings.appearance.useThemeColor')"
            @click="setColor(token, '')"
          >
            <XIcon class="vela-icon" />
          </button>
        </div>
      </div>
    </template>
  </SettingsItem>
</template>

<style scoped>
.color-settings {
  display: grid;
  width: 100%;
  gap: var(--vela-space-3) var(--vela-space-7);
  grid-template-columns: repeat(auto-fill, minmax(280px, 1fr));
}

.color-settings__role {
  display: flex;
  height: var(--vela-control);
  align-items: center;
  gap: var(--vela-space-4);
}

.color-settings__swatch {
  width: var(--vela-control);
  height: var(--vela-control-sm);
  flex: none;
  padding: 0;
  border: var(--vela-border) solid var(--vela-s3);
  border-radius: var(--vela-r-pill);
  background: none;
  cursor: pointer;
}

.color-settings__swatch::-webkit-color-swatch-wrapper {
  padding: 0;
}

.color-settings__swatch::-webkit-color-swatch {
  border: none;
  border-radius: var(--vela-r-pill);
}

.color-settings__label {
  min-width: 0;
  flex: 1;
  color: var(--vela-fg);
  font-size: var(--vela-text-md);
}

.color-settings__value {
  width: 96px;
  height: var(--vela-control-sm);
  padding: 0 var(--vela-space-4);
  border: none;
  border-radius: var(--vela-r-pill);
  background-color: var(--vela-s2);
  color: var(--vela-fg);
  font: var(--vela-text-num) var(--vela-font-mono);
}

.color-settings__value::placeholder {
  color: var(--vela-grey);
}
</style>
