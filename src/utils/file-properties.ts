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

export interface RecursivePermissions {
  files: number;
  folders: number;
}

export interface PermissionFailure {
  path: string;
  message: string;
}

export function setFilePermissions(path: string, mode: number, recursive?: RecursivePermissions) {
  return invoke<PermissionFailure[]>('set_file_permissions', {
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
