// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { defineStore } from 'pinia';
import { ref } from 'vue';
import userStorageFiles from '@shared/user-storage-files.json';
import { userPathsFunctions } from '@/data/user-paths';
import type { CustomPaths, UserPaths, UserPathsFunctions } from '@/data/user-paths';
import normalizePath from '@/utils/normalize-path';

export const useUserPathsStore = defineStore('userPaths', () => {
  const userPaths = ref<UserPaths>({
    appDataDir: '',
    homeDir: '',
    pictureDir: '',
  });

  const customPaths = ref<CustomPaths>({
    appUserDataDir: '',
    appUserDataSettingsPath: '',
    appUserDataWorkspacesPath: '',
    appUserDataStatsPath: '',
    appUserDataLifetimeStatsPath: '',
    appStorageCustomBackgroundsPath: '',
  });

  async function init() {
    try {
      const promises = Object.keys(userPathsFunctions).map(async (key) => {
        try {
          const resolvedPath = await userPathsFunctions[key as keyof UserPathsFunctions]();
          userPaths.value[key as keyof UserPaths] = normalizePath(resolvedPath);
        }
        catch {
          console.warn(`Failed to resolve path for ${key}`);
          userPaths.value[key as keyof UserPaths] = '';
        }
      });
      await Promise.allSettled(promises);
      setCustomPaths();
    }
    catch (error) {
      console.error('Failed to initialize user paths:', error);
    }
  }

  function setCustomPaths() {
    const fileNames = userStorageFiles.fileNames;
    customPaths.value.appUserDataDir = `${userPaths.value.appDataDir}/${userStorageFiles.userDataDirName}`;
    customPaths.value.appUserDataSettingsPath = `${customPaths.value.appUserDataDir}/${fileNames.userSettings}`;
    customPaths.value.appUserDataWorkspacesPath = `${customPaths.value.appUserDataDir}/${fileNames.workspaces}`;
    customPaths.value.appUserDataStatsPath = `${customPaths.value.appUserDataDir}/${fileNames.userStats}`;
    customPaths.value.appUserDataLifetimeStatsPath = `${customPaths.value.appUserDataDir}/${fileNames.lifetimeStats}`;
    customPaths.value.appStorageCustomBackgroundsPath = `${customPaths.value.appUserDataDir}/media/custom-backgrounds`;
  }

  return {
    userPaths,
    customPaths,
    init,
  };
});
