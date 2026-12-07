// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it } from 'vitest';
import type { DirEntry } from '@/types/dir-entry';
import {
  canDisconnectDriveEntry,
  canDisconnectDriveMetadata,
  canEjectDriveEntry,
  getDisconnectDriveTarget,
} from '@/utils/drive-disconnect-policy';

function createNetworkDriveEntry(path = 'Z:/'): DirEntry {
  return {
    name: 'test (Z:)',
    path,
    is_file: false,
    is_dir: true,
    is_hidden: false,
    is_symlink: false,
    size: 1000,
    item_count: null,
    created_time: 0,
    modified_time: 0,
    accessed_time: 0,
    ext: null,
    mime: null,
    drive_metadata: {
      drive_type: 'Network',
      file_system: 'NTFS',
      is_removable: false,
      is_mounted: true,
      mount_point: 'Z:\\',
      device_path: 'Z:\\',
    },
  };
}

describe('canDisconnectDriveEntry', () => {
  it('shows disconnect for network drive entries using metadata', () => {
    expect(canDisconnectDriveEntry(createNetworkDriveEntry(), 'windows')).toBe(true);
  });

  it('does not show disconnect for regular directories', () => {
    const entry: DirEntry = {
      ...createNetworkDriveEntry('D:/Apps'),
      drive_metadata: undefined,
    };

    expect(canDisconnectDriveEntry(entry, 'windows')).toBe(false);
  });
});

describe('getDisconnectDriveTarget', () => {
  it('builds a backend command target from entry metadata', () => {
    const entry = createNetworkDriveEntry();
    const target = getDisconnectDriveTarget(entry);

    expect(target).toEqual({
      devicePath: 'Z:\\',
      mountPoint: 'Z:\\',
      driveType: 'Network',
      filesystem: 'NTFS',
    });
  });
});

describe('canDisconnectDriveMetadata', () => {
  it('allows network metadata on every platform', () => {
    expect(canDisconnectDriveMetadata({
      drive_type: 'Network',
      file_system: 'NTFS',
      is_removable: false,
      is_mounted: true,
      mount_point: 'Z:\\',
      device_path: 'Z:\\',
    }, 'windows')).toBe(true);
  });

  it('blocks unmounted metadata', () => {
    expect(canDisconnectDriveMetadata({
      drive_type: 'Network',
      file_system: 'NTFS',
      is_removable: false,
      is_mounted: false,
      mount_point: 'Z:\\',
      device_path: 'Z:\\',
    }, 'windows')).toBe(false);
  });

  it('blocks non-removable linux root filesystem', () => {
    expect(canDisconnectDriveMetadata({
      drive_type: 'SSD',
      file_system: 'ext4',
      is_removable: false,
      is_mounted: true,
      mount_point: '/',
      device_path: '/dev/nvme0n1p2',
    }, 'linux')).toBe(false);
  });

  it('allows removable linux mounts', () => {
    expect(canDisconnectDriveMetadata({
      drive_type: 'SSD',
      file_system: 'ext4',
      is_removable: true,
      is_mounted: true,
      mount_point: '/media/user/Backup',
      device_path: '/dev/sdb1',
    }, 'linux')).toBe(true);
  });
});

describe('canEjectDriveEntry', () => {
  it('shows eject only for mounted drives that can be ejected', () => {
    const entry = createNetworkDriveEntry('E:/');
    const metadata = entry.drive_metadata!;

    expect(canEjectDriveEntry(entry)).toBe(false);
    expect(canEjectDriveEntry({
      ...entry,
      drive_metadata: {
        ...metadata,
        can_eject: true,
      },
    })).toBe(true);
    expect(canEjectDriveEntry({
      ...entry,
      drive_metadata: {
        ...metadata,
        can_eject: true,
        is_mounted: false,
      },
    })).toBe(false);
  });
});
