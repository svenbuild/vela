// SPDX-License-Identifier: GPL-3.0-or-later

import { invoke } from '@tauri-apps/api/core';

export function setDefaultAppForMime(desktopId: string, mimeType: string) {
  return invoke<void>('set_default_app_for_mime', {
    desktopId,
    mimeType,
  });
}
