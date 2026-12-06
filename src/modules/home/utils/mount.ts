// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { markRaw } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import type { Platform } from '@tauri-apps/plugin-os';
import { toast, ToastStatic } from '@/components/ui/toaster';
import { i18n } from '@/localization';
import type { NetworkLocation, NetworkProtocol } from '@/types/network-location';
import { refreshDrives } from '@/modules/home/composables/use-drives';

export type NetworkShareForm = {
  protocol: NetworkProtocol;
  host: string;
  port: string;
  username: string;
  remotePath: string;
  remember: boolean;
  mapDrive: boolean;
};

type NetworkConnection = {
  path: string;
  location: NetworkLocation;
};

export function getNetworkProtocols(platform: Platform | null): NetworkProtocol[] {
  if (platform === 'windows') {
    return ['smb'];
  }

  return ['smb', 'sftp', 'nfs'];
}

export type ParsedPort = {
  port: number | null;
  isValid: boolean;
};

export function parsePort(portText: string): ParsedPort {
  const trimmed = portText.trim();

  if (trimmed === '') {
    return {
      port: null,
      isValid: true,
    };
  }

  if (!/^\d+$/.test(trimmed)) {
    return {
      port: null,
      isValid: false,
    };
  }

  const port = Number(trimmed);
  const isValid = port >= 1 && port <= 65535;

  return {
    port: isValid ? port : null,
    isValid,
  };
}

async function refreshDrivesQuietly() {
  try {
    await refreshDrives();
  }
  catch (refreshError) {
    console.error('Failed to refresh drives:', refreshError);
  }
}

export async function mountDevice(devicePath: string): Promise<string> {
  const mountPoint = await invoke<string>('mount_drive', { devicePath });
  await refreshDrivesQuietly();
  return mountPoint;
}

export function networkLocationFromForm(form: NetworkShareForm): NetworkLocation {
  return {
    protocol: form.protocol,
    host: form.host.trim(),
    port: form.protocol === 'sftp' ? parsePort(form.port).port : null,
    username: form.protocol !== 'nfs' ? form.username.trim() || null : null,
    remote_path: form.remotePath.trim(),
    map_drive: form.mapDrive,
  };
}

export async function mountNetworkShare(location: NetworkLocation): Promise<NetworkConnection> {
  const connection = await invoke<NetworkConnection>('mount_network_share', { location });
  await refreshDrivesQuietly();
  return connection;
}

export async function mountNfsLocation(mountPoint: string): Promise<string> {
  const path = await invoke<string>('mount_nfs_location', { mountPoint });
  await refreshDrivesQuietly();
  return path;
}

export function showNetworkConnectionError(name: string, error: unknown) {
  const { te, t } = i18n.global;
  const message = error instanceof Error ? error.message : String(error);
  toast.custom(markRaw(ToastStatic), {
    componentProps: {
      data: {
        title: t('mountDialog.connectFailed', { name }),
        description: te(message) ? t(message) : message,
      },
    },
  });
}
