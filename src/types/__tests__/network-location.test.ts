// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it } from 'vitest';
import {
  isConnectedNetworkLocation, networkLocationLabel, networkLocationUri, parseNetworkLocation, type NetworkLocation,
} from '@/types/network-location';

const smb: NetworkLocation = {
  protocol: 'smb',
  host: '192.168.1.5',
  remote_path: 'media',
  username: 'alex',
  port: null,
  map_drive: false,
};

describe('saved network locations', () => {
  it('uses the same names as connected mounts', () => {
    const sftp: NetworkLocation = {
      ...smb,
      protocol: 'sftp',
      host: 'build.lan',
      port: 2222,
      remote_path: '/',
    };
    expect(networkLocationLabel(smb)).toBe('media (192.168.1.5)');
    expect(networkLocationLabel(sftp)).toBe('alex@build.lan:2222 (SFTP)');
    expect(networkLocationLabel({
      ...sftp,
      port: 22,
    })).toBe('alex@build.lan (SFTP)');
    expect(networkLocationLabel({
      ...smb,
      protocol: 'nfs',
      host: 'nas',
      remote_path: '/export/backups',
    })).toBe('backups (nas)');
  });

  it('rejects credentials and invalid fields from imported settings', () => {
    for (const location of [
      {
        ...smb,
        host: 'alex:secret@nas',
      },
      {
        ...smb,
        host: 'smb://alex:secret@nas',
      },
      {
        ...smb,
        host: '2001:invalid::1',
      },
      {
        ...smb,
        username: 'alex:secret',
      },
      {
        ...smb,
        username: 'alex@nas',
      },
      {
        ...smb,
        remote_path: 'media/../../other',
      },
      {
        ...smb,
        port: 1.5,
      },
      {
        ...smb,
        map_drive: 'true',
      },
    ]) {
      expect(parseNetworkLocation(location)).toBeNull();
    }
  });

  it('rebuilds the URI from canonical fields and preserves path bytes', () => {
    const location = parseNetworkLocation({
      ...smb,
      host: 'NAS',
      username: 'WORK\\ann',
      remote_path: 'Photos /%2F',
      label: 'ignored',
      uri: 'ignored',
    });
    expect(location).toEqual({
      ...smb,
      host: 'nas',
      username: 'WORK\\ann',
      remote_path: 'Photos /%2F',
    });
    expect(networkLocationUri(location!)).toBe('smb://WORK;ann@nas/Photos%20/%252F');
  });
});

describe('isConnectedNetworkLocation', () => {
  it('matches a Windows SMB share by host and share regardless of account or subfolder', () => {
    const location = {
      ...smb,
      host: 'nas',
      username: 'alice',
      port: 445,
      remote_path: 'Älbum/photos',
    };
    expect(isConnectedNetworkLocation(location, 'smb://NAS/%C3%A4LBUM', true)).toBe(true);
    expect(isConnectedNetworkLocation(location, 'smb://NAS/Other', true)).toBe(false);
    expect(isConnectedNetworkLocation(location, 'smb://other/%C3%A4LBUM', true)).toBe(false);
    expect(location.username).toBe('alice');
  });
});
