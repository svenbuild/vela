// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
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
