// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { defineStore } from 'pinia';
import { ref, computed } from 'vue';
import type { Platform } from '@tauri-apps/plugin-os';
import { invoke } from '@tauri-apps/api/core';
import { initPlatformInfo as initSharedPlatformInfo } from '@/utils/platform-info';
import { isPortableDataDir } from '@/utils/app-dirs';

export function canUseDefaultFileManager(
  platform: Platform | null,
  defaultFileManagerAvailable: boolean,
): boolean {
  return (platform === 'windows' || platform === 'linux') && defaultFileManagerAvailable;
}

export const usePlatformStore = defineStore('platform', () => {
  const currentPlatform = ref<Platform | null>(null);
  const appUpdatesManagedExternally = ref(false);
  const supportsDefaultFileManager = ref(false);
  const isPortable = ref(false);
  const webviewCompositingDisabled = ref(false);

  const isWindows = computed(() => currentPlatform.value === 'windows');
  const isLinux = computed(() => currentPlatform.value === 'linux');
  const isUnix = computed(() => isLinux.value);

  // The calls are independent, so they share one round trip to the backend.
  async function init() {
    const [
      platformInfo,
      updatesManagedExternally,
      portable,
      compositingDisabled,
      defaultFileManagerAvailable,
    ] = await Promise.all([
      initSharedPlatformInfo(),
      invoke<boolean>('app_updates_managed_externally').catch(() => false),
      isPortableDataDir().catch(() => false),
      invoke<boolean>('webview_compositing_disabled').catch(() => false),
      invoke<boolean>('default_file_manager_available').catch(() => false),
    ]);
    currentPlatform.value = platformInfo.os;
    appUpdatesManagedExternally.value = updatesManagedExternally;
    isPortable.value = portable;
    webviewCompositingDisabled.value = compositingDisabled;
    supportsDefaultFileManager.value = canUseDefaultFileManager(
      currentPlatform.value,
      defaultFileManagerAvailable,
    );
  }

  return {
    currentPlatform,
    appUpdatesManagedExternally,
    isWindows,
    isLinux,
    isUnix,
    supportsDefaultFileManager,
    isPortable,
    webviewCompositingDisabled,
    init,
  };
});
