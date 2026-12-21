// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { afterEach, describe, expect, it } from 'vitest';
import { systemDrives } from '@/stores/runtime/system-drives';
import type { DriveInfo } from '@/types/drive-info';
import { isOnDemandDrivePath } from '@/utils/on-demand-drive';

function drive(path: string, driveType: string): DriveInfo {
  return {
    path,
    drive_type: driveType,
  } as DriveInfo;
}

describe('isOnDemandDrivePath', () => {
  afterEach(() => {
    systemDrives.value = [];
  });

  it('is true inside a cloud drive only', () => {
    systemDrives.value = [drive('/', 'SSD'), drive('/home/user/Fylvo', 'Cloud')];

    expect(isOnDemandDrivePath('/home/user/Fylvo')).toBe(true);
    expect(isOnDemandDrivePath('/home/user/Fylvo/Photos/a.jpg')).toBe(true);
    expect(isOnDemandDrivePath('/home/user/Fylvo-old/a.jpg')).toBe(false);
    expect(isOnDemandDrivePath('/home/user/Documents')).toBe(false);
  });
});
