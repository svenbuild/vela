// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';

const SECONDARY_WINDOW_LABEL = /^main-\d+$/;

function currentLabel(): string | null {
  try {
    return getCurrentWebviewWindow().label;
  }
  catch {
    return null;
  }
}

/** True in the main window; false in other windows and outside Tauri. */
export function isMainWebviewWindow(): boolean {
  return currentLabel() === 'main';
}

/** A further full window (Settings > General > Allow multiple windows): `main-1`, `main-2`, ... */
export function isSecondaryWebviewWindow(): boolean {
  return SECONDARY_WINDOW_LABEL.test(currentLabel() ?? '');
}

/** The main window or a further full window: a window that shows tabs and folders. */
export function isBrowserWebviewWindow(): boolean {
  return isMainWebviewWindow() || isSecondaryWebviewWindow();
}

let multipleWindowsAllowed = false;

/** Mirrors Settings > General > "Open a new window on every start" for stores that cannot import the settings store. */
export function setMultipleWindowsAllowed(allowed: boolean) {
  multipleWindowsAllowed = allowed;
}

export function areMultipleWindowsAllowed(): boolean {
  return multipleWindowsAllowed;
}
