// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { systemDrives } from '@/stores/runtime/system-drives';
import { isSameOrDescendantPath } from '@/utils/normalize-path';

/**
 * Whether the path is on a cloud drive that downloads a file when it is read (Fylvo Desktop).
 * Vela reads nothing there on its own (thumbnails, folder sizes), so browsing loads no files.
 */
export function isOnDemandDrivePath(path: string): boolean {
  return systemDrives.value.some(drive => drive.drive_type === 'Cloud' && isSameOrDescendantPath(path, drive.path));
}
