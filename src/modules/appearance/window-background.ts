// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { invoke } from '@tauri-apps/api/core';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import { platform } from '@tauri-apps/plugin-os';
import { parseColor } from '@/modules/glyph-palette';

// tauri.conf.json gives the main window an opaque black background (cheaper to draw). The native
// window and webview are cleared only while transparency is on, else GTK paints black behind it.
const OPAQUE_BACKGROUND: [number, number, number, number] = [0, 0, 0, 255];
const CLEAR_BACKGROUND: [number, number, number, number] = [0, 0, 0, 0];
let isClear = false;
let wantClear = false;
let isApplying = false;

async function applyBackground(clear: boolean): Promise<boolean> {
  try {
    const currentWindow = getCurrentWebviewWindow();

    if (currentWindow.label !== 'main') {
      return true;
    }

    const color = clear ? CLEAR_BACKGROUND : OPAQUE_BACKGROUND;

    // Windows ignores the alpha of the native window colour, so only the WebView2 background changes there
    if (platform() === 'windows') {
      await getCurrentWebview().setBackgroundColor(color);
    }
    else {
      await currentWindow.setBackgroundColor(color);
    }

    return true;
  }
  catch (error) {
    console.error('Failed to set the window background:', error);
    return false;
  }
}

/** One native call at a time; when it ends, the latest wish is applied if it changed meanwhile. */
export async function setWindowBackgroundClear(clear: boolean) {
  wantClear = clear;

  if (isApplying) {
    return;
  }

  isApplying = true;

  try {
    while (wantClear !== isClear) {
      const target = wantClear;

      if (!await applyBackground(target)) {
        break;
      }

      isClear = target;
    }
  }
  finally {
    isApplying = false;
  }
}

let rememberedColor = '';

/** Tells Rust the page colour, so the next start opens in it instead of black. Sent only when it changes. */
export function rememberWindowBackground() {
  try {
    if (getCurrentWebviewWindow().label !== 'main') {
      return;
    }

    const channels = parseColor(getComputedStyle(document.documentElement).getPropertyValue('--vela-bg'));

    if (!channels) {
      return;
    }

    const color = `#${channels.slice(0, 3).map(channel => Math.round(channel * 255).toString(16).padStart(2, '0')).join('')}`;

    if (color === rememberedColor) {
      return;
    }

    rememberedColor = color;
    invoke('set_startup_background', { color }).catch(error => console.error('Failed to remember the window background:', error));
  }
  catch (error) {
    console.error('Failed to read the window background:', error);
  }
}
