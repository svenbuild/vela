// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { getCurrentWebview } from '@tauri-apps/api/webview';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import { platform } from '@tauri-apps/plugin-os';

// tauri.conf.json gives the main window an opaque black background (cheaper to draw). The native
// window and webview are cleared only while transparency is on, else GTK paints black behind it.
const OPAQUE_BACKGROUND: [number, number, number, number] = [0, 0, 0, 255];
const CLEAR_BACKGROUND: [number, number, number, number] = [0, 0, 0, 0];
let isClear = false;

export async function setWindowBackgroundClear(clear: boolean) {
  if (clear === isClear) {
    return;
  }

  try {
    const currentWindow = getCurrentWebviewWindow();

    if (currentWindow.label !== 'main') {
      return;
    }

    const color = clear ? CLEAR_BACKGROUND : OPAQUE_BACKGROUND;

    // Windows ignores the alpha of the native window colour, so only the WebView2 background changes there
    if (platform() === 'windows') {
      await getCurrentWebview().setBackgroundColor(color);
    }
    else {
      await currentWindow.setBackgroundColor(color);
    }

    isClear = clear;
  }
  catch (error) {
    console.error('Failed to set the window background:', error);
  }
}
