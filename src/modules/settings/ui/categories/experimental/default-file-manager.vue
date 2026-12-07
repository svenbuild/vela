<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import { FolderOpenIcon } from '@lucide/vue';
import { Switch } from '@/components/ui/switch';
import { toast } from '@/components/ui/toaster';
import { SettingsItem } from '@/modules/settings';
import SettingsAvailabilityBadge from '@/modules/settings/ui/availability-badge.vue';
import { useI18n } from 'vue-i18n';
import { usePlatformStore } from '@/stores/runtime/platform';
import {
  isDefaultFileManager,
  isFileManagerServiceTaken,
  setDefaultFileManager,
} from '@/utils/default-file-manager';
import { MIMEAPPS_SYMLINK_ERROR } from '@/utils/set-default-app-for-mime';

const { t } = useI18n();
const platformStore = usePlatformStore();

const isEnabled = ref(false);
const isLoading = ref(true);
const isApplying = ref(false);
const isServiceTaken = ref(false);
const isMimeappsLinked = ref(false);

const description = computed(() => {
  if (!platformStore.isLinux) {
    return t('settings.experimental.defaultFileManager.description');
  }

  const text = t('settings.experimental.defaultFileManager.descriptionLinux');

  if (isMimeappsLinked.value) {
    return `${text} ${t('settings.experimental.defaultFileManager.mimeappsSymlink')}`;
  }

  return isEnabled.value && isServiceTaken.value
    ? `${text} ${t('settings.experimental.defaultFileManager.serviceTaken')}`
    : text;
});

async function refreshServiceTaken() {
  isServiceTaken.value = platformStore.isLinux && isEnabled.value
    && await isFileManagerServiceTaken().catch(() => false);
}

const unavailableReason = computed(() => {
  if (platformStore.isPortable) {
    return t('settings.unavailableInPortableVersion');
  }

  return null;
});

async function refreshDefaultFileManagerState(showError = true) {
  isLoading.value = true;

  try {
    isEnabled.value = await isDefaultFileManager();
    await refreshServiceTaken();
  }
  catch (error) {
    console.error('Failed to read default file manager state:', error);

    if (showError) {
      toast.error(error instanceof Error ? error.message : String(error));
    }

    isEnabled.value = false;
  }
  finally {
    isLoading.value = false;
  }
}

async function onDefaultFileManagerChange(enabled: boolean) {
  isApplying.value = true;
  isMimeappsLinked.value = false;

  try {
    isEnabled.value = await setDefaultFileManager(enabled);
    await refreshServiceTaken();
  }
  catch (error) {
    console.error('Failed to update default file manager state:', error);
    const message = error instanceof Error ? error.message : String(error);
    isMimeappsLinked.value = message === MIMEAPPS_SYMLINK_ERROR;

    if (!isMimeappsLinked.value) {
      toast.error(message);
    }

    await refreshDefaultFileManagerState(false);
  }
  finally {
    isApplying.value = false;
  }
}

onMounted(async () => {
  if (!platformStore.supportsDefaultFileManager) {
    isLoading.value = false;
    return;
  }

  await refreshDefaultFileManagerState();
});
</script>

<template>
  <SettingsItem
    v-if="platformStore.isWindows || platformStore.isLinux"
    :title="t('settings.experimental.defaultFileManager.title')"
    :description="description"
    :icon="FolderOpenIcon"
  >
    <template #title-suffix>
      <SettingsAvailabilityBadge v-if="unavailableReason">
        {{ unavailableReason }}
      </SettingsAvailabilityBadge>
    </template>
    <Switch
      id="default-file-manager"
      :disabled="!platformStore.supportsDefaultFileManager || isLoading || isApplying"
      :model-value="isEnabled"
      @update:model-value="onDefaultFileManagerChange"
    />
  </SettingsItem>
</template>
