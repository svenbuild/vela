// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import toReadableBytes from '@/utils/to-readable-bytes';
import { getPathDisplayValue } from '@/utils/normalize-path';
import type { DriveInfo } from '@/types/drive-info';

type Translate = (key: string, named: Record<string, unknown>) => string;

/** Lines for the drive tooltip: space in use, then file system and mount path (the share for Windows shares). */
export function getDriveTooltipLines(drive: DriveInfo, t: Translate): string[] {
  const lines: string[] = [];

  if (!drive.is_mounted) {
    lines.push(t('driveNotMounted', {}));
  }
  else if (drive.total_space > 0) {
    lines.push(t('driveTooltip.usage', {
      used: toReadableBytes(drive.used_space, 1),
      total: toReadableBytes(drive.total_space, 1),
      free: toReadableBytes(drive.available_space, 1),
      percent: Math.round(drive.percent_used),
    }));
  }

  // Windows drive names leave out the server of a share, so the tooltip shows the share as is.
  const share = drive.device_path.startsWith('\\\\') ? drive.device_path : '';
  const location = drive.is_mounted ? drive.mount_point || drive.path : drive.device_path;
  lines.push([drive.file_system, share || getPathDisplayValue(location)].filter(Boolean).join(' · '));

  return lines;
}
