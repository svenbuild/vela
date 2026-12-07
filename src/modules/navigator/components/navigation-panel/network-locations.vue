<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed, ref, shallowReactive, watch } from 'vue';
import { useI18n } from 'vue-i18n';
import { invoke } from '@tauri-apps/api/core';
import { NetworkIcon, PlusIcon, UnplugIcon, XIcon } from '@lucide/vue';
import { Button } from '@/components/ui/button';
import { useDrives } from '@/modules/home/composables';
import MountDialog from '@/modules/home/components/mount-dialog.vue';
import { mountNetworkShare, mountNfsLocation, showNetworkConnectionError } from '@/modules/home/utils/mount';
import { connectNetworkLocation, networkConnections as connections } from './network-connections';
import { usePlatformStore } from '@/stores/runtime/platform';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import type { DriveInfo } from '@/types/drive-info';
import {
  isConnectedNetworkLocation, networkLocationKey, networkLocationLabel, networkLocationUri, type NetworkLocation, type NfsLocation,
} from '@/types/network-location';
import { disconnectDrive } from '@/utils/disconnect-drive';
import { isGvfsMount } from '@/utils/normalize-path';

const props = withDefaults(defineProps<{
  active: boolean;
  showConnected?: boolean;
}>(), {
  showConnected: true,
});
const emit = defineEmits<{
  navigate: [path: string];
}>();
const { t } = useI18n();
const { drives, refresh } = useDrives();
const platformStore = usePlatformStore();
const settingsStore = useUserSettingsStore();
const addButton = ref<InstanceType<typeof Button> | null>(null);
const addDialogOpen = ref(false);
const disconnecting = shallowReactive(new Set<string>());
const nfsLocations = ref<NfsLocation[]>([]);

const networkMounts = computed(() => drives.value.filter(drive => drive.drive_type === 'Network'));
const savedLocations = computed(() => settingsStore.userSettings.networkLocations.filter(location => (
  !networkMounts.value.some(drive => isConnectedNetworkLocation(location, drive.network_uri, platformStore.isWindows))
)));
const unmountedNfsLocations = computed(() => nfsLocations.value.filter(location => !location.mounted));

const nfsMountSignature = computed(() => networkMounts.value
  .filter(drive => drive.file_system === 'nfs' || drive.file_system === 'nfs4')
  .map(drive => drive.mount_id).join(','));

watch([() => props.active && platformStore.isLinux, nfsMountSignature], async ([active], _, onCleanup) => {
  if (!active) {
    return;
  }

  let stale = false;
  onCleanup(() => {
    stale = true;
  });

  try {
    const locations = await invoke<NfsLocation[]>('get_nfs_locations');

    if (!stale) {
      nfsLocations.value = locations;
    }
  }
  catch (error) {
    if (!stale) {
      showNetworkConnectionError('NFS', error);
    }
  }
}, { immediate: true });

async function connect(key: string, name: string, mount: (signal: AbortSignal) => Promise<string>) {
  const path = await connectNetworkLocation(key, name, mount);

  if (path) {
    emit('navigate', path);
  }
}

function connectSaved(location: NetworkLocation) {
  void connect(networkLocationKey(location), networkLocationLabel(location), async signal => (
    await mountNetworkShare(location, signal)
  ).path);
}

async function disconnect(drive: DriveInfo) {
  disconnecting.add(drive.path);

  try {
    await disconnectDrive({
      devicePath: drive.device_path,
      mountPoint: drive.mount_point,
      driveType: drive.drive_type,
      filesystem: drive.file_system,
      mountId: drive.mount_id,
    });
    await refresh();
  }
  finally {
    disconnecting.delete(drive.path);
  }
}

async function forget(location: NetworkLocation) {
  try {
    const key = networkLocationKey(location);
    await settingsStore.set('networkLocations', settingsStore.userSettings.networkLocations.filter(saved => networkLocationKey(saved) !== key));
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
      @click="addDialogOpen = true"
    >
      <PlusIcon :size="16" />
      {{ t('networkLocations.add') }}
    </Button>

    <ul
      v-if="showConnected && networkMounts.length"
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
          :title="drive.network_uri || drive.mount_point"
          @click="emit('navigate', drive.path)"
        >
          <NetworkIcon :size="16" />
          <span>{{ drive.name }}</span>
        </Button>
        <Button
          v-if="drive.can_disconnect"
          variant="ghost"
          size="xs"
          :title="t(isGvfsMount(drive) ? 'networkLocations.eject' : 'disconnect')"
          :aria-label="t(isGvfsMount(drive) ? 'networkLocations.eject' : 'disconnect')"
          :disabled="disconnecting.has(drive.path)"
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
          :title="networkLocationUri(location)"
          :disabled="connections.has(networkLocationKey(location))"
          @click="connectSaved(location)"
        >
          <NetworkIcon :size="16" />
          <span>{{ networkLocationLabel(location) }}</span>
        </Button>
        <Button
          v-if="connections.has(networkLocationKey(location))"
          variant="ghost"
          size="xs"
          @click="connections.get(networkLocationKey(location))?.abort()"
        >
          {{ t('cancel') }}
        </Button>
        <Button
          v-else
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
        <template v-if="location.can_mount">
          <Button
            variant="ghost"
            size="sm"
            class="network-locations__location"
            :title="location.mount_point"
            :disabled="connections.has(location.mount_point)"
            @click="connect(location.mount_point, location.source, signal => mountNfsLocation(location.mount_point, location.source, signal))"
          >
            <NetworkIcon :size="16" />
            <span>{{ location.source }}</span>
          </Button>
          <Button
            v-if="connections.has(location.mount_point)"
            variant="ghost"
            size="xs"
            @click="connections.get(location.mount_point)?.abort()"
          >
            {{ t('cancel') }}
          </Button>
        </template>
        <template v-else>
          {{ location.source }}
          <p class="network-locations__hint">
            {{ t('networkLocations.nfsSetup') }}
          </p>
        </template>
      </li>
    </ul>

    <MountDialog
      v-model:open="addDialogOpen"
      network-only
    />
  </div>
</template>

<style scoped>
.network-locations {
  padding: 8px;
  overflow-y: auto;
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

.network-locations__location svg {
  flex-shrink: 0;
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
