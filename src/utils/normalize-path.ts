// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { systemDrives } from '@/stores/runtime/system-drives';
import type { DriveInfo } from '@/types/drive-info';
import { getPlatformInfo, isPlatformInfoInitialized } from '@/utils/platform-info';
import {
  isNetworkVirtualPath,
  isVirtualLocationPath,
  toForwardSlashes,
  withoutTrailingSlashes,
} from '@/utils/virtual-path-constants';

function backslashIsPathSeparator(): boolean {
  return !isPlatformInfoInitialized() || getPlatformInfo().isWindows;
}

export default function normalizePath(path: string): string {
  return backslashIsPathSeparator() ? toForwardSlashes(path) : path;
}

export function canonicalizePath(path: string): string {
  const normalizedPath = normalizePath(path);
  return withoutTrailingSlashes(normalizedPath) || (normalizedPath.startsWith('/') ? '/' : '');
}

export function stripTrailingSlashesPreservingRoot(path: string): string {
  return canonicalizePath(path);
}

export function isUnixFilesystemRoot(path: string): boolean {
  return canonicalizePath(path) === '/';
}

export function isUncPath(path: string): boolean {
  const normalizedPath = normalizePath(path);
  return normalizedPath.startsWith('//') && !normalizedPath.startsWith('///');
}

export function isWslPath(path: string): boolean {
  const normalizedPath = normalizePath(path).toLowerCase();

  if (!isUncPath(normalizedPath)) {
    return false;
  }

  const firstSegment = normalizedPath.slice(2).split('/').filter(Boolean)[0] ?? '';
  return firstSegment === 'wsl.localhost' || firstSegment === 'wsl$';
}

export function isWslHostRootUncPath(path: string): boolean {
  const normalizedPath = canonicalizePath(path).toLowerCase();

  if (!isUncPath(normalizedPath)) {
    return false;
  }

  const segments = normalizedPath.slice(2).split('/').filter(Boolean);

  if (segments.length !== 1) {
    return false;
  }

  return segments[0] === 'wsl.localhost' || segments[0] === 'wsl$';
}

export function isWindowsDriveRootPath(path: string): boolean {
  const normalizedPath = canonicalizePath(path);
  return /^[A-Za-z]:$/.test(normalizedPath);
}

export function isUncShareRootPath(path: string): boolean {
  const normalizedPath = canonicalizePath(path);

  if (!isUncPath(normalizedPath)) {
    return false;
  }

  return normalizedPath.slice(2).split('/').filter(Boolean).length === 2;
}

export function getPathSegments(path: string): string[] {
  return canonicalizePath(path).split('/').filter(Boolean);
}

export function getAddressBarSegments(path: string): string[] {
  const canonicalPath = canonicalizePath(path);

  if (isUnixFilesystemRoot(canonicalPath)) {
    return ['/'];
  }

  return getPathSegments(canonicalPath);
}

export function getPathLeafName(path: string): string {
  const canonicalPath = canonicalizePath(path);

  if (!canonicalPath) {
    return '';
  }

  const pathSegments = getPathSegments(canonicalPath);
  return pathSegments[pathSegments.length - 1] || canonicalPath;
}

export function getParentPath(path: string): string | null {
  const canonicalPath = canonicalizePath(path);

  if (!canonicalPath || isUnixFilesystemRoot(canonicalPath)) {
    return null;
  }

  if (isUncPath(canonicalPath)) {
    const pathSegments = canonicalPath.slice(2).split('/').filter(Boolean);

    if (pathSegments.length <= 1) {
      return null;
    }

    return `//${pathSegments.slice(0, -1).join('/')}`;
  }

  const slashIndex = canonicalPath.lastIndexOf('/');

  if (slashIndex < 0) {
    return null;
  }

  if (slashIndex === 0) {
    return '/';
  }

  const parentPath = canonicalPath.substring(0, slashIndex);
  return parentPath.endsWith(':') ? `${parentPath}/` : parentPath;
}

export function getParentDirectory(filePath: string): string {
  return getParentPath(filePath) ?? canonicalizePath(filePath);
}

export function joinPath(parentPath: string, childName: string): string {
  const canonicalParentPath = canonicalizePath(parentPath);
  const trimmedChildName = childName.replace(/^\/+|\/+$/g, '');

  if (!trimmedChildName) {
    return canonicalParentPath;
  }

  if (!canonicalParentPath) {
    return trimmedChildName;
  }

  if (isUnixFilesystemRoot(canonicalParentPath)) {
    return `/${trimmedChildName}`;
  }

  return `${canonicalParentPath}/${trimmedChildName}`;
}

export function isSameOrDescendantPath(childPath: string, parentPath: string): boolean {
  const canonicalChildPath = canonicalizePath(childPath);
  const canonicalParentPath = canonicalizePath(parentPath);

  if (!canonicalChildPath || !canonicalParentPath) {
    return false;
  }

  if (canonicalChildPath === canonicalParentPath) {
    return true;
  }

  if (isUnixFilesystemRoot(canonicalParentPath)) {
    return canonicalChildPath.startsWith('/');
  }

  return canonicalChildPath.startsWith(`${canonicalParentPath}/`);
}

/**
 * `isSameOrDescendantPath` against many parents: looks up the folders above a path instead of
 * comparing it with every parent.
 */
export function createParentPathLookup(parentPaths: Iterable<string>) {
  const parentCounts = new Map<string, number>();

  for (const parentPath of parentPaths) {
    const canonicalPath = canonicalizePath(parentPath);

    if (canonicalPath) {
      parentCounts.set(canonicalPath, (parentCounts.get(canonicalPath) ?? 0) + 1);
    }
  }

  /** How many of the parents are the path itself. */
  function countSame(path: string): number {
    return parentCounts.get(canonicalizePath(path)) ?? 0;
  }

  function isInside(path: string): boolean {
    const canonicalPath = canonicalizePath(path);

    if (canonicalPath !== '/' && canonicalPath.startsWith('/') && parentCounts.has('/')) {
      return true;
    }

    for (let end = canonicalPath.lastIndexOf('/'); end > 0; end = canonicalPath.lastIndexOf('/', end - 1)) {
      if (parentCounts.has(canonicalPath.slice(0, end))) {
        return true;
      }
    }

    return false;
  }

  return {
    countSame,
    isInside,
    isSameOrInside: (path: string) => countSame(path) > 0 || isInside(path),
  };
}

export function getNetworkMountForPath(path: string): DriveInfo | undefined {
  if (!path.startsWith('/')) {
    return undefined;
  }

  return systemDrives.value.find(drive => (isGvfsMount(drive) || (drive.file_system === 'fuse.sshfs' && drive.network_uri?.startsWith('sftp://')))
    && isSameOrDescendantPath(path, drive.path));
}

export function isGvfsMount(drive: DriveInfo): boolean {
  return drive.drive_type === 'Network' && drive.mount_point.startsWith('/') && !drive.mount_point.startsWith('//')
    && drive.device_path === drive.mount_point;
}

export function isGvfsRootPath(path: string): boolean {
  const root = canonicalizePath(path);
  return root.endsWith('/gvfs') && (/^\/run\/user\/\d+\/gvfs$/.test(root)
    || systemDrives.value.some(drive => isGvfsMount(drive) && getParentPath(drive.path) === root));
}

export function getNetworkRootLabel(path: string): string | undefined {
  const mount = getNetworkMountForPath(path);
  return mount && canonicalizePath(path) === canonicalizePath(mount.path) ? mount.name : undefined;
}

export function getNetworkPathUrl(path: string): string | undefined {
  const mount = getNetworkMountForPath(path);

  if (!mount?.network_uri) {
    return undefined;
  }

  const relativePath = canonicalizePath(path).slice(canonicalizePath(mount.path).length);
  return relativePath
    ? mount.network_uri.replace(/\/$/, '') + relativePath.split('/').map(encodeURIComponent).join('/')
    : mount.network_uri;
}

export function getPathDisplayName(path: string, translate?: (key: string) => string): string {
  if (isNetworkVirtualPath(path) || isGvfsRootPath(path)) {
    return translate ? translate('networkTab') : 'Network';
  }

  if (isVirtualLocationPath(path)) {
    if (translate) {
      return translate('locations');
    }

    return 'Locations';
  }

  const normalizedPath = normalizePath(path);

  if (!normalizedPath) {
    return '';
  }

  if (isUnixFilesystemRoot(normalizedPath)) {
    return '/';
  }

  const leafName = getNetworkRootLabel(normalizedPath) ?? getPathLeafName(normalizedPath);
  return leafName || normalizedPath;
}

/** Paths are kept with `/` inside Vela; Windows shows them with `\`. URLs stay as they are. */
export function toNativePathSeparators(path: string): string {
  const isWindows = isPlatformInfoInitialized() && getPlatformInfo().isWindows;
  return isWindows && !path.includes('://') ? path.replace(/\//g, '\\') : path;
}

export function getPathDisplayValue(path: string): string {
  return toNativePathSeparators(getNormalizedPathDisplayValue(path));
}

export function getNormalizedPathDisplayValue(path: string): string {
  const normalizedPath = normalizePath(path);

  if (!normalizedPath) {
    return '';
  }

  if (isUnixFilesystemRoot(normalizedPath)) {
    return '/';
  }

  if (isWindowsDriveRootPath(normalizedPath)) {
    return `${canonicalizePath(normalizedPath)}/`;
  }

  if (isUncShareRootPath(normalizedPath)) {
    return canonicalizePath(normalizedPath);
  }

  return getNetworkPathUrl(normalizedPath) ?? normalizedPath;
}
