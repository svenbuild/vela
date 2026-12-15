// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import { watch } from 'vue';
import { toast } from '@/components/ui/toaster';
import { i18n } from '@/localization';
import { useStatusCenterStore } from '@/stores/runtime/status-center';
import { flushLifetimeStats } from '@/stores/storage/lifetime-stats-hooks';
import { useWorkspacesStore } from '@/stores/storage/workspaces';

/**
 * Sent by Rust before Vela quits or restarts: a close request from outside on Windows, Quit in the
 * tray or a restart after an update. Only a close request from outside may hide instead.
 */
export const MAIN_WINDOW_CLOSE_REQUESTED_EVENT = 'main-window:close-requested';

export function hasActiveFileOperation(): boolean {
  return useStatusCenterStore().activeOperations.some(operation => operation.type !== 'dir-size');
}

export async function saveBeforeExit(): Promise<void> {
  await Promise.all([useWorkspacesStore().saveWorkspaces(), flushLifetimeStats()]);
}

/** Lets Rust quit or restart after saving the tabs and the stats, or hides to the tray while a file operation still runs. Rust checks its jobs again. */
export async function handleMainWindowCloseRequest(canHide = true): Promise<void> {
  if (canHide && hasActiveFileOperation()) {
    await invoke('hide_main_window');
    return;
  }

  await saveBeforeExit();
  await invoke('quit');
}

export function listenForMainWindowCloseRequests(): Promise<UnlistenFn> {
  return listen<{ canHide: boolean }>(MAIN_WINDOW_CLOSE_REQUESTED_EVENT, (event) => {
    void handleMainWindowCloseRequest(event.payload.canHide);
  });
}

/** Sent by Rust to a further window when it should close (title bar, taskbar, Alt+F4). */
export const SECONDARY_WINDOW_CLOSE_REQUESTED_EVENT = 'secondary-window:close-requested';

/**
 * A further window keeps no tabs. It closes at once; with file operations still running it stays
 * open, so they can still be paused or cancelled there, and closes when they end.
 */
let isWaitingToClose = false;

export async function closeSecondaryWindow(): Promise<void> {
  const currentWindow = getCurrentWebviewWindow();

  if (!hasActiveFileOperation()) {
    await currentWindow.destroy();
    return;
  }

  await invoke('keep_secondary_window_open');
  toast.info(i18n.global.t('settings.general.windowBusyWithFileOperations'));

  if (isWaitingToClose) {
    return;
  }

  isWaitingToClose = true;
  // Started after the answer to Rust, so operations that ended meanwhile are seen at once
  watch(hasActiveFileOperation, (active) => {
    if (!active) {
      void currentWindow.destroy();
    }
  }, { immediate: true });
}

export function listenForSecondaryWindowCloseRequests(): Promise<UnlistenFn> {
  // Only this window's own close request, not those of other windows
  return getCurrentWebviewWindow().listen(SECONDARY_WINDOW_CLOSE_REQUESTED_EVENT, () => {
    void closeSecondaryWindow();
  });
}
