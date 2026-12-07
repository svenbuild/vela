// SPDX-License-Identifier: GPL-3.0-or-later

import { invoke } from '@tauri-apps/api/core';

interface FileIdentity {
  device: string;
  inode: string;
}

interface PermissionEdit {
  identity: FileIdentity;
  changed: number;
}

export const FILE_PROPERTIES_CHANGED = 'file-properties-changed';

export interface FileProperties {
  owner: string | null;
  group: string | null;
  uid: number;
  gid: number;
  mode: number;
  identity: FileIdentity;
  canChangePermissions: boolean;
}

export interface PropertiesMetadata {
  path: string;
  name: string;
  ext: string | null;
  size: number;
  allocatedSize: number;
  isDir: boolean;
  isFile: boolean;
  linkTarget: string | null;
  createdTime: number;
  modifiedTime: number;
  accessedTime: number;
}

export function getPropertiesMetadata(paths: string[]) {
  return invoke<Array<{ Ok: PropertiesMetadata } | { Err: string }>>('get_properties_metadata', { paths });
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

export function setFilePermissions(path: string, mode: number, recursive?: RecursivePermissions, edit?: PermissionEdit) {
  return invoke<PermissionFailure[]>('set_file_permissions', {
    path,
    mode,
    recursive,
    edit,
  });
}

export function setFileExecutable(path: string, executable: boolean | number, edit?: PermissionEdit) {
  return invoke<void>('set_file_executable', {
    path,
    executable,
    edit,
  });
}
