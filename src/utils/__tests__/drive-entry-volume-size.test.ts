// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it } from 'vitest';
import { createFolderEntry } from '@/test-support/dir-entries';
import type { DirEntry } from '@/types/dir-entry';
import { getDriveEntryVolumeSizeBytes } from '@/utils/drive-icon';
import { driveInfoToDirEntry } from '@/utils/virtual-locations';

describe('getDriveEntryVolumeSizeBytes', () => {
  it('returns null for regular directories and drives without space data', () => {
    const regularDirectory = createFolderEntry('D:/Apps');

    const directoryWithSizeButNoDriveMetadata: DirEntry = {
      ...regularDirectory,
      size: 1_000_000_000_000,
    };

    const wslDrive = driveInfoToDirEntry({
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
      device_path: '',
    });

    expect(getDriveEntryVolumeSizeBytes(regularDirectory)).toBeNull();
    expect(getDriveEntryVolumeSizeBytes(directoryWithSizeButNoDriveMetadata)).toBeNull();
    expect(getDriveEntryVolumeSizeBytes(wslDrive)).toBeNull();
  });
});
