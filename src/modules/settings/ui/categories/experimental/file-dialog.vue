<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import { AppWindowIcon } from '@lucide/vue';
import { useI18n } from 'vue-i18n';
import { Button } from '@/components/ui/button';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { Switch } from '@/components/ui/switch';
import { toast } from '@/components/ui/toaster';
import { SettingsItem } from '@/modules/settings';
import SettingsAvailabilityBadge from '@/modules/settings/ui/availability-badge.vue';
import { useLaunchAtStartup } from '@/modules/settings/composables/use-launch-at-startup';
import { usePlatformStore } from '@/stores/runtime/platform';
import {
  getFileDialogIntegrationStatus,
  prelaunchFileDialogWindow,
  setFileDialogIntegration,
} from '@/modules/file-dialog/api';
import type { FileDialogIntegrationStatus } from '@/modules/file-dialog/types';

const { t } = useI18n();
const platformStore = usePlatformStore();
const {
  launchAtStartup,
  launchAtStartupHidden,
  setLaunchAtStartup,
  setLaunchAtStartupHidden,
} = useLaunchAtStartup();

const status = ref<FileDialogIntegrationStatus | null>(null);
const isApplying = ref(false);
const isEnablingLaunchAtStartup = ref(false);
/** Linux: the switch waits for the choice when the portal restarts. */
const pendingChange = ref<boolean | null>(null);

const unavailableReason = computed(() => {
  switch (status.value?.unavailableReason) {
    case 'portable':
      return t('settings.unavailableInPortableVersion');
    case 'architecture':
      return t('settings.experimental.fileDialog.unavailableOnArm');
    case 'portalMissing':
      return t('settings.experimental.fileDialog.portalMissing');
    case 'noDisplay':
      return t('settings.experimental.fileDialog.noDisplay');
    case 'isolated':
    case 'unsupportedPlatform':
      return t('settings.experimental.fileDialog.unavailable');
    default:
      return null;
  }
});

const description = computed(() => platformStore.isWindows
  ? t('settings.experimental.fileDialog.description')
  : t('settings.experimental.fileDialog.descriptionLinux'));

/** On Linux the portal starts Vela itself when it starts. */
const showsLaunchAtStartupNote = computed(() => platformStore.isWindows && !!status.value?.enabled && !launchAtStartup.value);

const conflictText = computed(() => {
  const path = status.value?.conflictingDialogPath;

  if (!path) {
    return null;
  }

  return platformStore.isWindows
    ? t('settings.experimental.fileDialog.conflict', { path })
    : t('settings.experimental.fileDialog.configChanged', { path });
});

const configNote = computed(() => status.value?.enabled && status.value.configPath
  ? t('settings.experimental.fileDialog.configNote', { path: status.value.configPath })
  : null);

const hasNotes = computed(() => !!conflictText.value || !!configNote.value || !!status.value?.restartPending || showsLaunchAtStartupNote.value);

/** A window on screen at every login is not what a warm start for dialogs is for, so it starts hidden. */
async function launchHiddenOnSystemLogin() {
  isEnablingLaunchAtStartup.value = true;

  try {
    await setLaunchAtStartup(true);

    if (launchAtStartup.value && !launchAtStartupHidden.value) {
      await setLaunchAtStartupHidden(true);
    }
  }
  finally {
    isEnablingLaunchAtStartup.value = false;
  }
}

function showError(error: unknown) {
  toast.error(error instanceof Error ? error.message : String(error));
}

async function refresh() {
  try {
    status.value = await getFileDialogIntegrationStatus();
  }
  catch (error) {
    console.error('Failed to read the file dialog integration state:', error);
    showError(error);
  }
}

function onEnabledChange(enabled: boolean) {
  if (platformStore.isWindows) {
    void applyEnabled(enabled, true);
    return;
  }

  pendingChange.value = enabled;
}

function settlePendingChange(restartNow: boolean | null) {
  const enabled = pendingChange.value;
  pendingChange.value = null;

  if (enabled !== null && restartNow !== null) {
    void applyEnabled(enabled, restartNow);
  }
}

async function applyEnabled(enabled: boolean, restartNow: boolean) {
  isApplying.value = true;

  try {
    status.value = await setFileDialogIntegration(enabled, restartNow);

    if (status.value.enabled) {
      void prelaunchFileDialogWindow();
    }
  }
  catch (error) {
    console.error('Failed to update the file dialog integration:', error);
    showError(error);
    await refresh();
  }
  finally {
    isApplying.value = false;
  }
}

onMounted(refresh);
</script>

<template>
  <SettingsItem
    :title="t('settings.experimental.fileDialog.title')"
    :description="description"
    :icon="AppWindowIcon"
  >
    <template #title-suffix>
      <SettingsAvailabilityBadge v-if="unavailableReason">
        {{ unavailableReason }}
      </SettingsAvailabilityBadge>
    </template>
    <Switch
      id="file-dialog-integration"
      :disabled="!status || !!unavailableReason || isApplying"
      :model-value="status?.enabled ?? false"
      @update:model-value="onEnabledChange"
    />
    <template
      v-if="hasNotes"
      #nested
    >
      <p
        v-if="conflictText"
        class="file-dialog-settings__conflict"
      >
        {{ conflictText }}
      </p>
      <p
        v-if="configNote"
        class="file-dialog-settings__note"
      >
        {{ configNote }}
      </p>
      <p
        v-if="status?.restartPending"
        class="file-dialog-settings__note"
      >
        {{ t('settings.experimental.fileDialog.restartPending') }}
      </p>
      <div
        v-if="showsLaunchAtStartupNote"
        class="file-dialog-settings__startup-note"
      >
        <p class="file-dialog-settings__startup-note-text">
          {{ t('settings.experimental.fileDialog.launchAtStartupHint') }}
        </p>
        <Button
          size="sm"
          :disabled="isEnablingLaunchAtStartup"
          @click="launchHiddenOnSystemLogin"
        >
          {{ t('settings.experimental.fileDialog.launchAtStartupAction') }}
        </Button>
      </div>
    </template>
  </SettingsItem>

  <Dialog
    :open="pendingChange !== null"
    @update:open="(open: boolean) => { if (!open) settlePendingChange(null) }"
  >
    <DialogContent>
      <DialogHeader>
        <DialogTitle>{{ t('settings.experimental.fileDialog.restartTitle') }}</DialogTitle>
        <DialogDescription>
          {{ t('settings.experimental.fileDialog.restartDescription') }}
        </DialogDescription>
      </DialogHeader>
      <DialogFooter>
        <Button
          variant="outline"
          @click="settlePendingChange(null)"
        >
          {{ t('cancel') }}
        </Button>
        <Button
          variant="outline"
          @click="settlePendingChange(false)"
        >
          {{ t('settings.experimental.fileDialog.restartLater') }}
        </Button>
        <Button @click="settlePendingChange(true)">
          {{ t('settings.experimental.fileDialog.restartNow') }}
        </Button>
      </DialogFooter>
    </DialogContent>
  </Dialog>
</template>

<style scoped>
.file-dialog-settings__conflict {
  color: hsl(var(--destructive));
  font-size: 0.8125rem;
}

.file-dialog-settings__note {
  color: hsl(var(--muted-foreground));
  font-size: 0.8125rem;
}

.file-dialog-settings__startup-note {
  display: flex;
  flex: 1 1 100%;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem 1rem;
}

.file-dialog-settings__startup-note-text {
  min-width: 0;
  flex: 1 1 20rem;
  color: hsl(var(--muted-foreground));
  font-size: 0.8125rem;
}
</style>
