<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import { onBeforeUnmount, ref, watch } from 'vue';
import { useI18n } from 'vue-i18n';
import { CodeIcon } from '@lucide/vue';
import { Switch } from '@/components/ui/switch';
import { SettingsItem } from '@/modules/settings';
import { safeMode } from '@/modules/appearance';
import { useAppearanceSettings } from '@/modules/settings/composables/use-appearance-settings';
import AppearanceRow from './appearance-row.vue';
import ResetButton from './reset-button.vue';

const APPLY_DELAY_MS = 400;

const { appearance, setAppearance } = useAppearanceSettings();
const { t } = useI18n();
const draft = ref(appearance.value.customCss);
let applyTimer: ReturnType<typeof setTimeout> | undefined;

// Reset and theme import change the setting from outside
watch(() => appearance.value.customCss, (css) => {
  if (applyTimer === undefined) {
    draft.value = css;
  }
});

function apply() {
  clearTimeout(applyTimer);
  applyTimer = undefined;

  if (draft.value !== appearance.value.customCss) {
    void setAppearance({ customCss: draft.value });
  }
}

// Applied after a pause in typing, not on every key
function onInput() {
  clearTimeout(applyTimer);
  applyTimer = setTimeout(apply, APPLY_DELAY_MS);
}

function reset() {
  clearTimeout(applyTimer);
  applyTimer = undefined;
  void setAppearance({
    customCss: '',
    customCssEnabled: true,
  });
}

onBeforeUnmount(apply);
</script>

<template>
  <SettingsItem
    :title="t('settings.appearance.customCss')"
    :description="t('settings.appearance.customCssDescription')"
    :icon="CodeIcon"
  >
    <ResetButton @click="reset" />

    <template #nested>
      <AppearanceRow
        :label="t('settings.appearance.customCssEnabled')"
        :hint="safeMode ? t('settings.appearance.safeModeOn') : t('settings.appearance.safeModeHint')"
      >
        <Switch
          :model-value="appearance.customCssEnabled"
          @update:model-value="setAppearance({ customCssEnabled: $event })"
        />
      </AppearanceRow>
      <textarea
        v-model="draft"
        class="custom-css-settings__editor"
        spellcheck="false"
        placeholder=":root { --vela-accent: #2EC4B6; }"
        :aria-label="t('settings.appearance.customCss')"
        @input="onInput"
        @blur="apply"
      />
    </template>
  </SettingsItem>
</template>

<style scoped>
.custom-css-settings__editor {
  width: 100%;
  min-height: 140px;
  padding: var(--vela-space-5);
  border: var(--vela-border) solid var(--vela-line);
  border-radius: var(--vela-r-tile);
  background-color: var(--vela-s2);
  color: var(--vela-fg);
  font: var(--vela-text-num)/1.5 var(--vela-font-mono);
  resize: vertical;
  tab-size: 2;
}

.custom-css-settings__editor:focus-visible {
  outline: var(--vela-border) solid var(--vela-fg);
}
</style>
