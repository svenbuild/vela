// SPDX-License-Identifier: GPL-3.0-or-later

import { invoke } from '@tauri-apps/api/core';

export interface FileProperties {
  owner: string | null;
  group: string | null;
  uid: number;
  gid: number;
  mode: number;
  symbolicMode: string;
}

export function getFileProperties(path: string) {
  return invoke<FileProperties>('get_file_properties', { path });
}

export function setFilePermissions(path: string, mode: number, recursive = false) {
  return invoke<void>('set_file_permissions', {
    path,
    mode,
    recursive,
  });
}

export function setFileExecutable(path: string, executable: boolean) {
  return invoke<void>('set_file_executable', {
    path,
    executable,
  });
}
