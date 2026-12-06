// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { afterEach, describe, expect, it } from 'vitest';
import { systemDrives } from '@/stores/runtime/system-drives';
import type { DriveInfo } from '@/types/drive-info';
import { driveInfoToDirEntry } from '@/utils/virtual-locations';
import type { DirEntry } from '@/types/dir-entry';
import {
  getEntryActionPolicy,
  isActionBlockedByEntryPolicy,
  isSelectionVirtualLocation,
} from '@/utils/entry-action-policy';
import { LOCATIONS_VIRTUAL_PATH } from '@/utils/virtual-path-constants';

function createEntry(path: string): DirEntry {
  return {
    name: path,
    path,
    is_file: false,
    is_dir: true,
    is_hidden: false,
    is_symlink: false,
    size: 0,
    item_count: null,
    created_time: 0,
    modified_time: 0,
    accessed_time: 0,
    ext: null,
    mime: null,
  };
}

describe('entry-action-policy', () => {
  afterEach(() => {
    systemDrives.value = [];
  });

  it.each([
    ['/run/user/1000/gvfs/smb-share:server=nas,share=photos', 'smb-share'],
    ['/home/ann/.cache/vela/mounts/sftp-fixture', 'fuse.sshfs'],
    ['/backups/nas', 'nfs4'],
  ])('protects %s as a drive row and a plain directory entry', (path, fileSystem) => {
    const drive = {
      name: 'photos (nas)',
      path,
      mount_point: path,
      file_system: fileSystem,
      drive_type: 'Network',
      device_path: path,
      is_mounted: true,
    } as DriveInfo;
    const row = driveInfoToDirEntry(drive);

    for (const action of ['rename', 'cut', 'link', 'delete', 'delete-permanently'] as const) {
      expect(isActionBlockedByEntryPolicy(action, [row], 'linux')).toBe(true);
    }

    systemDrives.value = [drive];
    expect(getEntryActionPolicy(path, 'linux')).toBe('system-mount-root');
    expect(getEntryActionPolicy(`${path}/subfolder`, 'linux')).toBe('normal');
  });

  describe('getEntryActionPolicy', () => {
    it('classifies virtual, mount-root, and normal paths', () => {
      expect(getEntryActionPolicy(LOCATIONS_VIRTUAL_PATH, 'windows')).toBe('virtual-location');
      expect(getEntryActionPolicy('//wsl.localhost', 'windows')).toBe('virtual-location');
      expect(getEntryActionPolicy('C:/', 'windows')).toBe('system-mount-root');
      expect(getEntryActionPolicy('C:/Users', 'windows')).toBe('normal');
      expect(getEntryActionPolicy('//wsl.localhost/Ubuntu-24.04', 'windows')).toBe('system-mount-root');
    });
  });

  describe('isSelectionVirtualLocation', () => {
    it('detects when any selected entry is the virtual locations path', () => {
      expect(isSelectionVirtualLocation([createEntry(LOCATIONS_VIRTUAL_PATH)])).toBe(true);
      expect(isSelectionVirtualLocation([createEntry('C:/Users')])).toBe(false);
    });
  });

  describe('isActionBlockedByEntryPolicy', () => {
    it('blocks destructive actions on mount roots but keeps copy available', () => {
      const entries = [createEntry('D:/')];

      expect(isActionBlockedByEntryPolicy('delete', entries, 'windows')).toBe(true);
      expect(isActionBlockedByEntryPolicy('link', entries, 'windows')).toBe(true);
      expect(isActionBlockedByEntryPolicy('copy', entries, 'windows')).toBe(false);
      expect(isActionBlockedByEntryPolicy('open-in-new-tab', entries, 'windows')).toBe(false);
    });

    it('blocks most actions for the virtual locations path itself', () => {
      const entries = [createEntry(LOCATIONS_VIRTUAL_PATH)];

      expect(isActionBlockedByEntryPolicy('delete', entries, 'windows')).toBe(true);
      expect(isActionBlockedByEntryPolicy('copy', entries, 'windows')).toBe(true);
      expect(isActionBlockedByEntryPolicy('toggle-favorite', entries, 'windows')).toBe(false);
    });

    it('honors disableDestructiveActions for mount-root entries', () => {
      const entries = [createEntry('D:/')];

      expect(isActionBlockedByEntryPolicy('delete', entries, 'windows', {
        disableDestructiveActions: true,
      })).toBe(true);
    });
  });
});
