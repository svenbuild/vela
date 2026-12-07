// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

export const LOCATIONS_VIRTUAL_PATH = 'vela://locations';
export const NETWORK_VIRTUAL_PATH = 'vela://network';
export const WSL_HOST_VIRTUAL_PATH = '//wsl.localhost';

export function isVirtualLocationPath(path: string): boolean {
  return path.replace(/\\/g, '/') === LOCATIONS_VIRTUAL_PATH;
}

export function isNetworkVirtualPath(path: string): boolean {
  return path.replace(/\\/g, '/').replace(/\/+$/, '') === NETWORK_VIRTUAL_PATH;
}

export function isDriveListVirtualPath(path: string): boolean {
  return isVirtualLocationPath(path) || isNetworkVirtualPath(path);
}

export function isWslHostVirtualPath(path: string): boolean {
  const normalizedPath = path.replace(/\\/g, '/').replace(/\/+$/, '').toLowerCase();

  return normalizedPath === WSL_HOST_VIRTUAL_PATH || normalizedPath === '//wsl$';
}

export function isVirtualDirectoryPath(path: string): boolean {
  return isDriveListVirtualPath(path) || isWslHostVirtualPath(path);
}
