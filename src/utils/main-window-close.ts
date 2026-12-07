// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { useStatusCenterStore } from '@/stores/runtime/status-center';
import { useWorkspacesStore } from '@/stores/storage/workspaces';

/** Sent by Rust on Windows when the main window gets a close request from outside. */
export const MAIN_WINDOW_CLOSE_REQUESTED_EVENT = 'main-window:close-requested';

/** Quits after saving the tabs, or hides to the tray while a file operation still runs. */
export async function handleMainWindowCloseRequest(): Promise<void> {
  const hasFileOperation = useStatusCenterStore().activeOperations
    .some(operation => operation.type !== 'dir-size');

  if (hasFileOperation) {
    await getCurrentWindow().hide();
    return;
  }

  await useWorkspacesStore().saveWorkspaces();
  await invoke('quit');
}

export function listenForMainWindowCloseRequests(): Promise<UnlistenFn> {
  return listen(MAIN_WINDOW_CLOSE_REQUESTED_EVENT, () => {
    void handleMainWindowCloseRequest();
  });
}
