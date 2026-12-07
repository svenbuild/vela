// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it } from 'vitest';
import { getDriveTooltipLines } from '../drive-tooltip';
import type { DriveInfo } from '@/types/drive-info';

const GB = 1024 ** 3;

const drive: DriveInfo = {
  name: 'Data',
  path: '/mnt/data',
  mount_point: '/mnt/data',
  file_system: 'ext4',
  drive_type: 'Fixed',
  total_space: 931 * GB,
  available_space: 519 * GB,
  used_space: 412 * GB,
  percent_used: 44.3,
  is_removable: false,
  is_read_only: false,
  is_mounted: true,
  device_path: '/dev/sda1',
};

function t(key: string, named: Record<string, unknown>): string {
  if (key === 'driveTooltip.usage') {
    return `${named.used} used of ${named.total}, ${named.free} free (${named.percent}%)`;
  }

  return key;
}

describe('getDriveTooltipLines', () => {
  it('shows used, total, free, percent, file system and mount path', () => {
    expect(getDriveTooltipLines(drive, t)).toEqual([
      '412.0 GB used of 931.0 GB, 519.0 GB free (44%)',
      'ext4 · /mnt/data',
    ]);
  });

  it('leaves out the space line when the size is unknown', () => {
    expect(getDriveTooltipLines({
      ...drive,
      total_space: 0,
      file_system: '',
    }, t)).toEqual(['/mnt/data']);
  });

  it('shows the share of a Windows network drive instead of its letter', () => {
    expect(getDriveTooltipLines({
      ...drive,
      name: 'H: homes$',
      path: 'H:/',
      mount_point: 'H:\\',
      file_system: 'NTFS',
      drive_type: 'Network',
      total_space: 0,
      device_path: '\\\\vefs001\\homes$',
    }, t)).toEqual(['NTFS · \\\\vefs001\\homes$']);
  });

  it('shows the device of a drive that is not mounted', () => {
    expect(getDriveTooltipLines({
      ...drive,
      is_mounted: false,
      mount_point: '',
    }, t)).toEqual([
      'driveNotMounted',
      'ext4 · /dev/sda1',
    ]);
  });
});
