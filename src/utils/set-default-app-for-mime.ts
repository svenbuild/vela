// SPDX-License-Identifier: GPL-3.0-or-later

import { invoke } from '@tauri-apps/api/core';

// Error code from the Linux backend when ~/.config/mimeapps.list is a link.
export const MIMEAPPS_SYMLINK_ERROR = 'mimeapps-list-is-symlink';

export function setDefaultAppForMime(desktopId: string, mimeType: string) {
  return invoke<void>('set_default_app_for_mime', {
    desktopId,
    mimeType,
  });
}
