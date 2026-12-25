// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  homeDir,
  pictureDir,
} from '@tauri-apps/api/path';
import { appDataDir } from '@/utils/app-dirs';

export interface UserPaths {
  appDataDir: string;
  homeDir: string;
  pictureDir: string;
}

export interface CustomPaths {
  appUserDataDir: string;
  appUserDataSettingsPath: string;
  appUserDataWorkspacesPath: string;
  appUserDataStatsPath: string;
  appUserDataLifetimeStatsPath: string;
  appStorageCustomBackgroundsPath: string;
}

export interface UserPathsFunctions {
  appDataDir: () => Promise<string>;
  homeDir: () => Promise<string>;
  pictureDir: () => Promise<string>;
}

export const userPathsFunctions: UserPathsFunctions = {
  appDataDir,
  homeDir,
  pictureDir,
};
