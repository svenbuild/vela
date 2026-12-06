<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { useI18n } from 'vue-i18n';
import { invoke } from '@tauri-apps/api/core';
import { NetworkIcon, PlusIcon, UnplugIcon, XIcon } from '@lucide/vue';
import { Button } from '@/components/ui/button';
import { useDrives } from '@/modules/home/composables';
import MountDialog from '@/modules/home/components/mount-dialog.vue';
import { mountNetworkShare, mountNfsLocation, showNetworkConnectionError } from '@/modules/home/utils/mount';
import { usePlatformStore } from '@/stores/runtime/platform';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import type { DriveInfo } from '@/types/drive-info';
import { networkLocationKey, networkLocationLabel, type NetworkLocation, type NfsLocation } from '@/types/network-location';
import { disconnectDrive } from '@/utils/disconnect-drive';

const props = defineProps<{ active: boolean }>();
const emit = defineEmits<{ navigate: [path: string] }>();
const { t } = useI18n();
const { drives, refresh } = useDrives();
const platformStore = usePlatformStore();
const settingsStore = useUserSettingsStore();
const dialogOpen = ref(false);
const addButton = ref<InstanceType<typeof Button> | null>(null);
const pendingPath = ref<string | null>(null);
const nfsLocations = ref<NfsLocation[]>([]);

const networkMounts = computed(() => drives.value.filter(drive => drive.drive_type === 'Network'));
const savedLocations = computed(() => settingsStore.userSettings.networkLocations);
const unmountedNfsLocations = computed(() => nfsLocations.value.filter(location => (
  !networkMounts.value.some(drive => drive.mount_point === location.mount_point)
)));

watch(() => props.active && platformStore.isLinux, async (active) => {
  if (!active) {
    return;
  }

  try {
    nfsLocations.value = await invoke<NfsLocation[]>('get_nfs_locations');
  }
  catch (error) {
    showNetworkConnectionError('NFS', error);
  }
}, { immediate: true });

function isGvfsMount(drive: DriveInfo): boolean {
  return platformStore.isLinux && drive.device_path === drive.mount_point;
}

async function connect(name: string, mount: () => Promise<string>) {
  pendingPath.value = name;

  try {
    emit('navigate', await mount());
  }
  catch (error) {
    showNetworkConnectionError(name, error);
  }
  finally {
    pendingPath.value = null;
  }
}

function connectSaved(location: NetworkLocation) {
  return connect(networkLocationLabel(location), async () => (await mountNetworkShare(location)).path);
}

async function disconnect(drive: DriveInfo) {
  pendingPath.value = drive.path;

  try {
    await disconnectDrive({
      devicePath: drive.device_path,
      mountPoint: drive.mount_point,
      driveType: drive.drive_type,
    });
    await refresh();
  }
  finally {
    pendingPath.value = null;
  }
}

async function forget(location: NetworkLocation) {
  try {
    const key = networkLocationKey(location);
    await settingsStore.set('networkLocations', savedLocations.value.filter(saved => networkLocationKey(saved) !== key));
  }
  catch (error) {
    showNetworkConnectionError(networkLocationLabel(location), error);
  }
}

defineExpose({
  focus() {
    addButton.value?.$el.focus();
  },
});
</script>

<template>
  <div class="network-locations">
    <Button
      ref="addButton"
      size="sm"
      variant="ghost"
      class="network-locations__add"
      @click="dialogOpen = true"
    >
      <PlusIcon :size="16" />
      {{ t('networkLocations.add') }}
    </Button>

    <ul
      v-if="networkMounts.length"
      class="network-locations__list"
      :aria-label="t('networkLocations.connected')"
    >
      <li
        v-for="drive in networkMounts"
        :key="drive.path"
        class="network-locations__row"
      >
        <Button
          variant="ghost"
          size="sm"
          class="network-locations__location"
          :title="drive.mount_point"
          @click="emit('navigate', drive.path)"
        >
          <NetworkIcon :size="16" />
          <span>{{ drive.name }}</span>
        </Button>
        <Button
          variant="ghost"
          size="xs"
          :title="t(isGvfsMount(drive) ? 'networkLocations.eject' : 'disconnect')"
          :aria-label="t(isGvfsMount(drive) ? 'networkLocations.eject' : 'disconnect')"
          :disabled="pendingPath !== null"
          @click="disconnect(drive)"
        >
          <UnplugIcon :size="14" />
        </Button>
      </li>
    </ul>

    <ul
      v-if="savedLocations.length"
      class="network-locations__list"
      :aria-label="t('networkLocations.saved')"
    >
      <li
        v-for="location in savedLocations"
        :key="networkLocationKey(location)"
        class="network-locations__row"
      >
        <Button
          variant="ghost"
          size="sm"
          class="network-locations__location"
          :title="networkLocationLabel(location)"
          :disabled="pendingPath !== null"
          @click="connectSaved(location)"
        >
          <NetworkIcon :size="16" />
          <span>{{ networkLocationLabel(location) }}</span>
        </Button>
        <Button
          variant="ghost"
          size="xs"
          :title="t('networkLocations.forget')"
          :aria-label="t('networkLocations.forget')"
          @click="forget(location)"
        >
          <XIcon :size="14" />
        </Button>
      </li>
    </ul>

    <ul
      v-if="unmountedNfsLocations.length"
      class="network-locations__list"
      aria-label="NFS"
    >
      <li
        v-for="location in unmountedNfsLocations"
        :key="location.mount_point"
        class="network-locations__nfs"
      >
        <Button
          v-if="location.can_mount"
          variant="ghost"
          size="sm"
          class="network-locations__location"
          :title="location.mount_point"
          :disabled="pendingPath !== null"
          @click="connect(location.source, () => mountNfsLocation(location.mount_point))"
        >
          <NetworkIcon :size="16" />
          <span>{{ location.source }}</span>
        </Button>
        <template v-else>
          {{ location.source }}
          <p class="network-locations__hint">
            {{ t('networkLocations.nfsSetup') }}
          </p>
        </template>
      </li>
    </ul>

    <MountDialog
      v-model:open="dialogOpen"
      network-only
    />
  </div>
</template>

<style scoped>
.network-locations {
  overflow-y: auto;
  padding: 8px;
}

.network-locations__add {
  justify-content: flex-start;
  gap: 8px;
}

.network-locations__list {
  padding: 4px 0;
  border-top: 1px solid hsl(var(--border));
  margin: 4px 0 0;
  list-style: none;
}

.network-locations__row {
  display: flex;
  align-items: center;
  gap: 4px;
}

.network-locations__location {
  min-width: 0;
  flex: 1;
  justify-content: flex-start;
  gap: 8px;
}

.network-locations__location span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.network-locations__nfs {
  padding: 4px 8px;
  font-size: 12px;
  overflow-wrap: anywhere;
}

.network-locations__hint {
  margin-top: 4px;
  color: hsl(var(--muted-foreground));
}
</style>
