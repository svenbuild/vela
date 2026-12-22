// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { invoke } from '@tauri-apps/api/core';
import type { DirContents, DirEntry, ReadDirOptions } from '@/types/dir-entry';
import type { DriveInfo } from '@/types/drive-info';
import { systemDrives } from '@/stores/runtime/system-drives';
import { readDir } from '@/utils/read-dir';
import normalizePath, {
  canonicalizePath,
  getNetworkMountForPath,
  isGvfsRootPath,
  getParentPath,
  getPathDisplayName,
  isUncShareRootPath,
  isWslPath,
} from '@/utils/normalize-path';
import { isProtectedSystemPath } from '@/utils/is-protected-system-path';
import {
  isUnderUnixSystemMount,
  isWindowsLocationsScopePath,
} from '@/utils/system-mount-roots';
import {
  isNetworkVirtualPath,
  isVirtualDirectoryPath,
  isVirtualLocationPath,
  isWslHostVirtualPath,
  LOCATIONS_VIRTUAL_PATH,
  NETWORK_VIRTUAL_PATH,
  WSL_HOST_VIRTUAL_PATH,
} from '@/utils/virtual-path-constants';
import { createDriveEntryMetadata } from '@/utils/drive-icon';
import { rememberArchiveFolder } from '@/utils/archive-browse';

export {
  isDriveListVirtualPath,
  isVirtualDirectoryPath,
  isVirtualLocationPath,
  isWslHostVirtualPath,
  LOCATIONS_VIRTUAL_PATH,
  WSL_HOST_VIRTUAL_PATH,
} from '@/utils/virtual-path-constants';

export function virtualLocationPathExists(path: string): boolean {
  return isVirtualDirectoryPath(getNavigationPath(path));
}

export function getNavigationPath(path: string): string {
  return isNetworkVirtualPath(path) || isGvfsRootPath(path) ? NETWORK_VIRTUAL_PATH : normalizePath(path);
}

export function getVirtualLocationDisplayName(path: string, translate: (key: string) => string): string | null {
  if (isVirtualLocationPath(path)) {
    return translate('locations');
  }

  if (isNetworkVirtualPath(path) || isGvfsRootPath(path)) {
    return translate('networkTab');
  }

  if (isWslHostVirtualPath(path)) {
    return getPathDisplayName(WSL_HOST_VIRTUAL_PATH);
  }

  return null;
}

export function driveInfoToDirEntry(drive: DriveInfo): DirEntry {
  const normalizedPath = normalizePath(drive.path);
  const displayName = drive.name.trim() || getPathDisplayName(normalizedPath) || normalizedPath;

  return {
    name: displayName,
    path: normalizedPath,
    is_file: false,
    is_dir: true,
    is_hidden: false,
    is_symlink: false,
    size: drive.total_space,
    item_count: null,
    created_time: 0,
    modified_time: 0,
    accessed_time: 0,
    ext: null,
    mime: null,
    drive_metadata: createDriveEntryMetadata(drive),
  };
}

export function createDirectoryEntry(path: string, name: string, itemCount: number | null = null): DirEntry {
  return {
    name,
    path,
    is_file: false,
    is_dir: true,
    is_hidden: false,
    is_symlink: false,
    size: 0,
    item_count: itemCount,
    created_time: 0,
    modified_time: 0,
    accessed_time: 0,
    ext: null,
    mime: null,
  };
}

export function createLocationsDirEntry(): DirEntry {
  return createDirectoryEntry(LOCATIONS_VIRTUAL_PATH, '');
}

export function createWslHostDirEntry(distributionCount: number | null = null): DirEntry {
  return createDirectoryEntry(
    WSL_HOST_VIRTUAL_PATH,
    getPathDisplayName(WSL_HOST_VIRTUAL_PATH),
    distributionCount,
  );
}

export function isWslDistributionDrive(drive: DriveInfo): boolean {
  const normalizedPath = normalizePath(drive.path);
  return isWslPath(normalizedPath) && isUncShareRootPath(normalizedPath);
}

export function getWslDistributionDrives(drives: DriveInfo[]): DriveInfo[] {
  return drives.filter(drive => isWslDistributionDrive(drive));
}

export function buildLocationsDirectoryFromDrives(drives: DriveInfo[]): DirContents {
  return buildDriveDirectory(LOCATIONS_VIRTUAL_PATH, drives);
}

function buildNetworkDirectory(drives: DriveInfo[]): DirContents {
  return buildDriveDirectory(NETWORK_VIRTUAL_PATH, drives.filter(drive => drive.drive_type === 'Network'));
}

function buildDriveDirectory(path: string, drives: DriveInfo[]): DirContents {
  const entries = drives.map(drive => driveInfoToDirEntry(drive));
  const directoryCount = entries.length;

  return {
    path,
    entries,
    total_count: directoryCount,
    dir_count: directoryCount,
    file_count: 0,
    opened_directory_times: {
      modified_time: 0,
      accessed_time: 0,
      created_time: 0,
    },
  };
}

function formatLocationsEntryDisplaySignature(entry: DirEntry): string {
  return [
    normalizePath(entry.path),
    entry.name,
    String(entry.size),
    entry.drive_metadata?.drive_type ?? '',
    entry.drive_metadata?.device_path ?? '',
    entry.drive_metadata?.file_system ?? '',
    entry.drive_metadata?.mount_id ?? '',
    String(entry.drive_metadata?.can_disconnect ?? ''),
    entry.drive_metadata?.is_removable ? '1' : '0',
    entry.item_count === null ? '' : String(entry.item_count),
  ].join('\x1f');
}

export function getLocationsDriveListDisplaySignature(drives: DriveInfo[]): string {
  return buildLocationsDirectoryFromDrives(drives).entries
    .map(entry => formatLocationsEntryDisplaySignature(entry))
    .sort()
    .join('\0');
}

export function getLocationsEntriesDisplaySignature(entries: DirEntry[]): string {
  return entries
    .map(entry => formatLocationsEntryDisplaySignature(entry))
    .sort()
    .join('\0');
}

export async function readLocationsDirectory(): Promise<DirContents> {
  const drives = await invoke<DriveInfo[]>('get_system_drives');
  return buildLocationsDirectoryFromDrives(drives);
}

export function buildWslHostDirectoryFromDrives(drives: DriveInfo[]): DirContents {
  const entries = getWslDistributionDrives(drives).map(drive => driveInfoToDirEntry(drive));
  const directoryCount = entries.length;

  return {
    path: WSL_HOST_VIRTUAL_PATH,
    entries,
    total_count: directoryCount,
    dir_count: directoryCount,
    file_count: 0,
    opened_directory_times: {
      modified_time: 0,
      accessed_time: 0,
      created_time: 0,
    },
  };
}

export async function readWslHostDirectory(): Promise<DirContents> {
  const drives = await invoke<DriveInfo[]>('get_system_drives');
  return buildWslHostDirectoryFromDrives(drives);
}

export function buildVirtualDirectoryFromDrives(path: string, drives: DriveInfo[]): DirContents | null {
  if (isNetworkVirtualPath(path)) {
    return buildNetworkDirectory(drives);
  }

  if (isVirtualLocationPath(path)) {
    return buildLocationsDirectoryFromDrives(drives);
  }

  if (isWslHostVirtualPath(path)) {
    return buildWslHostDirectoryFromDrives(drives);
  }

  return null;
}

export async function resolveDirectoryContents(
  path: string,
  options?: ReadDirOptions,
): Promise<DirContents> {
  if (isNetworkVirtualPath(getNavigationPath(path))) {
    return buildNetworkDirectory(systemDrives.value);
  }

  if (isVirtualLocationPath(path)) {
    return readLocationsDirectory();
  }

  if (isWslHostVirtualPath(path)) {
    return readWslHostDirectory();
  }

  const contents = await readDir(path, options);
  rememberArchiveFolder(contents);
  return contents;
}

export async function resolveDirEntry(
  path: string,
  timeoutMs?: number,
): Promise<DirEntry | null> {
  if (isNetworkVirtualPath(getNavigationPath(path))) {
    return createDirectoryEntry(NETWORK_VIRTUAL_PATH, getPathDisplayName(NETWORK_VIRTUAL_PATH));
  }

  if (isVirtualLocationPath(path)) {
    return createLocationsDirEntry();
  }

  if (isWslHostVirtualPath(path)) {
    return createWslHostDirEntry();
  }

  try {
    return await invoke<DirEntry>('get_dir_entry_with_timeout', {
      path,
      timeoutMs,
    });
  }
  catch {
    return null;
  }
}

export async function getLocationsDrivePaths(): Promise<string[]> {
  const contents = await readLocationsDirectory();
  return contents.entries.map(entry => entry.path);
}

export function getNavigableParentPath(path: string, platform: string | null): string | null {
  const normalizedPath = getNavigationPath(path);

  if (isVirtualLocationPath(normalizedPath)) {
    return null;
  }

  if (isWslHostVirtualPath(normalizedPath) || isNetworkVirtualPath(normalizedPath)) {
    return LOCATIONS_VIRTUAL_PATH;
  }

  const canonicalPath = canonicalizePath(normalizedPath);

  if (platform === 'windows'
    && isWslPath(canonicalPath)
    && isUncShareRootPath(canonicalPath)) {
    return WSL_HOST_VIRTUAL_PATH;
  }

  const mount = getNetworkMountForPath(canonicalPath);

  if (mount && canonicalPath === canonicalizePath(mount.path)) {
    return NETWORK_VIRTUAL_PATH;
  }

  if (isProtectedSystemPath(canonicalPath, platform)) {
    return LOCATIONS_VIRTUAL_PATH;
  }

  return getParentPath(normalizedPath);
}

export function shouldPrependLocationsCrumb(path: string, platform: string | null): boolean {
  const normalizedPath = normalizePath(path);

  if (isVirtualLocationPath(normalizedPath)) {
    return true;
  }

  if (platform === 'windows') {
    return isWindowsLocationsScopePath(normalizedPath);
  }

  return isUnderUnixSystemMount(normalizedPath);
}
