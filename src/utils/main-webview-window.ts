// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';

/** True in the main window; false in other windows and outside Tauri. */
export function isMainWebviewWindow(): boolean {
  try {
    return getCurrentWebviewWindow().label === 'main';
  }
  catch {
    return false;
  }
}
