// SPDX-License-Identifier: GPL-3.0-or-later

import { invoke } from '@tauri-apps/api/core';

export interface DriveEjectCapabilities {
  ejectable: boolean;
  canPowerOff: boolean;
}

export function getDriveEjectCapabilities(devicePath: string) {
  return invoke<DriveEjectCapabilities>('get_drive_eject_capabilities', { devicePath });
}

export function ejectDrive(devicePath: string, powerOff = false) {
  return invoke<void>('eject_drive', {
    devicePath,
    powerOff,
  });
}
