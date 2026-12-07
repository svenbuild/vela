// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it } from 'vitest';
import {
  LOCATIONS_VIRTUAL_PATH,
  WSL_HOST_VIRTUAL_PATH,
  buildLocationsDirectoryFromDrives,
  buildWslHostDirectoryFromDrives,
  getLocationsDriveListDisplaySignature,
  getLocationsEntriesDisplaySignature,
  getNavigableParentPath,
  isVirtualDirectoryPath,
  isWslHostVirtualPath,
  shouldPrependLocationsCrumb,
  virtualLocationPathExists,
} from '@/utils/virtual-locations';
import type { DriveInfo } from '@/types/drive-info';

describe('virtual-locations', () => {
  it('detects the wsl host virtual path', () => {
    expect(isWslHostVirtualPath('//wsl.localhost')).toBe(true);
    expect(isWslHostVirtualPath('//wsl.localhost/')).toBe(true);
    expect(isWslHostVirtualPath('//wsl$')).toBe(true);
    expect(isVirtualDirectoryPath('//wsl.localhost')).toBe(true);
    expect(isWslHostVirtualPath('//wsl.localhost/Ubuntu')).toBe(false);
    expect(virtualLocationPathExists('//wsl.localhost/')).toBe(true);
  });

  it('changes the drive list signature when a share is remounted at the same path', () => {
    const drive = {
      name: 'photos (nas)',
      path: '/mnt/photos',
      mount_point: '/mnt/photos',
      file_system: 'nfs4',
      drive_type: 'Network',
      is_mounted: true,
      mount_id: '12',
    } as DriveInfo;
    expect(getLocationsDriveListDisplaySignature([drive]))
      .not.toBe(getLocationsDriveListDisplaySignature([{
        ...drive,
        mount_id: '14',
      }]));
  });

  it('keeps wsl distribution drives flat in locations', () => {
    const localDrive: DriveInfo = {
      name: 'Local Disk (C:)',
      path: 'C:/',
      mount_point: 'C:\\',
      file_system: 'NTFS',
      drive_type: 'SSD',
      total_space: 1000,
      available_space: 500,
      used_space: 500,
      percent_used: 50,
      is_removable: false,
      is_read_only: false,
      is_mounted: true,
      device_path: '\\\\.\\C:',
    };
    const wslDrive: DriveInfo = {
      name: 'Ubuntu-24.04',
      path: '//wsl.localhost/Ubuntu-24.04/',
      mount_point: '//wsl.localhost/Ubuntu-24.04/',
      file_system: 'WSL',
      drive_type: 'WSL',
      total_space: 0,
      available_space: 0,
      used_space: 0,
      percent_used: 0,
      is_removable: false,
      is_read_only: false,
      is_mounted: true,
      device_path: '//wsl.localhost/Ubuntu-24.04/',
    };

    const contents = buildLocationsDirectoryFromDrives([localDrive, wslDrive]);

    expect(contents.entries.map(entry => entry.path)).toEqual([
      'C:/',
      '//wsl.localhost/Ubuntu-24.04/',
    ]);
    expect(contents.entries[1]?.item_count).toBeNull();
  });

  it('builds wsl host directory contents from wsl distribution drives only', () => {
    const localDrive: DriveInfo = {
      name: 'Local Disk (C:)',
      path: 'C:/',
      mount_point: 'C:\\',
      file_system: 'NTFS',
      drive_type: 'SSD',
      total_space: 1000,
      available_space: 500,
      used_space: 500,
      percent_used: 50,
      is_removable: false,
      is_read_only: false,
      is_mounted: true,
      device_path: '\\\\.\\C:',
    };
    const wslDrive: DriveInfo = {
      name: 'Ubuntu-24.04',
      path: '//wsl.localhost/Ubuntu-24.04/',
      mount_point: '//wsl.localhost/Ubuntu-24.04/',
      file_system: 'WSL',
      drive_type: 'WSL',
      total_space: 0,
      available_space: 0,
      used_space: 0,
      percent_used: 0,
      is_removable: false,
      is_read_only: false,
      is_mounted: true,
      device_path: '//wsl.localhost/Ubuntu-24.04/',
    };
    const contents = buildWslHostDirectoryFromDrives([localDrive, wslDrive]);

    expect(contents.path).toBe(WSL_HOST_VIRTUAL_PATH);
    expect(contents.entries).toHaveLength(1);
    expect(contents.entries[0]?.path).toBe('//wsl.localhost/Ubuntu-24.04/');
  });

  it('detects drive metadata changes in locations display signatures', () => {
    const baseDrive: DriveInfo = {
      name: 'Local Disk (C:)',
      path: 'C:/',
      mount_point: 'C:\\',
      file_system: 'NTFS',
      drive_type: 'SSD',
      total_space: 1000,
      available_space: 500,
      used_space: 500,
      percent_used: 50,
      is_removable: false,
      is_read_only: false,
      is_mounted: true,
      device_path: '\\\\.\\C:',
    };

    const renamedDrive = {
      ...baseDrive,
      name: 'System (C:)',
    };
    const resizedDrive = {
      ...baseDrive,
      total_space: 2000,
    };
    const entries = buildLocationsDirectoryFromDrives([baseDrive]).entries;
    const baseSignature = getLocationsDriveListDisplaySignature([baseDrive]);

    expect(getLocationsEntriesDisplaySignature(entries)).toBe(baseSignature);
    expect(getLocationsDriveListDisplaySignature([renamedDrive])).not.toBe(baseSignature);
    expect(getLocationsDriveListDisplaySignature([resizedDrive])).not.toBe(baseSignature);
    expect(getLocationsDriveListDisplaySignature([{
      ...baseDrive,
      device_path: 'replacement',
    }])).not.toBe(baseSignature);
    expect(getLocationsDriveListDisplaySignature([{
      ...baseDrive,
      can_disconnect: false,
    }])).not.toBe(baseSignature);
  });

  describe('getNavigableParentPath', () => {
    it('maps windows drive roots and wsl mount roots to locations', () => {
      expect(getNavigableParentPath('C:/', 'windows')).toBe(LOCATIONS_VIRTUAL_PATH);
      expect(getNavigableParentPath('C:/Users', 'windows')).toBe('C:/');
      expect(getNavigableParentPath('//wsl.localhost', 'windows')).toBe(LOCATIONS_VIRTUAL_PATH);
      expect(getNavigableParentPath('//wsl$', 'windows')).toBe(LOCATIONS_VIRTUAL_PATH);
      expect(getNavigableParentPath('//wsl.localhost/Ubuntu', 'windows')).toBe('//wsl.localhost');
      expect(getNavigableParentPath('//wsl.localhost/Ubuntu/home', 'windows')).toBe('//wsl.localhost/Ubuntu');
    });

    it('maps unix mount roots to locations', () => {
      expect(getNavigableParentPath('/Volumes/MyDisk', 'macos')).toBe(LOCATIONS_VIRTUAL_PATH);
      expect(getNavigableParentPath('/Volumes/MyDisk/Documents', 'macos')).toBe('/Volumes/MyDisk');
      expect(getNavigableParentPath('/home/user', 'linux')).toBe('/home');
      expect(getNavigableParentPath('/', 'linux')).toBe(LOCATIONS_VIRTUAL_PATH);
    });

    it('keeps unc network paths outside locations', () => {
      expect(getNavigableParentPath('//server/share', 'windows')).toBe('//server');
      expect(getNavigableParentPath('//server/share/docs', 'windows')).toBe('//server/share');
    });
  });

  describe('shouldPrependLocationsCrumb', () => {
    it('does not prepend for unc network paths or unix home paths', () => {
      expect(shouldPrependLocationsCrumb('//server/share/docs', 'windows')).toBe(false);
      expect(shouldPrependLocationsCrumb('/home/user', 'linux')).toBe(false);
    });

    it('prepends for unix system mount paths', () => {
      expect(shouldPrependLocationsCrumb('/Volumes/MyDisk', 'macos')).toBe(true);
      expect(shouldPrependLocationsCrumb('/media/user/disk', 'linux')).toBe(true);
      expect(shouldPrependLocationsCrumb('/', 'linux')).toBe(true);
    });
  });
});
