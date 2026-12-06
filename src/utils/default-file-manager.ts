// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { invoke } from '@tauri-apps/api/core';

export async function isDefaultFileManager(): Promise<boolean> {
  return await invoke<boolean>('is_default_file_manager');
}

export async function setDefaultFileManager(enabled: boolean): Promise<boolean> {
  return await invoke<boolean>('set_default_file_manager', { enabled });
}

export interface FileManagerServiceStatus {
  enabled: boolean;
  ownsName: boolean;
}

export function getLinuxDefaultFileManager() {
  return invoke<string | null>('get_linux_default_file_manager');
}

export function setLinuxDefaultFileManager() {
  return invoke<void>('set_linux_default_file_manager');
}

export function getFileManagerServiceStatus() {
  return invoke<FileManagerServiceStatus>('get_file_manager_service_status');
}

export function setFileManagerServiceEnabled(enabled: boolean) {
  return invoke<void>('set_file_manager_service_enabled', { enabled });
}
