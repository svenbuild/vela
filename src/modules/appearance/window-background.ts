// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { invoke } from '@tauri-apps/api/core';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import { platform } from '@tauri-apps/plugin-os';
import { parseColor } from '@/modules/glyph-palette';
import { endStartupColour } from '@/utils/app-splash';
import { isBrowserWebviewWindow } from '@/utils/main-webview-window';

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

    if (!isBrowserWebviewWindow()) {
      return true;
    }

    const color = clear ? CLEAR_BACKGROUND : OPAQUE_BACKGROUND;

    // Windows ignores the alpha of the native window colour, so only the WebView2 background changes there
    if (platform() === 'windows') {
      // A see-through window must not show the app before the theme: the splash is opaque black again
      if (clear) {
        endStartupColour();
      }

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

let requestedKey: string | null = null;
let wantedColor: string | null = null;
let savedColor: string | null = null;
let isWriting = false;

/** One write at a time; when it ends, the latest wanted colour is written if it differs from the saved one. */
async function writeStartupBackground() {
  if (isWriting) {
    return;
  }

  isWriting = true;

  try {
    while (wantedColor !== null && wantedColor !== savedColor) {
      const color = wantedColor;

      try {
        await invoke('set_startup_background', { color });
        savedColor = color;
      }
      catch (error) {
        console.error('Failed to remember the window background:', error);
        // The next apply tries again
        requestedKey = null;
        break;
      }
    }
  }
  finally {
    isWriting = false;
  }
}

/**
 * Tells Rust the page colour, so the next start opens in it instead of black (Windows, main window).
 * With transparency on nothing is remembered: an opaque window backing would show behind the see-through page.
 * Sent only when the colour changes; the raw token is compared first, so most calls do no more.
 */
export function rememberWindowBackground(transparent: boolean) {
  try {
    if (platform() !== 'windows' || getCurrentWebviewWindow().label !== 'main') {
      return;
    }

    const raw = getComputedStyle(document.documentElement).getPropertyValue('--vela-bg').trim();
    const key = transparent ? 'transparent' : raw;

    if (!key || key === requestedKey) {
      return;
    }

    const channels = transparent ? null : parseColor(raw);

    if (!transparent && !channels) {
      return;
    }

    requestedKey = key;
    wantedColor = channels
      ? `#${channels.slice(0, 3).map(channel => Math.round(channel * 255).toString(16).padStart(2, '0')).join('')}`
      : '';
    void writeStartupBackground();
  }
  catch (error) {
    console.error('Failed to read the window background:', error);
  }
}
