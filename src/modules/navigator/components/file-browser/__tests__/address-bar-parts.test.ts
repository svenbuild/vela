// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { afterEach, describe, expect, it } from 'vitest';
import { systemDrives } from '@/stores/runtime/system-drives';
import { getNetworkPathUrl, getPathDisplayName } from '@/utils/normalize-path';
import { LOCATIONS_VIRTUAL_PATH, NETWORK_VIRTUAL_PATH } from '@/utils/virtual-path-constants';
import { getNavigableParentPath, getNavigationPath, resolveDirEntry } from '@/utils/virtual-locations';
import { buildAddressBarParts } from '../address-bar-parts';

describe('buildAddressBarParts', () => {
  afterEach(() => {
    systemDrives.value = [];
  });

  it('shows a GVfs root as a network location and keeps local breadcrumb paths', () => {
    const root = '/run/user/1000/gvfs/smb-share:port=41445,server=127.0.0.1,share=vela-test';
    systemDrives.value = [{
      drive_type: 'Network',
      name: 'vela-test (127.0.0.1)',
      path: root,
      mount_point: root,
      device_path: root,
      file_system: 'smb-share',
      network_uri: 'smb://127.0.0.1:41445/vela-test',
      total_space: 0,
      available_space: 0,
      used_space: 0,
      percent_used: 0,
      is_removable: false,
      is_read_only: false,
      is_mounted: true,
    }];

    const nested = `${root}/Photos and videos`;
    const parts = buildAddressBarParts(nested, 'linux', 'Locations', 'Network');
    expect(parts.map(part => part.name)).toEqual(['Network', 'vela-test (127.0.0.1)', 'Photos and videos']);
    expect(parts.map(part => part.path)).toEqual([NETWORK_VIRTUAL_PATH, root, nested]);
    expect(getPathDisplayName(root)).toBe('vela-test (127.0.0.1)');
    expect(getNavigableParentPath(root, 'linux')).toBe(NETWORK_VIRTUAL_PATH);
    expect(getNetworkPathUrl(nested)).toBe('smb://127.0.0.1:41445/vela-test/Photos%20and%20videos');
    expect(getNetworkPathUrl(`${root}-copy/Photos`)).toBeUndefined();
  });

  it('uses the Network breadcrumb and parent for an SSHFS root', () => {
    const root = '/home/ann/.cache/vela/mounts/sftp-fixture';
    const source = 'sftp://ann@nas:2222/';
    systemDrives.value = [{
      drive_type: 'Network',
      name: 'ann@nas:2222 (SFTP)',
      path: root,
      mount_point: root,
      device_path: source,
      file_system: 'fuse.sshfs',
      network_uri: source,
      can_disconnect: true,
      total_space: 0,
      available_space: 0,
      used_space: 0,
      percent_used: 0,
      is_removable: false,
      is_read_only: false,
      is_mounted: true,
    }];
    expect(buildAddressBarParts(root, 'linux', 'Locations', 'Network').map(part => part.name))
      .toEqual(['Network', 'ann@nas:2222 (SFTP)']);
    expect(getNavigableParentPath(root, 'linux')).toBe(NETWORK_VIRTUAL_PATH);
    expect(getNavigableParentPath(`${root}/photos`, 'linux')).toBe(root);
  });

  it('redirects the GVfs directory to Network', async () => {
    const path = '/run/user/1000/gvfs/';
    expect(getNavigationPath(path)).toBe(NETWORK_VIRTUAL_PATH);
    expect((await resolveDirEntry(path))?.path).toBe(NETWORK_VIRTUAL_PATH);
    expect(getPathDisplayName(path, key => `t:${key}`)).toBe('t:networkTab');
    expect(buildAddressBarParts(path, 'linux', 'Locations', 'Network')).toMatchObject([
      {
        path: NETWORK_VIRTUAL_PATH,
        name: 'Network',
        isLast: true,
      },
    ]);
  });

  it('builds Locations > / for the unix filesystem root', () => {
    const parts = buildAddressBarParts('/', 'linux', 'Locations');

    expect(parts.map(part => ({
      path: part.path,
      name: part.name,
    }))).toEqual([
      {
        path: LOCATIONS_VIRTUAL_PATH,
        name: 'Locations',
      },
      {
        path: '/',
        name: '/',
      },
    ]);
  });

  it('builds Locations > C: for a windows drive root', () => {
    const parts = buildAddressBarParts('C:/', 'windows', 'Locations');

    expect(parts.map(part => ({
      path: part.path,
      name: part.name,
    }))).toEqual([
      {
        path: LOCATIONS_VIRTUAL_PATH,
        name: 'Locations',
      },
      {
        path: 'C:/',
        name: 'C:',
      },
    ]);
  });

  it('builds Locations > / for trailing-slash-only unix roots', () => {
    const parts = buildAddressBarParts('///', 'linux', 'Locations');

    expect(parts.map(part => ({
      path: part.path,
      name: part.name,
    }))).toEqual([
      {
        path: LOCATIONS_VIRTUAL_PATH,
        name: 'Locations',
      },
      {
        path: '/',
        name: '/',
      },
    ]);
  });

  it('does not prepend Locations for nested unix home paths', () => {
    const parts = buildAddressBarParts('/home/user', 'linux', 'Locations');

    expect(parts.map(part => ({
      path: part.path,
      name: part.name,
    }))).toEqual([
      {
        path: '/home',
        name: 'home',
      },
      {
        path: '/home/user',
        name: 'user',
      },
    ]);
  });
});
