<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import { useI18n } from 'vue-i18n';
import { invoke } from '@tauri-apps/api/core';
import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog';
import { FileJsonIcon, DownloadIcon, UploadIcon, RotateCcwIcon } from '@lucide/vue';
import { toast } from '@/components/ui/toaster';
import { SettingsItem } from '@/modules/settings';
import { createDefaultAppearance, createThemeFile, parseThemeFile, THEME_FILE_MAX_BYTES } from '@/modules/appearance';
import { useAppearanceSettings } from '@/modules/settings/composables/use-appearance-settings';
import { useUserSettingsStore } from '@/stores/storage/user-settings';

type ReadTextPreviewResult = {
  bytes: number[];
  truncated: boolean;
};

const userSettingsStore = useUserSettingsStore();
const { appearance, setAppearance, resetDetailsPane } = useAppearanceSettings();
const { t } = useI18n();
const filters = [{
  name: t('settings.appearance.themeFile'),
  extensions: ['json'],
}];

async function exportTheme() {
  const text = createThemeFile(userSettingsStore.userSettings.theme, appearance.value);
  // A file this Vela could not import again is not saved
  const check = parseThemeFile(text);

  if (!check.ok) {
    toast.error(t(`settings.appearance.themeFileErrors.${check.error}`));
    return;
  }

  const path = await saveDialog({
    defaultPath: 'vela-theme.json',
    filters,
  });

  if (!path) {
    return;
  }

  try {
    const data = Array.from(new TextEncoder().encode(text));
    await invoke('write_file_binary', {
      path,
      data,
    });
    toast.success(t('settings.appearance.themeExported'));
  }
  catch (error) {
    toast.error(error instanceof Error ? error.message : String(error));
  }
}

async function importTheme() {
  const path = await openDialog({
    multiple: false,
    directory: false,
    filters,
  });

  if (typeof path !== 'string') {
    return;
  }

  try {
    // One byte more than allowed, so a file that is too large is noticed without reading all of it
    const preview = await invoke<ReadTextPreviewResult>('read_text_preview', {
      path,
      maxBytes: THEME_FILE_MAX_BYTES + 1,
    });
    const result = preview.truncated
      ? {
          ok: false as const,
          error: 'tooLarge' as const,
        }
      : parseThemeFile(new TextDecoder().decode(new Uint8Array(preview.bytes)));

    if (!result.ok) {
      toast.error(t(`settings.appearance.themeFileErrors.${result.error}`));
      return;
    }

    await setAppearance(result.look);
    await userSettingsStore.set('theme', result.theme);
    toast.success(t('settings.appearance.themeImported'));
  }
  catch (error) {
    toast.error(error instanceof Error ? error.message : String(error));
  }
}

async function resetAll() {
  await setAppearance(createDefaultAppearance());
  await userSettingsStore.set('theme', 'dark');
  await resetDetailsPane();
}
</script>

<template>
  <SettingsItem
    :title="t('settings.appearance.themeFile')"
    :description="t('settings.appearance.themeFileDescription')"
    :icon="FileJsonIcon"
  >
    <div class="theme-file-settings">
      <button
        type="button"
        class="vela-track-button theme-file-settings__button"
        @click="importTheme"
      >
        <UploadIcon class="vela-icon" />
        {{ t('settings.appearance.importTheme') }}
      </button>
      <button
        type="button"
        class="vela-track-button theme-file-settings__button"
        @click="exportTheme"
      >
        <DownloadIcon class="vela-icon" />
        {{ t('settings.appearance.exportTheme') }}
      </button>
      <button
        type="button"
        class="vela-track-button theme-file-settings__button"
        @click="resetAll"
      >
        <RotateCcwIcon class="vela-icon" />
        {{ t('settings.appearance.resetAll') }}
      </button>
    </div>
  </SettingsItem>
</template>

<style scoped>
.theme-file-settings {
  display: flex;
  flex-wrap: wrap;
  gap: var(--vela-space-3);
}

.theme-file-settings__button {
  height: var(--vela-control);
  background-color: var(--vela-s2);
}
</style>
